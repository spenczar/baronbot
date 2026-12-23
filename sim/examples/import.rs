//! Finished games from 18xx.games as traces (sim::import explains the checks):
//!     cargo run --release -p sim --example import -- --seats --out traces/human.txt.gz games/human/*.json
//! A game that does not replay is reported and left out. --seats names players A, B, C, D
//! instead of by user name.

#[path = "../tests/common/mod.rs"]
mod common;

use std::io::Write as _;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

use sim::{Move, State};

fn main() {
    let mut seats = false;
    let mut out = None;
    let mut files = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--seats" => seats = true,
            "--out" => out = args.next(),
            _ => files.push(a),
        }
    }
    let Some(out) = out else {
        eprintln!("usage: import [--seats] --out FILE GAME.json...");
        std::process::exit(2);
    };

    let next = AtomicUsize::new(0);
    let mut results: Vec<Option<Result<String, String>>> = vec![None; files.len()];
    let done: Vec<(usize, Result<String, String>)> = std::thread::scope(|sc| {
        let workers: Vec<_> = (0..std::thread::available_parallelism().map_or(4, |n| n.get()))
            .map(|_| {
                sc.spawn(|| {
                    let mut mine = Vec::new();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        if i >= files.len() {
                            return mine;
                        }
                        mine.push((i, import(Path::new(&files[i]), seats)));
                    }
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|w| w.join().unwrap())
            .collect()
    });
    for (i, r) in done {
        results[i] = Some(r);
    }

    let mut text = String::new();
    let (mut games, mut failed) = (0, 0);
    for (f, r) in files.iter().zip(results) {
        match r.unwrap() {
            Ok(t) => {
                text.push_str(&t);
                games += 1;
            }
            Err(e) => {
                eprintln!("{f} failed: {e}");
                failed += 1;
            }
        }
    }
    let file = std::fs::File::create(&out).unwrap();
    if out.ends_with(".gz") {
        let mut gz = flate2::write::GzEncoder::new(file, flate2::Compression::default());
        gz.write_all(text.as_bytes()).unwrap();
        gz.finish().unwrap();
    } else {
        std::io::BufWriter::new(file)
            .write_all(text.as_bytes())
            .unwrap();
    }
    let positions = text
        .lines()
        .filter(|l| l.starts_with(|c: char| c.is_ascii_digit()))
        .count();
    let tail = if failed > 0 {
        format!(", {failed} failed")
    } else {
        String::new()
    };
    println!("{games} games, {positions} positions, {out}{tail}");
    std::process::exit(if failed == 0 { 0 } else { 1 });
}

/// One finished game as trace text, or why it does not replay.
fn import(path: &Path, seats: bool) -> Result<String, String> {
    let raw = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let g = sim::import::game(&raw, seats)?;
    let name = path.file_stem().unwrap().to_string_lossy();
    let setup = g.setup();
    let mut s = State::new(&setup);
    let mut text = format!(
        "game {name}\nseed {}\nplayers {}\nsetup {}\n",
        g.seed,
        g.players.join(","),
        g.setup
    );
    for (i, mv) in g
        .moves
        .iter()
        .chain(std::iter::once(&"end".to_string()))
        .enumerate()
    {
        let (legal, n) = common::legal_text(&s);
        text.push_str(&format!(
            "{i} {} {} {n} {mv}\n",
            common::fingerprint(&s.text(&setup)),
            common::fingerprint(&legal)
        ));
        if mv != "end" {
            s.apply(Move::parse(mv).expect("a move the importer checked"));
        }
    }
    text.push('\n');
    Ok(text)
}
