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

/// The position at the start of each named round (`SR3`, `OR5.1`) in every game of a trace
/// with this many players.
pub fn from_trace(path: &Path, rounds: &[String], players: usize) -> Result<Vec<Start>, String> {
    let text = read_text(path)?;
    let mut out = Vec::new();
    for block in text.split("\n\n").filter(|b| !b.trim().is_empty()) {
        let mut head = std::collections::HashMap::new();
        let mut moves = Vec::new();
        for l in block.lines() {
            if l.starts_with(|c: char| c.is_ascii_digit()) {
                moves.push(l.splitn(5, ' ').nth(4).unwrap_or("end"));
            } else if let Some((k, v)) = l.split_once(' ') {
                head.insert(k, v);
            }
        }
        let name = head.get("game").copied().unwrap_or("?");
        let names: Vec<String> = head
            .get("players")
            .ok_or_else(|| format!("{name}: no players line"))?
            .split(',')
            .map(String::from)
            .collect();
        if names.len() != players {
            continue;
        }
        let setup = head
            .get("setup")
            .and_then(|x| Setup::parse(&names, x))
            .ok_or_else(|| format!("{name}: bad setup"))?;
        let mut s = State::new(&setup);
        let mut found = vec![false; rounds.len()];
        for mv in moves {
            let label = s.label();
            if let Some(i) = rounds.iter().position(|r| *r == label)
                && !found[i]
            {
                found[i] = true;
                out.push(Start {
                    label: format!("{name} {label}"),
                    state: s,
                });
            }
            if mv == "end" {
                break;
            }
            let m = Move::parse(mv).ok_or_else(|| format!("{name}: cannot parse {mv}"))?;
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
