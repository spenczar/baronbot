//! The benchmarks in docs/01-simulator.md. Results go in docs/benchmarks.md.
//!     cargo run --release --example bench

#[path = "../tests/common/mod.rs"]
mod common;

use std::hint::black_box;
use std::time::Instant;

use common::{Rng, random_move};
use sim::{Move, Setup, State};

fn per(what: &str, total: std::time::Duration, n: usize) {
    let ns = total.as_nanos() as f64 / n as f64;
    let (v, unit) = if ns >= 1e6 {
        (ns / 1e6, "ms")
    } else if ns >= 1e3 {
        (ns / 1e3, "µs")
    } else {
        (ns, "ns")
    };
    println!("{what:<44} {v:>9.2} {unit}   ({n} samples)");
}

/// A game of random legal moves, as the selfplay example plays them.
fn random_game(setup: &Setup, rng: &mut Rng, buf: &mut Vec<Move>) -> usize {
    let mut s = State::new(setup);
    for i in 0..3000 {
        buf.clear();
        s.legal(buf);
        if buf.is_empty() {
            return i;
        }
        let m = random_move(rng, buf);
        s.apply(m);
    }
    3000
}

fn main() {
    let games = common::read(&common::root().join("traces/random.txt.gz"));
    let mut positions: Vec<State> = Vec::new();
    let mut late_runs: Vec<State> = Vec::new();
    let mut buf = Vec::new();
    for g in &games {
        let mut s = State::new(&common::setup_of(g));
        let n = g.rows.len();
        for (i, row) in g.rows.iter().enumerate() {
            positions.push(s);
            if row.mv == "end" {
                break;
            }
            if i > n * 2 / 3 && row.mv.starts_with("run ") {
                late_runs.push(s);
            }
            s.apply(Move::parse(&row.mv).unwrap());
        }
    }
    println!("State is {} bytes", std::mem::size_of::<State>());

    let reps = 1_000_000;
    let t = Instant::now();
    for i in 0..reps {
        let copy: State = *black_box(&positions[i % positions.len()]);
        black_box(&copy);
    }
    per("Copy a position", t.elapsed(), reps);

    let t = Instant::now();
    let mut total = 0u64;
    let mut slowest = std::time::Duration::ZERO;
    for s in &late_runs {
        let one = Instant::now();
        total += black_box(s).best_revenue(s.operator()) as u64;
        slowest = slowest.max(one.elapsed());
    }
    black_box(total);
    per(
        "Best run for one company, late game",
        t.elapsed(),
        late_runs.len(),
    );
    per("  the slowest of them", slowest, 1);

    let t = Instant::now();
    for s in &positions {
        buf.clear();
        black_box(s).legal(&mut buf);
        black_box(&buf);
    }
    per("All legal moves, average", t.elapsed(), positions.len());

    let t = Instant::now();
    let mut moves = 0;
    let n = 200;
    let mut rng = Rng(1);
    for k in 0..n {
        moves += random_game(
            &common::setup_of(&games[k % games.len()]),
            &mut rng,
            &mut buf,
        );
    }
    per("Random game, start to finish", t.elapsed(), n);
    println!("{:<44} {:>9}", "  moves per random game", moves / n);
}
