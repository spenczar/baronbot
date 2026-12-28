//! What the major shareholding private costs in the auction and how its buyer does, trace
//! against trace (people's games beside the bots'):
//!     cargo run --release -p bot --example majors -- traces/human.txt.gz data/v2/gen-54.txt.gz
use std::path::Path;

use bot::starts::read_trace;
use sim::data::{COMPANY_MAJOR, COMPANY_NAMES, COMPANY_VALUE, NONE};
use sim::{Move, NCOMPANIES, Round};

fn main() {
    for arg in std::env::args().skip(1) {
        let games = read_trace(Path::new(&arg)).unwrap();
        // per game with a finished result: price over face, buyer's win and share, players
        let mut rows: Vec<(usize, f64, f64, f64, usize)> = Vec::new();
        let mut other: Vec<(f64, f64, f64, usize)> = Vec::new();
        for g in &games {
            let mut s = g.position(0).unwrap();
            let n = s.n();
            let mut bought: [Option<(usize, u32)>; NCOMPANIES] = [None; NCOMPANIES];
            for text in &g.moves {
                let m = Move::parse(text).unwrap();
                let auction = (s.round == Round::Auction)
                    .then(|| (bot::player::decider(&s), s.bids, s.companies));
                s.apply(m);
                if let Some((actor, bids, owners)) = auction {
                    for co in 0..NCOMPANIES {
                        let p = s.companies[co].owner as usize;
                        if owners[co].owner != NONE || p >= n {
                            continue;
                        }
                        let price =
                            if m.kind() == sim::Kind::Bid && m.a() as usize == co && actor == p {
                                m.lo()
                            } else {
                                bids[co][p]
                            };
                        bought[co] = Some((p, price));
                    }
                }
            }
            if !s.over() {
                continue;
            }
            let worth: Vec<f64> = (0..n).map(|p| s.worth(p) as f64).collect();
            let best = worth.iter().cloned().fold(f64::MIN, f64::max);
            let tied = worth.iter().filter(|&&w| w == best).count() as f64;
            let total: f64 = worth.iter().sum();
            for (co, b) in bought.iter().enumerate() {
                let Some((p, price)) = *b else { continue };
                let win = if worth[p] == best { 1.0 / tied } else { 0.0 };
                let share = worth[p] / total;
                let over = price as f64 / COMPANY_VALUE[co] as f64;
                if COMPANY_MAJOR[co] != NONE {
                    rows.push((co, over, win, share, n));
                } else {
                    other.push((over, win, share, n));
                }
            }
        }
        let mean = |v: &mut dyn Iterator<Item = f64>| {
            let (mut s, mut k) = (0.0f64, 0.0f64);
            for x in v {
                s += x;
                k += 1.0;
            }
            s / k.max(1.0)
        };
        println!("{arg}: {} finished games", rows.len());
        for np in [3, 4] {
            let r: Vec<_> = rows.iter().filter(|x| x.4 == np).collect();
            if r.is_empty() {
                continue;
            }
            println!(
                "  {np}p major private: {} bought, price {:.2}x face, buyer wins {:.1}% (even {:.1}%), buyer's share {:.1}%",
                r.len(),
                mean(&mut r.iter().map(|x| x.1)),
                100.0 * mean(&mut r.iter().map(|x| x.2)),
                100.0 / np as f64,
                100.0 * mean(&mut r.iter().map(|x| x.3)),
            );
            // by price paid: cheap half against dear half
            let mut by: Vec<_> = r.iter().map(|x| (x.1, x.2)).collect();
            by.sort_by(|a, b| a.0.total_cmp(&b.0));
            let h = by.len() / 2;
            println!(
                "     cheaper half (up to {:.2}x): buyer wins {:.1}%; dearer half: {:.1}%",
                by[h.saturating_sub(1)].0,
                100.0 * mean(&mut by[..h].iter().map(|x| x.1)),
                100.0 * mean(&mut by[h..].iter().map(|x| x.1)),
            );
            for (co, name) in COMPANY_NAMES.iter().enumerate() {
                let c: Vec<_> = r.iter().filter(|x| x.0 == co).collect();
                if c.is_empty() {
                    continue;
                }
                println!(
                    "     {:6} {:4} games  price {:.2}x  wins {:.1}%",
                    name,
                    c.len(),
                    mean(&mut c.iter().map(|x| x.1)),
                    100.0 * mean(&mut c.iter().map(|x| x.2)),
                );
            }
            let o: Vec<_> = other.iter().filter(|x| x.3 == np).collect();
            println!(
                "     other privates: price {:.2}x face, buyer wins {:.1}%",
                mean(&mut o.iter().map(|x| x.0)),
                100.0 * mean(&mut o.iter().map(|x| x.1)),
            );
        }
    }
}
