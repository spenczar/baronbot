//! The bot's search: a beam over the rest of the current turn (docs/02-fair-test.md).

use sim::{Move, Round, State};

use crate::eval::{Score, Weights, evaluate, horizon};
use crate::player::{decider, playable};
use crate::rng::Rng;

/// Lines stop here even if the turn has not ended.
pub const MAX_DEPTH: usize = 12;

#[derive(Clone, Debug)]
pub struct Bot {
    /// the weights file's name, for reports
    pub name: String,
    pub weights: Weights,
    /// lines kept at each depth; 1 is plain one-move look-ahead
    pub beam: usize,
    /// each complete turn's score is multiplied by 1 ± noise
    pub noise: f64,
}

/// Who is deciding, and in which turn. A turn lasts while this stays the same: the same
/// player, in the same round, and in operating rounds for the same company. A company's
/// president choosing for another of their companies mid-turn is still the same person.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct TurnKey {
    player: usize,
    round: Round,
    turn: u8,
    round_num: u8,
    operator: usize,
}

fn turn_key(s: &State) -> TurnKey {
    TurnKey {
        player: decider(s),
        round: s.round,
        turn: s.turn,
        round_num: s.round_num,
        operator: if s.round == Round::Operating {
            s.operator()
        } else {
            0
        },
    }
}

/// The moves worth trying: every legal move, with a move that takes an amount tried at both
/// ends of its range and three points between.
pub fn candidates(legal: &[Move], out: &mut Vec<Move>) {
    for &m in legal {
        if !m.ranged() {
            out.push(m);
            continue;
        }
        let (lo, hi, step) = (m.lo(), m.hi(), m.step());
        let steps = (hi - lo) / step;
        let mut last = None;
        for k in 0..=4u32 {
            let a = lo + (steps * k / 4) * step;
            if last != Some(a) {
                out.push(m.amount(a));
                last = Some(a);
            }
        }
    }
}

/// A line of play within the turn.
#[derive(Clone, Copy, Debug)]
pub struct Line {
    pub moves: [Move; MAX_DEPTH],
    pub len: usize,
    pub score: Score,
    /// the score the choice was made on, after noise
    pub value: f64,
}

impl Line {
    pub fn moves(&self) -> &[Move] {
        &self.moves[..self.len]
    }
}

/// Every complete turn the search scored, best first, ties in the order found. The first
/// line's first move is the bot's choice.
pub fn search(s: &State, bot: &Bot, rng: &mut Rng) -> Vec<Line> {
    let key = turn_key(s);
    let me = key.player;
    let horizon = horizon(s, &bot.weights);
    let mut done: Vec<Line> = Vec::new();
    let mut open: Vec<(State, Line)> = vec![(
        *s,
        Line {
            moves: [Move::pass(); MAX_DEPTH],
            len: 0,
            score: Score::default(),
            value: 0.0,
        },
    )];
    let mut all = Vec::new();
    let mut legal = Vec::new();
    let mut cands = Vec::new();
    for depth in 0..MAX_DEPTH {
        // children not yet finished: score, parent, move
        let mut next: Vec<(f64, usize, Move, Score)> = Vec::new();
        for (pi, (st, line)) in open.iter().enumerate() {
            all.clear();
            st.legal(&mut all);
            legal.clear();
            playable(st, &all, &mut legal);
            // a stuck position (docs/engine-quirks.md) ends the line where it stands
            if legal.is_empty() && line.len > 0 {
                done.push(*line);
                continue;
            }
            cands.clear();
            candidates(&legal, &mut cands);
            for &m in &cands {
                let mut child = *st;
                child.apply(m);
                let score = evaluate(&child, me, &bot.weights, horizon);
                let ended = child.over() || turn_key(&child) != key;
                if ended || depth + 1 == MAX_DEPTH {
                    let mut l = *line;
                    l.moves[l.len] = m;
                    l.len += 1;
                    l.score = score;
                    done.push(l);
                } else {
                    next.push((score.total(), pi, m, score));
                }
            }
        }
        if next.is_empty() {
            break;
        }
        // stable, so equal scores keep the order they were found in
        next.sort_by(|a, b| b.0.total_cmp(&a.0));
        next.truncate(bot.beam.max(1));
        open = next
            .iter()
            .map(|&(_, pi, m, score)| {
                let (st, line) = &open[pi];
                let mut child = *st;
                child.apply(m);
                let mut l = *line;
                l.moves[l.len] = m;
                l.len += 1;
                l.score = score;
                (child, l)
            })
            .collect();
    }
    for l in &mut done {
        l.value = l.score.total();
        if bot.noise != 0.0 {
            l.value *= 1.0 + bot.noise * (2.0 * rng.float() - 1.0);
        }
    }
    done.sort_by(|a, b| b.value.total_cmp(&a.value));
    done
}

pub fn choose(s: &State, legal: &[Move], bot: &Bot, rng: &mut Rng) -> Move {
    // a forced move needs no thought
    if legal.len() == 1 && !legal[0].ranged() {
        return legal[0];
    }
    search(s, bot, rng)[0].moves[0]
}
