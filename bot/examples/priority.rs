//! What going first in a stock round is worth: at the start of each stock round after the
//! first, each player's place in the order (set by who passed first in the one before), and
//! how their share of the worth moved from there to the end.
//!     cargo run --release -p bot --example priority -- traces/human.txt.gz data/v2/gen-54.txt.gz
use std::path::Path;

use bot::starts::read_trace;
use sim::{Move, Round};

fn main() {
    for arg in std::env::args().skip(1) {
        let games = read_trace(Path::new(&arg)).unwrap();
        for players in [3, 4] {
            // by place: rows, sum of the share's change to the end, sum of wins
            let mut by = [(0.0f64, 0.0f64, 0.0f64); 4];
            let mut finished = 0;
            for g in games.iter().filter(|g| g.setup.players.len() == players) {
                let mut s = g.position(0).unwrap();
                let mut starts: Vec<([usize; 4], [f64; 4])> = Vec::new();
                let mut was = s.round;
                let mut rounds = 0;
                for text in &g.moves {
                    s.apply(Move::parse(text).unwrap());
                    if s.round == Round::Stock && was != Round::Stock {
                        rounds += 1;
                        let total: f64 = (0..players).map(|p| s.worth(p) as f64).sum();
                        let mut place = [0; 4];
                        let mut share = [0.0; 4];
                        for (i, &p) in s.order[..players].iter().enumerate() {
                            place[p as usize] = i;
                        }
                        for (p, x) in share.iter_mut().enumerate().take(players) {
                            *x = s.worth(p) as f64 / total;
                        }
                        if rounds > 1 {
                            starts.push((place, share));
                        }
                    }
                    was = s.round;
                }
                if !s.over() {
                    continue;
                }
                finished += 1;
                let total: f64 = (0..players).map(|p| s.worth(p) as f64).sum();
                let best = (0..players).map(|p| s.worth(p)).max().unwrap();
                for (place, share) in &starts {
                    for p in 0..players {
                        let x = &mut by[place[p]];
                        x.0 += 1.0;
                        x.1 += s.worth(p) as f64 / total - share[p];
                        x.2 += (s.worth(p) == best) as u8 as f64;
                    }
                }
            }
            if finished == 0 {
                continue;
            }
            println!("{arg}, {players} players, {finished} finished games");
            for (i, x) in by.iter().enumerate().take(players) {
                println!(
                    "  place {}: share moves {:+.2} points to the end, wins {:.1}%",
                    i + 1,
                    100.0 * x.1 / x.0,
                    100.0 * x.2 / x.0
                );
            }
        }
    }
}
