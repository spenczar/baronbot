//! Step 2's diagnostics on human games (docs/02-fair-test.md, "Diagnostics").
//!     target/release/diagnose traces/human.txt.gz [BOT...]
//! Foresight: at the start of every stock and operating round, how often the player each
//! evaluation ranks first goes on to win, by phase. Ranking by worth alone is the floor.
//! Agreement: how often each bot's move is the move the person made, over every decision
//! with a choice, by kind, and for the eventual winner's moves alone.
//!     target/release/diagnose traces/human.txt.gz --plans [BOT]
//! Track plans instead, found with the bot's settings if one is given (docs/05-track-plans.md, "Checking plans"). Cover: of people's lays,
//! the share on a hex of one of the company's plans, beside the share of the hexes it could
//! lay on that its plans name; of their tokens, the share in a city on the way of any
//! company's plans. Reliability: of each company's best plan at the start of an operating
//! round, how often it was built in the rounds it gave itself, and its run then against the
//! plan's.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use bot::eval::{horizon, standing_totals};
use bot::plans::{Plan, planning_trains, progress, rounds_to_finish};
use bot::player::{Brain, Player, choose, decider, decision_rng};
use bot::starts::{TraceGame, read_trace};
use sim::data::PHASE_NAMES;
use sim::{Ent, Kind, MAX_PLAYERS, Move, NCORPS, Round, Routes, State};

/// Hits and tries, by a label.
type Tally = BTreeMap<String, (f64, usize)>;

fn add(t: &mut Tally, k: &str, hit: f64) {
    let e = t.entry(k.to_string()).or_default();
    e.0 += hit;
    e.1 += 1;
}

fn merge(into: &mut Tally, from: Tally) {
    for (k, (h, n)) in from {
        let e = into.entry(k).or_default();
        e.0 += h;
        e.1 += n;
    }
}

/// The players with the most worth when the trace ends.
fn winners(g: &TraceGame) -> Vec<usize> {
    let mut s = State::new(&g.setup);
    for mv in &g.moves {
        s.apply(Move::parse(mv).unwrap());
    }
    let w: Vec<i32> = (0..s.n()).map(|p| s.worth(p)).collect();
    let best = *w.iter().max().unwrap();
    (0..s.n()).filter(|&p| w[p] == best).collect()
}

/// 1 if the top-ranked player won, shared out when several tie for the top or the win.
fn credit(scores: &[f64], won: &[usize]) -> f64 {
    let best = scores.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let top: Vec<usize> = (0..scores.len()).filter(|&p| scores[p] == best).collect();
    top.iter().filter(|p| won.contains(p)).count() as f64 / top.len() as f64
}

/// The most lays a plan holds in these diagnostics: two rounds of track.
const PLAN_LAYS: usize = 4;

/// Cover and reliability of track plans on every game (the module's comment).
fn check_plans(games: &[TraceGame], w: &bot::eval::Weights) {
    let on = w.settings[bot::eval::PLAN_TRAINS] != 0.0;
    let upgrades = w.settings[bot::eval::PLAN_UPGRADES] != 0.0;
    let rate = w.settings[bot::eval::TRAIN_RATE];
    // a company's plans, with the trains it will run if the weights plan with them
    let find = |s: &State, c: usize, h: f64| {
        let sched = if on {
            bot::eval::schedule(s, c, h, rate)
        } else {
            Vec::new()
        };
        let opts = bot::plans::Opts {
            sched: &sched,
            upgrades,
        };
        bot::plans::find_with(s, c, PLAN_LAYS, h, opts)
    };
    let find_all = |s: &State, h: f64| -> Vec<bot::plans::Plans> {
        (0..NCORPS).map(|c| find(s, c, h)).collect()
    };
    let next = AtomicUsize::new(0);
    let total = Mutex::new(Tally::new());
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    std::thread::scope(|sc| {
        for _ in 0..threads {
            sc.spawn(|| {
                loop {
                    let gi = next.fetch_add(1, Ordering::Relaxed);
                    let Some(g) = games.get(gi) else { break };
                    let mut t = Tally::new();
                    let mut s = State::new(&g.setup);
                    let mut all = Vec::new();
                    let mut last = None;
                    // best plans found at a round's start: company, plan, the round it should
                    // be built by
                    let mut pending: Vec<(usize, Plan, u32)> = Vec::new();
                    let mut ors = 0u32;
                    for mv in &g.moves {
                        let m = Move::parse(mv).unwrap();
                        let round = (s.round, s.turn, s.round_num);
                        if s.round == Round::Operating && last != Some(round) {
                            ors += 1;
                            pending.retain(|&(c, p, by)| {
                                let g = progress(&s, &p);
                                if g.to_do == 0 && !g.cut {
                                    add(&mut t, "reliability: built in time", 1.0);
                                    let (k, n) = planning_trains(&s, c);
                                    let ran = Routes::new(&s).revenue(c, &k[..n]) as f64;
                                    let e = t
                                        .entry("reliability: run once built, per plan's".into())
                                        .or_default();
                                    e.0 += ran / p.run.max(1.0);
                                    e.1 += 1;
                                    false
                                } else if g.cut || ors > by {
                                    add(&mut t, "reliability: built in time", 0.0);
                                    false
                                } else {
                                    true
                                }
                            });
                            let h = horizon(&s, w);
                            for c in 0..NCORPS {
                                let plans = find(&s, c, h);
                                if let Some(p) = plans.list().first()
                                    && !pending.iter().any(|x| x.0 == c)
                                {
                                    let by = ors + rounds_to_finish(&progress(&s, p)) as u32;
                                    pending.push((c, *p, by));
                                }
                            }
                        }
                        last = Some(round);
                        let phase = PHASE_NAMES[s.phase as usize];
                        let c = s.operator();
                        let own = s.round == Round::Operating && s.turn_of().0 == Ent::Corp(c);
                        if own && m.kind() == Kind::Lay && s.turn_of().1 == "track" {
                            let plans = find(&s, c, horizon(&s, w));
                            let named: Vec<u8> = plans
                                .list()
                                .iter()
                                .flat_map(|p| p.lays().iter().map(|l| l.hex))
                                .collect();
                            all.clear();
                            s.legal(&mut all);
                            let mut hexes: Vec<u8> = all
                                .iter()
                                .filter(|x| x.kind() == Kind::Lay)
                                .map(|x| x.c())
                                .collect();
                            hexes.sort();
                            hexes.dedup();
                            let hit = named.contains(&m.c());
                            let share = hexes.iter().filter(|h| named.contains(h)).count() as f64
                                / hexes.len().max(1) as f64;
                            let kind = if s.is_white(m.c() as usize) {
                                "white"
                            } else {
                                "upgrades"
                            };
                            add(&mut t, &format!("cover: lays, {kind}"), hit as u8 as f64);
                            for k in [phase, "all"] {
                                add(&mut t, &format!("cover: lays, {k}"), hit as u8 as f64);
                                let e = t.entry(format!("cover: hexes named, {k}")).or_default();
                                e.0 += share;
                                e.1 += 1;
                            }
                        }
                        if own && m.kind() == Kind::Token && s.turn_of().1 == "token" {
                            let all_plans = find_all(&s, horizon(&s, w));
                            let on_way = all_plans.iter().any(|ps| {
                                ps.list().iter().any(|p| {
                                    p.target == m.a() || p.lays().iter().any(|l| l.hex == m.a())
                                })
                            });
                            add(&mut t, "cover: tokens on a plan's way", on_way as u8 as f64);
                        }
                        s.apply(m);
                    }
                    merge(&mut total.lock().unwrap(), t);
                }
            });
        }
    });
    let total = total.into_inner().unwrap();
    println!("{} games", games.len());
    for (k, (h, n)) in &total {
        println!("{k:<48}{:>7.1}% ({n})", 100.0 * h / *n as f64);
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(path) = args.first() else {
        eprintln!("usage: diagnose TRACE [BOT...] | diagnose TRACE --plans [BOT]");
        std::process::exit(2);
    };
    if args.get(1).is_some_and(|a| a == "--plans") {
        let games = read_trace(Path::new(path)).unwrap_or_else(|e| panic!("{e}"));
        // the plans' settings (plan_trains, train_rate) from a bot's weights, or the defaults
        let w = match args.get(2) {
            Some(spec) => match Player::parse(spec).map(|p| p.brain) {
                Ok(Brain::Bot(b)) => b.weights,
                _ => panic!("{spec}: not a bot"),
            },
            None => bot::eval::Weights::parse("worth 1").unwrap(),
        };
        check_plans(&games, &w);
        return;
    }
    let specs: Vec<String> = if args.len() > 1 {
        args[1..].to_vec()
    } else {
        vec!["base".to_string()]
    };
    let players: Vec<Player> = specs
        .iter()
        .map(|s| Player::parse(s).unwrap_or_else(|e| panic!("{e}")))
        .collect();
    let games = read_trace(Path::new(path)).unwrap_or_else(|e| panic!("{e}"));
    let next = AtomicUsize::new(0);
    // per evaluator (worth, then each bot): foresight by phase; per bot: agreement by kind
    let foresight = Mutex::new(vec![Tally::new(); players.len() + 1]);
    let agreement = Mutex::new(vec![Tally::new(); players.len()]);
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    std::thread::scope(|sc| {
        for _ in 0..threads {
            sc.spawn(|| {
                loop {
                    let gi = next.fetch_add(1, Ordering::Relaxed);
                    let Some(g) = games.get(gi) else { break };
                    let won = winners(g);
                    let mut fore = vec![Tally::new(); players.len() + 1];
                    let mut agree = vec![Tally::new(); players.len()];
                    let mut s = State::new(&g.setup);
                    let mut last = None;
                    let mut all = Vec::new();
                    for (i, mv) in g.moves.iter().enumerate() {
                        let m = Move::parse(mv).unwrap();
                        let round = (s.round, s.turn, s.round_num);
                        if s.round != Round::Auction && last != Some(round) {
                            let phase = PHASE_NAMES[s.phase as usize];
                            let n = s.n();
                            let worth: Vec<f64> = (0..n).map(|p| s.worth(p) as f64).collect();
                            add(&mut fore[0], phase, credit(&worth, &won));
                            add(&mut fore[0], "all", credit(&worth, &won));
                            for (b, pl) in players.iter().enumerate() {
                                let Brain::Bot(bot) = &pl.brain else { continue };
                                let h = horizon(&s, &bot.weights);
                                let t: [f64; MAX_PLAYERS] = standing_totals(&s, &bot.weights, h);
                                add(&mut fore[b + 1], phase, credit(&t[..n], &won));
                                add(&mut fore[b + 1], "all", credit(&t[..n], &won));
                            }
                        }
                        last = Some(round);
                        all.clear();
                        s.legal(&mut all);
                        if all.len() > 1 || all.first().is_some_and(|x| x.ranged()) {
                            let me = decider(&s);
                            for (b, pl) in players.iter().enumerate() {
                                let mut rng = decision_rng(0, i, pl.salt);
                                let c = choose(&s, &all, pl, &mut rng);
                                let hit = if c == m { 1.0 } else { 0.0 };
                                let kind = format!("{:?} {:?}", s.round, m.kind());
                                add(&mut agree[b], &kind, hit);
                                add(&mut agree[b], "all", hit);
                                if won.contains(&me) {
                                    add(&mut agree[b], "all, winners' moves", hit);
                                }
                            }
                        }
                        s.apply(m);
                    }
                    let mut f = foresight.lock().unwrap();
                    for (into, from) in f.iter_mut().zip(fore) {
                        merge(into, from);
                    }
                    let mut a = agreement.lock().unwrap();
                    for (into, from) in a.iter_mut().zip(agree) {
                        merge(into, from);
                    }
                }
            });
        }
    });
    let pct = |t: &Tally, k: &str| {
        t.get(k).map_or("-".to_string(), |&(h, n)| {
            format!("{:.1}% ({n})", 100.0 * h / n as f64)
        })
    };
    let foresight = foresight.into_inner().unwrap();
    println!("{} games, {path}", games.len());
    println!();
    let mut head = format!("{:<28}{:>16}", "Foresight, by phase", "worth");
    for s in &specs {
        head += &format!("{s:>22}");
    }
    println!("{head}");
    let mut stages: Vec<&str> = PHASE_NAMES.to_vec();
    stages.push("all");
    for k in stages {
        let mut row = format!("{k:<28}{:>16}", pct(&foresight[0], k));
        for t in &foresight[1..] {
            row += &format!("{:>22}", pct(t, k));
        }
        println!("{row}");
    }
    let agreement = agreement.into_inner().unwrap();
    println!();
    let mut head = format!("{:<28}", "Agreement, by kind");
    for s in &specs {
        head += &format!("{s:>22}");
    }
    println!("{head}");
    for k in agreement[0].keys() {
        let mut row = format!("{k:<28}");
        for t in &agreement {
            row += &format!("{:>22}", pct(t, k));
        }
        println!("{row}");
    }
}
