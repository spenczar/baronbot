//! Prints the best runs the route finder gives at every operating-round position where some
//! company owns a D, so that a change to the route finder can be checked against the one
//! before it: run this before and after on the same traces, and compare the outputs.
//!
//!     cargo run --release -p sim --example revenues -- [--pairs] [--all] TRACE... > out.txt
//!
//! For each company with a token: its run with every combination of the trains it owns, its
//! unrun trains (`best_revenue`), and a lone D and a lone 7, which bots ask about for trains
//! not yet bought. `--pairs` adds two Ds, and a D with a 7, for every such company too.
//! `--all` takes every operating-round position, D or not.

#[path = "../tests/common/mod.rs"]
mod common;

use std::fmt::Write as _;
use std::sync::atomic::{AtomicUsize, Ordering};

use sim::data::{NONE, TRAIN_NAMES};
use sim::{Move, NCORPS, Round, State};

const D: u8 = 6;
const SEVEN: u8 = 5;

fn kinds_text(k: &[u8]) -> String {
    let names: Vec<&str> = k.iter().map(|&t| TRAIN_NAMES[t as usize]).collect();
    names.join("+")
}

/// One position's lines, and how many companies owning a D it covered.
fn position(s: &State, name: &str, at: usize, pairs: bool, out: &mut String) -> usize {
    let mut owners = 0;
    for c in 0..NCORPS {
        let k = &s.corps[c];
        if !k.floated || k.tok_hex[0] == NONE {
            continue;
        }
        let trains = &k.trains[..k.ntrains as usize];
        owners += trains.contains(&D) as usize;
        let mut asks: Vec<Vec<u8>> = Vec::new();
        // every combination of its trains, by index
        for set in 1..(1u32 << trains.len()) {
            let mut sub: Vec<u8> = (0..trains.len())
                .filter(|&i| set & (1 << i) != 0)
                .map(|i| trains[i])
                .collect();
            sub.sort();
            asks.push(sub);
        }
        asks.push(vec![D]);
        asks.push(vec![SEVEN]);
        if pairs {
            asks.push(vec![D, D]);
            asks.push(vec![SEVEN, D]);
        }
        asks.sort();
        asks.dedup();
        let _ = write!(out, "{name} {at} c{c} best={}", s.best_revenue(c));
        for a in &asks {
            let _ = write!(out, " {}={}", kinds_text(a), s.revenue_with(c, a));
        }
        out.push('\n');
    }
    owners
}

fn main() {
    let (mut pairs, mut all) = (false, false);
    let mut files = Vec::new();
    for a in std::env::args().skip(1) {
        match a.as_str() {
            "--pairs" => pairs = true,
            "--all" => all = true,
            _ => files.push(a),
        }
    }
    let mut total_positions = 0;
    let mut total_owners = 0;
    for f in &files {
        let games = common::read(std::path::Path::new(f));
        let next = AtomicUsize::new(0);
        let workers = std::thread::available_parallelism().map_or(4, |n| n.get());
        let mut results: Vec<(usize, String, usize, usize)> = std::thread::scope(|sc| {
            let hands: Vec<_> = (0..workers)
                .map(|_| {
                    sc.spawn(|| {
                        let mut mine = Vec::new();
                        loop {
                            let i = next.fetch_add(1, Ordering::Relaxed);
                            if i >= games.len() {
                                break mine;
                            }
                            let g = &games[i];
                            let mut s = State::new(&common::setup_of(g));
                            let mut out = String::new();
                            let (mut positions, mut owners) = (0, 0);
                            for (at, row) in g.rows.iter().enumerate() {
                                let any_d = (0..NCORPS).any(|c| {
                                    let k = &s.corps[c];
                                    k.trains[..k.ntrains as usize].contains(&D)
                                });
                                if s.round == Round::Operating && (any_d || all) {
                                    positions += 1;
                                    owners += position(&s, &g.name, at, pairs, &mut out);
                                }
                                if row.mv == "end" {
                                    break;
                                }
                                s.apply(Move::parse(&row.mv).unwrap());
                            }
                            mine.push((i, out, positions, owners));
                        }
                    })
                })
                .collect();
            hands.into_iter().flat_map(|h| h.join().unwrap()).collect()
        });
        results.sort_by_key(|x| x.0);
        let (mut positions, mut owners) = (0, 0);
        for (_, out, p, o) in &results {
            print!("{out}");
            positions += p;
            owners += o;
        }
        eprintln!("{f}: {positions} positions, {owners} companies owning a D");
        total_positions += positions;
        total_owners += owners;
    }
    eprintln!("total: {total_positions} positions, {total_owners} companies owning a D");
}
