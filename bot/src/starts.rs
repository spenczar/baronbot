//! Starting positions taken from traces, such as finished human games.

use std::path::Path;
use std::process::Command;

use sim::{Move, Setup, State};

use crate::fair::Start;

/// A trace's text. Gzipped files go through the system's gzip, which keeps this crate free
/// of dependencies.
fn read_text(path: &Path) -> Result<String, String> {
    let shown = path.display();
    if path.extension().is_some_and(|x| x == "gz") {
        let out = Command::new("gzip")
            .arg("-dc")
            .arg(path)
            .output()
            .map_err(|e| format!("{shown}: {e}"))?;
        if !out.status.success() {
            return Err(format!("{shown}: {}", String::from_utf8_lossy(&out.stderr)));
        }
        String::from_utf8(out.stdout).map_err(|e| format!("{shown}: {e}"))
    } else {
        std::fs::read_to_string(path).map_err(|e| format!("{shown}: {e}"))
    }
}

/// One game of a trace: its header and the moves played.
pub struct TraceGame {
    pub name: String,
    pub setup: Setup,
    pub moves: Vec<String>,
}

impl TraceGame {
    pub fn players(&self) -> usize {
        self.setup.players.len()
    }

    /// The position after the first `n` moves.
    pub fn position(&self, n: usize) -> Result<State, String> {
        let mut s = State::new(&self.setup);
        for mv in self.moves.iter().take(n) {
            let m = Move::parse(mv).ok_or_else(|| format!("{}: cannot parse {mv}", self.name))?;
            s.apply(m);
        }
        Ok(s)
    }
}

pub fn read_trace(path: &Path) -> Result<Vec<TraceGame>, String> {
    let text = read_text(path)?;
    let mut out = Vec::new();
    for block in text.split("\n\n").filter(|b| !b.trim().is_empty()) {
        let mut head = std::collections::HashMap::new();
        let mut moves = Vec::new();
        for l in block.lines() {
            if l.starts_with(|c: char| c.is_ascii_digit()) {
                let mv = l.splitn(5, ' ').nth(4).unwrap_or("end");
                if mv != "end" {
                    moves.push(mv.to_string());
                }
            } else if let Some((k, v)) = l.split_once(' ') {
                head.insert(k, v);
            }
        }
        let name = head.get("game").copied().unwrap_or("?").to_string();
        let names: Vec<String> = head
            .get("players")
            .ok_or_else(|| format!("{name}: no players line"))?
            .split(',')
            .map(String::from)
            .collect();
        let setup = head
            .get("setup")
            .and_then(|x| Setup::parse(&names, x))
            .ok_or_else(|| format!("{name}: bad setup"))?;
        out.push(TraceGame { name, setup, moves });
    }
    Ok(out)
}

/// The position at the start of each named round (`SR3`, `OR5.1`) in every game of a trace
/// with this many players.
pub fn from_trace(path: &Path, rounds: &[String], players: usize) -> Result<Vec<Start>, String> {
    let mut out = Vec::new();
    for g in read_trace(path)?.iter().filter(|g| g.players() == players) {
        let mut s = State::new(&g.setup);
        let mut found = vec![false; rounds.len()];
        for mv in g.moves.iter().map(String::as_str).chain(["end"]) {
            let label = s.label();
            if let Some(i) = rounds.iter().position(|r| *r == label)
                && !found[i]
            {
                found[i] = true;
                out.push(Start {
                    label: format!("{} {label}", g.name),
                    state: s,
                });
            }
            if mv == "end" {
                break;
            }
            let m = Move::parse(mv).ok_or_else(|| format!("{}: cannot parse {mv}", g.name))?;
            s.apply(m);
        }
    }
    if out.is_empty() {
        return Err(format!(
            "{}: no {players}-player game reaches {}",
            path.display(),
            rounds.join(",")
        ));
    }
    Ok(out)
}
