use sim::data::CORP_NAMES;
use sim::{BY_CORP, Ent, Kind, MAX_PLAYERS, Move, State};

use crate::rng::{Rng, mix};

#[derive(Clone, Debug)]
pub enum Brain {
    /// Picks uniformly among the legal moves.
    Random,
}

#[derive(Clone, Debug)]
pub struct Player {
    pub brain: Brain,
    /// Changes the player's random numbers and nothing else.
    pub salt: u64,
}

impl Player {
    /// `random` or `random,salt=1`.
    pub fn parse(spec: &str) -> Result<Player, String> {
        let mut parts = spec.split(',');
        let brain = match parts.next() {
            Some("random") => Brain::Random,
            _ => return Err(format!("unknown player {spec}")),
        };
        let mut p = Player { brain, salt: 0 };
        for kv in parts {
            let (k, v) = kv
                .split_once('=')
                .ok_or_else(|| format!("expected name=value in {spec}"))?;
            let bad = |_| format!("bad value in {kv}");
            match k {
                "salt" => p.salt = v.parse().map_err(bad)?,
                _ => return Err(format!("unknown setting {k} in {spec}")),
            }
        }
        Ok(p)
    }

    pub fn describe(&self) -> String {
        match self.brain {
            Brain::Random => format!("random salt={}", self.salt),
        }
    }
}

/// The player who makes the current decision. A company's president decides for it, and a
/// private's owner (or its owner's president) decides for the private.
pub fn decider(s: &State) -> usize {
    match s.turn_of().0 {
        Ent::Player(p) => p,
        Ent::Corp(c) => president(s, c),
        Ent::Company(co) => {
            let o = s.companies[co].owner as usize;
            if o < MAX_PLAYERS {
                o
            } else {
                president(s, o - BY_CORP as usize)
            }
        }
    }
}

fn president(s: &State, c: usize) -> usize {
    s.owner(c)
        .unwrap_or_else(|| panic!("{} acts without a president", CORP_NAMES[c]))
}

/// A decision's random numbers come only from the deal, the position and the player's salt.
/// Games of one deal that differ only in who sits where therefore stay in step until two
/// players would choose differently.
pub fn decision_rng(deal: u64, position: usize, salt: u64) -> Rng {
    Rng::new(mix(mix(deal, position as u64), salt))
}

pub fn choose(_s: &State, legal: &[Move], player: &Player, rng: &mut Rng) -> Move {
    match player.brain {
        Brain::Random => random_move(legal, rng),
    }
}

/// A legal move picked uniformly; a move with an amount gets an amount picked uniformly from
/// its range, except that a run is always for the most it can make.
fn random_move(legal: &[Move], rng: &mut Rng) -> Move {
    let m = legal[rng.below(legal.len())];
    if !m.ranged() {
        return m;
    }
    if m.kind() == Kind::Run {
        return m.amount(m.hi());
    }
    let steps = (m.hi() - m.lo()) / m.step();
    m.amount(m.lo() + rng.below(steps as usize + 1) as u32 * m.step())
}
