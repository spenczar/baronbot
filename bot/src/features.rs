//! A position as numbers for a learned evaluation (docs/03-learned-evaluation.md): features
//! of the game and its companies, and features of each player, the decider first, then the
//! others in seat order after them. Python never computes these; it reads what Rust wrote,
//! so training and play see the same numbers.

use sim::data::{
    COLOR_NAMES, COMPANY_VALUE, CORP_NAMES, LAID_TILES, NONE, PHASE_NAMES, TILES, TRAIN_NAMES,
};
use sim::{MAX_PLAYERS, NCOMPANIES, NCORPS, NTRAINS, Round, State};

use crate::eval::{
    FRONTIER, GROWTH, INCOME, PARTS, PRICE, TRAIN_LIFE, Weights, company_runs, horizon, part_values,
};

/// The hand-made parts a player's features carry, each in thousands.
const PLAYER_PARTS: [usize; 5] = [INCOME, TRAIN_LIFE, PRICE, GROWTH, FRONTIER];

/// Kinds of tile counted in the supply, for each colour from yellow to gray.
const TILE_KINDS: [&str; 3] = ["track", "city", "labelled"];

/// How many features the game has, and each player (`game_names`, `player_names`). Features
/// are only ever added at the end: a model reads as many from the front as it was trained
/// on, so older models still play (`net::Net`).
pub const NGAME: usize =
    NCORPS * (10 + NTRAINS) + PHASE_NAMES.len() + NTRAINS + 7 + 4 * TILE_KINDS.len() + 1;
pub const NPLAYER: usize = 2 + PLAYER_PARTS.len() + 3 + 2 * NCORPS + 6;
/// The counts before the features of December 24, 2026, which models c0 to c3 read.
pub const NGAME_2026_12_23: usize = NCORPS * (10 + NTRAINS) + PHASE_NAMES.len() + NTRAINS + 7;
pub const NPLAYER_2026_12_23: usize = 2 + PLAYER_PARTS.len() + 3 + 2 * NCORPS;

/// Names of the game's features, in order.
pub fn game_names() -> Vec<String> {
    let mut v = Vec::new();
    for c in CORP_NAMES {
        for f in [
            "ipoed",
            "floated",
            "operated",
            "has_price",
            "price",
            "treasury",
        ] {
            v.push(format!("{c}.{f}"));
        }
        for t in TRAIN_NAMES {
            v.push(format!("{c}.trains_{t}"));
        }
        for f in ["tokens", "ipo_shares", "pool_shares", "revenue"] {
            v.push(format!("{c}.{f}"));
        }
    }
    for p in PHASE_NAMES {
        v.push(format!("phase_{p}"));
    }
    for t in TRAIN_NAMES {
        v.push(format!("depot_{t}"));
    }
    for f in [
        "auction",
        "stock",
        "operating",
        "or_of_set",
        "ors_left",
        "four_players",
        "final_set",
    ] {
        v.push(f.to_string());
    }
    for c in &COLOR_NAMES[1..] {
        for k in TILE_KINDS {
            v.push(format!("tiles_{c}_{k}"));
        }
    }
    v.push("shares_for_sale".to_string());
    v
}

/// Names of each player's features, in order.
pub fn player_names() -> Vec<String> {
    let mut v: Vec<String> = ["cash", "worth"].iter().map(|s| s.to_string()).collect();
    for &i in &PLAYER_PARTS {
        v.push(format!("part_{}", PARTS[i]));
    }
    for f in ["certs", "private_face", "private_income"] {
        v.push(f.to_string());
    }
    for c in CORP_NAMES {
        v.push(format!("{c}.shares"));
        v.push(format!("{c}.president"));
    }
    for f in [
        "log_cash",
        "worth_gap",
        "passed",
        "sold_this_round",
        "buyable",
        "idle_cash",
    ] {
        v.push(f.to_string());
    }
    v
}

/// The tile kind `TILE_KINDS` counts a supply tile as.
fn tile_kind(t: usize) -> usize {
    let d = &TILES[t];
    if d.cities.is_empty() {
        0
    } else if d.label == 0 {
        1
    } else {
        2
    }
}

/// The price of each share on sale, from the company's treasury at par once it has one,
/// and from the market at the market price, for the companies `open` allows.
fn shares_on_sale(s: &State, open: impl Fn(usize) -> bool, out: &mut Vec<u32>) {
    for c in (0..NCORPS).filter(|&c| open(c)) {
        let k = &s.corps[c];
        if k.ipoed {
            out.extend(std::iter::repeat_n(s.par_price(c), k.ipo as usize));
        }
        if k.has_price {
            out.extend(std::iter::repeat_n(s.price(c), k.market as usize));
        }
    }
}

/// Every part on, so all of them are worked out, but rivals, which is no player's own, and
/// plans and gray, which no model takes yet (docs/05-track-plans.md, "Features for the
/// learned model").
fn all_parts() -> Weights {
    let mut w = Weights::parse("").unwrap_or_else(|e| panic!("{e}"));
    for (i, x) in w.parts.iter_mut().enumerate() {
        *x = if ["rivals", "plans", "gray"].contains(&PARTS[i]) {
            0.0
        } else {
            1.0
        };
    }
    w
}

/// The operating rounds left as the position sees them itself: what training data records,
/// each position there being its own search's root.
pub fn own_horizon(s: &State) -> f64 {
    horizon(s, &all_parts())
}

/// The game's features and each player's, the decider `me` first. Players beyond the game's
/// count are left out. `h` is the operating rounds left: the search's root's in play, as for
/// the hand-made parts (`eval::horizon`), and the position's own in training data.
pub fn features(s: &State, me: usize, h: f64) -> (Vec<f32>, Vec<Vec<f32>>) {
    let n = s.n();
    let runs = company_runs(s);
    let mut g: Vec<f32> = Vec::with_capacity(NGAME);
    for c in 0..NCORPS {
        let k = &s.corps[c];
        g.extend([
            k.ipoed as u8 as f32,
            k.floated as u8 as f32,
            k.operated as u8 as f32,
            k.has_price as u8 as f32,
            if k.has_price {
                s.price(c) as f32 / 100.0
            } else {
                0.0
            },
            k.cash as f32 / 1000.0,
        ]);
        let mut by_kind = [0.0f32; NTRAINS];
        for &t in &k.trains[..k.ntrains as usize] {
            by_kind[t as usize] += 1.0;
        }
        g.extend(by_kind);
        let tokens = k.tok_hex.iter().filter(|&&h| h != NONE).count();
        let revenue = runs[c] as f32 / 100.0;
        g.extend([
            tokens as f32,
            k.ipo as f32 / 10.0,
            k.market as f32 / 10.0,
            revenue,
        ]);
    }
    for p in 0..PHASE_NAMES.len() {
        g.push((s.phase as usize == p) as u8 as f32);
    }
    for &left in &s.depot {
        g.push(left.min(10) as f32 / 10.0);
    }
    let w = all_parts();
    g.extend([
        (s.round == Round::Auction) as u8 as f32,
        (s.round == Round::Stock) as u8 as f32,
        (s.round == Round::Operating) as u8 as f32,
        if s.round == Round::Operating {
            s.round_num as f32 / 3.0
        } else {
            0.0
        },
        h as f32 / 10.0,
        (n == 4) as u8 as f32,
        (s.final_turn != 0) as u8 as f32,
    ]);
    // tiles left, as a share of the supply: when the green cities run out, nobody upgrades
    let (mut left, mut all) = ([[0u32; 3]; 4], [[0u32; 3]; 4]);
    for t in 0..LAID_TILES {
        let color = TILES[t].color as usize;
        if (1..=4).contains(&color) {
            left[color - 1][tile_kind(t)] += s.supply[t] as u32;
            all[color - 1][tile_kind(t)] += TILES[t].count as u32;
        }
    }
    for (l, a) in left.iter().zip(&all) {
        for k in 0..TILE_KINDS.len() {
            g.push(if a[k] > 0 {
                l[k] as f32 / a[k] as f32
            } else {
                0.0
            });
        }
    }
    let mut sale = Vec::new();
    shares_on_sale(s, |_| true, &mut sale);
    g.push(sale.iter().sum::<u32>() as f32 / 1000.0);
    let parts = part_values(s, &w, h);
    let mut players = Vec::with_capacity(n);
    for k in 0..n.min(MAX_PLAYERS) {
        let p = (me + k) % n;
        let mut v = Vec::with_capacity(NPLAYER);
        v.extend([
            s.players[p].cash as f32 / 1000.0,
            s.worth(p) as f32 / 1000.0,
        ]);
        for &i in &PLAYER_PARTS {
            v.push(parts[p][i] as f32 / 1000.0);
        }
        let (mut face, mut income) = (0.0f32, 0.0f32);
        for co in 0..NCOMPANIES {
            let x = &s.companies[co];
            if x.owner as usize == p && !x.closed {
                face += COMPANY_VALUE[co] as f32 / 100.0;
                income += s.company_revenue(co) as f32 / 100.0;
            }
        }
        v.extend([s.num_certs(p) as f32 / s.cert_limit() as f32, face, income]);
        for c in 0..NCORPS {
            v.push(s.num_shares(p, c) as f32 / 10.0);
            v.push((s.owner(c) == Some(p)) as u8 as f32);
        }
        // whether the player's cash will be put to work: what is on sale that they may still
        // buy this round, cheapest first, as far as their certificates allow. Models trained on
        // base's games took cash for as good as shares, base always spending it.
        let cash = s.players[p].cash.max(0) as f32;
        sale.clear();
        shares_on_sale(
            s,
            |c| s.sold[p] & (1 << c) == 0 && (s.num_shares(p, c) < 6 || s.unlimited(c)),
            &mut sale,
        );
        sale.sort_unstable();
        let room = s.cert_limit().saturating_sub(s.num_certs(p)) as usize;
        let on_sale = sale.iter().take(room).sum::<u32>() as f32;
        let best_other = (0..n)
            .filter(|&q| q != p)
            .map(|q| s.worth(q))
            .max()
            .unwrap_or(0);
        v.extend([
            (1.0 + cash / 100.0).ln(),
            (s.worth(p) - best_other) as f32 / 1000.0,
            s.players[p].passed as u8 as f32,
            s.sold[p].count_ones() as f32,
            on_sale.min(cash) / 1000.0,
            (cash - on_sale).max(0.0) / 1000.0,
        ]);
        players.push(v);
    }
    (g, players)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn features_match_their_names() {
        let names: Vec<String> = ["A", "B", "C"].iter().map(|x| x.to_string()).collect();
        let setup = sim::Setup::parse(&names, "major=PLM teleport=SAC").unwrap();
        let s = State::new(&setup);
        let (g, players) = features(&s, 0, own_horizon(&s));
        assert_eq!(g.len(), game_names().len());
        assert_eq!(g.len(), NGAME);
        assert_eq!(players.len(), 3);
        for v in players {
            assert_eq!(v.len(), player_names().len());
            assert_eq!(v.len(), NPLAYER);
        }
    }
}
