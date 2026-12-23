//! Plays games with random moves and writes them as traces, for `bin/oracle check`. The engine
//! did not pick these moves, so they reach positions its own random games miss.
//!     cargo run --release --example selfplay -- --games 1000 --out traces/big-selfplay.txt.gz
//! Each game borrows a seed and setup from a trace header (`--from`, default
//! traces/random.txt.gz), because the engine draws the setup from the seed.

#[path = "../tests/common/mod.rs"]
mod common;

use std::io::Write as _;

use common::{Rng, random_move};
use sim::State;

fn play(g: &common::Game, name: &str, rng: &mut Rng, max: usize) -> String {
    let setup = common::setup_of(g);
    let mut s = State::new(&setup);
    let mut out = format!(
        "game {name}\nseed {}\nplayers {}\nsetup {}\n",
        g.seed,
        g.players.join(","),
        g.setup
    );
    let mut buf = Vec::new();
    for i in 0.. {
        let (legal, n) = common::legal_text(&s);
        let row = |mv: &str| {
            format!(
                "{i} {} {} {n} {mv}\n",
                common::fingerprint(&s.text(&setup)),
                common::fingerprint(&legal)
            )
        };
        buf.clear();
        s.legal(&mut buf);
        if buf.is_empty() || i >= max {
            out.push_str(&row("end"));
            break;
        }
        let m = random_move(rng, &buf);
        out.push_str(&row(&m.to_string()));
        s.apply(m);
    }
    out
}

fn main() {
    let mut games = 1000;
    let mut from = "traces/random.txt.gz".to_string();
    let mut out = "traces/big-selfplay.txt.gz".to_string();
    let mut seed = 1u64;
    let mut max = 3000;
    let args: Vec<String> = std::env::args().skip(1).collect();
    for pair in args.chunks(2) {
        let v = pair.get(1).cloned().unwrap_or_default();
        match pair[0].as_str() {
            "--games" => games = v.parse().unwrap(),
            "--from" => from = v,
            "--out" => out = v,
            "--seed" => seed = v.parse().unwrap(),
            "--max" => max = v.parse().unwrap(),
            x => panic!("unknown option {x}"),
        }
    }
    let heads = common::read(&common::root().join(&from));
    let mut text = String::new();
    let mut positions = 0;
    for k in 0..games {
        let g = &heads[k % heads.len()];
        let mut rng = Rng(seed.wrapping_mul(1_000_003).wrapping_add(k as u64));
        let game = play(g, &format!("self-{seed}-{k}"), &mut rng, max);
        positions += game.lines().count() - 4;
        text.push_str(&game);
        text.push('\n');
    }
    let path = common::root().join(&out);
    let file = std::fs::File::create(&path).unwrap();
    let mut gz = flate2::write::GzEncoder::new(file, flate2::Compression::default());
    gz.write_all(text.as_bytes()).unwrap();
    gz.finish().unwrap();
    println!("{games} games, {positions} positions, {}", path.display());
}
