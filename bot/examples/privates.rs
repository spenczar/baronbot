//! Each player's auction in each finished game, one row apiece: what they paid for each
//! private, and how the game ended for them. `learn/privates.py` fits what each private is
//! worth from the rows.
//!     cargo run --release -p bot --example privates -- traces/human.txt.gz data/v2/gen-54.txt.gz > privates.tsv
use std::path::Path;

use bot::starts::read_trace;
use sim::data::{COMPANY_NAMES, NONE};
use sim::{Move, NCOMPANIES, Round};

fn main() {
    let names: Vec<String> = COMPANY_NAMES.iter().map(|x| x.to_string()).collect();
    println!(
        "source\tgame\tplayers\tseat\t{}\tworth\tshare\twin",
        names.join("\t")
    );
    for arg in std::env::args().skip(1) {
        let source = Path::new(&arg)
            .file_name()
            .map_or(arg.clone(), |x| x.to_string_lossy().into_owned());
        for g in &read_trace(Path::new(&arg)).unwrap() {
            let mut s = g.position(0).unwrap();
            let n = s.n();
            // what each player paid for each private, read as the auction sells it: a bid
            // that wins at once (the cheapest private) or a standing bid when it resolves
            let mut paid = [[0u32; NCOMPANIES]; sim::MAX_PLAYERS];
            for text in &g.moves {
                let m = Move::parse(text).unwrap();
                let auction = (s.round == Round::Auction)
                    .then(|| (bot::player::decider(&s), s.bids, s.companies));
                s.apply(m);
                let Some((actor, bids, owners)) = auction else {
                    continue;
                };
                for co in 0..NCOMPANIES {
                    let p = s.companies[co].owner as usize;
                    if owners[co].owner != NONE || p >= n {
                        continue;
                    }
                    paid[p][co] =
                        if m.kind() == sim::Kind::Bid && m.a() as usize == co && actor == p {
                            m.lo()
                        } else {
                            bids[co][p]
                        };
                }
            }
            if !s.over() {
                continue;
            }
            let worth: Vec<f64> = (0..n).map(|p| s.worth(p) as f64).collect();
            let best = worth.iter().cloned().fold(f64::MIN, f64::max);
            let tied = worth.iter().filter(|&&w| w == best).count() as f64;
            let total: f64 = worth.iter().sum();
            for (p, row) in paid.iter().enumerate().take(n) {
                let cols: Vec<String> = row.iter().map(|x| x.to_string()).collect();
                println!(
                    "{source}\t{}\t{n}\t{p}\t{}\t{}\t{:.5}\t{:.4}",
                    g.name,
                    cols.join("\t"),
                    worth[p],
                    worth[p] / total,
                    if worth[p] == best { 1.0 / tied } else { 0.0 },
                );
            }
        }
    }
}
