//! Reading reference traces and replaying them through the simulator. Shared by the trace
//! tests and the examples; docs/01-simulator.md defines the format.
#![allow(dead_code)]

use std::fmt::Write as _;
use std::io::Read;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::process::Command;

use sha2::{Digest, Sha256};
use sim::{Kind, Move, Setup, State};

pub struct Game {
    pub name: String,
    pub seed: String,
    pub players: Vec<String>,
    pub setup: String,
    pub rows: Vec<Row>,
}

pub struct Row {
    pub state: String,
    pub legal: String,
    pub count: usize,
    pub mv: String,
}

/// The repository root, so tests find traces and bin/oracle wherever cargo runs them.
pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf()
}

pub fn read_text(path: &Path) -> String {
    let raw = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    if path.extension().is_some_and(|x| x == "gz") {
        let mut s = String::new();
        flate2::read::GzDecoder::new(&raw[..])
            .read_to_string(&mut s)
            .unwrap();
        s
    } else {
        String::from_utf8(raw).unwrap()
    }
}

pub fn read(path: &Path) -> Vec<Game> {
    read_text(path)
        .split("\n\n")
        .filter(|b| !b.trim().is_empty())
        .map(|block| {
            let mut lines = block.lines();
            let mut head = |key: &str| {
                let l = lines.next().unwrap();
                l.strip_prefix(key)
                    .unwrap_or_else(|| panic!("expected {key}: {l}"))
                    .to_string()
            };
            let name = head("game ");
            let seed = head("seed ");
            let players = head("players ").split(',').map(String::from).collect();
            let setup = head("setup ");
            let rows = lines
                .map(|l| {
                    let f: Vec<&str> = l.splitn(5, ' ').collect();
                    Row {
                        state: f[1].into(),
                        legal: f[2].into(),
                        count: f[3].parse().unwrap(),
                        mv: f[4].into(),
                    }
                })
                .collect();
            Game {
                name,
                seed,
                players,
                setup,
                rows,
            }
        })
        .collect()
}

pub fn fingerprint(text: &str) -> String {
    let d = Sha256::digest(text.as_bytes());
    d[..8].iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

pub fn setup_of(g: &Game) -> Setup {
    Setup::parse(&g.players, &g.setup)
        .unwrap_or_else(|| panic!("{}: bad setup {}", g.name, g.setup))
}

/// Every legal move as text, sorted by byte order, one per line.
pub fn legal_text(s: &State) -> (String, usize) {
    let mut buf = Vec::new();
    s.legal(&mut buf);
    let mut lines: Vec<String> = buf.iter().map(|m| m.to_string()).collect();
    lines.sort();
    let n = lines.len();
    let mut out = String::new();
    for l in lines {
        out.push_str(&l);
        out.push('\n');
    }
    (out, n)
}

pub struct Mismatch {
    pub at: usize,
    pub what: String,
    /// our round label at the mismatch, e.g. OR3.1
    pub label: String,
}

/// Replays a game until the first position that differs. Ok(positions) if all match.
pub fn replay(g: &Game) -> Result<usize, Mismatch> {
    let setup = setup_of(g);
    let mut s = State::new(&setup);
    for (i, row) in g.rows.iter().enumerate() {
        let label = s.label();
        let step = catch_unwind(AssertUnwindSafe(|| -> Result<(), String> {
            if fingerprint(&s.text(&setup)) != row.state {
                return Err("state differs".into());
            }
            let (legal, n) = legal_text(&s);
            if fingerprint(&legal) != row.legal || n != row.count {
                return Err("legal moves differ".into());
            }
            if row.mv == "end" {
                return Ok(());
            }
            let m = Move::parse(&row.mv).ok_or_else(|| format!("cannot parse move {}", row.mv))?;
            s.apply(m);
            Ok(())
        }));
        match step {
            Ok(Ok(())) => {}
            Ok(Err(what)) => return Err(Mismatch { at: i, what, label }),
            Err(p) => {
                let msg = p
                    .downcast_ref::<String>()
                    .cloned()
                    .or_else(|| p.downcast_ref::<&str>().map(|x| x.to_string()))
                    .unwrap_or_default();
                return Err(Mismatch {
                    at: i,
                    what: format!("panic: {msg}"),
                    label,
                });
            }
        }
    }
    Ok(g.rows.len())
}

/// Our state and legal moves after the first `at` moves of a game.
pub fn ours_at(g: &Game, at: usize) -> (String, String) {
    let setup = setup_of(g);
    let mut s = State::new(&setup);
    for row in &g.rows[..at] {
        s.apply(Move::parse(&row.mv).unwrap());
    }
    (s.text(&setup), legal_text(&s).0)
}

/// The engine's state and legal moves at the same point, from bin/oracle show.
pub fn oracle_at(file: &Path, game: &str, at: usize) -> Option<(String, String)> {
    let out = Command::new(root().join("bin/oracle"))
        .arg("show")
        .arg(file)
        .arg(game)
        .arg(at.to_string())
        .current_dir(root())
        .output()
        .ok()?;
    if !out.status.success() {
        eprintln!(
            "bin/oracle failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        return None;
    }
    let text = String::from_utf8(out.stdout).ok()?;
    let (mut state, mut legal) = (String::new(), String::new());
    let mut into = 0;
    for l in text.lines() {
        if l.starts_with("# state") {
            into = 1;
        } else if l.starts_with("# legal") {
            into = 2;
        } else if l.starts_with("# move") {
            into = 0;
        } else if into == 1 {
            state.push_str(l);
            state.push('\n');
        } else if into == 2 {
            legal.push_str(l);
            legal.push('\n');
        }
    }
    Some((state, legal))
}

/// Line diff: `-` only ours, `+` only the engine's. Context lines are left out.
pub fn diff(ours: &str, theirs: &str) -> String {
    let a: Vec<&str> = ours.lines().collect();
    let b: Vec<&str> = theirs.lines().collect();
    let (n, m) = (a.len(), b.len());
    let mut lcs = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            lcs[i][j] = if a[i] == b[j] {
                lcs[i + 1][j + 1] + 1
            } else {
                lcs[i + 1][j].max(lcs[i][j + 1])
            };
        }
    }
    let mut out = String::new();
    let (mut i, mut j) = (0, 0);
    while i < n || j < m {
        if i < n && j < m && a[i] == b[j] {
            i += 1;
            j += 1;
        } else if j < m && (i == n || lcs[i][j + 1] >= lcs[i + 1][j]) {
            let _ = writeln!(out, "+ {}", b[j]);
            j += 1;
        } else {
            let _ = writeln!(out, "- {}", a[i]);
            i += 1;
        }
    }
    out
}

/// A report of one mismatch, with a diff against the engine when bin/oracle runs.
pub fn explain(file: &Path, g: &Game, m: &Mismatch) -> String {
    let mut out = format!("{} position {}: {}\n", g.name, m.at, m.what);
    if m.at > 0 {
        let _ = writeln!(out, "  previous move: {}", g.rows[m.at - 1].mv);
    }
    let _ = writeln!(out, "  next move: {}", g.rows[m.at].mv);
    let ours = catch_unwind(AssertUnwindSafe(|| ours_at(g, m.at)));
    let Ok((state, legal)) = ours else {
        return out + "  (our side panics before this position)\n";
    };
    match oracle_at(file, &g.name, m.at) {
        Some((ts, tl)) => {
            let _ = write!(out, "state diff (- ours, + engine):\n{}", diff(&state, &ts));
            let _ = write!(out, "legal diff (- ours, + engine):\n{}", diff(&legal, &tl));
        }
        None => {
            let _ = write!(out, "our state:\n{state}our legal moves:\n{legal}");
        }
    }
    out
}

pub struct Report {
    pub games: usize,
    pub whole: usize,
    pub positions: usize,
    pub matched: usize,
    pub failures: Vec<(usize, Mismatch)>,
}

/// Replays every game in a file, in parallel. `only` limits it to one game by name.
pub fn replay_file(file: &Path, only: Option<&str>) -> (Vec<Game>, Report) {
    let games: Vec<Game> = read(file)
        .into_iter()
        .filter(|g| only.is_none_or(|n| g.name == n))
        .collect();
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get());
    let next = std::sync::atomic::AtomicUsize::new(0);
    let results: Vec<(usize, Result<usize, Mismatch>)> = std::thread::scope(|sc| {
        let hands: Vec<_> = (0..workers)
            .map(|_| {
                sc.spawn(|| {
                    let mut mine = Vec::new();
                    loop {
                        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        if i >= games.len() {
                            break mine;
                        }
                        mine.push((i, replay(&games[i])));
                    }
                })
            })
            .collect();
        hands.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    let mut r = Report {
        games: games.len(),
        whole: 0,
        positions: 0,
        matched: 0,
        failures: Vec::new(),
    };
    let mut results = results;
    results.sort_by_key(|(i, _)| *i);
    for (i, res) in results {
        r.positions += games[i].rows.len();
        match res {
            Ok(n) => {
                r.whole += 1;
                r.matched += n;
            }
            Err(m) => {
                r.matched += m.at;
                r.failures.push((i, m));
            }
        }
    }
    (games, r)
}

pub fn quiet() {
    std::panic::set_hook(Box::new(|_| {}));
}

/// SplitMix64: small, and the same everywhere. For games of random moves.
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// A random legal move, with an amount if it takes one. The ends of a range are where the
/// rules bite, so they come up often.
pub fn random_move(rng: &mut Rng, legal: &[Move]) -> Move {
    let m = legal[rng.below(legal.len())];
    if !m.ranged() {
        return m;
    }
    let (lo, hi) = (m.lo(), m.hi());
    // a company almost always runs for the most it can
    if m.kind() == Kind::Run && rng.below(10) < 8 {
        return m.amount(hi);
    }
    let steps = (hi - lo) / m.step();
    let k = match rng.below(4) {
        0 => 0,
        1 => steps,
        _ => (rng.next() % (steps + 1) as u64) as u32,
    };
    m.amount(lo + k * m.step())
}
