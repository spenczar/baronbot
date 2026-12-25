//! How a bot plays the stock rounds against another, from the games `botgames --a A --b B`
//! writes (`fair-DEAL-SEAT`, A in seat SEAT): for each stock round, A's seat and the others'
//! cash and shares at its end, shares sold and bought in it, and presidencies held.
//!     cargo run --release -p bot --example srstats -- GAMES.txt.gz
//! The learned models sold shares and sat on the cash (docs/fair-tests.md, "A learned
//! evaluation"); this shows whether a model still does.

use std::path::Path;

use bot::starts::read_trace;
use sim::{Kind, Move, NCORPS, Round, State};

const ROUNDS: usize = 8;
const COLS: [&str; 6] = ["cash", "shares", "presidencies", "sold", "bought", "passes"];

#[derive(Clone, Copy, Default)]
struct Sums {
    x: [f64; COLS.len()],
    n: f64,
}

fn holding(s: &State, p: usize) -> u32 {
    (0..NCORPS).map(|c| s.num_shares(p, c)).sum()
}

fn main() {
    let path = std::env::args().nth(1).unwrap_or_else(|| {
        eprintln!("usage: srstats GAMES.txt.gz");
        std::process::exit(2);
    });
    let games = read_trace(Path::new(&path)).unwrap_or_else(|e| panic!("{e}"));
    // [round][0 for A, 1 for the others]
    let mut sums = [[Sums::default(); 2]; ROUNDS];
    let (mut wins, mut count) = (0.0, 0);
    for g in &games {
        let Some(seat) = g
            .name
            .rsplit('-')
            .next()
            .and_then(|x| x.parse::<usize>().ok())
        else {
            continue;
        };
        let mut s = State::new(&g.setup);
        let n = s.n();
        let mut sr = 0;
        let mut round = [[0.0; COLS.len()]; sim::MAX_PLAYERS];
        for m in g.moves.iter().take_while(|m| m.as_str() != "end") {
            let mv = Move::parse(m).unwrap_or_else(|| panic!("{}: bad move {m}", g.name));
            let was = s.round;
            let p = bot::player::decider(&s);
            let before = holding(&s, p);
            s.apply(mv);
            if was == Round::Stock {
                let after = holding(&s, p);
                match mv.kind() {
                    Kind::Sell => round[p][3] += before.saturating_sub(after) as f64,
                    Kind::BuyIpo | Kind::BuyMarket | Kind::Par => {
                        round[p][4] += after.saturating_sub(before) as f64
                    }
                    Kind::Pass => round[p][5] += 1.0,
                    _ => {}
                }
                if s.round != Round::Stock {
                    if sr < ROUNDS {
                        for (q, r) in round.iter_mut().enumerate().take(n) {
                            r[0] = s.players[q].cash as f64;
                            r[1] = holding(&s, q) as f64;
                            r[2] = (0..NCORPS).filter(|&c| s.owner(c) == Some(q)).count() as f64;
                            let k = &mut sums[sr][(q != seat) as usize];
                            for (t, v) in k.x.iter_mut().zip(r.iter()) {
                                *t += v;
                            }
                            k.n += 1.0;
                        }
                    }
                    round = [[0.0; COLS.len()]; sim::MAX_PLAYERS];
                    sr += 1;
                }
            }
        }
        let best = (0..n).map(|q| s.worth(q)).max().unwrap_or(0);
        let top = (0..n).filter(|&q| s.worth(q) == best).count() as f64;
        if s.worth(seat) == best {
            wins += 1.0 / top;
        }
        count += 1;
    }
    println!(
        "{count} games, A wins {:.1}%; each cell A / the others, per seat",
        100.0 * wins / count.max(1) as f64
    );
    println!("SR  {}", COLS.map(|c| format!("{c:>15}")).join(""));
    for (r, k) in sums.iter().enumerate() {
        if k[0].n == 0.0 {
            break;
        }
        let cells: Vec<String> = (0..COLS.len())
            .map(|i| format!("{:>7.1}/{:<7.1}", k[0].x[i] / k[0].n, k[1].x[i] / k[1].n))
            .collect();
        println!("{:<3} {}", r + 1, cells.join(""));
    }
}
