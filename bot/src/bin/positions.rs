//! Training data for a learned evaluation (docs/03-learned-evaluation.md): features of
//! positions sampled from traces, and how each game ended.
//!     target/release/positions --out data/d1 traces/human.txt.gz:1:human data/self.txt.gz:0.03
//! Each input is TRACE[:RATE[:human]]. Every stock and operating round's first position is
//! kept, and each other position with probability RATE (default 1), chosen by a hash of the
//! game and position so the same inputs give the same file. Games listed in
//! games/human-test.txt (or --test FILE) are marked as held out when the input is human.
//!
//! Writes OUT.f32, fixed-size records of little-endian f32, and OUT.txt, which names every
//! column and the games. A record is: game index, human, held out, phase, round (0 auction,
//! 1 stock, 2 operating), round start, players, decider's seat; then the game's features;
//! then four players' features, the decider first and then seat order, zeros past the
//! game's players; then the same four players' final worth.

use std::collections::HashSet;
use std::io::Write as _;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

use bot::features::{features, game_names, own_horizon, player_names};
use bot::player::decider;
use bot::rng::mix;
use bot::starts::{TraceGame, read_trace};
use sim::{MAX_PLAYERS, Move, Round, State};

const META: [&str; 8] = [
    "game",
    "human",
    "held_out",
    "phase",
    "round",
    "round_start",
    "players",
    "decider",
];

struct Input {
    games: Vec<TraceGame>,
    rate: f64,
    human: bool,
    path: String,
}

fn fail(msg: &str) -> ! {
    eprintln!("{msg}");
    std::process::exit(2);
}

/// One game's records, end to end.
fn records(g: &TraceGame, index: usize, human: bool, held_out: bool, rate: f64) -> Vec<f32> {
    let moves: Vec<Move> = g
        .moves
        .iter()
        .map(|m| Move::parse(m).unwrap_or_else(|| fail(&format!("{}: bad move {m}", g.name))))
        .collect();
    let mut s = State::new(&g.setup);
    for &m in &moves {
        s.apply(m);
    }
    let worth: Vec<f32> = (0..s.n()).map(|p| s.worth(p) as f32).collect();
    let n = s.n();
    let plen = player_names().len();
    let mut out = Vec::new();
    let mut s = State::new(&g.setup);
    let mut last = None;
    for (i, &m) in moves.iter().enumerate() {
        let round = (s.round, s.turn, s.round_num);
        let start = s.round != Round::Auction && last != Some(round);
        last = Some(round);
        let draw =
            (mix(mix(index as u64, i as u64), 0x9e37_79b9) >> 11) as f64 / (1u64 << 53) as f64;
        if !s.over() && (start || draw < rate) {
            let me = decider(&s);
            let (game, players) = features(&s, me, own_horizon(&s));
            out.extend([
                index as f32,
                human as u8 as f32,
                held_out as u8 as f32,
                s.phase as f32,
                match s.round {
                    Round::Auction => 0.0,
                    Round::Stock => 1.0,
                    Round::Operating => 2.0,
                },
                start as u8 as f32,
                n as f32,
                me as f32,
            ]);
            out.extend(game);
            for k in 0..MAX_PLAYERS {
                match players.get(k) {
                    Some(v) => out.extend(v),
                    None => out.extend(std::iter::repeat_n(0.0, plen)),
                }
            }
            for k in 0..MAX_PLAYERS {
                out.push(if k < n { worth[(me + k) % n] } else { 0.0 });
            }
        }
        s.apply(m);
    }
    out
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut out = None;
    let mut test_file = "games/human-test.txt".to_string();
    let mut inputs = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--out" => out = it.next().cloned(),
            "--test" => test_file = it.next().cloned().unwrap_or_else(|| fail("--test FILE")),
            spec => {
                let mut f = spec.split(':');
                let path = f.next().unwrap_or_default().to_string();
                let rate = f.next().map_or(1.0, |r| {
                    r.parse()
                        .unwrap_or_else(|_| fail(&format!("bad rate in {spec}")))
                });
                let human = f.next() == Some("human");
                let games = read_trace(Path::new(&path)).unwrap_or_else(|e| fail(&e));
                inputs.push(Input {
                    games,
                    rate,
                    human,
                    path,
                });
            }
        }
    }
    let Some(out) = out else {
        fail("usage: positions --out PREFIX [--test FILE] TRACE[:RATE[:human]]...")
    };
    let held: HashSet<String> = std::fs::read_to_string(&test_file)
        .unwrap_or_else(|e| fail(&format!("{test_file}: {e}")))
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect();
    // every game from every input, numbered in order
    let jobs: Vec<(&Input, &TraceGame)> = inputs
        .iter()
        .flat_map(|inp| inp.games.iter().map(move |g| (inp, g)))
        .collect();
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let mut done: Vec<(usize, Vec<f32>)> = std::thread::scope(|sc| {
        let hands: Vec<_> = (0..threads)
            .map(|_| {
                sc.spawn(|| {
                    let mut mine = Vec::new();
                    loop {
                        let k = next.fetch_add(1, Ordering::Relaxed);
                        let Some(&(inp, g)) = jobs.get(k) else { break };
                        let held_out = inp.human && held.contains(&g.name);
                        mine.push((k, records(g, k, inp.human, held_out, inp.rate)));
                    }
                    mine
                })
            })
            .collect();
        hands.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    done.sort_by_key(|x| x.0);
    let width = META.len() + game_names().len() + MAX_PLAYERS * player_names().len() + MAX_PLAYERS;
    let mut bytes = Vec::new();
    let mut count = 0;
    for (_, recs) in &done {
        assert_eq!(recs.len() % width, 0);
        count += recs.len() / width;
        for x in recs {
            bytes.extend(x.to_le_bytes());
        }
    }
    std::fs::write(format!("{out}.f32"), &bytes)
        .unwrap_or_else(|e| fail(&format!("{out}.f32: {e}")));
    let mut head = String::new();
    head += &format!("records {count}\nwidth {width}\nplayers {MAX_PLAYERS}\n");
    head += &format!("meta {}\n", META.join(" "));
    head += &format!("game {}\n", game_names().join(" "));
    head += &format!("player {}\n", player_names().join(" "));
    head += "target final_worth\n";
    for (k, (inp, g)) in jobs.iter().enumerate() {
        let held_out = inp.human && held.contains(&g.name);
        head += &format!(
            "g {k} {} {} {} {}\n",
            g.name, inp.human as u8, held_out as u8, inp.path
        );
    }
    let mut f = std::fs::File::create(format!("{out}.txt"))
        .unwrap_or_else(|e| fail(&format!("{out}.txt: {e}")));
    f.write_all(head.as_bytes()).unwrap();
    eprintln!(
        "{count} records of {width} values from {} games",
        jobs.len()
    );
}
