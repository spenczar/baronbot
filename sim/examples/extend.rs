//! A trace game cut at a position and continued with chosen moves, for asking the engine
//! about a line the trace never played:
//!     cargo run --release -p sim --example extend -- FILE GAME N OUT 'pass' 'token E10 1'
//!     bin/oracle check OUT
//! Rows carry the simulator's fingerprints, so `bin/oracle check` reports the first place
//! the engine sees it differently. If the simulator cannot apply a move, the trace ends
//! with that move, and the engine still plays it.

#[path = "../tests/common/mod.rs"]
mod common;

use std::io::Write as _;
use std::path::Path;

use sim::{Move, State};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 4 {
        eprintln!("usage: extend FILE GAME N OUT [MOVE...]");
        std::process::exit(2);
    }
    let (file, name, out) = (&args[0], &args[1], &args[3]);
    let at: usize = args[2].parse().expect("N");
    let games = common::read(Path::new(file));
    let g = games
        .iter()
        .find(|g| g.name == *name)
        .unwrap_or_else(|| panic!("no game {name} in {file}"));
    let setup = common::setup_of(g);
    let mut s = State::new(&setup);
    let mut text = format!(
        "game {name}\nseed {}\nplayers {}\nsetup {}\n",
        g.seed,
        g.players.join(","),
        g.setup
    );
    let mut moves: Vec<String> = g.rows[..at].iter().map(|r| r.mv.clone()).collect();
    moves.extend(args[4..].iter().cloned());
    let mut ended = false;
    for (i, mv) in moves.iter().enumerate() {
        let (legal, n) = common::legal_text(&s);
        text.push_str(&format!(
            "{i} {} {} {n} {mv}\n",
            common::fingerprint(&s.text(&setup)),
            common::fingerprint(&legal)
        ));
        let m = Move::parse(mv).unwrap_or_else(|| panic!("cannot read move {mv}"));
        let applied = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut t = s;
            t.apply(m);
            t
        }));
        match applied {
            Ok(t) => s = t,
            Err(_) => {
                eprintln!("the simulator panicked applying {mv} at position {i}");
                ended = true;
                break;
            }
        }
    }
    if !ended {
        let (legal, n) = common::legal_text(&s);
        text.push_str(&format!(
            "{} {} {} {n} end\n",
            moves.len(),
            common::fingerprint(&s.text(&setup)),
            common::fingerprint(&legal)
        ));
    }
    text.push('\n');
    let f = std::fs::File::create(out).unwrap();
    let mut gz = flate2::write::GzEncoder::new(f, flate2::Compression::default());
    gz.write_all(text.as_bytes()).unwrap();
    gz.finish().unwrap();
}
