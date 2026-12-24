//! Scores records of training data with a net, for `learn/netcheck.py` to compare with
//! PyTorch's scores of the same records (docs/03-learned-evaluation.md).
//!     cargo run --release -p bot --example netcheck -- MODEL DATA EVERY
//! DATA is what `positions --out DATA` wrote. Prints, for every EVERY-th record, its number
//! and each of its players' scores, the decider first.

use bot::features::{NGAME, NPLAYER};
use bot::net::Net;
use sim::MAX_PLAYERS;

const META: usize = 8;
const PLAYERS: usize = 6;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [model, data, every] = args.as_slice() else {
        eprintln!("usage: netcheck MODEL DATA EVERY");
        std::process::exit(2);
    };
    let every: usize = every.parse().expect("EVERY is a number");
    let net = Net::parse(&std::fs::read_to_string(model).expect("read MODEL"))
        .unwrap_or_else(|e| panic!("{model}: {e}"));
    let bytes = std::fs::read(format!("{data}.f32")).expect("read DATA.f32");
    let width = META + NGAME + MAX_PLAYERS * NPLAYER + MAX_PLAYERS;
    assert_eq!(bytes.len() % (4 * width), 0, "records are {width} wide");
    let all: Vec<f32> = bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&b| f32::from_le_bytes(b))
        .collect();
    for (i, r) in all.chunks_exact(width).enumerate().step_by(every) {
        let n = r[PLAYERS] as usize;
        let game = &r[META..META + NGAME];
        let players: Vec<Vec<f32>> = (0..n)
            .map(|k| r[META + NGAME + k * NPLAYER..META + NGAME + (k + 1) * NPLAYER].to_vec())
            .collect();
        let z = net.scores(game, &players);
        let z: Vec<String> = z[..n].iter().map(|v| format!("{v:.6}")).collect();
        println!("{i} {}", z.join(" "));
    }
}
