//! How games go, trace against trace: length, pace, trains, revenue, pars and holdings. Made
//! to set the bot's games beside people's, on the same deals:
//!     cargo run --release -p bot --example botgames -- --from traces/human.txt.gz \
//!         --games 187 --seats base --out /tmp/bots.txt.gz
//!     target/release/stats traces/human.txt.gz /tmp/bots.txt.gz
//! Each column is one trace. Games ended by agreement count only toward the rounds they
//! reached; length, endings and wins count finished games.

use std::path::Path;

use std::collections::HashMap;

use bot::eval::{Weights, company_runs, horizon, settled};
use bot::plans::{Plan, find, plan_run};
use bot::player::decider;
use bot::starts::read_trace;
use sim::data::{BROWN_CITY_TILES, COMPANY_NAMES, COMPANY_VALUE, NONE, PHASE_NAMES, TRAIN_NAMES};
use sim::{Kind, MAX_PLAYERS, Move, NCOMPANIES, NCORPS, NTRAINS, Round, State};

/// Rounds shown in the round-by-round tables.
const ROUNDS: usize = 24;

#[derive(Default)]
struct Game {
    players: usize,
    finished: bool,
    moves: usize,
    srs: usize,
    ors: usize,
    /// 0 last set, 1 bankruptcy, 2 a price at 450
    end: usize,
    end_phase: usize,
    /// each seat's share of the win
    wins: [f64; MAX_PLAYERS],
    final_worth: f64,
    /// the operating round, counted from the first, in which each phase began
    phase_at: [Option<usize>; 7],
    depot: [usize; NTRAINS],
    rusted: usize,
    trades: usize,
    upgrades: usize,
    discards: usize,
    /// total run revenue in each operating round
    revenue: Vec<f64>,
    runs: usize,
    pays: usize,
    holds: usize,
    /// price, and whether it came with a major's shareholding in the auction
    pars: Vec<(u32, bool)>,
    /// stock round of each par outside the auction
    par_sr: Vec<usize>,
    /// at the start of each stock round: shares and cash per player, companies floated
    sr_shares: Vec<f64>,
    sr_cash: Vec<f64>,
    sr_floated: Vec<f64>,
    /// shares bought and sold in each stock round
    sr_bought: Vec<f64>,
    sr_sold: Vec<f64>,
    lays: usize,
    tokens: usize,
    /// tokens that lower another company's run when they go down, splits that do, and
    /// tokens or lays that lower the run of another company's best plan
    run_blocks: usize,
    split_blocks: usize,
    plan_blocks: usize,
    /// each private bought in the auction: the buyer's seat and the price
    bought: [Option<(usize, u32)>; NCOMPANIES],
    auction_moves: usize,
    /// the seat that acts first in the first stock round, and each seat's cash then
    sr1_first: Option<usize>,
    sr1_cash: [f64; MAX_PLAYERS],
    /// floated companies on a gray space at each stock round's start, and in all; moves into
    /// and out of gray between one stock round's start and the next; shares bought there
    sr_gray: Vec<f64>,
    gray_srs: usize,
    into_gray: usize,
    out_of_gray: usize,
    gray_buys: usize,
    /// at the end, the worth of shares in companies ever gray at a stock round's start: the
    /// winner's, and the mean of the others'
    gray_worth_winner: f64,
    gray_worth_others: f64,
    /// shares companies bought back from the market and what they paid, and shares put back
    /// on sale at 100 by reissuing
    redeemed: usize,
    redeem_cost: f64,
    reissues: usize,
    reissued: usize,
}

/// The finished games of a set.
fn fin(g: &[Game]) -> Vec<&Game> {
    g.iter().filter(|x| x.finished).collect()
}

/// Weights for the horizon plans are judged by: worth alone, which leaves the clock as it is.
fn plain() -> Weights {
    Weights::parse("worth 1").unwrap()
}

fn trains_held(s: &State) -> usize {
    (0..NCORPS).map(|c| s.corps[c].ntrains as usize).sum()
}

fn study(g: &bot::starts::TraceGame) -> Game {
    let mut s = State::new(&g.setup);
    let n = s.n();
    let mut out = Game {
        players: n,
        moves: g.moves.len(),
        ..Game::default()
    };
    let mut label = String::new();
    let mut phase = s.phase as usize;
    let mut gray = [false; NCORPS];
    let mut ever_gray = [false; NCORPS];
    for text in &g.moves {
        let now = s.label();
        if now != label {
            if s.round == Round::Stock {
                out.srs += 1;
                let shares: usize = (0..n)
                    .map(|p| {
                        (0..NCORPS)
                            .map(|c| s.num_shares(p, c) as usize)
                            .sum::<usize>()
                    })
                    .sum();
                let cash: i64 = (0..n).map(|p| s.players[p].cash as i64).sum();
                out.sr_shares.push(shares as f64 / n as f64);
                out.sr_cash.push(cash as f64 / n as f64);
                out.sr_floated
                    .push((0..NCORPS).filter(|&c| s.corps[c].floated).count() as f64);
                out.sr_bought.push(0.0);
                out.sr_sold.push(0.0);
                let now: [bool; NCORPS] =
                    std::array::from_fn(|c| s.corps[c].floated && s.unlimited(c));
                for c in 0..NCORPS {
                    out.into_gray += (now[c] && !gray[c]) as usize;
                    out.out_of_gray += (!now[c] && gray[c] && s.corps[c].floated) as usize;
                    ever_gray[c] |= now[c];
                }
                gray = now;
                let k = gray.iter().filter(|&&g| g).count();
                out.gray_srs += k;
                out.sr_gray.push(k as f64);
            } else if s.round == Round::Operating {
                out.ors += 1;
                out.revenue.push(0.0);
            }
            label = now;
        }
        let m = Move::parse(text).expect("a move the trace played");
        if s.round == Round::Auction {
            out.auction_moves += 1;
        } else if out.sr1_first.is_none() && s.round == Round::Stock {
            out.sr1_first = Some(decider(&s));
            for p in 0..n {
                out.sr1_cash[p] = s.players[p].cash as f64;
            }
        }
        let auction = (s.round == Round::Auction).then(|| (decider(&s), s.bids, s.companies));
        let before = trains_held(&s);
        let stock = s.depot;
        let round = s.round;
        let split = m.kind() == Kind::Lay && BROWN_CITY_TILES.contains(&m.a());
        if matches!(m.kind(), Kind::BuyIpo | Kind::BuyMarket) && s.unlimited(m.a() as usize) {
            out.gray_buys += 1;
        }
        if m.kind() == Kind::Redeem {
            out.redeemed += m.a() as usize;
            out.redeem_cost += m.a() as f64 * s.price(s.operator()) as f64;
        }
        if m.kind() == Kind::Reissue {
            out.reissues += 1;
            out.reissued += s.corps[s.operator()].reserved as usize;
        }
        let blocking =
            (m.kind() == Kind::Token || m.kind() == Kind::Lay) && round == Round::Operating;
        let watch = blocking.then(|| {
            let h = horizon(&s, &plain());
            let own = s.operator();
            let runs = company_runs(&s);
            let plans: Vec<(usize, Plan, f64)> = (0..NCORPS)
                .filter(|&c| c != own)
                .filter_map(|c| {
                    let p = *find(&s, c, 4, h).list().first()?;
                    Some((c, p, plan_run(&s, c, &p)))
                })
                .collect();
            (own, runs, plans)
        });
        s.apply(m);
        if let Some((own, runs, plans)) = watch {
            let after = settled(&s).unwrap_or(s);
            let now = company_runs(&after);
            let cut = (0..NCORPS).any(|c| c != own && now[c] < runs[c]);
            if cut && m.kind() == Kind::Token {
                out.run_blocks += 1;
            }
            if cut && split {
                out.split_blocks += 1;
            }
            if plans.iter().any(|&(c, p, r)| plan_run(&after, c, &p) < r) {
                out.plan_blocks += 1;
            }
        }
        let after = trains_held(&s);
        match m.kind() {
            Kind::Run => {
                out.runs += 1;
                if let Some(r) = out.revenue.last_mut() {
                    *r += m.lo() as f64;
                }
            }
            Kind::Pay => out.pays += 1,
            Kind::Hold => out.holds += 1,
            Kind::Par => {
                out.pars.push((m.lo(), round == Round::Auction));
                if round == Round::Stock {
                    out.par_sr.push(out.srs);
                }
                if let Some(b) = out.sr_bought.last_mut() {
                    *b += 2.0;
                }
            }
            Kind::BuyIpo | Kind::BuyMarket => {
                if let Some(b) = out.sr_bought.last_mut() {
                    *b += 1.0;
                }
            }
            Kind::Sell => {
                if let Some(x) = out.sr_sold.last_mut() {
                    *x += m.b() as f64;
                }
            }
            Kind::TrainDepot => {
                // the train bought is the one gone from the depot; D trains are unlimited,
                // so the depot keeps no count of them
                let k = (0..NTRAINS)
                    .find(|&k| s.depot[k] < stock[k])
                    .unwrap_or(NTRAINS - 1);
                out.depot[k] += 1;
                out.rusted += (before + 1).saturating_sub(after);
            }
            Kind::TrainFrom => out.trades += 1,
            Kind::Trade => {
                out.upgrades += 1;
                out.rusted += before.saturating_sub(after);
            }
            Kind::Discard => out.discards += 1,
            Kind::Lay => out.lays += 1,
            Kind::Token => out.tokens += 1,
            _ => {}
        }
        if let Some((actor, bids, owners)) = auction {
            for co in 0..NCOMPANIES {
                let p = s.companies[co].owner as usize;
                if owners[co].owner != NONE || p >= n {
                    continue;
                }
                // what the buyer bid, or paid outright for the cheapest
                let price = if m.kind() == Kind::Bid && m.a() as usize == co && actor == p {
                    m.lo()
                } else {
                    bids[co][p]
                };
                out.bought[co] = Some((p, price));
            }
        }
        while phase < s.phase as usize {
            phase += 1;
            out.phase_at[phase] = Some(out.ors);
        }
    }
    out.finished = s.over();
    out.end_phase = s.phase as usize;
    if out.finished {
        out.end = if s.max_reached {
            2
        } else if s.players[..n].iter().any(|p| p.bankrupt) {
            1
        } else {
            0
        };
        let worth: Vec<i32> = (0..n).map(|p| s.worth(p)).collect();
        let best = *worth.iter().max().unwrap();
        let tied = worth.iter().filter(|&&w| w == best).count() as f64;
        for p in 0..n {
            if worth[p] == best {
                out.wins[p] = 1.0 / tied;
            }
        }
        out.final_worth = worth.iter().map(|&w| w as f64).sum::<f64>() / n as f64;
        let held = |p: usize| -> f64 {
            (0..NCORPS)
                .filter(|&c| ever_gray[c] && s.corps[c].has_price)
                .map(|c| s.num_shares(p, c) as f64 * s.price(c) as f64)
                .sum()
        };
        let winner = (0..n).find(|&p| worth[p] == best).unwrap();
        out.gray_worth_winner = held(winner);
        out.gray_worth_others =
            (0..n).filter(|&p| p != winner).map(held).sum::<f64>() / (n - 1) as f64;
    }
    out
}

/// Mean of the values present, and how many there were.
fn mean(xs: impl Iterator<Item = f64>) -> (f64, usize) {
    let (mut sum, mut k) = (0.0, 0);
    for x in xs {
        sum += x;
        k += 1;
    }
    (if k == 0 { 0.0 } else { sum / k as f64 }, k)
}

struct Table {
    names: Vec<String>,
}

impl Table {
    fn head(&self, title: &str) {
        print!("\n{title:<34}");
        for n in &self.names {
            print!("{n:>16}");
        }
        println!();
    }

    fn row(&self, label: &str, cells: &[String]) {
        print!("{label:<34}");
        for c in cells {
            print!("{c:>16}");
        }
        println!();
    }
}

fn num(x: f64) -> String {
    if x.abs() >= 100.0 {
        format!("{x:.0}")
    } else {
        format!("{x:.1}")
    }
}

fn pct(x: f64) -> String {
    format!("{:.0}%", 100.0 * x)
}

fn main() {
    let paths: Vec<String> = std::env::args().skip(1).collect();
    if paths.is_empty() {
        eprintln!("usage: stats TRACE...");
        std::process::exit(2);
    }
    let sets: Vec<Vec<Game>> = paths
        .iter()
        .map(|p| {
            read_trace(Path::new(p))
                .unwrap_or_else(|e| panic!("{e}"))
                .iter()
                .map(study)
                .collect()
        })
        .collect();
    let t = Table {
        names: paths
            .iter()
            .map(|p| {
                let name = Path::new(p).file_name().unwrap().to_string_lossy();
                name.trim_end_matches(".gz")
                    .trim_end_matches(".txt")
                    .to_string()
            })
            .collect(),
    };
    let each =
        |f: &dyn Fn(&[Game]) -> String| -> Vec<String> { sets.iter().map(|g| f(g)).collect() };

    t.head("Games");
    t.row("games", &each(&|g| g.len().to_string()));
    t.row("finished", &each(&|g| fin(g).len().to_string()));
    for np in [3, 4] {
        t.row(
            &format!("{np} players"),
            &each(&|g| g.iter().filter(|x| x.players == np).count().to_string()),
        );
    }

    t.head("Length (finished games)");
    t.row(
        "moves",
        &each(&|g| num(mean(fin(g).iter().map(|x| x.moves as f64)).0)),
    );
    t.row(
        "stock rounds",
        &each(&|g| num(mean(fin(g).iter().map(|x| x.srs as f64)).0)),
    );
    t.row(
        "operating rounds",
        &each(&|g| num(mean(fin(g).iter().map(|x| x.ors as f64)).0)),
    );
    let ends = ["last set", "bankruptcy", "a price at 450"];
    for (e, name) in ends.iter().enumerate() {
        t.row(
            &format!("ended by {name}"),
            &each(&|g| {
                let f = fin(g);
                pct(f.iter().filter(|x| x.end == e).count() as f64 / f.len().max(1) as f64)
            }),
        );
    }
    for (k, name) in PHASE_NAMES.iter().enumerate() {
        t.row(
            &format!("ended in {name}"),
            &each(&|g| {
                let f = fin(g);
                pct(f.iter().filter(|x| x.end_phase == k).count() as f64 / f.len().max(1) as f64)
            }),
        );
    }
    t.row(
        "final worth per player",
        &each(&|g| num(mean(fin(g).iter().map(|x| x.final_worth)).0)),
    );
    for np in [3, 4] {
        for seat in 0..np {
            t.row(
                &format!("{np}p: seat {} wins", (b'A' + seat as u8) as char),
                &each(&|g| {
                    let f: Vec<&Game> = fin(g).into_iter().filter(|x| x.players == np).collect();
                    pct(mean(f.iter().map(|x| x.wins[seat])).0)
                }),
            );
        }
    }

    t.head("Pace: OR in which a phase began");
    for (k, name) in PHASE_NAMES.iter().enumerate().skip(1) {
        t.row(
            name,
            &each(&|g| {
                let (m, c) = mean(g.iter().filter_map(|x| x.phase_at[k]).map(|o| o as f64));
                format!("{} ({})", num(m), c)
            }),
        );
    }

    t.head("Trains per game (finished games)");
    for (k, name) in TRAIN_NAMES.iter().enumerate() {
        t.row(
            &format!("{name} bought from the depot"),
            &each(&|g| num(mean(fin(g).iter().map(|x| x.depot[k] as f64)).0)),
        );
    }
    t.row(
        "rusted",
        &each(&|g| num(mean(fin(g).iter().map(|x| x.rusted as f64)).0)),
    );
    t.row(
        "bought from a company",
        &each(&|g| num(mean(fin(g).iter().map(|x| x.trades as f64)).0)),
    );
    t.row(
        "upgraded",
        &each(&|g| num(mean(fin(g).iter().map(|x| x.upgrades as f64)).0)),
    );
    t.row(
        "discarded",
        &each(&|g| num(mean(fin(g).iter().map(|x| x.discards as f64)).0)),
    );

    t.head("Operating");
    t.row(
        "revenue per run",
        &each(&|g| {
            let total: f64 = g.iter().map(|x| x.revenue.iter().sum::<f64>()).sum();
            let runs: usize = g.iter().map(|x| x.runs).sum();
            num(total / runs.max(1) as f64)
        }),
    );
    t.row(
        "dividends paid",
        &each(&|g| {
            let pays: usize = g.iter().map(|x| x.pays).sum();
            let holds: usize = g.iter().map(|x| x.holds).sum();
            pct(pays as f64 / (pays + holds).max(1) as f64)
        }),
    );
    t.row(
        "tiles laid per game",
        &each(&|g| num(mean(fin(g).iter().map(|x| x.lays as f64)).0)),
    );
    t.row(
        "tokens per game",
        &each(&|g| num(mean(fin(g).iter().map(|x| x.tokens as f64)).0)),
    );
    t.row(
        "tokens cutting a run",
        &each(&|g| num(mean(fin(g).iter().map(|x| x.run_blocks as f64)).0)),
    );
    t.row(
        "splits cutting a run",
        &each(&|g| num(mean(fin(g).iter().map(|x| x.split_blocks as f64)).0)),
    );
    t.row(
        "tokens, lays cutting a plan",
        &each(&|g| num(mean(fin(g).iter().map(|x| x.plan_blocks as f64)).0)),
    );

    t.head("Gray market (finished games)");
    t.row(
        "games with a company in gray",
        &each(&|g| pct(mean(fin(g).iter().map(|x| (x.gray_srs > 0) as u8 as f64)).0)),
    );
    t.row(
        "company-SRs in gray per game",
        &each(&|g| num(mean(fin(g).iter().map(|x| x.gray_srs as f64)).0)),
    );
    t.row(
        "moves into gray per game",
        &each(&|g| num(mean(fin(g).iter().map(|x| x.into_gray as f64)).0)),
    );
    t.row(
        "moves out of gray per game",
        &each(&|g| num(mean(fin(g).iter().map(|x| x.out_of_gray as f64)).0)),
    );
    t.row(
        "shares bought in gray per game",
        &each(&|g| num(mean(fin(g).iter().map(|x| x.gray_buys as f64)).0)),
    );
    t.row(
        "winner's worth in once-gray cos",
        &each(&|g| num(mean(fin(g).iter().map(|x| x.gray_worth_winner)).0)),
    );
    t.row(
        "others' worth in once-gray cos",
        &each(&|g| num(mean(fin(g).iter().map(|x| x.gray_worth_others)).0)),
    );

    t.head("Redeeming and reissuing (finished games)");
    t.row(
        "games with a redeem",
        &each(&|g| pct(mean(fin(g).iter().map(|x| (x.redeemed > 0) as u8 as f64)).0)),
    );
    t.row(
        "shares redeemed per game",
        &each(&|g| num(mean(fin(g).iter().map(|x| x.redeemed as f64)).0)),
    );
    t.row(
        "price paid per share redeemed",
        &each(&|g| {
            let cost: f64 = fin(g).iter().map(|x| x.redeem_cost).sum();
            let n: usize = fin(g).iter().map(|x| x.redeemed).sum();
            num(cost / n.max(1) as f64)
        }),
    );
    t.row(
        "games with a reissue",
        &each(&|g| pct(mean(fin(g).iter().map(|x| (x.reissues > 0) as u8 as f64)).0)),
    );
    t.row(
        "reissues per game",
        &each(&|g| num(mean(fin(g).iter().map(|x| x.reissues as f64)).0)),
    );
    t.row(
        "shares reissued per game",
        &each(&|g| num(mean(fin(g).iter().map(|x| x.reissued as f64)).0)),
    );

    t.head("Pars");
    t.row(
        "companies parred per game",
        &each(&|g| num(mean(fin(g).iter().map(|x| x.pars.len() as f64)).0)),
    );
    t.row(
        "stock round of a par",
        &each(&|g| num(mean(g.iter().flat_map(|x| x.par_sr.iter().map(|&r| r as f64))).0)),
    );
    for (auction, what) in [(true, "major"), (false, "other")] {
        for price in [67, 80, 95, 100] {
            t.row(
                &format!("{what} parred at {price}"),
                &each(&|g| {
                    let all: Vec<u32> = g
                        .iter()
                        .flat_map(|x| x.pars.iter().filter(|p| p.1 == auction).map(|p| p.0))
                        .collect();
                    pct(all.iter().filter(|&&p| p == price).count() as f64
                        / all.len().max(1) as f64)
                }),
            );
        }
    }

    t.head("Auction");
    t.row(
        "moves",
        &each(&|g| num(mean(g.iter().map(|x| x.auction_moves as f64)).0)),
    );
    for co in 0..NCOMPANIES {
        let sold = |g: &[Game]| -> Vec<(usize, u32, usize)> {
            g.iter()
                .filter_map(|x| x.bought[co].map(|(p, price)| (p, price, x.players)))
                .collect()
        };
        if sets.iter().all(|g| sold(g).is_empty()) {
            continue;
        }
        let name = COMPANY_NAMES[co];
        t.row(
            &format!("{name} (face {}) price", COMPANY_VALUE[co]),
            &each(&|g| {
                let v = sold(g);
                format!(
                    "{} ({})",
                    num(mean(v.iter().map(|x| x.1 as f64)).0),
                    v.len()
                )
            }),
        );
        for np in [3, 4] {
            t.row(
                &format!("  {np}p buyer's seat"),
                &each(&|g| {
                    let v: Vec<usize> = sold(g).iter().filter(|x| x.2 == np).map(|x| x.0).collect();
                    (0..np)
                        .map(|seat| {
                            let k = v.iter().filter(|&&p| p == seat).count();
                            let share = 100.0 * k as f64 / v.len().max(1) as f64;
                            format!("{}{:.0}", (b'A' + seat as u8) as char, share)
                        })
                        .collect::<Vec<_>>()
                        .join(" ")
                }),
            );
        }
    }
    for np in [3, 4] {
        for seat in 0..np {
            let ch = (b'A' + seat as u8) as char;
            t.row(
                &format!("{np}p: seat {ch} spent"),
                &each(&|g| {
                    let v = g.iter().filter(|x| x.players == np).map(|x| {
                        x.bought
                            .iter()
                            .flatten()
                            .filter(|b| b.0 == seat)
                            .map(|b| b.1 as f64)
                            .sum()
                    });
                    num(mean(v).0)
                }),
            );
            t.row(
                &format!("{np}p: seat {ch} first in SR1"),
                &each(&|g| {
                    let v = g
                        .iter()
                        .filter(|x| x.players == np && x.sr1_first.is_some())
                        .map(|x| if x.sr1_first == Some(seat) { 1.0 } else { 0.0 });
                    pct(mean(v).0)
                }),
            );
        }
    }

    let by_round = |title: &str, f: &dyn Fn(&Game) -> &Vec<f64>| {
        t.head(title);
        for r in 0..ROUNDS {
            let cells = each(&|g| {
                let (m, c) = mean(g.iter().filter_map(|x| f(x).get(r).copied()));
                if c == 0 {
                    "-".into()
                } else {
                    format!("{} ({})", num(m), c)
                }
            });
            if cells.iter().all(|c| c == "-") {
                break;
            }
            t.row(&format!("{}", r + 1), &cells);
        }
    };
    by_round("Revenue of all runs, by OR (games)", &|x| &x.revenue);
    by_round("Shares per player at SR start", &|x| &x.sr_shares);
    by_round("Cash per player at SR start", &|x| &x.sr_cash);
    by_round("Companies floated at SR start", &|x| &x.sr_floated);
    by_round("Companies in gray at SR start", &|x| &x.sr_gray);
    by_round("Shares bought in each SR", &|x| &x.sr_bought);
    by_round("Shares sold in each SR", &|x| &x.sr_sold);

    // what each seat ends the auction holding, most common first
    for (name, g) in t.names.iter().zip(&sets) {
        for np in [3, 4] {
            println!("\nPrivates each seat bought, {np} players, {name}");
            for seat in 0..np {
                let mut count: HashMap<String, usize> = HashMap::new();
                let games: Vec<&Game> = g.iter().filter(|x| x.players == np).collect();
                for x in &games {
                    let mut held: Vec<&str> = (0..NCOMPANIES)
                        .filter(|&co| x.bought[co].is_some_and(|b| b.0 == seat))
                        .map(|co| COMPANY_NAMES[co])
                        .collect();
                    held.sort();
                    let key = if held.is_empty() {
                        "-".to_string()
                    } else {
                        held.join("+")
                    };
                    *count.entry(key).or_default() += 1;
                }
                let mut top: Vec<(String, usize)> = count.into_iter().collect();
                top.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
                let list: Vec<String> = top
                    .iter()
                    .take(4)
                    .map(|(k, c)| {
                        format!("{k} {:.0}%", 100.0 * *c as f64 / games.len().max(1) as f64)
                    })
                    .collect();
                println!("  {}: {}", (b'A' + seat as u8) as char, list.join(", "));
            }
        }
    }
}
