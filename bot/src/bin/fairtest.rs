//! Bot A against copies of bot B, with every deal played from every seat.
//!     cargo run --release -p bot --bin fairtest -- --a random --b random,salt=1
//! Options: --players 3|4, --deals N (default about 2,200 games), --seed N, --threads N,
//! --max N (moves before a game counts as stalled), --from TRACE --at SR3,OR5.1 (start from
//! those rounds of the trace's games instead of fresh setups), --per-deal FILE (A's win and
//! share in each deal, one line each, `-` for a stalled deal). `--b X:Y:Z` plays A against a
//! field: the other seats of each game taken by X, Y and Z in turn (`fair::seats`).
//! `--journal FILE` writes each game to FILE as it finishes, and a test run again with the
//! same journal plays only the games missing from it, so a test that stops is not lost. Run
//! it again with the same program: the journal checks the bots and the deals, not the code.

use std::fs::OpenOptions;
use std::io::Write as _;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Mutex;

use bot::fair::{self, Game, Test, fresh_starts, report, run_from, summarize};
use bot::player::Player;
use bot::starts::from_trace;

/// The commit, and whether tracked files differ from it, so a result can be run again.
fn commit() -> String {
    let git = |args: &[&str]| {
        Command::new("git")
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
    };
    let Some(head) = git(&["rev-parse", "--short", "HEAD"]) else {
        return "commit unknown".into();
    };
    let dirty =
        git(&["status", "--porcelain", "--untracked-files=no"]).is_some_and(|s| !s.is_empty());
    format!("commit {head}{}", if dirty { " (dirty)" } else { "" })
}

fn fail(msg: &str) -> ! {
    eprintln!("fairtest: {msg}");
    std::process::exit(2);
}

fn main() {
    let mut a = None;
    let mut b: Option<Vec<Player>> = None;
    let mut per_deal: Option<PathBuf> = None;
    let mut journal: Option<PathBuf> = None;
    let mut players = 3;
    let mut deals = None;
    let mut seed = 1;
    let mut threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let mut max_moves = 3000;
    let mut from: Option<PathBuf> = None;
    let mut at: Vec<String> = Vec::new();
    let args: Vec<String> = std::env::args().skip(1).collect();
    for pair in args.chunks(2) {
        let Some(v) = pair.get(1) else {
            fail(&format!("{} needs a value", pair[0]))
        };
        let num = |v: &str| -> usize {
            v.parse()
                .unwrap_or_else(|_| fail(&format!("bad number {v}")))
        };
        match pair[0].as_str() {
            "--a" => a = Some(Player::parse(v).unwrap_or_else(|e| fail(&e))),
            "--b" => {
                b = Some(
                    v.split(':')
                        .map(|x| Player::parse(x).unwrap_or_else(|e| fail(&e)))
                        .collect(),
                )
            }
            "--per-deal" => per_deal = Some(PathBuf::from(v)),
            "--journal" => journal = Some(PathBuf::from(v)),
            "--players" => players = num(v),
            "--deals" => deals = Some(num(v)),
            "--seed" => seed = num(v) as u64,
            "--threads" => threads = num(v),
            "--max" => max_moves = num(v),
            "--from" => from = Some(PathBuf::from(v)),
            "--at" => at = v.split(',').map(String::from).collect(),
            x => fail(&format!("unknown option {x}")),
        }
    }
    let (Some(a), Some(b)) = (a, b) else {
        fail("give both --a and --b")
    };
    if !(3..=4).contains(&players) {
        fail("--players must be 3 or 4");
    }
    let (starts, source) = match &from {
        None => (fresh_starts(players), "fresh setups".to_string()),
        Some(path) => {
            if at.is_empty() {
                fail("--from needs --at, such as --at SR3");
            }
            let starts = from_trace(path, &at, players).unwrap_or_else(|e| fail(&e));
            let source = format!(
                "{} positions from {} at {}",
                starts.len(),
                path.display(),
                at.join(",")
            );
            (starts, source)
        }
    };
    // about 2,200 games: enough to see a two-point gain in win rate
    let deals = deals.unwrap_or(2200usize.div_ceil(players));
    let t = Test {
        a: &a,
        field: &b,
        starts: &starts,
        source: &source,
        deals,
        seed,
        threads,
        max_moves,
    };
    let (done, journal) = match &journal {
        None => (Vec::new(), None),
        Some(path) => {
            let (done, file) = open_journal(path, &journal_key(&t, players), players);
            (done, Some(Mutex::new(file)))
        }
    };
    if !done.is_empty() {
        eprintln!("fairtest: {} games from the journal", done.len());
    }
    let record = |g: usize, game: &Game| {
        if let Some(f) = &journal {
            let line = fair::journal_line(g, game, players);
            f.lock()
                .unwrap()
                .write_all(line.as_bytes())
                .unwrap_or_else(|e| fail(&format!("journal: {e}")));
        }
    };
    let r = run_from(&t, done, &record);
    if let Some(path) = per_deal {
        let lines: String = fair::per_deal(&r)
            .iter()
            .enumerate()
            .map(|(k, x)| match x {
                Some((w, s)) => format!("{k} {w} {s}\n"),
                None => format!("{k} -\n"),
            })
            .collect();
        std::fs::write(&path, lines).unwrap_or_else(|e| fail(&format!("{}: {e}", path.display())));
    }
    print!("{}", report(&t, &summarize(&r), &commit()));
}

/// What a journal's games depend on: the bots, the seed and the starts. Not the number of
/// deals, so a journal can be taken up by a longer test.
fn journal_key(t: &Test, players: usize) -> String {
    let field: Vec<String> = t.field.iter().map(|p| p.describe()).collect();
    format!(
        "# A {}   B {}   {} players, seed {}, {}, max {}\n",
        t.a.describe(),
        field.join(" | "),
        players,
        t.seed,
        t.source,
        t.max_moves
    )
}

/// The games already in a journal, and the journal open for more. A last line cut off part
/// way, by a test that stopped while writing it, is dropped.
fn open_journal(path: &PathBuf, key: &str, players: usize) -> (Vec<(usize, Game)>, std::fs::File) {
    let mut done = Vec::new();
    let mut kept = key.to_string();
    if let Ok(text) = std::fs::read_to_string(path) {
        let mut lines = text.split_inclusive('\n');
        if lines.next() != Some(key) {
            fail(&format!(
                "{} is the journal of another test:\n  {}",
                path.display(),
                text.lines().next().unwrap_or("")
            ));
        }
        for line in lines {
            if !line.ends_with('\n') {
                break;
            }
            let Some(x) = fair::parse_journal_line(line, players) else {
                fail(&format!("{}: bad line {line}", path.display()))
            };
            done.push(x);
            kept.push_str(line);
        }
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, &kept)
        .and_then(|_| std::fs::rename(&tmp, path))
        .unwrap_or_else(|e| fail(&format!("{}: {e}", path.display())));
    let file = OpenOptions::new()
        .append(true)
        .open(path)
        .unwrap_or_else(|e| fail(&format!("{}: {e}", path.display())));
    (done, file)
}
