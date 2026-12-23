//! Rewrites traces after a deliberate change to the rules:
//!     cargo run --release -p sim --example retrace -- IN OUT
//! Each game's moves are replayed and every row gets the simulator's fingerprints. A game
//! stops at a move that is no longer legal. It reports how many positions changed, so the
//! commit that changes a rule can say how far the change reaches.

#[path = "../tests/common/mod.rs"]
mod common;

use std::io::Write as _;
use std::path::Path;

use sim::{Move, State};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() != 2 {
        eprintln!("usage: retrace IN OUT");
        std::process::exit(2);
    }
    let games = common::read(Path::new(&args[0]));
    let (mut positions, mut changed, mut games_changed, mut cut) = (0, 0, 0, 0);
    let mut text = String::new();
    let mut buf = Vec::new();
    for g in &games {
        let setup = common::setup_of(g);
        let mut s = State::new(&setup);
        text.push_str(&format!(
            "game {}\nseed {}\nplayers {}\nsetup {}\n",
            g.name,
            g.seed,
            g.players.join(","),
            g.setup
        ));
        let mut first_change = None;
        for (i, r) in g.rows.iter().enumerate() {
            let (legal, n) = common::legal_text(&s);
            let (sf, lf) = (
                common::fingerprint(&s.text(&setup)),
                common::fingerprint(&legal),
            );
            positions += 1;
            if sf != r.state || lf != r.legal || n != r.count {
                changed += 1;
                first_change.get_or_insert(i);
            }
            let m = (r.mv != "end").then(|| Move::parse(&r.mv).expect("a move"));
            let fits = m.is_none_or(|m| {
                buf.clear();
                s.legal(&mut buf);
                buf.iter().any(|l| l.covers(m))
            });
            let mv = if fits { r.mv.as_str() } else { "end" };
            text.push_str(&format!("{i} {sf} {lf} {n} {mv}\n"));
            match m {
                Some(m) if fits => s.apply(m),
                Some(_) => {
                    eprintln!(
                        "{}: move {i} ({}) is no longer legal; cut there",
                        g.name, r.mv
                    );
                    cut += 1;
                    break;
                }
                None => break,
            }
        }
        text.push('\n');
        if let Some(i) = first_change {
            games_changed += 1;
            eprintln!("{}: changes from position {i} ({})", g.name, g.rows[i].mv);
        }
    }
    let f = std::fs::File::create(&args[1]).unwrap();
    let mut gz = flate2::write::GzEncoder::new(f, flate2::Compression::default());
    gz.write_all(text.as_bytes()).unwrap();
    gz.finish().unwrap();
    println!(
        "{} games, {positions} positions; {changed} positions in {games_changed} games changed, {cut} games cut",
        games.len()
    );
}
