//! How long a major shareholding private ties up its buyer's cash: at the start of each stock
//! round, the cash and the share of the worth of BMS's buyer, the drawn major's buyer and
//! everyone else, and how often their major has floated by then.
//!     cargo run --release -p bot --example locked -- traces/human.txt.gz data/v2/gen-54.txt.gz
use std::path::Path;

use bot::starts::read_trace;
use sim::data::{COMPANY_MAJOR, NONE};
use sim::{Move, NCOMPANIES, Round};

const BMS: usize = 12;
const ROUNDS: usize = 8;
const GROUPS: [&str; 3] = ["BMS buyer", "drawn major buyer", "neither"];

#[derive(Clone, Copy, Default)]
struct Sum {
    n: f64,
    cash: f64,
    share: f64,
    floated: f64,
    win: f64,
}

fn main() {
    for arg in std::env::args().skip(1) {
        let games = read_trace(Path::new(&arg)).unwrap();
        for players in [3, 4] {
            let mut sums = [[Sum::default(); ROUNDS]; 3];
            let mut finished = 0;
            for g in games.iter().filter(|g| g.setup.players.len() == players) {
                let mut s = g.position(0).unwrap();
                // per stock round: each player's cash, worth, and whether their major floated
                let mut seen: Vec<[(f64, f64, bool); 4]> = Vec::new();
                let mut buyer = [NONE as usize; NCOMPANIES];
                let mut was = s.round;
                for text in &g.moves {
                    s.apply(Move::parse(text).unwrap());
                    if s.round == Round::Stock && was != Round::Stock {
                        if seen.is_empty() {
                            for (co, b) in buyer.iter_mut().enumerate() {
                                *b = s.companies[co].owner as usize;
                            }
                        }
                        let total: f64 = (0..players).map(|p| s.worth(p) as f64).sum();
                        let mut row = [(0.0, 0.0, false); 4];
                        for (p, x) in row.iter_mut().enumerate().take(players) {
                            let mine = (0..NCOMPANIES)
                                .filter(|&co| COMPANY_MAJOR[co] != NONE && buyer[co] == p)
                                .all(|co| s.corps[COMPANY_MAJOR[co] as usize].floated);
                            *x = (s.players[p].cash as f64, s.worth(p) as f64 / total, mine);
                        }
                        seen.push(row);
                    }
                    was = s.round;
                }
                if !s.over() || seen.is_empty() {
                    continue;
                }
                finished += 1;
                let worth: Vec<f64> = (0..players).map(|p| s.worth(p) as f64).collect();
                let best = worth.iter().cloned().fold(f64::MIN, f64::max);
                for p in 0..players {
                    let group = if buyer[BMS] == p {
                        0
                    } else if (0..BMS).any(|co| COMPANY_MAJOR[co] != NONE && buyer[co] == p) {
                        1
                    } else {
                        2
                    };
                    let win = (worth[p] == best) as u8 as f64;
                    for (r, row) in seen.iter().take(ROUNDS).enumerate() {
                        let x = &mut sums[group][r];
                        x.n += 1.0;
                        x.cash += row[p].0;
                        x.share += row[p].1;
                        x.floated += row[p].2 as u8 as f64;
                        x.win += win;
                    }
                }
            }
            if finished == 0 {
                continue;
            }
            println!("{arg}, {players} players, {finished} finished games");
            println!(
                "  cash at the start of each stock round, then share of the worth (%), then major floated (%)"
            );
            for (k, name) in GROUPS.iter().enumerate() {
                let line = |f: &dyn Fn(&Sum) -> f64| {
                    sums[k]
                        .iter()
                        .filter(|x| x.n > 0.0)
                        .map(|x| format!("{:5.0}", f(x)))
                        .collect::<Vec<_>>()
                        .join(" ")
                };
                println!("  {name:18} cash   {}", line(&|x| x.cash / x.n));
                println!("  {:18} share  {}", "", line(&|x| 100.0 * x.share / x.n));
                if k < 2 {
                    println!("  {:18} float  {}", "", line(&|x| 100.0 * x.floated / x.n));
                }
            }
        }
    }
}
