//! Step 2's diagnostics on human games (docs/02-fair-test.md, "Diagnostics").
//!     target/release/diagnose traces/human.txt.gz [BOT...]
//! Foresight: at the start of every stock and operating round, how often the player each
//! evaluation ranks first goes on to win, by phase. Ranking by worth alone is the floor.
//! Agreement: how often each bot's move is the move the person made, over every decision
//! with a choice, by kind, and for the eventual winner's moves alone.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use bot::eval::{horizon, standing_totals};
use bot::player::{Brain, Player, choose, decider, decision_rng};
use bot::starts::{TraceGame, read_trace};
use sim::data::PHASE_NAMES;
use sim::{MAX_PLAYERS, Move, Round, State};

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

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(path) = args.first() else {
        eprintln!("usage: diagnose TRACE [BOT...]");
        std::process::exit(2);
    };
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
