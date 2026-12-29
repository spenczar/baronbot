use sim::data::{CORP_NAMES, PHASE_TRAIN_LIMIT, TRAIN_PRICE};
use sim::{BY_CORP, Ent, Kind, MAX_PLAYERS, Move, Round, State};

use crate::auction;
use crate::eval::{Weights, cheapest_depot_train};
use crate::rng::{Rng, mix};
use crate::search::{self, Bot};

/// Enough to break near-ties, which is all it takes for games to differ. With none, a bot
/// plays the same game from the same start every time: fresh starts come in ten setups, so
/// 100 deals were ten games and the error bars three times too small.
pub const DEFAULT_NOISE: f64 = 0.002;

/// How surely another player makes their best choice, in the units of the bot's score in a
/// stock and an operating round (`search::Bot::temps`): fitted by `predict` to the 241
/// human games' turns that base with c52 found, half of them (44.5 and 7.3). People made the
/// search's best choice 29% of the time among 44 in a stock round and 69% among 4 in an
/// operating round.
pub const TEMP_STOCK: f64 = 45.0;
pub const TEMP_OPERATING: f64 = 7.0;

// A player is made once per seat, so a bot's settings sit in the enum unboxed.
#[allow(clippy::large_enum_variant)]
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
    /// weight, which is how a bot without that part is made. The file may set the search
    /// too, a line such as `ahead_rounds 1` for each of `SEARCH`, which the spec overrides.
    pub fn parse(spec: &str) -> Result<Player, String> {
        let mut parts = spec.split(',');
        let name = parts.next().unwrap_or_default();
        let mut brain = if name == "random" {
            Brain::Random
        } else {
            let path = if name.contains('/') {
                std::path::PathBuf::from(name)
            } else {
                crate::home().join(format!("weights/{name}.txt"))
            };
            let text =
                std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            let at = |e: String| format!("{}: {e}", path.display());
            let (search, weights): (Vec<&str>, Vec<&str>) = text.lines().partition(|line| {
                let key = line.split('#').next().unwrap().split_whitespace().next();
                key.is_some_and(|k| SEARCH.contains(&k))
            });
            let mut bot = Bot {
                name: name.to_string(),
                weights: Weights::parse(&weights.join("\n")).map_err(at)?,
                beam: 8,
                noise: DEFAULT_NOISE,
                ahead: 0,
                ahead_rounds: 0,
                lines: 4,
                reply_beam: 1,
                forks: 1,
                fork_min: 0.15,
                fork_beam: 8,
                temps: [TEMP_STOCK, TEMP_OPERATING],
                risk: 0.0,
                win: 0.0,
                friction: 0.0,
                keep_pass: false,
            };
            for line in search {
                let mut kv = line.split('#').next().unwrap().split_whitespace();
                let (k, v) = (kv.next().unwrap(), kv.next().unwrap_or_default());
                set_search(&mut bot, k, v).map_err(at)?;
            }
            Brain::Bot(bot)
        };
        let mut salt = 0;
        for kv in parts {
            let (k, v) = kv
                .split_once('=')
                .ok_or_else(|| format!("expected name=value in {spec}"))?;
            match (k, &mut brain) {
                ("salt", _) => salt = v.parse().map_err(|_| format!("bad value in {kv}"))?,
                (k, Brain::Bot(b)) if SEARCH.contains(&k) => set_search(b, k, v)?,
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
        let text = self.describe_search();
        match &self.brain {
            Brain::Bot(b) => {
                let mut text = text;
                if b.win > 0.0 {
                    text += &format!(" win={}", b.win);
                }
                if b.friction > 0.0 {
                    text += &format!(" friction={}", b.friction);
                }
                if b.keep_pass {
                    text += " keep_pass=1";
                }
                text
            }
            _ => text,
        }
    }

    fn describe_search(&self) -> String {
        match &self.brain {
            Brain::Random => format!("random salt={}", self.salt),
            // look-ahead shows only when on, and forks only when on, so reports without them
            // read as before
            Brain::Bot(b)
                if (b.ahead > 0 || b.ahead_rounds > 0) && (b.forks > 1 || b.risk > 0.0) =>
            {
                format!(
                    "{} beam={} ahead={} ahead_rounds={} lines={} reply_beam={} forks={} \
                     fork_min={} fork_beam={} temp_stock={} temp_operating={} risk={} noise={} \
                     salt={}",
                    b.name,
                    b.beam,
                    b.ahead,
                    b.ahead_rounds,
                    b.lines,
                    b.reply_beam,
                    b.forks,
                    b.fork_min,
                    b.fork_beam,
                    b.temps[0],
                    b.temps[1],
                    b.risk,
                    b.noise,
                    self.salt
                )
            }
            Brain::Bot(b) if b.ahead > 0 || b.ahead_rounds > 0 => format!(
                "{} beam={} ahead={} ahead_rounds={} lines={} reply_beam={} noise={} salt={}",
                b.name, b.beam, b.ahead, b.ahead_rounds, b.lines, b.reply_beam, b.noise, self.salt
            ),
            Brain::Bot(b) => format!(
                "{} beam={} noise={} salt={}",
                b.name, b.beam, b.noise, self.salt
            ),
        }
    }
}

/// The settings of a bot's search rather than its weights, set in a spec or a weights file.
pub const SEARCH: [&str; 15] = [
    "beam",
    "noise",
    "ahead",
    "ahead_rounds",
    "lines",
    "reply_beam",
    "forks",
    "fork_min",
    "fork_beam",
    "temp_stock",
    "temp_operating",
    "risk",
    "win",
    "friction",
    "keep_pass",
];

fn set_search(b: &mut Bot, k: &str, v: &str) -> Result<(), String> {
    let bad = || format!("bad value for {k}: {v}");
    let count = || v.parse::<usize>().map_err(|_| bad());
    let real = || v.parse::<f64>().map_err(|_| bad());
    match k {
        "beam" => b.beam = count()?,
        "noise" => b.noise = real()?,
        "ahead" => b.ahead = count()?,
        "ahead_rounds" => b.ahead_rounds = count()?,
        "lines" => b.lines = count()?,
        "reply_beam" => b.reply_beam = count()?,
        "forks" => b.forks = count()?,
        "fork_min" => b.fork_min = real()?,
        "fork_beam" => b.fork_beam = count()?,
        "temp_stock" => b.temps[0] = real()?,
        "temp_operating" => b.temps[1] = real()?,
        "risk" => b.risk = real()?,
        "win" => b.win = real()?,
        "friction" => b.friction = real()?,
        "keep_pass" => b.keep_pass = count()? != 0,
        _ => return Err(format!("unknown search setting {k}")),
    }
    Ok(())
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
    let strict = matches!(&player.brain, Brain::Bot(b) if b.weights.strict_trades());
    playable(s, legal, strict, &mut moves);
    match &player.brain {
        Brain::Random => random_move(&moves, rng),
        Brain::Bot(b) => {
            let bid = if s.round == Round::Auction {
                auction::choose(s, &moves, b, rng)
            } else {
                None
            };
            bid.unwrap_or_else(|| search::choose(s, &moves, b, rng))
        }
    }
}

/// The legal moves a player would actually make. The engine lets a company buy a train from
/// any other company at any price, because the seller's agreement (rules 4.7.3, "the agreed
/// upon price") happens outside it. No player here buys from a company another player runs:
/// without the seller to refuse, companies passed their trains around for 1 F, ran them for
/// every company each round, and never bought from the depot. From its own companies it
/// buys only when `worth_trading` says so. Privates are the same: a company may buy one from
/// a player only if both agree (rules 11.2), and the bots bought other players' privates at
/// half their face, where people sold all 935 of theirs in 187 games to their own companies,
/// at nearly twice the face. So a company buys only its president's privates. If that leaves
/// nothing, all the legal moves stay. `strict` counts the president's cash in a company's
/// need (`Weights::strict_trades`).
pub fn playable(s: &State, legal: &[Move], strict: bool, out: &mut Vec<Move>) {
    let start = out.len();
    out.extend(legal.iter().copied().filter(|&m| match m.kind() {
        Kind::TrainFrom => worth_trading(s, m.a() as usize, strict),
        Kind::Private => s.owner(s.operator()) == Some(s.companies[m.a() as usize].owner as usize),
        _ => true,
    }));
    if out.len() == start {
        out.extend_from_slice(legal);
    }
}

/// Whether the operating company would buy a train from company `seller`, which the same
/// player runs. Moving a train between one's own companies leaves the seller a turn without
/// it, and a company can buy trains only after it runs, so a company left bare misses its
/// next run. The bots took each other's trains back and forth until neither ever ran,
/// because each position assumed the bare company would buy from the depot next. Players
/// trade between their own companies in two cases: in desperation, when the buyer has no
/// train and its treasury cannot pay for one from the depot, and to open a slot, when the
/// seller is at its train limit and wants a newer train. With `strict`, desperation counts the
/// president's cash too, which the rules make them pay toward a train the treasury cannot.
fn worth_trading(s: &State, seller: usize, strict: bool) -> bool {
    let buyer = s.operator();
    if s.owner(seller) != s.owner(buyer) {
        return false;
    }
    let k = &s.corps[buyer];
    let cheapest = TRAIN_PRICE[cheapest_depot_train(s) as usize] as i32;
    let president = match s.owner(buyer) {
        Some(p) if strict => s.players[p].cash,
        _ => 0,
    };
    let desperate = k.ntrains == 0 && k.cash + president < cheapest;
    let full = s.corps[seller].ntrains >= PHASE_TRAIN_LIMIT[s.phase as usize];
    desperate || full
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
