//! A game to play on from: read from the site's JSON or from a trace, with its points named
//! by round (`SR10`, `OR8.1`) and by who acts first there (`SR10/A`, `OR8.1/CFOR`), and
//! moves as a person types them.

use std::collections::HashSet;
use std::path::Path;

use sim::data::{COMPANY_NAMES, CORP_NAMES};
use sim::{Ent, Kind, Move, State};

use crate::starts::{TraceGame, read_trace};

/// A game from a site JSON file, or from a trace file; `game` picks one from a trace that
/// holds several.
pub fn load(path: &str, game: Option<&str>) -> Result<TraceGame, String> {
    let p = Path::new(path);
    if p.extension().is_some_and(|x| x == "json") {
        let text = std::fs::read_to_string(p).map_err(|e| format!("{path}: {e}"))?;
        let g = sim::import::game(&text, false).map_err(|e| format!("{path}: {e}"))?;
        return Ok(TraceGame {
            name: p.file_stem().unwrap_or_default().to_string_lossy().into(),
            setup: g.setup(),
            moves: g.moves,
        });
    }
    let mut games = read_trace(p)?;
    match game {
        Some(n) => games
            .into_iter()
            .find(|g| g.name == n)
            .ok_or_else(|| format!("no game {n} in {path}")),
        None if games.len() == 1 => Ok(games.pop().unwrap()),
        None => Err(format!(
            "{path} holds {} games; pick one with --game",
            games.len()
        )),
    }
}

/// Who acts: a player's name, or a company's or private's code.
pub fn actor(s: &State, names: &[String]) -> String {
    match s.turn_of().0 {
        Ent::Player(p) => names[p].clone(),
        Ent::Corp(c) => CORP_NAMES[c].to_string(),
        Ent::Company(co) => COMPANY_NAMES[co].to_string(),
    }
}

/// The named points of a game in order, each with the number of moves before it: where
/// each round starts (`SR10`), and where each player or company first acts in it
/// (`SR10/A`, `OR8.1/CFOR`).
pub fn marks(g: &TraceGame) -> Result<Vec<(String, usize)>, String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut s = State::new(&g.setup);
    for i in 0..=g.moves.len() {
        if !s.over() {
            let label = s.label();
            let who = format!("{label}/{}", actor(&s, &g.setup.players));
            for name in [label, who] {
                if seen.insert(name.clone()) {
                    out.push((name, i));
                }
            }
        }
        let Some(mv) = g.moves.get(i) else { break };
        s.apply(Move::parse(mv).ok_or_else(|| format!("{}: cannot read {mv}", g.name))?);
    }
    Ok(out)
}

/// The number of moves before a named point, matched without regard to case.
pub fn find_mark(marks: &[(String, usize)], name: &str) -> Option<usize> {
    marks
        .iter()
        .find(|(m, _)| m.eq_ignore_ascii_case(name))
        .map(|&(_, i)| i)
}

/// The legal move a person means. Words match without regard to case, and the start of
/// exactly one legal move is enough: `token D3` when one city there is open, `buy PLM` when
/// only one of ipo and market sells, `sell CFOR` when only one share can go. A move that
/// takes an amount needs one, except `run`, which means the best run.
pub fn resolve(s: &State, typed: &str) -> Result<Move, String> {
    let words: Vec<String> = typed.split_whitespace().map(str::to_lowercase).collect();
    if words.is_empty() {
        return Err("type a move".into());
    }
    let mut legal = Vec::new();
    s.legal(&mut legal);
    let mut starts = Vec::new();
    for &l in &legal {
        let text = l.to_string();
        let mut lw: Vec<String> = text.split(' ').map(str::to_lowercase).collect();
        if l.ranged() {
            lw.pop();
            if words.len() == lw.len() + 1 && words[..lw.len()] == lw[..] {
                let n: u32 = words[lw.len()]
                    .parse()
                    .map_err(|_| format!("{} needs a number", lw.join(" ")))?;
                let m = l.amount(n);
                return if l.covers(m) {
                    Ok(m)
                } else {
                    Err(format!("the legal amounts are {text}"))
                };
            }
        } else if words == lw {
            return Ok(l);
        }
        if words.len() <= lw.len() && words[..] == lw[..words.len()] {
            starts.push(l);
        }
    }
    match starts[..] {
        [] => Err(format!(
            "{typed} is not a legal move now; type moves to see them"
        )),
        [l] if !l.ranged() => Ok(l),
        [l] if l.kind() == Kind::Run => Ok(l.amount(l.hi())),
        [l] => Err(format!("say how much: {l}")),
        _ => {
            let mut options: Vec<String> = starts.iter().map(|m| m.to_string()).collect();
            options.sort();
            let more = if options.len() > 8 { " ..." } else { "" };
            options.truncate(8);
            Err(format!("which one? {}{more}", options.join(" | ")))
        }
    }
}
