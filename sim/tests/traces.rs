//! Replays the traces. Every state and every list of legal moves must match the fingerprints
//! recorded in them, so any change to what the simulator does shows up here. A deliberate
//! change to the rules rewrites them with the retrace example (docs/01-simulator.md).
//! GAME=random-17 limits a run to one game; DIFFS=n explains the first n failures (default
//! 1). TRACES=traces/big-1000000.txt.gz,... replays other trace files too, such as the
//! 10,000 random games.

mod common;

use common::{explain, quiet, replay_file, root};

fn check(name: &str) {
    let file = root().join(name);
    let only = std::env::var("GAME").ok();
    quiet();
    let (games, r) = replay_file(&file, only.as_deref());
    let _ = std::panic::take_hook();
    let pct = 100.0 * r.matched as f64 / r.positions.max(1) as f64;
    println!(
        "{name}: {}/{} games whole, {}/{} positions before the first mismatch ({pct:.2}%)",
        r.whole, r.games, r.matched, r.positions
    );
    let show: usize = std::env::var("DIFFS")
        .ok()
        .and_then(|x| x.parse().ok())
        .unwrap_or(1);
    for (i, m) in r.failures.iter().take(show) {
        println!("{}", explain(&games[*i], m));
    }
    let mut firsts: Vec<String> = r
        .failures
        .iter()
        .map(|(i, m)| format!("{}@{}({})", games[*i].name, m.at, m.label))
        .collect();
    firsts.truncate(200);
    if !firsts.is_empty() {
        println!("first mismatches: {}", firsts.join(" "));
    }
    assert!(
        r.failures.is_empty(),
        "{} of {} games differ",
        r.failures.len(),
        r.games
    );
}

#[test]
fn recorded() {
    check("traces/recorded.txt.gz");
}

/// Finished games played by people on the site (docs/02-fair-test.md, "Human games").
#[test]
fn human() {
    check("traces/human.txt.gz");
}

#[test]
fn random() {
    check("traces/random.txt.gz");
}

#[test]
fn more() {
    for name in std::env::var("TRACES").unwrap_or_default().split(',') {
        if !name.is_empty() {
            check(name);
        }
    }
}
