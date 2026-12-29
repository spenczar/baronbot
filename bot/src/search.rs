//! The bot's search: a beam over the rest of the current turn (docs/02-fair-test.md).

use std::collections::HashSet;

use sim::{Kind, Move, Round, State};

use crate::eval::{MODEL, Root, Score, Weights, evaluate, model_shares, root, settled, win_score};
use crate::player::{self, Brain, Player, decider, playable};
use crate::rng::{Rng, mix};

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
    /// The most futures each line is played out into. At another player's turn the replies
    /// can fork: each choice that player makes at least `fork_min` of the time, as the
    /// chances `temps` give, is played out as a future of its own, the likeliest futures
    /// forking first. A line's score is its futures' scores weighted by their chances. 1
    /// (or 0) plays the one future, everyone making their best choice.
    pub forks: usize,
    pub fork_min: f64,
    /// how widely another player's choices are searched where they may fork; at beam 1 a
    /// line that holds the dividend is never finished once paying it scores better midway
    pub fork_beam: usize,
    /// How surely a player makes the choice that scores best for them, in the stock and the
    /// operating rounds: their choices' chances go as exp(score / temp), in the units the
    /// bot's score has in that round (`predict` fits them to people).
    pub temps: [f64; 2],
    /// Above 0, a future reached by look-ahead scores the bot's chance to win there, its
    /// predicted share of the final worth raised to this power against everyone's, as
    /// `winprob` reckons it, instead of its margin. Averaged over futures, the chance
    /// counts a future that loses the game at its cost, which the margin does not: ahead,
    /// the bot avoids a gamble; behind, it takes one. It needs a model.
    pub risk: f64,
    /// Above 0, the turn search judges positions by the bot's chance to win as `win_score`
    /// reckons it, at this sharpness, instead of its margin over the rivals. The replies and
    /// forks still choose as base does, which is what `temps` were fitted to.
    pub win: f64,
    /// What each buy or sell costs a turn, in the bot's score, so turns that score alike go
    /// to the one with fewer trades. Without it, a share bought and sold back where the
    /// price cannot fall, at the foot of the market, ties with passing, and the noise picks
    /// one of the many ways to trade over the one way to pass. The replies pay it too.
    pub friction: f64,
    /// Plays out a turn of passing alone beside the best `lines`, wherever passing ends the
    /// turn. The lines played out are the best by the score before looking ahead, which
    /// can leave passing out: in game 8 a bot bought a share that the look-ahead, once
    /// passing was among its lines, said to sell straight back.
    pub keep_pass: bool,
}

/// The shares a turn buys and sells, which `Bot::friction` charges for.
fn trades(moves: &[Move]) -> f64 {
    moves
        .iter()
        .filter(|m| matches!(m.kind(), Kind::BuyIpo | Kind::BuyMarket | Kind::Sell))
        .count() as f64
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
                let score = if bot.win > 0.0 {
                    win_score(&child, me, &bot.weights, &root, bot.win)
                } else {
                    evaluate(&child, me, &bot.weights, &root)
                };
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
        l.value = l.score.total() - bot.friction * trades(l.moves());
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

/// What a turn does, for telling a player's choices apart: the set of its moves, without
/// the tiles laid, the steps passed, what the run made or the price of a private or another
/// company's train. Turns that differ only in these are one choice made different ways,
/// and the way that scores best stands for it.
pub fn gist(moves: &[Move]) -> u64 {
    let mut keys: Vec<u64> = moves
        .iter()
        .filter(|m| !matches!(m.kind(), Kind::Lay | Kind::Pass))
        .map(|m| match m.kind() {
            Kind::Run | Kind::Private | Kind::TrainFrom => m.stem(),
            _ => m.0,
        })
        .collect();
    keys.sort_unstable();
    keys.into_iter().fold(0, mix)
}

/// A decision's distinct choices among the complete turns `lines`, best first: for each
/// gist, the index of the line that scores best.
pub fn choices(lines: &[Line]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..lines.len()).collect();
    order.sort_by(|&a, &b| lines[b].score.total().total_cmp(&lines[a].score.total()));
    let mut seen = HashSet::new();
    order.retain(|&i| seen.insert(gist(lines[i].moves())));
    order
}

/// The chances a player who prefers higher scores, but not surely, makes each choice
/// scoring `values`: exp(value / temp), summing to 1.
pub fn odds(values: &[f64], temp: f64) -> Vec<f64> {
    let top = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let e: Vec<f64> = values.iter().map(|v| ((v - top) / temp).exp()).collect();
    let sum: f64 = e.iter().sum();
    e.iter().map(|x| x / sum).collect()
}

/// The choices to follow separately at a decision with complete turns `lines`: the best,
/// then the others made at least `least` of the time, at most `room` in all, as (line,
/// chance) with the chances of those followed scaled to sum to 1. Two or more is a fork.
pub fn forks(lines: &[Line], temp: f64, least: f64, room: usize) -> Vec<(usize, f64)> {
    let picks = choices(lines);
    let values: Vec<f64> = picks.iter().map(|&i| lines[i].score.total()).collect();
    let chances = odds(&values, temp);
    let mut out: Vec<(usize, f64)> = picks
        .iter()
        .zip(&chances)
        .enumerate()
        .filter(|&(k, (_, &q))| k == 0 || q >= least)
        .take(room.max(1))
        .map(|(_, (&i, &q))| (i, q))
        .collect();
    let sum: f64 = out.iter().map(|x| x.1).sum();
    for x in &mut out {
        x.1 /= sum;
    }
    out
}

/// The bot's chance to win at `s`: its predicted share of the final worth raised to
/// `sharpness`, over everyone's (`winprob`).
pub fn chance(s: &State, me: usize, w: &Weights, root: &Root, sharpness: f64) -> f64 {
    let t = if s.nsaved > 0 {
        settled(s).unwrap_or(*s)
    } else {
        *s
    };
    let shares = model_shares(&t, w, root);
    let total: f64 = shares[..s.n()].iter().map(|x| x.powf(sharpness)).sum();
    shares[me].powf(sharpness) / total
}

/// One way the play after a line may go.
#[derive(Clone, Debug)]
pub struct Future {
    /// how likely the forks taken make it
    pub chance: f64,
    pub score: Score,
    /// the moves played after the line
    pub replies: Vec<Move>,
}

/// A future while it is played out.
struct Playout {
    st: State,
    chance: f64,
    ors_done: usize,
    turns: usize,
    rounds: usize,
    last: TurnKey,
    round: (Round, u8, u8),
    rng: Rng,
    replies: Vec<Move>,
}

impl Playout {
    fn play(&mut self, m: Move) {
        self.replies.push(m);
        step(&mut self.st, m, &mut self.ors_done);
        let now = turn_key(&self.st);
        if now != self.last {
            self.turns += 1;
            self.last = now;
        }
        let r = (self.st.round, self.st.turn, self.st.round_num);
        if r != self.round {
            self.rounds += 1;
            self.round = r;
        }
    }
}

/// The best `lines` complete turns, re-scored by where `ahead` more turns (or `ahead_rounds`
/// rounds) leave the bot, best first, each with its futures, likeliest first, then the rest
/// as the turn search scored them (docs/04-look-ahead.md). Every turn after the bot's is
/// played by the reply bot: the same weights at beam `reply_beam`, with no look-ahead of its
/// own, choosing as a player does, so each entity chases its own decider's score. With
/// `forks`, another player's turn may instead fork into the choices they might make.
pub fn look_ahead(
    s: &State,
    lines: Vec<Line>,
    bot: &Bot,
    rng: &mut Rng,
) -> Vec<(Line, Vec<Future>)> {
    let mut lines: Vec<(Line, Vec<Future>)> = lines.into_iter().map(|l| (l, Vec::new())).collect();
    let me = decider(s);
    let at_root = root(s, &bot.weights);
    let reply_bot = Bot {
        beam: bot.reply_beam,
        ahead: 0,
        ahead_rounds: 0,
        forks: 0,
        win: 0.0,
        ..bot.clone()
    };
    let fork_bot = Bot {
        beam: bot.fork_beam,
        ..reply_bot.clone()
    };
    let reply = Player {
        brain: Brain::Bot(reply_bot),
        salt: 0,
    };
    let risk = bot.risk > 0.0 && bot.weights.model != 0;
    let mut n = bot.lines.clamp(1, lines.len());
    if bot.keep_pass
        && let Some(i) = lines[n..]
            .iter()
            .position(|(l, _)| l.len == 1 && l.moves[0].kind() == Kind::Pass)
    {
        lines.swap(n, n + i);
        n += 1;
    }
    let mut all = Vec::new();
    for (line, futures) in &mut lines[..n] {
        // drawn whatever happens below, so each line's replies have their own numbers
        let rng_line = Rng::new(rng.next_u64());
        let mut st = *s;
        let mut ors_done = 0;
        for &m in &line.moves[..line.len] {
            step(&mut st, m, &mut ors_done);
        }
        // a line the turn search cut short finishes its turn as the first of these
        let mut open = vec![Playout {
            st,
            chance: 1.0,
            ors_done,
            turns: 0,
            rounds: 0,
            last: turn_key(&st),
            round: (st.round, st.turn, st.round_num),
            rng: rng_line,
            replies: Vec::new(),
        }];
        let mut ended: Vec<Playout> = Vec::new();
        // the likeliest open future goes on a turn at a time, so the forks go where most
        // of the chance is
        while !open.is_empty() {
            let k = (1..open.len()).fold(0, |b, i| {
                if open[i].chance > open[b].chance {
                    i
                } else {
                    b
                }
            });
            let mut f = open.swap_remove(k);
            let more = (bot.ahead == 0 || f.turns < bot.ahead)
                && (bot.ahead_rounds == 0 || f.rounds < bot.ahead_rounds);
            all.clear();
            f.st.legal(&mut all);
            if f.st.over() || !more || all.is_empty() {
                ended.push(f);
                continue;
            }
            let key = turn_key(&f.st);
            let room = bot.forks.saturating_sub(open.len() + ended.len());
            if room >= 2 && f.st.round != Round::Auction && key.player != me {
                let found = search(&f.st, &fork_bot, &mut f.rng);
                let temp = bot.temps[(f.st.round == Round::Operating) as usize];
                let picks = forks(&found, temp, bot.fork_min, room);
                if picks.len() >= 2 {
                    for &(i, q) in &picks {
                        let mut g = Playout {
                            rng: Rng::new(f.rng.next_u64()),
                            chance: f.chance * q,
                            replies: f.replies.clone(),
                            ..f
                        };
                        for &m in found[i].moves() {
                            g.play(m);
                        }
                        open.push(g);
                    }
                    continue;
                }
                if let Some(l) = found.first() {
                    for &m in l.moves() {
                        f.play(m);
                    }
                }
            }
            // the rest of the turn, all of it unless it forked or was searched above
            while !f.st.over() && turn_key(&f.st) == key {
                all.clear();
                f.st.legal(&mut all);
                if all.is_empty() {
                    break;
                }
                let m = player::choose(&f.st, &all, &reply, &mut f.rng);
                f.play(m);
            }
            open.push(f);
        }
        for f in ended {
            // time spent in the replies counts, and leaves at different depths compare fairly
            let r = Root {
                horizon: (at_root.horizon - f.ors_done as f64).max(0.0),
                model_horizon: (at_root.model_horizon - f.ors_done as f64).max(0.0),
                ..at_root
            };
            let score = if risk {
                let mut x = Score::default();
                x.0[MODEL] = 1000.0 * chance(&f.st, me, &bot.weights, &r, bot.risk);
                x
            } else {
                evaluate(&f.st, me, &bot.weights, &r)
            };
            futures.push(Future {
                chance: f.chance,
                score,
                replies: f.replies,
            });
        }
        futures.sort_by(|a, b| b.chance.total_cmp(&a.chance));
        line.score = if futures.len() == 1 {
            futures[0].score
        } else {
            let mut x = Score::default();
            for f in futures.iter() {
                for (a, b) in x.0.iter_mut().zip(f.score.0) {
                    *a += f.chance * b;
                }
            }
            x
        };
        line.value = line.score.total() - bot.friction * trades(line.moves());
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

#[cfg(test)]
mod tests {
    use super::*;

    fn line(moves: &[&str], score: f64) -> Line {
        let mut l = Line {
            moves: [Move::pass(); MAX_DEPTH],
            len: moves.len(),
            score: Score::default(),
            value: score,
        };
        for (k, m) in moves.iter().enumerate() {
            l.moves[k] = Move::parse(m).unwrap();
        }
        l.score.0[MODEL] = score;
        l
    }

    /// Turns that differ only in the tile, the order of their steps, the steps passed or
    /// what the run made are one choice; a different dividend is another.
    #[test]
    fn a_turns_gist_is_what_it_does() {
        let a = line(
            &["lay 57 0 D17", "pass", "run 170", "pay", "ferry", "pass"],
            0.0,
        );
        let b = line(&["lay 14 2 E16", "run 120", "pay", "pass", "ferry"], 0.0);
        let c = line(
            &["lay 57 0 D17", "pass", "run 170", "hold", "ferry", "pass"],
            0.0,
        );
        assert_eq!(gist(a.moves()), gist(b.moves()));
        assert_ne!(gist(a.moves()), gist(c.moves()));
    }

    /// Each choice counts once, in the form that scores best, best first; and only the
    /// choices made often enough are followed, their chances summing to 1.
    #[test]
    fn forks_follow_the_likely_choices() {
        let lines = [
            line(&["lay 14 2 E16", "run 120", "pay"], 10.0),
            line(&["lay 57 0 D17", "run 170", "pay"], 12.0),
            line(&["lay 57 0 D17", "run 170", "hold"], 11.0),
            line(&["lay 57 0 D17", "run 170", "hold", "train depot"], -30.0),
        ];
        assert_eq!(choices(&lines), vec![1, 2, 3]);
        let q = odds(&[12.0, 11.0, -30.0], 7.0);
        assert!((q.iter().sum::<f64>() - 1.0).abs() < 1e-12);
        let f = forks(&lines, 7.0, 0.15, 4);
        assert_eq!(f.iter().map(|x| x.0).collect::<Vec<_>>(), vec![1, 2]);
        assert!((f[0].1 + f[1].1 - 1.0).abs() < 1e-12 && f[0].1 > f[1].1);
        // no room, or a sure choice, is no fork
        assert_eq!(forks(&lines, 7.0, 0.15, 1).len(), 1);
        assert_eq!(forks(&lines, 0.1, 0.15, 4).len(), 1);
    }

    /// In game 8 against a person, a bot bought two shares at the foot of the market and
    /// sold them back: the same position as passing, so the same score, and the noise chose.
    /// With friction each trade costs a point, and a tie goes to the turn with fewer.
    #[test]
    fn equal_turns_go_to_the_one_with_fewer_trades() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../traces/human.txt.gz");
        let g = &crate::starts::read_trace(&path).unwrap()[0];
        let Brain::Bot(bot) = Player::parse("base,noise=0,friction=1").unwrap().brain else {
            panic!("base is a bot")
        };
        let mut s = g.position(0).unwrap();
        let mut checked = 0;
        for mv in &g.moves {
            if s.round == Round::Stock && checked < 4 {
                let lines = search(&s, &bot, &mut Rng::new(1));
                for l in &lines {
                    assert_eq!(l.value, l.score.total() - trades(l.moves()));
                }
                for w in lines.windows(2) {
                    if w[0].score.total() == w[1].score.total() {
                        assert!(trades(w[0].moves()) <= trades(w[1].moves()));
                    }
                }
                checked += 1;
            }
            s.apply(Move::parse(mv).unwrap());
        }
        assert_eq!(checked, 4);
    }
}
