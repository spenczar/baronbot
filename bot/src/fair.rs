//! The fair test: bot A against copies of bot B, or against a field of bots, every deal
//! played with A in each seat.

use std::fmt::Write as _;
use std::sync::atomic::{AtomicUsize, Ordering};

use sim::data::{COMPANY_NAMES, CORP_NAMES};
use sim::{CFOR, EST, GLG, MAX_PLAYERS, Move, NORD, OUEST, PLM, SAC, Setup, State};

use crate::player::{Player, choose, decider, decision_rng};
use crate::rng::mix;

/// A position a deal starts from.
pub struct Start {
    pub label: String,
    pub state: State,
}

/// The ten setups: the French major sold with its shareholding, and the teleport left in.
pub fn fresh_starts(players: usize) -> Vec<Start> {
    let names: Vec<String> = ["A", "B", "C", "D"][..players]
        .iter()
        .map(|x| x.to_string())
        .collect();
    let mut v = Vec::new();
    for major in [PLM, OUEST, NORD, EST, CFOR] {
        for teleport in [SAC, GLG] {
            let setup = Setup {
                players: names.clone(),
                major,
                teleport,
            };
            v.push(Start {
                label: format!(
                    "major={} teleport={}",
                    CORP_NAMES[major as usize], COMPANY_NAMES[teleport as usize]
                ),
                state: State::new(&setup),
            });
        }
    }
    v
}

pub struct Test<'a> {
    pub a: &'a Player,
    /// A's opponents: one bot, whose copies take every other seat, or several, which take
    /// the other seats in turn (`seats`)
    pub field: &'a [Player],
    pub starts: &'a [Start],
    /// where the starts came from, for the report
    pub source: &'a str,
    pub deals: usize,
    pub seed: u64,
    pub threads: usize,
    /// a game that reaches this many moves has stalled
    pub max_moves: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    /// a share price reached 450
    Max,
    Bankrupt,
    /// the last set of operating rounds finished
    LastSet,
    /// no legal moves before the end
    Stuck,
    /// too many moves
    TooLong,
}

impl End {
    pub fn stalled(self) -> bool {
        matches!(self, End::Stuck | End::TooLong)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Game {
    pub worth: [i32; MAX_PLAYERS],
    pub end: End,
    pub moves: usize,
    /// of the moves played, to tell games apart
    pub fingerprint: u64,
}

/// Plays one game to the end. `seats[p]` plays for player p.
pub fn play(start: &State, seats: &[&Player], deal: u64, max_moves: usize) -> Game {
    let mut s = *start;
    let mut buf: Vec<Move> = Vec::with_capacity(256);
    let mut moves = 0;
    let mut fingerprint = 0;
    let end = loop {
        if s.over() {
            break if s.max_reached {
                End::Max
            } else if s.players[..s.n()].iter().any(|p| p.bankrupt) {
                End::Bankrupt
            } else {
                End::LastSet
            };
        }
        buf.clear();
        s.legal(&mut buf);
        if buf.is_empty() {
            break End::Stuck;
        }
        if moves >= max_moves {
            break End::TooLong;
        }
        let p = decider(&s);
        let mut rng = decision_rng(deal, moves, seats[p].salt);
        let m = choose(&s, &buf, seats[p], &mut rng);
        debug_assert!(buf.iter().any(|x| x.covers(m)), "{m} is not legal");
        s.apply(m);
        fingerprint = mix(fingerprint, m.0);
        moves += 1;
    };
    let mut worth = [0; MAX_PLAYERS];
    for (p, w) in worth.iter_mut().enumerate().take(s.n()) {
        *w = s.worth(p);
    }
    Game {
        worth,
        end,
        moves,
        fingerprint,
    }
}

/// Every game of a test, numbered `deal * n + seat`, where `seat` is where A sits.
pub struct Results {
    pub n: usize,
    pub games: Vec<Game>,
}

/// A game as a line of a journal (`run_from`): its number, how it ended, its moves, its
/// fingerprint and each player's worth.
pub fn journal_line(g: usize, game: &Game, n: usize) -> String {
    let end = match game.end {
        End::Max => "max",
        End::Bankrupt => "bankrupt",
        End::LastSet => "last",
        End::Stuck => "stuck",
        End::TooLong => "long",
    };
    let mut o = format!("{g} {end} {} {:x}", game.moves, game.fingerprint);
    for w in &game.worth[..n] {
        let _ = write!(o, " {w}");
    }
    o.push('\n');
    o
}

/// The game a journal line holds, or None if the line is not one.
pub fn parse_journal_line(line: &str, n: usize) -> Option<(usize, Game)> {
    let f: Vec<&str> = line.split_whitespace().collect();
    if f.len() != 4 + n {
        return None;
    }
    let end = match f[1] {
        "max" => End::Max,
        "bankrupt" => End::Bankrupt,
        "last" => End::LastSet,
        "stuck" => End::Stuck,
        "long" => End::TooLong,
        _ => return None,
    };
    let mut worth = [0; MAX_PLAYERS];
    for (w, x) in worth.iter_mut().zip(&f[4..]) {
        *w = x.parse().ok()?;
    }
    let game = Game {
        worth,
        end,
        moves: f[2].parse().ok()?,
        fingerprint: u64::from_str_radix(f[3], 16).ok()?,
    };
    Some((f[0].parse().ok()?, game))
}

/// Who plays game `seat` of deal `deal`: A in that seat, and the field in the others, from
/// entry `deal` on and round, so that every game of a deal meets the same opponents in the
/// same order around the table, and a field of F bots meets each run of F - 1 in turn.
pub fn seats<'a>(t: &Test<'a>, deal: usize, seat: usize, n: usize) -> Vec<&'a Player> {
    let mut k = 0;
    (0..n)
        .map(|p| {
            if p == seat {
                return t.a;
            }
            let x = &t.field[(deal + k) % t.field.len()];
            k += 1;
            x
        })
        .collect()
}

pub fn deal_seed(seed: u64, deal: usize) -> u64 {
    mix(seed, deal as u64)
}

pub fn run(t: &Test) -> Results {
    run_from(t, Vec::new(), &|_, _| {})
}

/// `run`, with some games already played (`done`, numbered as in `Results`), and `record`
/// told of each game as it finishes. A game depends only on its deal, seat and the bots, so
/// a test that stopped part way can be taken up again from the games it recorded, and ends
/// as it would have.
pub fn run_from(
    t: &Test,
    done: Vec<(usize, Game)>,
    record: &(dyn Fn(usize, &Game) + Sync),
) -> Results {
    let n = t.starts[0].state.n();
    assert!(
        t.starts.iter().all(|s| s.state.n() == n),
        "every start must have the same number of players"
    );
    let total = t.deals * n;
    let mut have = vec![false; total];
    let done: Vec<(usize, Game)> = done.into_iter().filter(|&(g, _)| g < total).collect();
    for &(g, _) in &done {
        have[g] = true;
    }
    let next = AtomicUsize::new(0);
    let mut found: Vec<(usize, Game)> = std::thread::scope(|sc| {
        let hands: Vec<_> = (0..t.threads.max(1))
            .map(|_| {
                sc.spawn(|| {
                    let mut mine = Vec::new();
                    loop {
                        let g = next.fetch_add(1, Ordering::Relaxed);
                        if g >= total {
                            break mine;
                        }
                        if have[g] {
                            continue;
                        }
                        let (deal, seat) = (g / n, g % n);
                        let start = &t.starts[deal % t.starts.len()].state;
                        let game = play(
                            start,
                            &seats(t, deal, seat, n),
                            deal_seed(t.seed, deal),
                            t.max_moves,
                        );
                        record(g, &game);
                        mine.push((g, game));
                    }
                })
            })
            .collect();
        hands.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    found.extend(done);
    found.sort_by_key(|(g, _)| *g);
    found.dedup_by_key(|(g, _)| *g);
    assert_eq!(found.len(), total, "every game once");
    Results {
        n,
        games: found.into_iter().map(|(_, g)| g).collect(),
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Stat {
    pub mean: f64,
    pub se: f64,
}

impl Stat {
    fn of(xs: &[f64]) -> Stat {
        let k = xs.len() as f64;
        if xs.is_empty() {
            return Stat { mean: 0.0, se: 0.0 };
        }
        let mean = xs.iter().sum::<f64>() / k;
        if xs.len() < 2 {
            return Stat { mean, se: 0.0 };
        }
        let var = xs.iter().map(|x| (x - mean) * (x - mean)).sum::<f64>() / (k - 1.0);
        Stat {
            mean,
            se: (var / k).sqrt(),
        }
    }
}

pub struct Summary {
    pub n: usize,
    pub deals: usize,
    pub stalled_deals: usize,
    /// stalled games: stuck, too long
    pub stalls: [usize; 2],
    pub win: Stat,
    pub share: Stat,
    pub margin: Stat,
    /// A's win rate in each seat
    pub by_seat: Vec<f64>,
    pub ends: [usize; 3],
    pub moves: f64,
    /// deals kept whose games differ from every other kept deal's
    pub distinct: usize,
}

/// A's result in one game: its win (split on a tie), its share of all worth, and its margin
/// over the best other player.
fn result(g: &Game, n: usize, seat: usize) -> (f64, f64, f64) {
    let w = &g.worth[..n];
    let top = *w.iter().max().unwrap();
    let tied = w.iter().filter(|&&x| x == top).count();
    let win = if w[seat] == top {
        1.0 / tied as f64
    } else {
        0.0
    };
    let total: i32 = w.iter().sum();
    let share = if total > 0 {
        w[seat] as f64 / total as f64
    } else {
        1.0 / n as f64
    };
    let best_other = (0..n).filter(|&p| p != seat).map(|p| w[p]).max().unwrap();
    (win, share, (w[seat] - best_other) as f64)
}

/// A's win and share in each deal, averaged over its seats, or None for a deal with a
/// stalled game, which `summarize` drops: what tests on the same deals compare deal by deal.
pub fn per_deal(r: &Results) -> Vec<Option<(f64, f64)>> {
    r.games
        .chunks(r.n)
        .map(|deal| {
            if deal.iter().any(|g| g.end.stalled()) {
                return None;
            }
            let (mut w, mut s) = (0.0, 0.0);
            for (seat, g) in deal.iter().enumerate() {
                let (win, share, _) = result(g, r.n, seat);
                w += win;
                s += share;
            }
            Some((w / r.n as f64, s / r.n as f64))
        })
        .collect()
}

/// Averages A's results over the games of each deal first, because games of one deal are not
/// independent, then takes the mean and standard error over deals. A deal with a stalled
/// game is dropped whole, so every seat stays balanced.
pub fn summarize(r: &Results) -> Summary {
    let n = r.n;
    let (mut wins, mut shares, mut margins) = (Vec::new(), Vec::new(), Vec::new());
    let mut by_seat = vec![0.0; n];
    let mut ends = [0; 3];
    let mut moves = 0usize;
    let mut stalled = 0;
    let mut stalls = [0; 2];
    let mut seen = std::collections::HashSet::new();
    for deal in r.games.chunks(n) {
        if deal.iter().any(|g| g.end.stalled()) {
            stalled += 1;
            for g in deal {
                match g.end {
                    End::Stuck => stalls[0] += 1,
                    End::TooLong => stalls[1] += 1,
                    _ => {}
                }
            }
            continue;
        }
        seen.insert(deal.iter().fold(0, |h, g| mix(h, g.fingerprint)));
        let (mut w, mut s, mut m) = (0.0, 0.0, 0.0);
        for (seat, g) in deal.iter().enumerate() {
            let (win, share, margin) = result(g, n, seat);
            w += win;
            s += share;
            m += margin;
            by_seat[seat] += win;
            ends[match g.end {
                End::Max => 0,
                End::Bankrupt => 1,
                _ => 2,
            }] += 1;
            moves += g.moves;
        }
        wins.push(w / n as f64);
        shares.push(s / n as f64);
        margins.push(m / n as f64);
    }
    let kept = wins.len();
    for x in &mut by_seat {
        *x /= kept.max(1) as f64;
    }
    Summary {
        n,
        deals: kept,
        stalled_deals: stalled,
        stalls,
        win: Stat::of(&wins),
        share: Stat::of(&shares),
        margin: Stat::of(&margins),
        by_seat,
        ends,
        moves: moves as f64 / (kept * n).max(1) as f64,
        distinct: seen.len(),
    }
}

/// The report. `note` is added to the first line, for the commit.
pub fn report(t: &Test, s: &Summary, note: &str) -> String {
    let pct = |x: f64| format!("{:.1}", 100.0 * x);
    let mut o = String::new();
    let field: Vec<String> = t.field.iter().map(|p| p.describe()).collect();
    let _ = writeln!(
        o,
        "A {}   B {}{}",
        t.a.describe(),
        field.join(" | "),
        if note.is_empty() {
            String::new()
        } else {
            format!("   {note}")
        }
    );
    let _ = writeln!(
        o,
        "{} players, {} deals, {} games, seed {}, {}",
        s.n,
        t.deals,
        t.deals * s.n,
        t.seed,
        t.source
    );
    let seats: Vec<String> = s.by_seat.iter().map(|&x| pct(x)).collect();
    let _ = writeln!(
        o,
        "win     {}% ± {}   even {}%   by seat {}",
        pct(s.win.mean),
        pct(s.win.se),
        pct(1.0 / s.n as f64),
        seats.join(" ")
    );
    if s.distinct < s.deals {
        // the error bars treat every deal as a separate sample
        let _ = writeln!(
            o,
            "only {} of {} deals differ: the error bars are too small",
            s.distinct, s.deals
        );
    }
    let _ = writeln!(o, "share   {}% ± {}", pct(s.share.mean), pct(s.share.se));
    let _ = writeln!(o, "margin  {:+.0} ± {:.0}", s.margin.mean, s.margin.se);
    let _ = writeln!(
        o,
        "ended   450: {}  bankrupt: {}  last set: {}   moves {:.0}   stalled deals {}",
        s.ends[0], s.ends[1], s.ends[2], s.moves, s.stalled_deals
    );
    if s.stalled_deals > 0 {
        let _ = writeln!(
            o,
            "stalled games: {} with no legal moves, {} too long",
            s.stalls[0], s.stalls[1]
        );
    }
    o
}
