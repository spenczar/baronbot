use sim::data::CORP_NAMES;
use sim::{BY_CORP, Ent, Kind, MAX_PLAYERS, Move, State};

use crate::eval::Weights;
use crate::rng::{Rng, mix};
use crate::search::{self, Bot};

/// Enough to break near-ties, which is all it takes for games to differ. With none, a bot
/// plays the same game from the same start every time: fresh starts come in ten setups, so
/// 100 deals were ten games and the error bars three times too small.
pub const DEFAULT_NOISE: f64 = 0.002;

#[derive(Clone, Debug)]
pub enum Brain {
    /// Picks uniformly among the legal moves.
    Random,
    Bot(Bot),
}

#[derive(Clone, Debug)]
pub struct Player {
    pub brain: Brain,
    /// Changes the player's random numbers and nothing else.
    pub salt: u64,
}

impl Player {
    /// `random`, or the name of a weights file in `bot/weights/` (or a path to one), then
    /// any settings: `base,beam=4,noise=0.05,salt=1,frontier=0`. A part's name sets its
    /// weight, which is how a bot without that part is made.
    pub fn parse(spec: &str) -> Result<Player, String> {
        let mut parts = spec.split(',');
        let name = parts.next().unwrap_or_default();
        let mut brain = if name == "random" {
            Brain::Random
        } else {
            let path = if name.contains('/') {
                std::path::PathBuf::from(name)
            } else {
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("weights/{name}.txt"))
            };
            let text =
                std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            Brain::Bot(Bot {
                name: name.to_string(),
                weights: Weights::parse(&text).map_err(|e| format!("{}: {e}", path.display()))?,
                beam: 8,
                noise: DEFAULT_NOISE,
            })
        };
        let mut salt = 0;
        for kv in parts {
            let (k, v) = kv
                .split_once('=')
                .ok_or_else(|| format!("expected name=value in {spec}"))?;
            let bad = || format!("bad value in {kv}");
            match (k, &mut brain) {
                ("salt", _) => salt = v.parse().map_err(|_| bad())?,
                ("beam", Brain::Bot(b)) => b.beam = v.parse().map_err(|_| bad())?,
                ("noise", Brain::Bot(b)) => b.noise = v.parse().map_err(|_| bad())?,
                (_, Brain::Bot(b)) => {
                    b.weights.set(k, v)?;
                    // the name shows which weights differ from the file
                    b.name = format!("{} {kv}", b.name);
                }
                _ => return Err(format!("unknown setting {k} in {spec}")),
            }
        }
        Ok(Player { brain, salt })
    }

    pub fn describe(&self) -> String {
        match &self.brain {
            Brain::Random => format!("random salt={}", self.salt),
            Brain::Bot(b) => format!(
                "{} beam={} noise={} salt={}",
                b.name, b.beam, b.noise, self.salt
            ),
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

pub fn choose(s: &State, legal: &[Move], player: &Player, rng: &mut Rng) -> Move {
    let mut moves = Vec::with_capacity(legal.len());
    playable(s, legal, &mut moves);
    match &player.brain {
        Brain::Random => random_move(&moves, rng),
        Brain::Bot(b) => search::choose(s, &moves, b, rng),
    }
}

/// The legal moves a player would actually make. The engine lets a company buy a train from
/// any other company at any price, because the seller's agreement (rules 4.7.3, "the agreed
/// upon price") happens outside it. No player here buys from a company another player runs:
/// without the seller to refuse, companies passed their trains around for 1 F, ran them for
/// every company each round, and never bought from the depot. If that leaves nothing, all
/// the legal moves stay.
pub fn playable(s: &State, legal: &[Move], out: &mut Vec<Move>) {
    let start = out.len();
    out.extend(legal.iter().copied().filter(|&m| {
        m.kind() != Kind::TrainFrom || s.owner(m.a() as usize) == s.owner(s.operator())
    }));
    if out.len() == start {
        out.extend_from_slice(legal);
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
