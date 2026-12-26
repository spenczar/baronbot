//! The bot's search: a beam over the rest of the current turn (docs/02-fair-test.md).

use sim::{Move, Round, State};

use crate::eval::{Root, Score, Weights, evaluate, root};
use crate::player::{self, Brain, Player, decider, playable};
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
    /// turns played out after each of the best complete turns before it is judged; 0 for
    /// none (docs/03-look-ahead.md)
    pub ahead: usize,
    /// rounds played out after each of the best complete turns before it is judged, counting
    /// the one the turn is in: 1 finishes the current round, 2 the round after it too. The
    /// turns of other players mostly answer the bot's; what a choice brings, such as the
    /// first operating round that drops a company floated in the stock round, shows a round
    /// or two on. 0 for none; with `ahead` too, whichever comes first.
    pub ahead_rounds: usize,
    /// how many of the best complete turns are played out
    pub lines: usize,
    /// the beam the replies search with
    pub reply_beam: usize,
}

/// Who is deciding, and in which turn. A turn lasts while this stays the same: the same
/// player, in the same round, and in operating rounds for the same company. A company's
/// president choosing for another of their companies mid-turn is still the same person.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TurnKey {
    player: usize,
    round: Round,
    turn: u8,
    round_num: u8,
    operator: usize,
}

pub fn turn_key(s: &State) -> TurnKey {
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
    let root = root(s, &bot.weights);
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
            playable(st, &all, bot.weights.strict_trades(), &mut legal);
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
                let score = evaluate(&child, me, &bot.weights, &root);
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
    let lines = search(s, bot, rng);
    if bot.ahead == 0 && bot.ahead_rounds == 0 {
        return lines[0].moves[0];
    }
    look_ahead(s, lines, bot, rng)[0].0.moves[0]
}

/// The best `lines` complete turns, re-scored by where `ahead` more turns leave the bot, best
/// first, each with the replies played, then the rest as the turn search scored them
/// (docs/03-look-ahead.md). Every turn after the bot's is played by the reply bot: the same
/// weights at beam 1, with no look-ahead of its own, choosing as a player does, so each
/// entity chases its own decider's score.
pub fn look_ahead(s: &State, lines: Vec<Line>, bot: &Bot, rng: &mut Rng) -> Vec<(Line, Vec<Move>)> {
    let mut lines: Vec<(Line, Vec<Move>)> = lines.into_iter().map(|l| (l, Vec::new())).collect();
    let me = decider(s);
    let at_root = root(s, &bot.weights);
    let reply = Player {
        brain: Brain::Bot(Bot {
            beam: bot.reply_beam,
            ahead: 0,
            ahead_rounds: 0,
            ..bot.clone()
        }),
        salt: 0,
    };
    let n = bot.lines.clamp(1, lines.len());
    let mut all = Vec::new();
    for (line, played) in &mut lines[..n] {
        // drawn whatever happens below, so each line's replies have their own numbers
        let mut replies = Rng::new(rng.next_u64());
        let mut st = *s;
        let mut ors_done = 0;
        for &m in &line.moves[..line.len] {
            step(&mut st, m, &mut ors_done);
        }
        // a line the turn search cut short finishes its turn as the first of these
        let (mut turns, mut rounds) = (0, 0);
        let mut last = turn_key(&st);
        let mut round = (st.round, st.turn, st.round_num);
        let more = |turns: usize, rounds: usize| {
            (bot.ahead == 0 || turns < bot.ahead)
                && (bot.ahead_rounds == 0 || rounds < bot.ahead_rounds)
        };
        while !st.over() && more(turns, rounds) {
            all.clear();
            st.legal(&mut all);
            if all.is_empty() {
                break;
            }
            let m = player::choose(&st, &all, &reply, &mut replies);
            played.push(m);
            step(&mut st, m, &mut ors_done);
            let now = turn_key(&st);
            if now != last {
                turns += 1;
                last = now;
            }
            let r = (st.round, st.turn, st.round_num);
            if r != round {
                rounds += 1;
                round = r;
            }
        }
        // time spent in the replies counts, and leaves at different depths compare fairly
        let r = Root {
            horizon: (at_root.horizon - ors_done as f64).max(0.0),
            model_horizon: (at_root.model_horizon - ors_done as f64).max(0.0),
            ..at_root
        };
        line.score = evaluate(&st, me, &bot.weights, &r);
        line.value = line.score.total();
        if bot.noise != 0.0 {
            line.value *= 1.0 + bot.noise * (2.0 * rng.float() - 1.0);
        }
    }
    lines[..n].sort_by(|a, b| b.0.value.total_cmp(&a.0.value));
    lines
}

/// Plays a move, counting an operating round as finished once its round or number changes.
fn step(st: &mut State, m: Move, ors_done: &mut usize) {
    let before = (st.round, st.turn, st.round_num);
    st.apply(m);
    if before.0 == Round::Operating && (st.round, st.turn, st.round_num) != before {
        *ors_done += 1;
    }
}
