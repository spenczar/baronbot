//! Our view of one trace position: the state text and the legal moves.
//!     cargo run --release --example show -- traces/random.txt.gz random-17 240
//! With no position, replays the game and explains its first mismatch with the trace.

#[path = "../tests/common/mod.rs"]
mod common;

use std::path::PathBuf;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [file, game, rest @ ..] = &args[..] else {
        eprintln!("usage: show FILE GAME [N]");
        std::process::exit(2);
    };
    let file = common::root().join(PathBuf::from(file));
    let games = common::read(&file);
    let g = games
        .iter()
        .find(|g| &g.name == game)
        .expect("no such game");
    match rest.first() {
        Some(n) => {
            let at: usize = n.parse().unwrap();
            let (state, legal) = common::ours_at(g, at);
            print!("# state\n{state}# legal\n{legal}");
            println!("# next move {}", g.rows[at].mv);
        }
        None => match common::replay(g) {
            Ok(n) => println!("{game}: all {n} positions match"),
            Err(m) => print!("{}", common::explain(g, &m)),
        },
    }
}
