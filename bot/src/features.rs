//! A position as numbers for a learned evaluation (docs/03-learned-evaluation.md): features
//! of the game and its companies, and features of each player, the decider first, then the
//! others in seat order after them. Python never computes these; it reads what Rust wrote,
//! so training and play see the same numbers.

use sim::data::{COMPANY_VALUE, CORP_NAMES, NONE, PHASE_NAMES, TRAIN_NAMES};
use sim::{MAX_PLAYERS, NCOMPANIES, NCORPS, NTRAINS, Round, State};

use crate::eval::{
    FRONTIER, GROWTH, INCOME, PARTS, PRICE, TRAIN_LIFE, Weights, company_runs, horizon, part_values,
};

/// The hand-made parts a player's features carry, each in thousands.
const PLAYER_PARTS: [usize; 5] = [INCOME, TRAIN_LIFE, PRICE, GROWTH, FRONTIER];

/// How many features the game has, and each player (`game_names`, `player_names`).
pub const NGAME: usize = NCORPS * (10 + NTRAINS) + PHASE_NAMES.len() + NTRAINS + 7;
pub const NPLAYER: usize = 2 + PLAYER_PARTS.len() + 3 + 2 * NCORPS;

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
    v
}

/// Every part on, so all of them are worked out, but rivals, which is no player's own, and
/// plans, which no model takes yet (docs/05-track-plans.md, "Features for the learned model").
fn all_parts() -> Weights {
    let mut w = Weights::parse("").unwrap_or_else(|e| panic!("{e}"));
    for (i, x) in w.parts.iter_mut().enumerate() {
        *x = if PARTS[i] == "rivals" || PARTS[i] == "plans" {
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
