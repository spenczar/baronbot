//! Scoring a position for one player, in money, part by part (docs/02-fair-test.md).

use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

use sim::data::{
    COMPANY_MAJOR, COMPANY_VALUE, LONDON_BONUS_FERRY_SUPPLY_HEX, NONE, PHASE_TILES, TILES,
    TRAIN_PRICE, TRAIN_RUSTS_ON,
};
use sim::{
    Ent, HexState, MAX_PLAYERS, NCOMPANIES, NCORPS, NHEXES, NMINORS, NORD, NTRAINS, Round, Routes,
    SQG, State, same_track,
};

use crate::net;
use crate::plans::{self, Plans};
use crate::rng::mix;

/// The parts of the evaluation, in the order they are built.
pub const PARTS: [&str; 9] = [
    "worth",
    "income",
    "train_life",
    "price",
    "growth",
    "frontier",
    "plans",
    "gray",
    "rivals",
];
pub const WORTH: usize = 0;
pub const INCOME: usize = 1;
pub const TRAIN_LIFE: usize = 2;
pub const PRICE: usize = 3;
pub const GROWTH: usize = 4;
pub const FRONTIER: usize = 5;
pub const PLANS: usize = 6;
/// What a company in the gray area offers its holders: shares off the certificate limit and
/// past 60% (rules 3.3), so a player can buy as many of its cheap shares as there are, which
/// pays when they are worth more than their price (`gray`).
pub const GRAY: usize = 7;
/// last, since a player's own score is the parts before it
pub const RIVALS: usize = 8;
pub const NPARTS: usize = PARTS.len();
/// A score's slots: the parts, then a learned model's (`Weights::model`).
pub const SCORE_NAMES: [&str; NPARTS + 1] = [
    "worth",
    "income",
    "train_life",
    "price",
    "growth",
    "frontier",
    "plans",
    "gray",
    "rivals",
    "model",
];
pub const MODEL: usize = NPARTS;

/// Numbers the parts use, which a weights file may also set.
pub const SETTINGS: [&str; 13] = [
    "pay_rate",
    "train_rate",
    "cash_rate",
    "bid_rate",
    "rivals_mean",
    "plan_lays",
    "model_rounds",
    "model_plans",
    "own_trades",
    "price_rust",
    "priority",
    "plan_trains",
    "plan_upgrades",
];
pub const NSETTINGS: usize = SETTINGS.len();
/// the share of operating rounds in which a company pays out
pub const PAY_RATE: usize = 0;
/// trains bought per operating round, which sets how soon phases change
pub const TRAIN_RATE: usize = 1;
/// what cash spent in the auction would have earned in the first stock round's shares, per F
pub const CASH_RATE: usize = 2;
/// how much more than the evaluation the auction weighs a private's income
/// (`private_values`)
pub const BID_RATE: usize = 3;
/// how much of the rivals part is the mean of the rivals other than the best, so that hurting
/// one who is not leading counts too (`rivals`)
pub const RIVALS_MEAN: usize = 4;
/// the most lays a track plan holds (`plans`)
pub const PLAN_LAYS: usize = 5;
/// which rounds a model judges, for finding where it goes wrong: 1 the stock rounds, 2 the
/// operating rounds, 3 both; the hand-made parts judge the others
pub const MODEL_ROUNDS: usize = 6;
/// how much the track plans count beside a model where it judges: a model reads no map, so
/// a lay that takes a company toward a stop rounds away is worth nothing to it now. Each
/// player's plans part, in money, as a fraction of the players' worth now and weighted by
/// this, is added to their predicted share before the rivals are deducted; 0 for the model
/// alone
pub const MODEL_PLANS: usize = 7;
/// when a company may buy a train from another its president runs (`player::worth_trading`):
/// 0 when its treasury cannot pay for the cheapest train in the depot, 1 only when its
/// treasury and its president together cannot. Once only D trains are left, nearly every
/// company without a train counts as unable on its own, and the bots passed their trains
/// round their companies, each left a turn without one, where a president would pay
const OWN_TRADES: usize = 8;
/// Above 0, the price part's forecast (`future`) lets a company withhold in the operating
/// round its last train rusts, as it must to buy another, instead of paying every round
/// after its first train.
const PRICE_RUST: usize = 9;
/// What going first in the next stock round is worth over going last, in points of the
/// final worth's share, the places between in proportion (`priority`). The next order is
/// the order the players passed in (G1894's NEXT_SR_PLAYER_ORDER, first_to_pass), and
/// neither the models nor the other parts read it, so a bot that traded for nothing lost
/// its place without seeing it. In the generation 54 games, first place in a stock round
/// gained about 0.2 points more by the end than last.
const PRIORITY: usize = 10;
/// Above 0, track plans count their gain train by train, as `schedule` foresees the
/// company's trains: those it has until they rust, then each it must buy. A plan routed with
/// only the trains a company has now was worth nothing when those were too short to use
/// it: in game 8 CFOR, with one 3 train, valued its way to Paris and its lay at E2 at 0.
pub const PLAN_TRAINS: usize = 11;
/// Above 0, a city a company already reaches is a target for its plans too, upgraded to the
/// tile that makes it worth most. Plans aimed only at stops a company could not yet reach,
/// so upgrading Paris, once reached, was never one; people's upgrades are half their lays.
pub const PLAN_UPGRADES: usize = 12;
const DEFAULT_SETTINGS: [f64; NSETTINGS] = [
    0.8, 2.5, 2.0, 1.0, 0.0, 4.0, 3.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
];
/// The most models a bot averages (`Weights::also`).
pub const MAX_ALSO: usize = 2;

/// A guess at what a company that has not yet run will earn per operating round, by phase.
/// From the retired Ruby bot's NEW_COMPANY_REVENUE.
const NEW_COMPANY_REVENUE: [f64; 7] = [60.0, 120.0, 150.0, 220.0, 250.0, 250.0, 230.0];
/// A share of a company not yet parred (the major's and Belge's from the setup, Nord's from
/// its minor) is worth the par its president will choose, at most 100 (rules 5.3).
const PAR_GUESS: f64 = 100.0;

/// The 6 train starts phase Red, which closes the privates; the D starts Purple, which
/// closes SQG and ends the game a set later.
const SIX: usize = 4;
const D: usize = 6;
/// the 3 train starts phase Green
const GREEN: usize = 1;
const BROWN: u8 = 3;

/// One weight per part, and the settings. A weight of 0 turns its part off.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Weights {
    pub parts: [f64; NPARTS],
    pub settings: [f64; NSETTINGS],
    /// A learned model that scores positions in place of the parts, numbered by
    /// `net::load`; 0 for none. The parts and settings still value the privates in the
    /// auction and set the horizon.
    pub model: u8,
    /// More models whose predicted shares are averaged with `model`'s (`model c52+c53+c54`):
    /// models trained apart err apart. 0 for none.
    pub also: [u8; MAX_ALSO],
}

impl Weights {
    /// Whether a company counts its president's cash before it buys from a sister company.
    pub fn strict_trades(&self) -> bool {
        self.settings[OWN_TRADES] != 0.0
    }

    /// A weights file: one `name value` per line; `#` starts a comment. Parts left out are
    /// 0; settings left out keep their defaults.
    pub fn parse(text: &str) -> Result<Weights, String> {
        let mut w = Weights {
            parts: [0.0; NPARTS],
            settings: DEFAULT_SETTINGS,
            model: 0,
            also: [0; MAX_ALSO],
        };
        for line in text.lines() {
            let line = line.split('#').next().unwrap().trim();
            if line.is_empty() {
                continue;
            }
            let (k, v) = line
                .split_once(char::is_whitespace)
                .ok_or_else(|| format!("expected `name value`: {line}"))?;
            w.set(k, v.trim())?;
        }
        Ok(w)
    }

    /// `model NAME` loads `bot/models/NAME.txt`, or the file at a path; `model A+B+C`
    /// averages several.
    pub fn set(&mut self, name: &str, value: &str) -> Result<(), String> {
        if name == "model" {
            let names: Vec<&str> = value.split('+').collect();
            if names.len() > 1 + MAX_ALSO {
                return Err(format!("at most {} models: {value}", 1 + MAX_ALSO));
            }
            let mut ids = [0u8; 1 + MAX_ALSO];
            for (id, name) in ids.iter_mut().zip(&names) {
                let path = if name.contains('/') {
                    std::path::PathBuf::from(name)
                } else {
                    crate::home().join(format!("models/{name}.txt"))
                };
                *id = net::load(&path)?;
            }
            self.model = ids[0];
            self.also.copy_from_slice(&ids[1..]);
            return Ok(());
        }
        let v: f64 = value
            .parse()
            .map_err(|_| format!("bad value for {name}: {value}"))?;
        if let Some(i) = PARTS.iter().position(|p| *p == name) {
            self.parts[i] = v;
        } else if let Some(i) = SETTINGS.iter().position(|p| *p == name) {
            self.settings[i] = v;
        } else {
            return Err(format!("unknown weight {name}"));
        }
        Ok(())
    }
}

/// A position's score for one player, part by part, each already weighted. The rivals part
/// is the deduction for the best rival.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Score(pub [f64; NPARTS + 1]);

impl Score {
    pub fn total(&self) -> f64 {
        self.0.iter().sum()
    }
}

// ---- timing ------------------------------------------------------------------

/// Operating rounds still to come, counting the current one.
pub fn ors_left(s: &State, train_rate: f64) -> f64 {
    if s.over() {
        return 0.0;
    }
    let in_or = s.round == Round::Operating;
    let here = if in_or {
        (s.ors as f64 - s.round_num as f64 + 1.0).max(0.0)
    } else {
        0.0
    };
    if s.final_turn != 0 {
        // the game ends with the set of operating rounds in turn final_turn
        let sets = s.final_turn as f64 - s.turn as f64 + if in_or { 0.0 } else { 1.0 };
        let per = sim::data::PHASE_ORS[s.phase as usize] as f64;
        return here + sets.max(0.0) * per;
    }
    // the D comes once the trains before it are sold, and one more set follows it
    here + trains_before(s, D) / train_rate + 3.0
}

/// The operating rounds left as the search's root position sees them. One turn's train
/// purchases do not set the game's pace; everyone's do. If a position counted the trains
/// still in the depot for itself, each train bought would shorten the game for all of the
/// buyer's income, every bot would wait for the others to buy, and games stayed in Yellow
/// until a stock price reached 450. A position whose end is fixed, by Purple, counts that.
pub fn horizon(root: &State, w: &Weights) -> f64 {
    ors_left(root, w.settings[TRAIN_RATE])
}

/// What a search's evaluations take from its root position, so that one turn's moves cannot
/// change how every position is judged: the operating rounds left (`horizon`), a model's
/// part weights, which its gate sets from the root's game, and every company's track plans.
/// A gate read at each position was fooled as the depot's horizon was: a bot behind made the
/// game look young, so that the model doubted everyone's lead, by running its trains for
/// nothing. Plans found again at each position would let a cut plan give way to the next, so
/// that no block showed (docs/05-track-plans.md, "Judged from the root").
#[derive(Clone, Copy, Debug)]
pub struct Root {
    pub horizon: f64,
    /// The operating rounds left as a model sees them: at the default `train_rate`, as in
    /// its training data (`features::own_horizon`), whatever the hand-made parts assume. A
    /// bot that tunes its pace must not change what the model reads.
    pub model_horizon: f64,
    pub weights: [f32; NPARTS],
    /// the same for each model in `Weights::also`
    pub also_weights: [[f32; NPARTS]; MAX_ALSO],
    /// found only when the plans part is on
    pub plans: [Plans; NCORPS],
    /// a model judges this search (`model_rounds`)
    pub model: bool,
}

impl Root {
    /// A root with only a horizon, for judging positions outside a search.
    pub fn bare(horizon: f64) -> Root {
        Root {
            horizon,
            model_horizon: horizon,
            weights: [0.0; NPARTS],
            also_weights: [[0.0; NPARTS]; MAX_ALSO],
            plans: [Plans::EMPTY; NCORPS],
            model: false,
        }
    }
}

pub fn root(s: &State, w: &Weights) -> Root {
    let horizon = horizon(s, w);
    let model_horizon = crate::features::own_horizon(s);
    let weights = if w.model != 0 {
        net::get(w.model).root_weights(s, model_horizon)
    } else {
        [0.0; NPARTS]
    };
    let also_weights = w.also.map(|id| {
        if id != 0 {
            net::get(id).root_weights(s, model_horizon)
        } else {
            [0.0; NPARTS]
        }
    });
    let later = w.settings[PLAN_TRAINS] != 0.0 || w.settings[PLAN_UPGRADES] != 0.0;
    let plans = if w.parts[PLANS] != 0.0 && later {
        let rate = w.settings[TRAIN_RATE];
        let scheds = std::array::from_fn(|c| {
            if w.settings[PLAN_TRAINS] != 0.0 {
                schedule(s, c, horizon, rate)
            } else {
                Vec::new()
            }
        });
        let upgrades = w.settings[PLAN_UPGRADES] != 0.0;
        plans::find_all_with(
            s,
            w.settings[PLAN_LAYS] as usize,
            horizon,
            &scheds,
            upgrades,
        )
    } else if w.parts[PLANS] != 0.0 {
        plans::find_all(s, w.settings[PLAN_LAYS] as usize, horizon)
    } else {
        [Plans::EMPTY; NCORPS]
    };
    let mask = w.settings[MODEL_ROUNDS] as u32;
    let model = w.model != 0
        && match s.round {
            Round::Stock => mask & 1 != 0,
            Round::Operating => mask & 2 != 0,
            Round::Auction => true,
        };
    Root {
        horizon,
        model_horizon,
        weights,
        also_weights,
        plans,
        model,
    }
}

/// Each player's share of the final worth as the bot's models predict it: `Weights::model`'s,
/// averaged with those in `also`.
pub fn model_shares(s: &State, w: &Weights, root: &Root) -> [f64; MAX_PLAYERS] {
    let mut out = net::get(w.model).shares(s, root);
    let mut k = 1.0;
    for (i, &id) in w.also.iter().enumerate() {
        if id == 0 {
            continue;
        }
        let r = Root {
            weights: root.also_weights[i],
            ..*root
        };
        for (a, b) in out.iter_mut().zip(net::get(id).shares(s, &r)) {
            *a += b;
        }
        k += 1.0;
    }
    for a in &mut out {
        *a /= k;
    }
    let bonus = priority(s, w);
    for (a, b) in out.iter_mut().zip(bonus) {
        *a += b;
    }
    out
}

/// Each player's place in the next stock round's order, 0 first. In a stock round, those
/// who have passed come first, in the order they passed (Round::Stock#finish_round, with
/// first_to_pass), then the rest as their turns come, as if each passed at their next;
/// after it, the order it set.
pub fn next_places(s: &State) -> [usize; MAX_PLAYERS] {
    let n = s.n();
    let mut places = [0; MAX_PLAYERS];
    if s.round != Round::Stock {
        for (i, &p) in s.order[..n].iter().enumerate() {
            places[p as usize] = i;
        }
        return places;
    }
    let mut placed = [false; MAX_PLAYERS];
    let mut k = 0;
    for &p in &s.pass_order[..s.npass_order as usize] {
        places[p as usize] = k;
        placed[p as usize] = true;
        k += 1;
    }
    // A player who has bought or sold this turn is not passed when the turn ends
    // (BuySellParShares#pass!), so they come round again after the others.
    let m = s.nentities as usize;
    let first = s.entity_index as usize + s.acted as usize;
    for i in 0..m {
        let p = s.entities[(first + i) % m] as usize;
        if p < n && !placed[p] {
            places[p] = k;
            placed[p] = true;
            k += 1;
        }
    }
    places
}

/// What each player's place in the next stock round adds to their predicted share
/// (`PRIORITY`), less the players' mean, so the shares still add up. Nothing in the auction,
/// whose order is not the stock round's, or once the game is over.
fn priority(s: &State, w: &Weights) -> [f64; MAX_PLAYERS] {
    let mut out = [0.0; MAX_PLAYERS];
    let k = w.settings[PRIORITY];
    if k == 0.0 || s.round == Round::Auction || s.over() {
        return out;
    }
    let n = s.n();
    let places = next_places(s);
    for (p, x) in out.iter_mut().enumerate().take(n) {
        // first gets the whole, last nothing, then the mean, half, comes off
        *x = k / 100.0 * ((n - 1 - places[p]) as f64 / (n - 1) as f64 - 0.5);
    }
    out
}

/// The rest of the game as a position pictures it: how many operating rounds are left, and
/// each company's price at the end.
struct Future {
    ors: f64,
    prices: [f64; NCORPS],
}

/// Plays the market forward on a copy of the position, for the operating rounds the root
/// expects (`horizon`), or fewer if a price reaches 450 first. In each operating round a
/// floated company that has a train pays and its price moves right. One without a train
/// withholds and moves left (Dividend#process_dividend), and runs from the next round on,
/// with the train it must buy (rules 7.3.7.3): a company runs before it buys trains
/// (G1894's operating_round), so nothing floated in the first stock round runs in the first
/// operating round, whatever its treasury. At the end of each stock round, sold-out
/// companies rise (rules 3.3). Unlike the train clock this is the position's own: one sale
/// into the pool stops a company rising.
fn future(s: &State, w: &Weights, horizon: f64) -> Future {
    let mut prices = [0.0; NCORPS];
    let price_of = |t: &State, prices: &mut [f64; NCORPS]| {
        for (c, p) in prices.iter_mut().enumerate() {
            if t.corps[c].has_price {
                *p = t.price(c) as f64;
            }
        }
    };
    price_of(s, &mut prices);
    if s.over() {
        return Future { ors: 0.0, prices };
    }
    let total = if s.final_turn != 0 {
        ors_left(s, w.settings[TRAIN_RATE])
    } else {
        horizon
    };
    let mut trained: [bool; NCORPS] = std::array::from_fn(|c| s.corps[c].ntrains > 0);
    // when each company's last train rusts, in operating rounds from now
    let rate = w.settings[TRAIN_RATE];
    let rusty = w.settings[PRICE_RUST] != 0.0;
    let mut life: [f64; NCORPS] = std::array::from_fn(|c| {
        let k = &s.corps[c];
        k.trains[..k.ntrains as usize]
            .iter()
            .map(|&t| rusts_at(s, t as usize, rate))
            .fold(0.0, f64::max)
    });
    let mut t = *s;
    let mut current = s.round == Round::Operating;
    let mut set_left = if current {
        (s.ors as i32 - s.round_num as i32 + 1).max(0)
    } else {
        0
    };
    let mut played = 0;
    let mut ended = false;
    'game: while (played as f64) < total.round() {
        if set_left == 0 {
            t.sold_out_prices();
            if t.max_reached {
                ended = true;
                break;
            }
            set_left = sim::data::PHASE_ORS[t.phase as usize] as i32;
        }
        for c in 0..NCORPS {
            let k = &t.corps[c];
            if !k.floated || (current && done_this_round(s, c)) {
                continue;
            }
            if trained[c] && !(rusty && played as f64 >= life[c]) {
                t.move_right(c);
            } else {
                t.move_left(c);
                trained[c] = true;
                if rusty {
                    // it buys the train on sale then, which runs from the round after
                    let kind = on_sale_at(s, played as f64, rate);
                    life[c] = rusts_at(s, kind, rate).max(played as f64 + 1.0);
                }
            }
            if t.max_reached {
                played += 1;
                ended = true;
                break 'game;
            }
        }
        current = false;
        played += 1;
        set_left -= 1;
    }
    price_of(&t, &mut prices);
    Future {
        ors: if ended { played as f64 } else { total },
        prices,
    }
}

/// Trains still in the depot ahead of the first of this kind.
fn trains_before(s: &State, kind: usize) -> f64 {
    s.depot[..kind.min(NTRAINS)].iter().map(|&n| n as f64).sum()
}

/// Whether a company's revenue for the current operating round is already decided.
fn done_this_round(s: &State, c: usize) -> bool {
    if s.round != Round::Operating {
        return false;
    }
    let n = s.nentities as usize;
    match s.entities[..n].iter().position(|&x| x as usize == c) {
        Some(i) if i < s.entity_index as usize => true,
        Some(i) if i == s.entity_index as usize => s.corps[c].ran != 0,
        _ => false,
    }
}

// ---- revenue -------------------------------------------------------------------

/// The keys here come out of `mix` already well spread, so they can be their own hashes.
/// The standard hasher guards against keys chosen to collide, which nothing here needs, and
/// it cost more than the lookups it served.
#[derive(Default)]
struct KeyHasher(u64);

impl Hasher for KeyHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, _: &[u8]) {
        unreachable!("only u64 keys are hashed")
    }
    fn write_u64(&mut self, x: u64) {
        self.0 = x;
    }
}

thread_local! {
    /// Best runs already found, by map, company and trains. Most positions a search scores
    /// differ from their parent by a move that leaves the map alone.
    static REVENUE: RefCell<HashMap<u64, u32, BuildHasherDefault<KeyHasher>>> =
        RefCell::new(HashMap::default());
}

thread_local! {
    /// The last map fingerprinted, and its key. Most positions a search scores have the
    /// same map as the one before, and comparing maps is quicker than fingerprinting one.
    static LAST_MAP: RefCell<Option<(u8, [HexState; NHEXES], u64)>> = const { RefCell::new(None) };
}

/// A fingerprint of everything on the map a route depends on.
pub(crate) fn map_key(s: &State) -> u64 {
    LAST_MAP.with(|last| {
        let mut last = last.borrow_mut();
        if let Some((phase, hexes, key)) = &*last
            && *phase == s.phase
            && same_track(hexes, &s.hexes)
        {
            return *key;
        }
        let key = fingerprint(s);
        *last = Some((s.phase, s.hexes, key));
        key
    })
}

/// `map_key` worked out. It goes a hex at a time rather than a byte at a time, and the hexes
/// are mixed apart from each other, which lets the processor work on several at once.
fn fingerprint(s: &State) -> u64 {
    let mut h = mix(s.phase as u64, 0x4d41_5000);
    for (i, x) in s.hexes.iter().enumerate() {
        let [a, b] = x.tokens;
        let tokens = u64::from(u32::from_le_bytes(a)) | u64::from(u32::from_le_bytes(b)) << 32;
        let rest = x.tile as u64
            | (x.rot as u64) << 8
            | (x.nslots[0] as u64) << 16
            | (x.nslots[1] as u64) << 24
            | (i as u64) << 32;
        h = h.wrapping_add(mix(tokens, rest));
    }
    h
}

/// A fingerprint of the part of the map a company's runs depend on: the hexes its track
/// reaches from its tokens, and whether it has the London bonus. Its routes cannot leave
/// those hexes, so a tile laid where it cannot reach leaves its runs as they were.
pub fn company_map_key(s: &State, c: usize) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut eat = |b: u8| {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    };
    eat(s.phase);
    eat(c as u8);
    eat(s.corps[c].ferry as u8);
    eat(s.tokened_by(LONDON_BONUS_FERRY_SUPPLY_HEX as usize, 0, c) as u8);
    let reachable = s.graph(c).reachable;
    for (i, x) in s.hexes.iter().enumerate() {
        if reachable & (1 << i) == 0 {
            continue;
        }
        eat(i as u8);
        eat(x.tile);
        eat(x.rot);
        for city in &x.tokens {
            for &t in city {
                eat(t);
            }
        }
        eat(x.nslots[0]);
        eat(x.nslots[1]);
    }
    h
}

/// One position's map, for the questions about runs that an evaluation asks of it.
struct Map<'a> {
    s: &'a State,
    key: u64,
    /// `company_map_key` by company, worked out when first needed; 0 until then
    company_keys: [u64; NCORPS],
    /// built at the first question the caches cannot answer
    routes: Option<Routes<'a>>,
}

impl<'a> Map<'a> {
    fn new(s: &'a State) -> Map<'a> {
        Map {
            s,
            key: map_key(s),
            company_keys: [0; NCORPS],
            routes: None,
        }
    }

    /// The company's best run on this map with trains of these kinds. Runs are kept by the
    /// whole map, which is quick to fingerprint, and by the part the company reaches.
    fn revenue(&mut self, c: usize, kinds: &[u8]) -> f64 {
        let s = self.s;
        let mut sorted = [NONE; 4];
        sorted[..kinds.len()].copy_from_slice(kinds);
        sorted.sort();
        let with_trains = |mut key: u64| {
            for k in sorted {
                key = mix(key, k as u64);
            }
            key
        };
        let whole = with_trains(mix(self.key, c as u64 | (s.corps[c].ferry as u64) << 8));
        if let Some(r) = REVENUE.with(|r| r.borrow().get(&whole).copied()) {
            return r as f64;
        }
        if self.company_keys[c] == 0 {
            self.company_keys[c] = company_map_key(s, c);
        }
        // a different stream of keys from the whole map's
        let part = with_trains(mix(self.company_keys[c], 0x5041_5254));
        let routes = &mut self.routes;
        REVENUE.with(|r| {
            let mut r = r.borrow_mut();
            if r.len() > 400_000 {
                r.clear();
            }
            let rev = *r.entry(part).or_insert_with(|| {
                routes
                    .get_or_insert_with(|| Routes::new(s))
                    .revenue(c, kinds)
            });
            r.insert(whole, rev);
            rev as f64
        })
    }
}

/// Each company's best run now with its own trains, 0 for one without trains or a home
/// token, from the same cache as the evaluation's.
pub fn company_runs(s: &State) -> [f64; NCORPS] {
    let mut map = Map::new(s);
    let mut out = [0.0; NCORPS];
    for (c, x) in out.iter_mut().enumerate() {
        let k = &s.corps[c];
        if k.ntrains > 0 && k.tok_hex[0] != NONE {
            *x = map.revenue(c, &k.trains[..k.ntrains as usize]);
        }
    }
    out
}

/// The position once the tokens a brown split unseated are back, each in the city where its
/// company runs best, or the first of equals. They wait off the map until the layer's turn
/// is over (`State::nsaved`), so when the search ends a line there, on another player's
/// decision, the position it scores has them missing: a company whose only token was in the
/// split city would look as if it ran nothing. None when no token is waiting.
pub fn settled(s: &State) -> Option<State> {
    let mut t = *s;
    let mut legal = Vec::new();
    while t.nsaved > 0 && t.turn_of().1 == "replace_token" {
        let Ent::Corp(c) = t.turn_of().0 else { break };
        legal.clear();
        t.legal(&mut legal);
        let mut best = None;
        for &m in &legal {
            let mut u = t;
            u.apply(m);
            let k = &u.corps[c];
            let cheapest = [cheapest_depot_train(&u)];
            let trains = if k.ntrains > 0 {
                &k.trains[..k.ntrains as usize]
            } else {
                &cheapest[..]
            };
            let run = Map::new(&u).revenue(c, trains);
            if best.is_none_or(|(r, _)| run > r) {
                best = Some((run, u));
            }
        }
        let Some((_, u)) = best else { break };
        t = u;
    }
    (t.nsaved < s.nsaved).then_some(t)
}

/// The cheapest train a company could buy from the depot now.
pub fn cheapest_depot_train(s: &State) -> u8 {
    (0..NTRAINS).find(|&k| s.depot[k] > 0).unwrap_or(D) as u8
}

/// What the future holds, worked out once per position.
struct Outlook {
    /// expected payouts per 10% share for the rest of the game
    per_share: [f64; NCORPS],
    /// the change in that once trains rust and must be replaced
    rust: [f64; NCORPS],
    /// what a company's president will probably have to pay toward its next train
    debt: [f64; NCORPS],
    /// for a company that must buy a train before it runs again, what its president pays
    /// toward the cheapest one (rules 7.3.7.3)
    shortfall: [f64; NCORPS],
    /// a private's income until it closes, less the face value that `worth` counts, which
    /// disappears when it closes
    private: [f64; NCOMPANIES],
    /// per 10% share, what the company's track would add with a longer train (`growth`)
    growth: [f64; NCORPS],
    /// per 10% share, what its loose track points at (`frontier`)
    frontier: [f64; NCORPS],
    /// per 10% share, what its best track plan is worth (`plans`)
    plans: [f64; NCORPS],
}

/// `ors` is how many operating rounds are left (`future`); `plans` the root's.
fn outlook(s: &State, w: &Weights, ors: f64, plans: &[Plans; NCORPS]) -> Outlook {
    let rate = w.settings[TRAIN_RATE];
    let pay = w.settings[PAY_RATE];
    let mut map = Map::new(s);
    let mut per_share = [0.0; NCORPS];
    let mut rust = [0.0; NCORPS];
    let mut debt = [0.0; NCORPS];
    let mut shortfall = [0.0; NCORPS];
    let mut growth = [0.0; NCORPS];
    let mut frontier = [0.0; NCORPS];
    let mut plan = [0.0; NCORPS];
    for c in 0..NCORPS {
        let k = &s.corps[c];
        if !k.ipoed {
            continue;
        }
        let left = (ors - if done_this_round(s, c) { 1.0 } else { 0.0 }).max(0.0);
        let trains = &k.trains[..k.ntrains as usize];
        let earning = k.floated && k.tok_hex[0] != NONE;
        let (rev, rounds) = if !trains.is_empty() {
            (map.revenue(c, trains), left)
        } else if earning {
            // It must buy a train before it earns, and its president pays what the treasury
            // lacks. Counting the train as free let a president sell one company's train to
            // another of theirs for 1 F and count it for both, so the bots passed trains around
            // instead of buying them. Train life counts this debt itself, with later ones.
            let cheapest = cheapest_depot_train(s);
            if w.parts[TRAIN_LIFE] == 0.0 {
                shortfall[c] = (TRAIN_PRICE[cheapest as usize] as f64 - k.cash as f64).max(0.0);
            }
            (map.revenue(c, &[cheapest]), left - 1.0)
        } else {
            (NEW_COMPANY_REVENUE[s.phase as usize], left - 1.0)
        };
        let plain = rev * rounds.max(0.0);
        // A company earns nothing until it floats, at 60% sold, and floating takes a share
        // per stock turn. Counting its income in full from the par made every par look free
        // (the shares hold their price in `worth`), so the bot parred one company after
        // another and floated none.
        let floating = if k.floated {
            1.0
        } else {
            ((100 - s.ipo_percent(c)) as f64 / 60.0).min(1.0)
        };
        per_share[c] = plain * pay / 10.0 * floating;
        if earning && w.parts[GROWTH] != 0.0 {
            let more = longer_train(s, &mut map, c, trains, rev, left, rate);
            growth[c] = more * pay / 10.0 * floating;
        }
        if earning && w.parts[FRONTIER] != 0.0 {
            frontier[c] = loose_ends(s, c, left) * pay / 10.0 * floating;
        }
        if earning && w.parts[PLANS] != 0.0 {
            let building_over = s.round == Round::Operating
                && s.operator() == c
                && !done_this_round(s, c)
                && s.turn_of().1 != "track";
            let sched = if w.settings[PLAN_TRAINS] != 0.0 {
                schedule(s, c, left, rate)
            } else {
                Vec::new()
            };
            plan[c] =
                plans::value(s, map.key, c, &plans[c], left, pay, building_over, &sched) / 10.0;
        }
        if earning && w.parts[TRAIN_LIFE] != 0.0 {
            let (lasting, owed) = train_life(s, &mut map, c, left, rate, pay);
            rust[c] = (lasting - plain) * pay / 10.0;
            debt[c] = owed;
        }
    }
    // privates have paid already in this operating round
    let future = ors
        - if s.round == Round::Operating {
            1.0
        } else {
            0.0
        };
    let mut private = [0.0; NCOMPANIES];
    for (co, out) in private.iter_mut().enumerate() {
        let now = s.company_revenue(co) as f64;
        let income = if COMPANY_MAJOR[co] != NONE {
            // closes when its company first operates
            now
        } else if co == SQG as usize {
            // Pays 70 once Saint-Quentin is green and 100 once brown, until Purple (rules
            // 11.2.2.5), and only what it pays now counts. Counting 70 from the first green
            // tiles made it worth about 460 before anyone had built there, so the bots bid
            // it to 445 and its buyer lost, where people pay 90: someone has to upgrade
            // Saint-Quentin, and nobody else wants to.
            now * (trains_before(s, D) / rate).min(future).max(0.0)
        } else {
            now * (trains_before(s, SIX) / rate).min(future).max(0.0)
        };
        let face = COMPANY_VALUE[co] as f64;
        *out = income - face;
        // In green, blue and brown a company may buy a private from a player for up to
        // twice its face (rules 11.2). People sell nearly every private but SQG that way:
        // it pays until then, and the sale turns a treasury into cash, a face's worth more
        // than `worth` counts. A major's shareholding closes instead and may not be sold.
        if COMPANY_MAJOR[co] == NONE && s.phase <= BROWN {
            let until = if s.phase == 0 {
                (trains_before(s, GREEN) / rate).min(future).max(0.0)
            } else {
                0.0
            };
            let pays = if co == SQG as usize { 0.0 } else { now };
            *out = out.max(pays * until + face);
        }
    }
    Outlook {
        per_share,
        rust,
        debt,
        shortfall,
        private,
        growth,
        frontier,
        plans: plan,
    }
}

/// What a company's run would gain with its shortest train swapped for the next longer kind,
/// for the operating rounds after that kind goes on sale and the company runs it
/// (docs/02-fair-test.md, "Growth"). Income counts only the run with the trains the company
/// has, so track and tokens that only a longer train can use were worth nothing. `rev` is the
/// run `outlook` counts.
fn longer_train(
    s: &State,
    map: &mut Map,
    c: usize,
    trains: &[u8],
    rev: f64,
    left: f64,
    rate: f64,
) -> f64 {
    let mut kinds = [NONE; 4];
    let n = trains.len().max(1);
    if trains.is_empty() {
        kinds[0] = cheapest_depot_train(s);
    } else {
        kinds[..n].copy_from_slice(trains);
    }
    let longest = kinds[..n].iter().copied().max().unwrap_or(0) as usize;
    let Some(next) = (longest + 1..NTRAINS).find(|&k| s.depot[k] > 0) else {
        return 0.0;
    };
    let shortest = (0..n).min_by_key(|&i| kinds[i]).unwrap_or(0);
    kinds[shortest] = next as u8;
    // a train bought in one operating round first runs in the next
    let rounds = left - trains_before(s, next) / rate - 1.0;
    (map.revenue(c, &kinds[..n]) - rev).max(0.0) * rounds.max(0.0)
}

/// How many hexes next to a company's loose ends count toward its frontier.
const FRONTIER_HEXES: usize = 2;

/// The best stops a company's loose track points at but does not reach yet: each what it
/// would add to a run for the operating rounds left, less the terrain cost of the lay there
/// (docs/02-fair-test.md, "Frontier"). A turn's search ends after one operating round's
/// lays, so without this a lay toward a city two lays away scored nothing. A stop counts only
/// if a tile left in the supply could join it to the loose end now.
fn loose_ends(s: &State, c: usize, left: f64) -> f64 {
    let level = PHASE_TILES[s.phase as usize] as usize - 1;
    let mut best = [0.0; FRONTIER_HEXES];
    for (h, reach) in s.frontier(c) {
        let t = &TILES[s.hexes[h].tile as usize];
        let stop = t
            .cities
            .iter()
            .map(|x| x.revenue[level])
            .chain(t.towns.iter().map(|x| x[level]))
            .chain(t.offboards.iter().map(|x| x[level]))
            .max()
            .unwrap_or(0) as f64;
        let v = stop * (left - 1.0).max(0.0) - t.cost as f64;
        if v > best[FRONTIER_HEXES - 1] && s.could_lay(c, h, reach) {
            best[FRONTIER_HEXES - 1] = v;
            best.sort_by(|a, b| b.total_cmp(a));
        }
    }
    best.iter().sum()
}

/// The outlook, company by company, for reading by eye (`why --outlook`).
pub fn outlook_lines(s: &State, w: &Weights, root: &Root) -> Vec<String> {
    let f = future(s, w, root.horizon);
    let o = outlook(s, w, f.ors, &root.plans);
    let mut out = vec![format!("operating rounds left {:.1}", f.ors)];
    for c in 0..NCORPS {
        let k = &s.corps[c];
        if !k.ipoed {
            continue;
        }
        let trains: Vec<&str> = k.trains[..k.ntrains as usize]
            .iter()
            .map(|&t| sim::data::TRAIN_NAMES[t as usize])
            .collect();
        out.push(format!(
            "{:>6} cash {:>5} trains {:<12} per share {:>7.1} rust {:>7.1} debt {:>6.1} growth {:>6.1} frontier {:>6.1} plans {:>6.1} price {:>4} to {:>4}",
            sim::data::CORP_NAMES[c],
            k.cash,
            trains.join(","),
            o.per_share[c],
            o.rust[c],
            o.debt[c],
            o.growth[c],
            o.frontier[c],
            o.plans[c],
            if k.has_price { s.price(c) } else { 0 },
            f.prices[c]
        ));
    }
    out
}

/// A company's revenue for the `left` operating rounds to come as its trains rust one by
/// one, and what its president will probably owe toward the trains that replace them.
/// Whenever a company is left without a train it buys the one on sale then, and runs it
/// from the round after until it too rusts. Whatever its treasury cannot cover by then,
/// counting the share of revenue it keeps (`1 - pay`), its president pays
/// (docs/02-fair-test.md, "Train life").
fn train_life(s: &State, map: &mut Map, c: usize, left: f64, rate: f64, pay: f64) -> (f64, f64) {
    let k = &s.corps[c];
    let mut trains: Vec<(f64, u8)> = k.trains[..k.ntrains as usize]
        .iter()
        .map(|&t| (rusts_at(s, t as usize, rate).min(left), t))
        .collect();
    trains.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let mut total = 0.0;
    let mut from = 0.0;
    for i in 0..trains.len() {
        let life = trains[i].0;
        if life > from {
            let kinds: Vec<u8> = trains[i..].iter().map(|x| x.1).collect();
            total += map.revenue(c, &kinds) * (life - from);
            from = life;
        }
    }
    let mut cash = k.cash as f64 + (1.0 - pay) * total;
    let mut owed = 0.0;
    while from < left {
        let kind = on_sale_at(s, from, rate);
        cash -= TRAIN_PRICE[kind] as f64;
        if cash < 0.0 {
            owed -= cash;
            cash = 0.0;
        }
        let until = rusts_at(s, kind, rate).min(left);
        // A D's run is estimated by a 7's. With no limit on stops, the router tries every
        // path through the network, which took most of the bot's time, for a guess about
        // rounds far enough ahead that the map will have changed anyway.
        let routed = if kind == D { D - 1 } else { kind };
        let earned = map.revenue(c, &[routed as u8]) * (until - from - 1.0).max(0.0);
        total += earned;
        cash += (1.0 - pay) * earned;
        // a train that rusts before it runs still takes a round to replace
        from = until.max(from + 1.0);
    }
    (total, owed)
}

/// The trains company `c` runs over the `left` operating rounds to come, as `train_life`
/// foresees them: those it has, each until it rusts, then, whenever it is left without one,
/// the one on sale then, from the round after it is bought until it rusts in turn. A 7
/// stands in for a D, as in train life. For plans (`PLAN_TRAINS`).
pub fn schedule(s: &State, c: usize, left: f64, rate: f64) -> Vec<plans::Segment> {
    let k = &s.corps[c];
    let seg = |from: f64, until: f64, kinds: &[u8]| {
        let mut trains = [NONE; 4];
        let n = kinds.len().min(4);
        for (x, &t) in trains.iter_mut().zip(&kinds[..n]) {
            *x = if t as usize == D { D as u8 - 1 } else { t };
        }
        plans::Segment {
            from,
            until,
            trains,
            n: n as u8,
        }
    };
    let mut trains: Vec<(f64, u8)> = k.trains[..k.ntrains as usize]
        .iter()
        .map(|&t| (rusts_at(s, t as usize, rate).min(left), t))
        .collect();
    trains.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let mut out = Vec::new();
    let mut from = 0.0;
    for i in 0..trains.len() {
        let life = trains[i].0;
        if life > from {
            let kinds: Vec<u8> = trains[i..].iter().map(|x| x.1).collect();
            out.push(seg(from, life, &kinds));
            from = life;
        }
    }
    while from < left {
        let kind = on_sale_at(s, from, rate);
        let until = rusts_at(s, kind, rate).min(left);
        if until > from + 1.0 {
            out.push(seg(from + 1.0, until, &[kind as u8]));
        }
        from = until.max(from + 1.0);
    }
    out
}

/// When, in operating rounds from now, a train of this kind rusts.
fn rusts_at(s: &State, kind: usize, rate: f64) -> f64 {
    let on = TRAIN_RUSTS_ON[kind];
    if on == NONE {
        f64::INFINITY
    } else {
        trains_before(s, on as usize) / rate
    }
}

/// The train the depot will be selling this many operating rounds from now.
fn on_sale_at(s: &State, when: f64, rate: f64) -> usize {
    (0..NTRAINS)
        .find(|&k| s.depot[k] > 0 && trains_before(s, k + 1) / rate > when)
        .unwrap_or(D)
}

/// What each private would be worth to whoever wins it for nothing, in cash spent now: the
/// most a bot would bid (`auction`). Without the income part a private is worth its face.
///
/// Cash in the auction is worth more than its face: in the first stock round it buys shares in
/// companies its owner runs, which pay all game. People pay about 1.2 times face, though a
/// private's income and its sale to a company at twice face (rules 11.2) bring two or three
/// times that; the Nord minor, 430 that way, goes for 169. So what a private pays itself
/// counts at `1 / (1 + cash_rate)` of cash now, while the shares it brings (the Nord share, a
/// major's president's certificate) count in full, since they are that first round's shares.
pub fn private_values(s: &State, w: &Weights, horizon: f64) -> [f64; NCOMPANIES] {
    let mut v = [0.0; NCOMPANIES];
    let f = future(s, w, horizon);
    // nothing has floated in the auction, so nothing has plans
    let o = outlook(s, w, f.ors, &[Plans::EMPTY; NCORPS]);
    let later = 1.0 - 1.0 / (1.0 + w.settings[CASH_RATE]);
    for (co, x) in v.iter_mut().enumerate() {
        let face = COMPANY_VALUE[co] as f64;
        let income = w.parts[INCOME] * w.settings[BID_RATE];
        let own = face + income * o.private[co];
        *x = face + income * (bid_value(s, &o, co, 0.0) - face) - own * later;
    }
    v
}

/// What winning a private at `price` would be worth to its buyer. A bid's result shows only
/// when the auction resolves, so the evaluation credits the top bidder with it now.
fn bid_value(s: &State, o: &Outlook, co: usize, price: f64) -> f64 {
    let mut v = o.private[co] + COMPANY_VALUE[co] as f64 - price;
    if co == NMINORS as usize {
        // it brings a Nord share
        let nord = NORD as usize;
        let at = if s.corps[nord].ipoed {
            s.price(nord) as f64
        } else {
            PAR_GUESS
        };
        v += at + o.per_share[nord];
    }
    v + certificate_to_come(s, o, co)
}

/// A major shareholding private hands over its company's president's certificate only when
/// the owner chooses the par (rules 5.3). Until then it is the owner's all the same.
fn certificate_to_come(s: &State, o: &Outlook, co: usize) -> f64 {
    let major = COMPANY_MAJOR[co];
    if major == NONE || s.corps[major as usize].ipoed {
        return 0.0;
    }
    2.0 * (PAR_GUESS + o.per_share[major as usize])
}

/// Each player's unweighted part values, judged from `root`. A finished game counts actual
/// worth only.
fn standings(s: &State, w: &Weights, root: &Root) -> [[f64; NPARTS]; MAX_PLAYERS] {
    let mut v = [[0.0; NPARTS]; MAX_PLAYERS];
    for (p, row) in v.iter_mut().enumerate().take(s.n()) {
        row[WORTH] = s.worth(p) as f64;
    }
    // the place in the next stock round, as a share of everyone's worth now
    let bonus = priority(s, w);
    if bonus.iter().any(|&b| b != 0.0) {
        let total: f64 = (0..s.n()).map(|p| s.worth(p).max(0) as f64).sum();
        for (row, b) in v.iter_mut().zip(bonus) {
            row[WORTH] += b * total;
        }
    }
    if s.over() || w.parts[1..].iter().all(|&x| x == 0.0) {
        return v;
    }
    let f = future(s, w, root.horizon);
    let o = outlook(s, w, f.ors, &root.plans);
    // every part below asks for each holding
    let mut shares = [[0.0; NCORPS]; MAX_PLAYERS];
    for (p, row) in shares.iter_mut().enumerate().take(s.n()) {
        for (c, x) in row.iter_mut().enumerate() {
            *x = s.num_shares(p, c) as f64;
        }
    }
    for (p, row) in v.iter_mut().enumerate().take(s.n()) {
        let shares = &shares[p];
        let mut income: f64 = (0..NCORPS).map(|c| shares[c] * o.per_share[c]).sum();
        // `worth` counts these shares at nothing until the par is chosen. A bid credits them
        // at PAR_GUESS (`bid_value`), so winning must keep that, or settling the auction,
        // between the win and the par, looks like losing the shares, and nobody buys.
        for c in 0..NCORPS {
            if !s.corps[c].ipoed {
                income += shares[c] * PAR_GUESS;
            }
        }
        for co in 0..NCOMPANIES {
            let x = &s.companies[co];
            if x.owner as usize == p && !x.closed {
                income += o.private[co] + certificate_to_come(s, &o, co);
            }
        }
        for (c, owed) in o.shortfall.iter().enumerate() {
            if s.owner(c) == Some(p) {
                income -= owed;
            }
        }
        row[INCOME] = income;
        let mut life = 0.0;
        for c in 0..NCORPS {
            life += shares[c] * o.rust[c];
            if s.owner(c) == Some(p) {
                life -= o.debt[c];
            }
        }
        row[TRAIN_LIFE] = life;
        let mut rise = 0.0;
        for c in 0..NCORPS {
            if s.corps[c].has_price {
                rise += shares[c] * (f.prices[c] - s.price(c) as f64);
            }
        }
        row[PRICE] = rise;
        row[GROWTH] = (0..NCORPS).map(|c| shares[c] * o.growth[c]).sum();
        row[FRONTIER] = (0..NCORPS).map(|c| shares[c] * o.frontier[c]).sum();
        row[PLANS] = (0..NCORPS).map(|c| shares[c] * o.plans[c]).sum();
        if w.parts[GRAY] != 0.0 {
            row[GRAY] = gray(s, p, &f, &o);
        }
    }
    if s.round == Round::Auction {
        for co in 0..NCOMPANIES {
            let bids = &s.bids[co][..s.n()];
            let top = bids.iter().copied().max().unwrap_or(0);
            if top > 0 {
                let p = bids.iter().position(|&b| b == top).unwrap();
                v[p][INCOME] += bid_value(s, &o, co, top as f64);
            }
        }
    }
    v
}

/// What the gray area offers a player (`GRAY`): for each company there whose share is worth
/// more than its price, its payouts to come and the price it is heading for, that gain on
/// each share the player could buy only because the limits are off. Elsewhere they could
/// hold at most 60% of a company, and only while under the certificate limit (rules 3.3).
fn gray(s: &State, p: usize, f: &Future, o: &Outlook) -> f64 {
    let room = s.cert_limit().saturating_sub(s.num_certs(p)) as f64;
    let mut v = 0.0;
    for c in 0..NCORPS {
        let k = &s.corps[c];
        if !k.floated || !k.has_price || !s.unlimited(c) {
            continue;
        }
        let price = s.price(c) as f64;
        let gain = o.per_share[c] + f.prices[c] - price;
        if gain <= 0.0 || price <= 0.0 {
            continue;
        }
        let can =
            ((k.ipo + k.market) as f64).min((s.players[p].cash.max(0) as f64 / price).floor());
        let usual = (6.0 - s.num_shares(p, c) as f64).max(0.0).min(room);
        v += gain * (can - usual.min(can));
    }
    v
}

/// Each player's unweighted value for every part the weights turn on, rivals aside: the
/// hand-made evaluation's inputs to a learned one (`features`).
pub fn part_values(s: &State, w: &Weights, horizon: f64) -> [[f64; NPARTS]; MAX_PLAYERS] {
    standings(s, w, &Root::bare(horizon))
}

/// Each player's own score, every part but rivals, weighted: who the evaluation thinks is
/// ahead (`diagnose`).
pub fn standing_totals(s: &State, w: &Weights, horizon: f64) -> [f64; MAX_PLAYERS] {
    let st = standings(s, w, &Root::bare(horizon));
    let mut out = [0.0; MAX_PLAYERS];
    for (p, x) in out.iter_mut().enumerate().take(s.n()) {
        *x = (0..RIVALS).map(|i| w.parts[i] * st[p][i]).sum();
    }
    out
}

/// Player `me`'s score at `s`, judged as from the search's `root`, with any tokens a split
/// unseated back on the map (`settled`). With a model, it is the model's predicted share of
/// the final worth less the best rival's, in thousandths: the learned form of worth and
/// rivals.
pub fn evaluate(s: &State, me: usize, w: &Weights, root: &Root) -> Score {
    if s.nsaved > 0
        && let Some(t) = settled(s)
    {
        return evaluate(&t, me, w, root);
    }
    if root.model {
        let shares = model_shares(s, w, root);
        let mut out = Score::default();
        out.0[MODEL] = 1000.0 * (shares[me] - rivals(s.n(), me, w, |p| shares[p]));
        let k = w.settings[MODEL_PLANS];
        if k != 0.0 && w.parts[PLANS] != 0.0 && !s.over() {
            // Each player's plans, their shares times each company's plan value, move their
            // predicted share, and the rivals rule then picks whom to hold back from those:
            // a plan cut matters as much as its owners own of the company and as much as
            // they threaten to win. Deducting the rival with the most plans, in full, made
            // cutting a rival's plan pay as well as building one's own: the bots cut plans
            // 27 times a game, not 15, and ran for less (`stats`).
            let st = standings(s, w, root);
            let total: f64 = (0..s.n()).map(|p| s.worth(p).max(0) as f64).sum();
            let with = |p: usize| shares[p] + k * st[p][PLANS] / total.max(1.0);
            let score = 1000.0 * (with(me) - rivals(s.n(), me, w, with));
            out.0[PLANS] = score - out.0[MODEL];
        }
        return out;
    }
    let st = standings(s, w, root);
    let own = |p: usize| -> f64 { (0..RIVALS).map(|i| w.parts[i] * st[p][i]).sum() };
    let mut out = Score::default();
    for i in 0..RIVALS {
        out.0[i] = w.parts[i] * st[me][i];
    }
    if w.parts[RIVALS] != 0.0 {
        out.0[RIVALS] = -w.parts[RIVALS] * rivals(s.n(), me, w, own);
    }
    out
}

/// `me`'s chance to win at `s` as a score: each player's predicted share of the final worth
/// raised to `sharpness`, against everyone's (`winprob`). Where a model judges, the shares
/// are its; elsewhere they are the players' hand-made scores, rivals aside, over their sum.
/// A turn's lines judged so weigh each rival by how near they are to winning, where the
/// rivals part counts the best one and a fixed part of the rest.
pub fn win_score(s: &State, me: usize, w: &Weights, root: &Root, sharpness: f64) -> Score {
    if s.nsaved > 0
        && let Some(t) = settled(s)
    {
        return win_score(&t, me, w, root, sharpness);
    }
    let n = s.n();
    let shares: [f64; MAX_PLAYERS] = if root.model {
        model_shares(s, w, root)
    } else {
        let st = standings(s, w, root);
        std::array::from_fn(|p| {
            if p < n {
                (0..RIVALS)
                    .map(|i| w.parts[i] * st[p][i])
                    .sum::<f64>()
                    .max(1.0)
            } else {
                0.0
            }
        })
    };
    let total: f64 = shares[..n].iter().map(|x| x.powf(sharpness)).sum();
    let mut out = Score::default();
    out.0[MODEL] = 1000.0 * shares[me].powf(sharpness) / total;
    out
}

/// What the rivals part deducts for `me`'s rivals with scores `score`: the best one's, with
/// `rivals_mean` of it given to the mean of the others.
fn rivals(n: usize, me: usize, w: &Weights, score: impl Fn(usize) -> f64) -> f64 {
    let (mut best, mut sum, mut k) = (f64::NEG_INFINITY, 0.0, 0);
    for p in (0..n).filter(|&p| p != me) {
        let x = score(p);
        best = best.max(x);
        sum += x;
        k += 1;
    }
    let m = w.settings[RIVALS_MEAN];
    if m == 0.0 || k < 2 {
        return best;
    }
    (1.0 - m) * best + m * (sum - best) / (k - 1) as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A company runs before it buys trains (G1894's operating_round: Route and Dividend,
    /// then BuyTrain), so one floated with a full treasury and no train still withholds in
    /// its first operating round.
    #[test]
    fn a_company_without_a_train_drops_before_it_runs() {
        let names: Vec<String> = ["A", "B", "C"].iter().map(|x| x.to_string()).collect();
        let setup = sim::Setup::parse(&names, "major=PLM teleport=SAC").unwrap();
        let mut s = State::new(&setup);
        let c = 1;
        let (row, col) = (0..sim::data::MARKET.len())
            .flat_map(|r| (0..sim::data::MARKET[r].len()).map(move |k| (r, k)))
            .find(|&(r, k)| sim::data::MARKET[r][k] == 100)
            .unwrap();
        s.par(c, row as u8, col as u8);
        s.corps[c].ipoed = true;
        s.corps[c].floated = true;
        s.corps[c].cash = 1000;
        s.round = Round::Operating;
        s.ors = 1;
        s.round_num = 1;
        let w = Weights::parse("worth 1").unwrap();
        let first = future(&s, &w, 1.0).prices[c];
        assert!(first < 100.0, "withholds in its first round: {first}");
        let second = future(&s, &w, 2.0).prices[c];
        assert_eq!(second, 100.0, "then runs with the train it bought");
    }

    /// A model learned from positions whose operating rounds left were counted at the default
    /// pace, so a bot that assumes another `train_rate` must still show it the same game.
    /// Fed the bot's own pace, c24 read a shorter game than any it had seen.
    #[test]
    fn a_model_reads_the_pace_it_learned_at() {
        let names: Vec<String> = ["A", "B", "C"].iter().map(|x| x.to_string()).collect();
        let setup = sim::Setup::parse(&names, "major=PLM teleport=SAC").unwrap();
        let mut s = State::new(&setup);
        s.round = Round::Stock;
        let w = Weights::parse("worth 1\nmodel c24").unwrap();
        let mut fast = w;
        fast.set("train_rate", "6").unwrap();
        let (a, b) = (root(&s, &w), root(&s, &fast));
        assert!(
            b.horizon < a.horizon,
            "the hand-made parts see the faster game"
        );
        assert_eq!(a.model_horizon, b.model_horizon);
        assert_eq!(a.weights, b.weights);
    }

    /// A three-player game with company `c` floated at the market space priced `price` in
    /// the given kind of space (3 for gray), with a 2 train and 1000 in its treasury.
    fn floated_at(price: u16, kind: u8, c: usize) -> State {
        let names: Vec<String> = ["A", "B", "C"].iter().map(|x| x.to_string()).collect();
        let setup = sim::Setup::parse(&names, "major=PLM teleport=SAC").unwrap();
        let mut s = State::new(&setup);
        let (row, col) = (0..sim::data::MARKET.len())
            .flat_map(|r| (0..sim::data::MARKET[r].len()).map(move |k| (r, k)))
            .find(|&(r, k)| {
                sim::data::MARKET[r][k] == price && sim::data::MARKET_TYPE[r][k] == kind
            })
            .unwrap();
        s.par(c, row as u8, col as u8);
        let k = &mut s.corps[c];
        k.ipoed = true;
        k.floated = true;
        k.cash = 1000;
        k.ipo = 8;
        k.trains[0] = 0;
        k.ntrains = 1;
        s.round = Round::Stock;
        s
    }

    /// Played forward at six trains a round, the depot sells the 4 that rusts the 2 in two
    /// operating rounds; a company whose only train is a 2 then withholds to buy another
    /// (rules 7.3.7.3), and its price falls back a step where it would have risen.
    #[test]
    fn a_company_withholds_when_its_last_train_rusts() {
        let s = floated_at(100, 0, 1);
        let plain = Weights::parse("worth 1\ntrain_rate 6").unwrap();
        let mut rusty = plain;
        rusty.set("price_rust", "1").unwrap();
        let (a, b) = (future(&s, &plain, 4.0), future(&s, &rusty, 4.0));
        assert!(
            b.prices[1] < a.prices[1],
            "{} against {}",
            b.prices[1],
            a.prices[1]
        );
        assert_eq!(
            future(&s, &plain, 1.0).prices,
            future(&s, &rusty, 1.0).prices
        );
    }

    /// In the gray area a player may buy past 60% and the certificate limit (rules 3.3), so
    /// the two shares of eight beyond the usual six count, at what each gains; elsewhere
    /// nothing does.
    #[test]
    fn the_gray_area_counts_the_shares_past_the_limits() {
        let w = Weights::parse("worth 1\ngray 1").unwrap();
        let gray = floated_at(40, 3, 1);
        assert!(gray.unlimited(1));
        let v = standings(&gray, &w, &Root::bare(3.0));
        assert!(v[0][GRAY] > 0.0, "{}", v[0][GRAY]);
        let f = future(&gray, &w, 3.0);
        let gain = f.prices[1] - 40.0;
        assert!(
            v[0][GRAY] >= 2.0 * gain,
            "{} for a gain of {gain}",
            v[0][GRAY]
        );
        let usual = floated_at(100, 0, 1);
        assert_eq!(standings(&usual, &w, &Root::bare(3.0))[0][GRAY], 0.0);
    }

    /// Everyone's chances to win add up to one.
    #[test]
    fn the_chances_to_win_add_up() {
        let s = floated_at(100, 0, 1);
        let w = Weights::parse("worth 1\nincome 1\nprice 0.5").unwrap();
        let r = Root::bare(3.0);
        let total: f64 = (0..3).map(|p| win_score(&s, p, &w, &r, 4.0).0[MODEL]).sum();
        assert!((total - 1000.0).abs() < 1e-9, "{total}");
    }

    /// A model averaged with itself predicts what it does alone.
    #[test]
    fn models_averaged_predict_their_mean() {
        let s = floated_at(100, 0, 1);
        let one = Weights::parse("worth 1\nmodel c24").unwrap();
        let two = Weights::parse("worth 1\nmodel c24+c24").unwrap();
        assert_ne!(two.also[0], 0);
        let (a, b) = (
            model_shares(&s, &one, &root(&s, &one)),
            model_shares(&s, &two, &root(&s, &two)),
        );
        for (x, y) in a.iter().zip(b) {
            assert!((x - y).abs() < 1e-12, "{a:?} against {b:?}");
        }
    }

    /// The next stock round goes in the order the players passed in (G1894's
    /// NEXT_SR_PLAYER_ORDER, first_to_pass), so the first to pass is first next time, and
    /// where a round ends on a pass, the order it sets is the one foreseen before it. (One
    /// that ends on a buy, after which nobody can do anything, skips the buyer last.)
    #[test]
    fn the_next_stock_round_goes_in_the_order_the_players_passed() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../traces/human.txt.gz");
        let w = Weights::parse("worth 1\npriority 0.6").unwrap();
        let (mut passed, mut ended) = (0, 0);
        for g in crate::starts::read_trace(&path).unwrap().iter().take(20) {
            let mut s = g.position(0).unwrap();
            for mv in &g.moves {
                let before = s;
                let foreseen = next_places(&s);
                s.apply(sim::Move::parse(mv).unwrap());
                if s.round == Round::Stock && s.npass_order > 0 {
                    assert_eq!(next_places(&s)[s.pass_order[0] as usize], 0);
                    passed += 1;
                }
                if before.round == Round::Stock && s.round != Round::Stock {
                    if mv == "pass" {
                        assert_eq!(next_places(&s), foreseen, "{}", g.name);
                        ended += 1;
                    }
                    let bonus: f64 = priority(&s, &w).iter().sum();
                    assert!(bonus.abs() < 1e-12, "{bonus}");
                }
            }
        }
        assert!(passed > 100 && ended > 50, "{passed} {ended}");
    }

    #[test]
    fn phase_names_match_the_new_company_guesses() {
        assert_eq!(sim::data::PHASE_NAMES.len(), NEW_COMPANY_REVENUE.len());
    }
}
