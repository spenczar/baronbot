//! The position: a flat, Copy struct of fixed-size arrays. Nothing here allocates.

use crate::data::*;
use crate::map;

pub const MAX_PLAYERS: usize = 4;
pub const NCORPS: usize = CORP_NAMES.len();
pub const NCOMPANIES: usize = COMPANY_NAMES.len();
pub const NHEXES: usize = HEX_NAMES.len();
pub const NTRAINS: usize = TRAIN_NAMES.len();

// Corporation indexes, in data order.
pub const OUEST: u8 = 0;
pub const NORD: u8 = 1;
pub const AG: u8 = 2;
pub const CFOR: u8 = 3;
pub const BELGE: u8 = 4;
pub const PLM: u8 = 5;
pub const EST: u8 = 6;
pub const LF: u8 = 7;
pub const LB: u8 = 8;

// Private company indexes, in data order.
pub const LRC: u8 = 0;
pub const AR: u8 = 1;
pub const GLG: u8 = 2;
pub const SAC: u8 = 3;
pub const SQG: u8 = 4;
pub const LS: u8 = 5;
pub const NMINORS: u8 = 6;

/// Who holds a president's certificate: a player index, or the company itself.
pub const IPO: u8 = 8;

/// A private company's owner: NONE, a player index, or OWNED_BY_CORP + corporation.
pub const BY_CORP: u8 = 16;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Round {
    Auction,
    Stock,
    Operating,
}

#[derive(Clone, Copy, Debug)]
pub struct Player {
    pub cash: i32,
    /// ordinary 10% shares; the president's certificate is tracked on the company
    pub shares: [u8; NCORPS],
    pub passed: bool,
    pub bankrupt: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Corp {
    pub cash: i32,
    pub ipoed: bool,
    pub floated: bool,
    pub has_price: bool,
    /// market row and column of the share price
    pub row: u8,
    pub col: u8,
    /// order of arrival on the market space; breaks ties in operating order
    pub arrival: u16,
    pub par_row: u8,
    pub par_col: u8,
    /// ordinary shares the company holds for sale
    pub ipo: u8,
    /// redeemed shares, not for sale until reissued
    pub reserved: u8,
    pub market: u8,
    /// holder of the president's certificate: a player, or IPO
    pub pres: u8,
    /// a late company's home, once chosen
    pub home: u8,
    /// trains owned, by kind
    pub trains: [u8; 4],
    pub ntrains: u8,
    /// each token's hex and city once placed (NONE before), and its price
    pub tok_hex: [u8; 5],
    pub tok_city: [u8; 5],
    pub tok_price: [u16; 5],
    pub ntokens: u8,
    pub ferry: bool,
    pub operated: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Company {
    pub owner: u8,
    pub closed: bool,
    /// the cheapest private's price falls while nobody buys in the auction
    pub discount: u8,
}

#[derive(Clone, Copy, Debug)]
pub struct HexState {
    pub tile: u8,
    pub rot: u8,
    /// tokens by city and slot: a corporation or NONE
    pub tokens: [[u8; 3]; 2],
    /// city reservations by slot position, as the engine's arrays
    pub res: [[u8; 3]; 2],
    /// reservations for the whole tile, before a company picks a city
    pub tile_res: [u8; 2],
}

#[derive(Clone, Copy)]
pub struct State {
    pub nplayers: u8,
    pub players: [Player; MAX_PLAYERS],
    /// game.players: the player order, which rotates and is reordered
    pub order: [u8; MAX_PLAYERS],
    pub corps: [Corp; NCORPS],
    pub companies: [Company; NCOMPANIES],
    pub hexes: [HexState; NHEXES],
    /// tiles left in the supply
    pub supply: [u8; LAID_TILES],
    /// trains left in the depot; the last kind never runs out
    pub depot: [u8; NTRAINS],
    pub phase: u8,
    pub turn: u8,
    pub round: Round,
    pub round_num: u8,
    pub ors: u8,
    pub finished: bool,
    /// a share price reached the end-of-game space
    pub max_reached: bool,
    pub late_available: bool,
    pub arrivals: u16,
    /// the round's entities (players or companies) and whose turn it is
    pub entities: [u8; NCORPS],
    pub nentities: u8,
    pub entity_index: u8,
    pub pass_order: [u8; MAX_PLAYERS],
    pub npass_order: u8,

    // auction
    /// privates still for sale, as a bit set
    pub for_sale: u16,
    pub bids: [[u16; MAX_PLAYERS]; NCOMPANIES],
    pub auctioning: u8,
    /// major shareholdings bought, waiting for their buyer to set a par price
    pub pending_par: [u8; 2],
    pub npending_par: u8,

    // stock round
    /// bit set of companies each player has sold this round
    pub sold: [u16; MAX_PLAYERS],
    /// this turn: any action, a purchase, a par, a sale; the company bought and how often
    pub acted: bool,
    pub bought: bool,
    pub parred: bool,
    pub bought_corp: u8,
    pub bought_count: u8,
    /// a late company just parred that must choose its home
    pub pending_home: u8,
}

pub struct Setup {
    pub players: Vec<String>,
    pub major: u8,
    pub teleport: u8,
}

impl Setup {
    /// From a trace header: player names and `major=PLM teleport=SAC`.
    pub fn parse(players: &[String], setup: &str) -> Option<Setup> {
        let mut major = None;
        let mut teleport = None;
        for kv in setup.split(' ') {
            let (k, v) = kv.split_once('=')?;
            match k {
                "major" => major = CORP_NAMES.iter().position(|x| *x == v),
                "teleport" => teleport = COMPANY_NAMES.iter().position(|x| *x == v),
                _ => return None,
            }
        }
        if !(3..=4).contains(&players.len()) {
            return None;
        }
        Some(Setup {
            players: players.to_vec(),
            major: major? as u8,
            teleport: teleport? as u8,
        })
    }
}

impl State {
    pub fn new(setup: &Setup) -> State {
        let n = setup.players.len();
        let four = (n == 4) as usize;
        let player = Player {
            cash: STARTING_CASH[four] as i32,
            shares: [0; NCORPS],
            passed: false,
            bankrupt: false,
        };
        let corp = Corp {
            cash: 0,
            ipoed: false,
            floated: false,
            has_price: false,
            row: 0,
            col: 0,
            arrival: 0,
            par_row: 0,
            par_col: 0,
            ipo: 8,
            reserved: 0,
            market: 0,
            pres: IPO,
            home: NONE,
            trains: [NONE; 4],
            ntrains: 0,
            tok_hex: [NONE; 5],
            tok_city: [0; 5],
            tok_price: [0; 5],
            ntokens: 0,
            ferry: false,
            operated: false,
        };
        let mut hexes = [HexState {
            tile: 0,
            rot: 0,
            tokens: [[NONE; 3]; 2],
            res: [[NONE; 3]; 2],
            tile_res: [NONE; 2],
        }; NHEXES];
        for (h, hs) in hexes.iter_mut().enumerate() {
            hs.tile = map::preprinted(h) as u8;
        }
        let mut s = State {
            nplayers: n as u8,
            players: [player; MAX_PLAYERS],
            order: [0, 1, 2, 3],
            corps: [corp; NCORPS],
            companies: [Company {
                owner: NONE,
                closed: false,
                discount: 0,
            }; NCOMPANIES],
            hexes,
            supply: [0; LAID_TILES],
            depot: TRAIN_COUNT,
            phase: 0,
            turn: 1,
            round: Round::Auction,
            round_num: 1,
            ors: 1,
            finished: false,
            max_reached: false,
            late_available: false,
            arrivals: 0,
            entities: [0; NCORPS],
            nentities: 0,
            entity_index: 0,
            pass_order: [0; MAX_PLAYERS],
            npass_order: 0,
            for_sale: 0,
            bids: [[0; MAX_PLAYERS]; NCOMPANIES],
            auctioning: NONE,
            pending_par: [NONE; 2],
            npending_par: 0,
            sold: [0; MAX_PLAYERS],
            acted: false,
            bought: false,
            parred: false,
            bought_corp: NONE,
            bought_count: 0,
            pending_home: NONE,
        };
        for (c, prices) in CORP_TOKENS.iter().enumerate() {
            s.corps[c].ntokens = prices.len() as u8;
            s.corps[c].tok_price[..prices.len()].copy_from_slice(prices);
        }
        for (i, t) in TILES[..LAID_TILES].iter().enumerate() {
            s.supply[i] = t.count;
        }
        // home reservations (Game::Base#init_hexes): every home hex here has one city,
        // except Paris, where PLM reserves the first
        for (c, homes) in CORP_HOMES.iter().enumerate() {
            for &h in homes.iter() {
                s.hexes[h as usize].res[0][0] = c as u8;
            }
        }
        // G1894::Game#setup: the other French major shareholdings and teleports close
        for co in 0..NCOMPANIES {
            let major = COMPANY_MAJOR[co];
            let other_major = COMPANY_VALUE[co] == 180 && major != setup.major;
            let other_teleport = COMPANY_VALUE[co] == 50 && co as u8 != setup.teleport;
            if other_major || other_teleport {
                s.companies[co].closed = true;
            } else {
                s.for_sale |= 1 << co;
            }
        }
        // each player starts with a share of the French major and of the Belge; with three
        // players one of each also goes to the market
        for p in 0..n {
            for c in [setup.major, BELGE] {
                s.corps[c as usize].ipo -= 1;
                s.players[p].shares[c as usize] += 1;
            }
        }
        if n == 3 {
            for c in [setup.major, BELGE] {
                s.corps[c as usize].ipo -= 1;
                s.corps[c as usize].market += 1;
            }
        }
        s.start_auction();
        s
    }

    pub fn n(&self) -> usize {
        self.nplayers as usize
    }

    pub fn over(&self) -> bool {
        self.finished
    }

    // ---- shares ------------------------------------------------------------

    /// Percent of a company a player holds.
    pub fn percent(&self, p: usize, c: usize) -> u32 {
        self.players[p].shares[c] as u32 * 10 + if self.corps[c].pres == p as u8 { 20 } else { 0 }
    }

    /// ShareHolder#num_shares_of: the president's certificate counts as two.
    pub fn num_shares(&self, p: usize, c: usize) -> u32 {
        self.percent(p, c) / 10
    }

    /// Percent the company holds of itself, redeemed shares included.
    pub fn ipo_percent(&self, c: usize) -> u32 {
        let k = &self.corps[c];
        (k.ipo + k.reserved) as u32 * 10 + if k.pres == IPO { 20 } else { 0 }
    }

    /// The player who is president, if any.
    pub fn owner(&self, c: usize) -> Option<usize> {
        let p = self.corps[c].pres;
        (p != IPO).then_some(p as usize)
    }

    pub fn price(&self, c: usize) -> u32 {
        let k = &self.corps[c];
        if k.has_price {
            MARKET[k.row as usize][k.col as usize] as u32
        } else {
            0
        }
    }

    /// Price of a share bought from the company: its par price, or the lowest par price
    /// before it has one (Corporation#min_price).
    pub fn par_price(&self, c: usize) -> u32 {
        let k = &self.corps[c];
        if k.ipoed || k.has_price {
            MARKET[k.par_row as usize][k.par_col as usize] as u32
        } else {
            min_par()
        }
    }

    /// Market type of the company's space: 0 normal, 1 par, 2 end of game, 3 unlimited.
    pub fn space_type(&self, c: usize) -> u8 {
        let k = &self.corps[c];
        if k.has_price {
            MARKET_TYPE[k.row as usize][k.col as usize]
        } else {
            0
        }
    }

    /// Gray: shares off the certificate limit, holdings past 60%, two buys a turn.
    pub fn unlimited(&self, c: usize) -> bool {
        self.space_type(c) == 3
    }

    pub fn cert_limit(&self) -> u32 {
        CERT_LIMIT[(self.nplayers == 4) as usize] as u32
    }

    /// Game::Base#num_certs: certificates counting toward the limit, privates included.
    pub fn num_certs(&self, p: usize) -> u32 {
        let mut n = 0;
        for c in 0..NCORPS {
            if self.unlimited(c) {
                continue;
            }
            n += self.players[p].shares[c] as u32 + (self.corps[c].pres == p as u8) as u32;
        }
        n + self
            .companies
            .iter()
            .filter(|co| co.owner == p as u8)
            .count() as u32
    }

    /// Game::Base#player_value.
    pub fn worth(&self, p: usize) -> i32 {
        let mut v = self.players[p].cash;
        for c in 0..NCORPS {
            if self.corps[c].ipoed {
                v += (self.num_shares(p, c) * self.price(c)) as i32;
            }
        }
        for (co, x) in self.companies.iter().enumerate() {
            if x.owner == p as u8 {
                v += COMPANY_VALUE[co] as i32;
            }
        }
        v
    }

    /// Corporation#floated?, which latches once true.
    pub fn check_float(&mut self, c: usize) {
        if !self.corps[c].floated && self.ipo_percent(c) <= 40 {
            self.corps[c].floated = true;
            // full capitalization: ten times par at once
            let par = self.par_price(c) as i32;
            self.corps[c].cash += par * 10;
        }
    }

    /// Players in seat order (the engine's possible_presidents), for the distance rule.
    fn seat_distance(&self, from: usize, to: usize) -> usize {
        let seats: Vec<usize> = (0..self.n())
            .map(|i| self.order[i] as usize)
            .filter(|&p| !self.players[p].bankrupt)
            .collect();
        let a = seats.iter().position(|&x| x == from).unwrap_or(0);
        let b = seats.iter().position(|&x| x == to).unwrap_or(0);
        if a < b { b - a } else { b + seats.len() - a }
    }

    /// The presidency check at the end of SharePool#transfer_shares, after `seller` (who may
    /// have been president) gave up shares or `buyer` gained them. Only ordinary 10% shares
    /// move in the callers; the president's certificate follows here.
    fn check_president(&mut self, c: usize, previous: Option<usize>, sold_pres: bool) {
        let n = self.n();
        let max = (0..n)
            .map(|p| self.percent_after_sale(p, c, previous, sold_pres))
            .max()
            .unwrap_or(0);
        let majority: Vec<usize> = (0..n)
            .filter(|&p| self.percent_after_sale(p, c, previous, sold_pres) == max && max > 0)
            .collect();
        let Some(prev) = previous else {
            // no president yet: shares bought before a par only move with the certificate
            return;
        };
        if !sold_pres && majority.contains(&prev) {
            return;
        }
        let candidates: Vec<usize> = majority
            .iter()
            .copied()
            .filter(|&p| self.percent_after_sale(p, c, previous, sold_pres) >= 20)
            .collect();
        let Some(&new) = candidates
            .iter()
            .min_by_key(|&&p| self.seat_distance(prev, p))
        else {
            return;
        };
        if new == prev {
            return;
        }
        // SharePool#change_president: two ordinary shares go back for the certificate
        if sold_pres {
            // the old president's certificate went to the market with the sale; the new
            // president swaps two shares into the market for it
            self.players[new].shares[c] -= 2;
            self.corps[c].market += 2;
        } else {
            self.players[new].shares[c] -= 2;
            self.players[prev].shares[c] += 2;
        }
        self.corps[c].pres = new as u8;
    }

    /// A player's percent, treating a certificate just sold to the market as gone.
    fn percent_after_sale(
        &self,
        p: usize,
        c: usize,
        seller: Option<usize>,
        sold_pres: bool,
    ) -> u32 {
        if sold_pres && Some(p) == seller {
            self.players[p].shares[c] as u32 * 10
        } else {
            self.percent(p, c)
        }
    }

    /// A player buys one ordinary share from the company or the market.
    pub fn buy_share(&mut self, p: usize, c: usize, from_market: bool) {
        let price = if from_market {
            self.price(c)
        } else {
            self.par_price(c)
        };
        self.players[p].cash -= price as i32;
        if from_market {
            self.corps[c].market -= 1;
        } else {
            self.corps[c].ipo -= 1;
        }
        self.players[p].shares[c] += 1;
        let prev = self.owner(c);
        self.check_president(c, prev, false);
        self.check_float(c);
    }

    /// A player sells `n` shares to the market (Game#sell_shares_and_change_price). If the
    /// player is president and sells more than their ordinary shares, the bundle includes
    /// the certificate: all of it if n is two more than the ordinary shares, half otherwise.
    pub fn sell_shares(&mut self, p: usize, c: usize, n: u32) {
        let price = self.price(c);
        self.players[p].cash += (price * n) as i32;
        let ordinary = self.players[p].shares[c] as u32;
        if n <= ordinary {
            self.players[p].shares[c] -= n as u8;
            self.corps[c].market += n as u8;
            let prev = self.owner(c);
            self.check_president(c, prev, false);
        } else {
            // the certificate goes with the bundle; a partial bundle leaves one share behind
            self.players[p].shares[c] = 0;
            self.corps[c].market += ordinary as u8;
            let keep = ordinary + 2 - n;
            self.check_president(c, Some(p), true);
            // SharePool#handle_partial: the old president takes one share back
            self.players[p].shares[c] += keep as u8;
            self.corps[c].market -= keep as u8;
        }
        for _ in 0..n {
            self.move_down(c);
        }
    }

    // ---- market ------------------------------------------------------------

    fn set_space(&mut self, c: usize, row: u8, col: u8) {
        let k = &mut self.corps[c];
        if k.has_price && k.row == row && k.col == col {
            return;
        }
        k.has_price = true;
        k.row = row;
        k.col = col;
        if MARKET_TYPE[row as usize][col as usize] == 2 {
            self.max_reached = true;
        }
        self.arrivals += 1;
        self.corps[c].arrival = self.arrivals;
    }

    fn exists(row: i32, col: i32) -> bool {
        row >= 0
            && (row as usize) < MARKET.len()
            && col >= 0
            && (col as usize) < MARKET_WIDTH[row as usize] as usize
    }

    pub fn move_up(&mut self, c: usize) {
        let (r, col) = (self.corps[c].row as i32, self.corps[c].col as i32);
        let r2 = if r > 0 { r - 1 } else { r };
        if Self::exists(r2, col) {
            self.set_space(c, r2 as u8, col as u8);
        }
    }

    pub fn move_down(&mut self, c: usize) {
        let (r, col) = (self.corps[c].row as i32, self.corps[c].col as i32);
        let r2 = if r + 1 < MARKET.len() as i32 {
            r + 1
        } else {
            r
        };
        if Self::exists(r2, col) {
            self.set_space(c, r2 as u8, col as u8);
        }
    }

    pub fn move_right(&mut self, c: usize) {
        let (r, col) = (self.corps[c].row as i32, self.corps[c].col as i32);
        if col + 1 >= MARKET_WIDTH[r as usize] as i32 {
            self.move_up(c);
        } else {
            self.set_space(c, r as u8, (col + 1) as u8);
        }
    }

    pub fn move_left(&mut self, c: usize) {
        let (r, col) = (self.corps[c].row as i32, self.corps[c].col as i32);
        if col > 0 && Self::exists(r, col - 1) {
            self.set_space(c, r as u8, (col - 1) as u8);
        } else {
            self.move_down(c);
        }
    }

    pub fn par(&mut self, c: usize, row: u8, col: u8) {
        self.corps[c].par_row = row;
        self.corps[c].par_col = col;
        self.set_space(c, row, col);
    }

    /// Place on the market space among companies there, for operating order.
    pub fn space_index(&self, c: usize) -> usize {
        let k = &self.corps[c];
        (0..NCORPS)
            .filter(|&o| {
                let x = &self.corps[o];
                o != c && x.has_price && x.row == k.row && x.col == k.col && x.arrival < k.arrival
            })
            .count()
    }

    /// Corporation#sort_order_key, for operating order.
    pub fn sort_key(&self, c: usize) -> (i32, i32, i32, usize, &'static str) {
        let k = &self.corps[c];
        (
            -(self.price(c) as i32),
            -(k.col as i32),
            k.row as i32,
            self.space_index(c),
            CORP_NAMES[c],
        )
    }

    /// game.corporations: the late two join when the 5+1 train is bought.
    pub fn corporations(&self) -> impl Iterator<Item = usize> {
        let n = if self.late_available {
            NCORPS
        } else {
            NCORPS - 2
        };
        0..n
    }
}

impl State {
    // ---- cities ------------------------------------------------------------

    /// City indexes on a hex's tile.
    pub fn cities(&self, h: usize) -> std::ops::Range<usize> {
        0..TILES[self.hexes[h].tile as usize].cities.len()
    }

    pub fn slots(&self, h: usize, i: usize) -> usize {
        TILES[self.hexes[h].tile as usize].cities[i].slots as usize
    }

    /// City#get_slot: the company's reserved slot, or the first slot neither tokened nor
    /// reserved.
    pub fn get_slot(&self, h: usize, i: usize, c: usize) -> Option<usize> {
        let hs = &self.hexes[h];
        if let Some(r) = hs.res[i].iter().position(|&x| x == c as u8) {
            return Some(r);
        }
        (0..self.slots(h, i)).find(|&j| hs.tokens[i][j] == NONE && hs.res[i][j] == NONE)
    }

    pub fn tokened_by(&self, h: usize, i: usize, c: usize) -> bool {
        self.hexes[h].tokens[i].contains(&(c as u8))
    }

    /// City#available_slots.
    pub fn available_slots(&self, h: usize, i: usize) -> usize {
        let hs = &self.hexes[h];
        (0..self.slots(h, i))
            .filter(|&j| hs.tokens[i][j] == NONE && hs.res[i][j] == NONE)
            .count()
    }

    /// Tile#token_blocked_by_reservation? (reservations never block outright here).
    pub fn blocked_by_reservation(&self, h: usize, c: usize) -> bool {
        let others = self.hexes[h]
            .tile_res
            .iter()
            .filter(|&&x| x != NONE && x != c as u8)
            .count();
        if self.hexes[h].tile_res.iter().all(|&x| x == NONE) {
            return false;
        }
        others
            >= self
                .cities(h)
                .map(|i| self.available_slots(h, i))
                .sum::<usize>()
    }

    /// City#tokenable? with free: true and the company's unused tokens.
    pub fn city_tokenable_free(&self, h: usize, i: usize, c: usize) -> bool {
        if !self.has_unused_token(c) || self.get_slot(h, i, c).is_none() {
            return false;
        }
        if self.cities(h).any(|j| self.tokened_by(h, j, c)) {
            return false;
        }
        self.hexes[h].res[i].contains(&(c as u8)) || !self.blocked_by_reservation(h, c)
    }

    pub fn has_unused_token(&self, c: usize) -> bool {
        let k = &self.corps[c];
        k.tok_hex[..k.ntokens as usize].contains(&NONE)
    }

    /// City#add_reservation! at a slot: the engine inserts, shifting later entries.
    pub fn insert_reservation(&mut self, h: usize, i: usize, slot: usize, c: usize) {
        let r = &mut self.hexes[h].res[i];
        for j in (slot + 1..3).rev() {
            r[j] = r[j - 1];
        }
        r[slot] = c as u8;
    }

    /// Tile#add_reservation!(entity, city, nil, reserve_city).
    pub fn add_reservation(&mut self, h: usize, city: Option<usize>, reserve_city: bool, c: usize) {
        let ncities = self.cities(h).len();
        let city = if ncities == 1 && reserve_city {
            Some(0)
        } else {
            city
        };
        if let Some(i) = city
            && let Some(slot) = self.get_slot(h, i, c) {
                self.insert_reservation(h, i, slot, c);
                return;
            }
        let tr = &mut self.hexes[h].tile_res;
        let k = tr.iter().position(|&x| x == NONE).unwrap();
        tr[k] = c as u8;
    }

    /// G1894::Game#late_corporation_home_hex.
    pub fn set_late_home(&mut self, c: usize, h: usize) {
        self.corps[c].home = h as u8;
        let color = TILES[self.hexes[h].tile as usize].color;
        if h as u8 == PARIS_HEX {
            self.add_reservation(h, Some(1), true, c);
        } else if color != 3 || h as u8 == BRUXELLES_HEX || h as u8 == LILLE_HEX {
            self.add_reservation(h, Some(0), true, c);
        } else {
            let t0 = self.city_tokenable(h, 0, c);
            let t1 = self.city_tokenable(h, 1, c);
            match (t0, t1) {
                (true, false) => self.add_reservation(h, Some(0), true, c),
                (false, true) => self.add_reservation(h, Some(1), true, c),
                _ => self.add_reservation(h, None, false, c),
            }
        }
    }

    /// City#tokenable? paying for the next token.
    pub fn city_tokenable(&self, h: usize, i: usize, c: usize) -> bool {
        self.city_tokenable_free(h, i, c)
    }
}

/// The lowest par price on the market.
pub fn min_par() -> u32 {
    par_spaces()
        .map(|(r, c)| MARKET[r][c] as u32)
        .min()
        .unwrap()
}

/// Par spaces as (row, column).
pub fn par_spaces() -> impl Iterator<Item = (usize, usize)> {
    (0..MARKET.len())
        .flat_map(|r| (0..MARKET_WIDTH[r] as usize).map(move |c| (r, c)))
        .filter(|&(r, c)| MARKET_TYPE[r][c] == 1)
}
