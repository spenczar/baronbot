//! The benchmarks in docs/01-simulator.md, and best runs with D trains. Results go in
//! docs/benchmarks.md.
//!     cargo run --release --example bench

#[path = "../tests/common/mod.rs"]
mod common;

use std::hint::black_box;
use std::time::Instant;

use common::{Rng, random_move};
use sim::{Move, NCORPS, Round, Setup, State};

/// The D train's kind.
const D: u8 = 6;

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

/// Mean, 99th percentile and slowest of a set of timings, in the units `per` picks.
fn spread(what: &str, mut times: Vec<std::time::Duration>) {
    times.sort();
    let n = times.len();
    let total: std::time::Duration = times.iter().sum();
    per(what, total, n);
    per("  99th percentile", times[(n - 1) * 99 / 100], 1);
    per("  the slowest", times[n - 1], 1);
}

/// Every company with a token at every `run` where some company owns a D, in the human and
/// random games: the positions where D trains run, in networks built by people and at random.
fn d_positions() -> Vec<(State, usize)> {
    let mut out = Vec::new();
    for file in ["traces/human.txt.gz", "traces/random.txt.gz"] {
        for g in &common::read(&common::root().join(file)) {
            let mut s = State::new(&common::setup_of(g));
            for row in &g.rows {
                if row.mv == "end" {
                    break;
                }
                let owns_d = |c: usize| {
                    let k = &s.corps[c];
                    k.trains[..k.ntrains as usize].contains(&D)
                };
                if s.round == Round::Operating
                    && row.mv.starts_with("run ")
                    && (0..NCORPS).any(owns_d)
                {
                    for c in 0..NCORPS {
                        let k = &s.corps[c];
                        if k.floated && k.tok_hex[0] != sim::data::NONE {
                            out.push((s, c));
                        }
                    }
                }
                s.apply(Move::parse(&row.mv).unwrap());
            }
        }
    }
    out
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

    // D trains have no limit on stops, so they have the longest searches
    let ds = d_positions();
    let mut owners = Vec::new();
    let mut lone = Vec::new();
    let mut total = 0u64;
    for (s, c) in &ds {
        let k = &s.corps[*c];
        let trains = &k.trains[..k.ntrains as usize];
        if trains.contains(&D) {
            let one = Instant::now();
            total += black_box(s).revenue_with(*c, trains) as u64;
            owners.push(one.elapsed());
        }
        let one = Instant::now();
        total += black_box(s).revenue_with(*c, &[D]) as u64;
        lone.push(one.elapsed());
    }
    black_box(total);
    spread("Best run, a D owner's trains", owners);
    spread("Best run, a lone D, every company", lone);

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
