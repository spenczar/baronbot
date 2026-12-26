//! Plays games with bots and writes them as traces, which the trace test then replays. Bot
//! games reach positions that random play never does.
//!     cargo run --release -p bot --example botgames -- --games 1000 --seats base:random:random
//! Each game borrows a seed, players and setup from a trace header (`--from`, default
//! traces/random.txt.gz), so that its setups come from the engine's draws. Seat i of game k
//! is played by `--seats` entry (separated by colons) (i + k) mod the number of entries.
//! `--explore P` makes each decision with a choice a random legal move with probability P,
//! so training data for a learned evaluation covers positions the bots would not reach.

#[path = "../../sim/tests/common/mod.rs"]
mod common;

use std::io::Write as _;

use bot::fair::deal_seed;
use bot::player::{Player, choose, decider, decision_rng, playable};
use bot::rng::{Rng, mix};
use bot::search::candidates;
use sim::{Move, State};

/// Explores the moves a seat would not make, with probability `EXPLORE` per decision.
static EXPLORE: std::sync::OnceLock<(f64, Player)> = std::sync::OnceLock::new();

fn play(g: &common::Game, name: &str, seats: &[&Player], deal: u64, max: usize) -> String {
    let setup = common::setup_of(g);
    let mut s = State::new(&setup);
    let mut out = format!(
        "game {name}\nseed {}\nplayers {}\nsetup {}\n",
        g.seed,
        g.players.join(","),
        g.setup
    );
    let mut buf = Vec::new();
    for i in 0.. {
        let (legal, n) = common::legal_text(&s);
        let row = |mv: &str| {
            format!(
                "{i} {} {} {n} {mv}\n",
                common::fingerprint(&s.text(&setup)),
                common::fingerprint(&legal)
            )
        };
        buf.clear();
        s.legal(&mut buf);
        if buf.is_empty() || i >= max {
            out.push_str(&row("end"));
            break;
        }
        let p = decider(&s);
        let mut rng = decision_rng(deal, i, seats[p].salt);
        let seat = match EXPLORE.get() {
            Some((rate, random))
                if (buf.len() > 1 || buf[0].ranged())
                    && Rng::new(mix(mix(deal, i as u64), 0xe7)).float() < *rate =>
            {
                random
            }
            _ => seats[p],
        };
        let chosen = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            choose(&s, &buf, seat, &mut rng)
        }));
        let Ok(m) = chosen else {
            // the search applied a move the simulator cannot: find the line that does it
            let line = find_panic(&s, 3).map_or("not found".to_string(), |l| {
                l.iter()
                    .map(|m| m.to_string())
                    .collect::<Vec<_>>()
                    .join("; ")
            });
            eprintln!("{name} position {i}: the search panicked; the line: {line}");
            out.push_str(&row("end"));
            break;
        };
        assert!(
            buf.iter().any(|x| x.covers(m)),
            "{name} position {i}: {m} is not legal"
        );
        out.push_str(&row(&m.to_string()));
        // a move the simulator cannot apply ends the trace there, so the panic can be
        // replayed
        let applied = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut t = s;
            t.apply(m);
            t
        }));
        match applied {
            Ok(t) => s = t,
            Err(_) => {
                eprintln!("{name} position {i}: the simulator panicked applying {m}");
                break;
            }
        }
    }
    out
}

fn main() {
    let mut games = 1000;
    let mut from = "traces/random.txt.gz".to_string();
    let mut out = "traces/big-botgames.txt.gz".to_string();
    let mut seed = 1u64;
    let mut max = 3000;
    let mut specs = "base:random:random".to_string();
    // the fair test's games instead: A in each seat against copies of B
    let (mut a, mut b, mut nplayers) = (None, None, 3usize);
    let args: Vec<String> = std::env::args().skip(1).collect();
    for pair in args.chunks(2) {
        let v = pair.get(1).cloned().unwrap_or_default();
        match pair[0].as_str() {
            "--games" => games = v.parse().unwrap(),
            "--from" => from = v,
            "--out" => out = v,
            "--seed" => seed = v.parse().unwrap(),
            "--max" => max = v.parse().unwrap(),
            "--seats" => specs = v,
            "--a" => a = Some(v),
            "--b" => b = Some(v),
            "--players" => nplayers = v.parse().unwrap(),
            "--explore" => {
                let random = Player::parse("random").unwrap();
                EXPLORE.set((v.parse().unwrap(), random)).ok();
            }
            x => panic!("unknown option {x}"),
        }
    }
    let players: Vec<Player> = specs
        .split(':')
        .map(|x| Player::parse(x).unwrap_or_else(|e| panic!("{e}")))
        .collect();
    let heads = common::read(&common::root().join(&from));
    if let (Some(a), Some(b)) = (&a, &b) {
        return fair_games(&heads, a, b, nplayers, games, seed, max, &out);
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get());
    let path = common::root().join(&out);
    let file = std::fs::File::create(&path).unwrap();
    let mut gz = flate2::write::GzEncoder::new(file, flate2::Compression::default());
    // games go to the file in order as they finish, not held until the end: twenty thousand
    // games of text are gigabytes
    let (tx, rx) = std::sync::mpsc::channel::<(usize, String)>();
    let mut positions = 0;
    std::thread::scope(|sc| {
        for _ in 0..workers {
            let tx = tx.clone();
            let (next, heads, players) = (&next, &heads, &players);
            sc.spawn(move || {
                loop {
                    let k = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if k >= games {
                        break;
                    }
                    let g = &heads[k % heads.len()];
                    let seats: Vec<&Player> = (0..g.players.len())
                        .map(|i| &players[(i + k) % players.len()])
                        .collect();
                    let text = play(
                        g,
                        &format!("bot-{seed}-{k}"),
                        &seats,
                        deal_seed(seed, k),
                        max,
                    );
                    tx.send((k, text)).unwrap();
                }
            });
        }
        drop(tx);
        let mut waiting = std::collections::BTreeMap::new();
        let mut due = 0;
        for (k, text) in rx {
            waiting.insert(k, text);
            while let Some(game) = waiting.remove(&due) {
                positions += game.lines().count() - 4;
                gz.write_all(game.as_bytes()).unwrap();
                gz.write_all(b"\n").unwrap();
                due += 1;
            }
        }
    });
    gz.finish().unwrap();
    println!("{games} games, {positions} positions, {out}");
}

/// The games `fairtest --a A --b B --deals N --seed S` plays, written as a trace: deal d's
/// start is fresh setup d mod 10, played from a header in `heads` with that setup, and its
/// games are named fair-d-seat.
#[allow(clippy::too_many_arguments)]
fn fair_games(
    heads: &[common::Game],
    a: &str,
    b: &str,
    players: usize,
    deals: usize,
    seed: u64,
    max: usize,
    out: &str,
) {
    let a = Player::parse(a).unwrap_or_else(|e| panic!("{e}"));
    let b = Player::parse(b).unwrap_or_else(|e| panic!("{e}"));
    let starts = bot::fair::fresh_starts(players);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get());
    let total = deals * players;
    let mut done: Vec<(usize, String)> = std::thread::scope(|sc| {
        let hands: Vec<_> = (0..workers)
            .map(|_| {
                sc.spawn(|| {
                    let mut mine = Vec::new();
                    loop {
                        let k = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        if k >= total {
                            break mine;
                        }
                        let (deal, seat) = (k / players, k % players);
                        let label = &starts[deal % starts.len()].label;
                        let g = heads
                            .iter()
                            .find(|g| g.players.len() == players && g.setup == *label)
                            .unwrap_or_else(|| panic!("no trace header with {label}"));
                        let seats: Vec<&Player> = (0..players)
                            .map(|p| if p == seat { &a } else { &b })
                            .collect();
                        let name = format!("fair-{deal}-{seat}");
                        mine.push((k, play(g, &name, &seats, deal_seed(seed, deal), max)));
                    }
                })
            })
            .collect();
        hands.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    done.sort_by_key(|(k, _)| *k);
    let text: String = done.iter().map(|(_, g)| format!("{g}\n")).collect();
    let path = common::root().join(out);
    let file = std::fs::File::create(&path).unwrap();
    let mut gz = flate2::write::GzEncoder::new(file, flate2::Compression::default());
    gz.write_all(text.as_bytes()).unwrap();
    gz.finish().unwrap();
    println!("{total} games, {out}");
}

/// Up to `depth` moves from `s`, among the moves the bot would try, ending in one the
/// simulator panics on.
fn find_panic(s: &State, depth: usize) -> Option<Vec<Move>> {
    if depth == 0 || s.over() {
        return None;
    }
    let (mut legal, mut mine, mut cands) = (Vec::new(), Vec::new(), Vec::new());
    s.legal(&mut legal);
    playable(s, &legal, false, &mut mine);
    candidates(&mine, &mut cands);
    let quiet = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let mut found = None;
    let mut fine = Vec::new();
    for &m in &cands {
        let r = std::panic::catch_unwind(|| {
            let mut t = *s;
            t.apply(m);
            t
        });
        match r {
            Err(_) => {
                found = Some(vec![m]);
                break;
            }
            Ok(t) => fine.push((m, t)),
        }
    }
    std::panic::set_hook(quiet);
    if found.is_some() {
        return found;
    }
    for (m, t) in fine {
        if let Some(mut rest) = find_panic(&t, depth - 1) {
            rest.insert(0, m);
            return Some(rest);
        }
    }
    None
}
