//! Training data for a learned evaluation (docs/03-learned-evaluation.md): features of
//! positions sampled from traces, and how each game ended.
//!     target/release/positions --out data/d1 traces/human.txt.gz:1:human data/self.txt.gz:0.03
//! Each input is TRACE[:RATE[:human]]. Every stock and operating round's first position is
//! kept, and each other position with probability RATE (default 1), chosen by a hash of the
//! game and position so the same inputs give the same file. Games listed in
//! games/human-test.txt (or --test FILE) are marked as held out when the input is human.
//!
//! Writes OUT.f32.zst, fixed-size records of little-endian f32 stored a column at a time and
//! compressed (`bot::columns`), and OUT.txt, which names every column and the games. A
//! record is: game index, human, held out, phase, round (0 auction,
//! 1 stock, 2 operating), round start, players, decider's seat; then the game's features;
//! then four players' features, the decider first and then seat order, zeros past the
//! game's players; then the same four players' final worth. Then what came later, which a
//! model can learn to foresee beside the final worth: the same four players' percent of each
//! company at the start of the next stock round, of the one after, and at the end (the end
//! when there is no such round); and each company's next run and the total of its runs to
//! the end, a run at the position itself included. OUT.txt names these blocks and their
//! widths on its `aux` line.

use std::collections::HashSet;
use std::io::Write as _;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

use bot::columns;
use bot::features::{features, game_names, own_horizon, player_names};
use bot::player::decider;
use bot::rng::mix;
use bot::starts::{TraceGame, read_trace};
use sim::data::CORP_NAMES;
use sim::{Kind, MAX_PLAYERS, Move, NCORPS, Round, State};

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

/// The blocks after the final worth, with their widths.
const AUX: [(&str, usize); 5] = [
    ("own_next", MAX_PLAYERS * NCORPS),
    ("own_next2", MAX_PLAYERS * NCORPS),
    ("own_end", MAX_PLAYERS * NCORPS),
    ("run_next", NCORPS),
    ("run_total", NCORPS),
];

type Holdings = [[u8; NCORPS]; MAX_PLAYERS];

fn holdings(s: &State) -> Holdings {
    let mut out = [[0; NCORPS]; MAX_PLAYERS];
    for (p, row) in out.iter_mut().enumerate().take(s.n()) {
        for (c, x) in row.iter_mut().enumerate() {
            *x = s.percent(p, c) as u8;
        }
    }
    out
}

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
    // the whole game first: who held what at each stock round's start, and every run
    let mut s = State::new(&g.setup);
    let mut srs: Vec<(usize, Holdings)> = Vec::new();
    let mut runs: Vec<(usize, usize, f32)> = Vec::new();
    let mut last = None;
    for (i, &m) in moves.iter().enumerate() {
        let round = (s.round, s.turn, s.round_num);
        if s.round == Round::Stock && last != Some(round) {
            srs.push((i, holdings(&s)));
        }
        last = Some(round);
        if m.kind() == Kind::Run {
            runs.push((i, s.operator(), m.lo() as f32));
        }
        s.apply(m);
    }
    let end = holdings(&s);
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
            let mut later = srs.iter().filter(|x| x.0 > i).map(|x| &x.1);
            let next = later.next().unwrap_or(&end);
            let next2 = later.next().unwrap_or(&end);
            for h in [next, next2, &end] {
                for k in 0..MAX_PLAYERS {
                    if k < n {
                        out.extend(h[(me + k) % n].iter().map(|&x| x as f32));
                    } else {
                        out.extend([0.0; NCORPS]);
                    }
                }
            }
            let (mut first, mut total) = ([None; NCORPS], [0.0; NCORPS]);
            for &(_, c, x) in runs.iter().filter(|r| r.0 >= i) {
                first[c] = first[c].or(Some(x));
                total[c] += x;
            }
            out.extend(first.iter().map(|x| x.unwrap_or(0.0)));
            out.extend(total);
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
    let width = META.len()
        + game_names().len()
        + MAX_PLAYERS * player_names().len()
        + MAX_PLAYERS
        + AUX.iter().map(|a| a.1).sum::<usize>();
    let rows: Vec<&[f32]> = done
        .iter()
        .flat_map(|(_, recs)| {
            assert_eq!(recs.len() % width, 0);
            recs.chunks(width)
        })
        .collect();
    let count = rows.len();
    columns::write(&format!("{out}.f32.zst"), &rows).unwrap_or_else(|e| fail(&e));
    let mut head = String::new();
    head += &format!("records {count}\nwidth {width}\nplayers {MAX_PLAYERS}\n");
    head += columns::LAYOUT;
    head += &format!("meta {}\n", META.join(" "));
    head += &format!("game {}\n", game_names().join(" "));
    head += &format!("player {}\n", player_names().join(" "));
    head += "target final_worth\n";
    let aux: Vec<String> = AUX.iter().map(|(k, w)| format!("{k}:{w}")).collect();
    head += &format!("aux {}\n", aux.join(" "));
    head += &format!("corps {}\n", CORP_NAMES.join(" "));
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
