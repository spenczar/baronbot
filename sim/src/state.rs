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
    /// trains owned, by kind, in the order bought
    pub trains: [u8; 4],
    pub ntrains: u8,
    /// which copy of its kind each train is (Train#index), which decides the one sold
    pub tidx: [u8; 4],
    /// bit i: trains[i] has run this operating round
    pub ran: u8,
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
    /// its special ability (LRC's lay, a teleport, LS's token): UNUSED, USED or GONE
    pub ability: u8,
}

pub const UNUSED: u8 = 0;
pub const USED: u8 = 1;
pub const GONE: u8 = 2;

#[derive(Clone, Copy, Debug)]
pub struct HexState {
    pub tile: u8,
    pub rot: u8,
    /// tokens by city and slot: a corporation or NONE
    pub tokens: [[u8; 4]; 2],
    /// slots in each city: the tile's, plus any a token was squeezed into
    pub nslots: [u8; 2],
    /// city reservations by slot position, as the engine's arrays, and their lengths
    pub res: [[u8; 4]; 2],
    pub nres: [u8; 2],
    /// reservations for the whole tile, before a company picks a city
    pub tile_res: [u8; 2],
}

/// Whether two maps have the same track and tokens: every hex's tile, rotation, tokens and
/// slots, which is all that routes and graphs read. Caches of them ask this often, and it
/// goes through every hex without stopping at the first difference, which is quicker than
/// stopping.
pub fn same_track(a: &[HexState; NHEXES], b: &[HexState; NHEXES]) -> bool {
    let mut diff = 0;
    for (x, y) in a.iter().zip(b) {
        for i in 0..2 {
            diff |= u32::from_le_bytes(x.tokens[i]) ^ u32::from_le_bytes(y.tokens[i]);
        }
        diff |= u32::from_le_bytes([x.tile, x.rot, x.nslots[0], x.nslots[1]])
            ^ u32::from_le_bytes([y.tile, y.rot, y.nslots[0], y.nslots[1]]);
    }
    diff == 0
}

/// A token waiting for its city: whose, where, and which of the company's tokens.
#[derive(Clone, Copy, Debug)]
pub struct Pending {
    pub corp: u8,
    pub hex: u8,
    pub token: u8,
}

/// What one company's operating turn has done so far (the steps' round state).
#[derive(Clone, Copy, Debug)]
pub struct Turn {
    /// bit per step that has passed (operating.rs numbers the steps)
    pub passed: u32,
    /// tiles laid, whether one was an upgrade, and where
    pub laid: u8,
    pub upgraded: bool,
    pub laid_hexes: [u8; 4],
    pub tokened: bool,
    /// the revenue run this turn, if the company ran
    pub ran: bool,
    pub revenue: u16,
    /// tokens waiting for a city, placed by the home token step
    pub pending: [Pending; 2],
    pub npending: u8,
    /// a teleport private that has just laid track and may place a token
    pub teleported: u8,
    /// a train was traded in this turn
    pub exchanged: bool,
    /// price of the last share the president sold to buy a train, or 0
    pub sold_price: u16,
}

#[derive(Clone, Copy)]
pub struct State {
    pub nplayers: u8,
    /// the French company whose president's certificate starts in a private
    pub major: u8,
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
    pub bids: [[u32; MAX_PLAYERS]; NCOMPANIES],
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

    // operating rounds
    pub or: Turn,
    /// tokens lifted off a city that split into two, waiting to go back: G1894's saved tokens
    pub saved: [Pending; 4],
    pub nsaved: u8,
    pub saved_hex: u8,
    /// ferry markers left at A12
    pub ferries: u8,
    /// D trains sold so far: they never run out, so the depot count says nothing
    pub d_sold: u8,
    /// a D train was bought: the next set of operating rounds is the last
    pub last_set: bool,
    /// in the last set, track and token steps are skipped
    pub skip_track: bool,
    /// the turn after which the game ends, once the last phase starts
    pub final_turn: u8,
}

impl Pending {
    pub const NONE: Pending = Pending {
        corp: NONE,
        hex: NONE,
        token: NONE,
    };
}

impl Turn {
    pub const fn new() -> Turn {
        Turn {
            passed: 0,
            laid: 0,
            upgraded: false,
            laid_hexes: [NONE; 4],
            tokened: false,
            ran: false,
            revenue: 0,
            pending: [Pending::NONE; 2],
            npending: 0,
            teleported: NONE,
            exchanged: false,
            sold_price: 0,
        }
    }
}

impl Default for Turn {
    fn default() -> Self {
        Self::new()
    }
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
            tidx: [0; 4],
            ran: 0,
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
            tokens: [[NONE; 4]; 2],
            nslots: [0; 2],
            res: [[NONE; 4]; 2],
            nres: [0; 2],
            tile_res: [NONE; 2],
        }; NHEXES];
        for (h, hs) in hexes.iter_mut().enumerate() {
            let t = map::preprinted(h);
            hs.tile = t as u8;
            for (i, city) in TILES[t].cities.iter().enumerate() {
                hs.nslots[i] = city.slots;
            }
        }
        let mut s = State {
            nplayers: n as u8,
            major: setup.major,
            players: [player; MAX_PLAYERS],
            order: [0, 1, 2, 3],
            corps: [corp; NCORPS],
            companies: [Company {
                owner: NONE,
                closed: false,
                discount: 0,
                ability: UNUSED,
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
            or: Turn::new(),
            saved: [Pending::NONE; 4],
            nsaved: 0,
            saved_hex: NONE,
            ferries: FERRY_MARKERS,
            d_sold: 0,
            last_set: false,
            skip_track: false,
            final_turn: 0,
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
                s.insert_reservation(h as usize, 0, 0, c);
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

    /// Game::Base#process_action: a round that finishes in turn 100 or later ends the game
    /// unfinished (:dnf) instead of starting the next round. Only very passive play gets
    /// there.
    pub fn out_of_turns(&self) -> bool {
        self.turn >= 100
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
    pub fn corporations(&self) -> impl Iterator<Item = usize> + use<> {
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
        self.hexes[h].nslots[i] as usize
    }

    fn reservation(&self, h: usize, i: usize, j: usize) -> u8 {
        let hs = &self.hexes[h];
        if j < hs.nres[i] as usize {
            hs.res[i][j]
        } else {
            NONE
        }
    }

    /// City#find_reservation.
    pub fn find_reservation(&self, h: usize, i: usize, c: usize) -> Option<usize> {
        let hs = &self.hexes[h];
        hs.res[i][..hs.nres[i] as usize]
            .iter()
            .position(|&x| x == c as u8)
    }

    /// The first slot neither tokened nor reserved.
    fn open_slot(&self, h: usize, i: usize) -> Option<usize> {
        (0..self.slots(h, i))
            .find(|&j| self.hexes[h].tokens[i][j] == NONE && self.reservation(h, i, j) == NONE)
    }

    /// City#get_slot: the company's reserved slot, or the first slot neither tokened nor
    /// reserved.
    pub fn get_slot(&self, h: usize, i: usize, c: usize) -> Option<usize> {
        self.find_reservation(h, i, c)
            .or_else(|| self.open_slot(h, i))
    }

    /// City#get_slot with cheater: the first open slot, or a new one past the end.
    pub fn cheater_slot(&self, h: usize, i: usize) -> usize {
        self.open_slot(h, i).unwrap_or(self.slots(h, i))
    }

    pub fn tokened_by(&self, h: usize, i: usize, c: usize) -> bool {
        self.hexes[h].tokens[i][..self.slots(h, i)].contains(&(c as u8))
    }

    /// City#available_slots.
    pub fn available_slots(&self, h: usize, i: usize) -> usize {
        (0..self.slots(h, i))
            .filter(|&j| self.hexes[h].tokens[i][j] == NONE && self.reservation(h, i, j) == NONE)
            .count()
    }

    /// Tile#token_blocked_by_reservation? (reservations never block outright here).
    pub fn blocked_by_reservation(&self, h: usize, c: usize) -> bool {
        let tr = &self.hexes[h].tile_res;
        if tr.iter().all(|&x| x == NONE) {
            return false;
        }
        let others = tr.iter().filter(|&&x| x != NONE && x != c as u8).count();
        others
            >= self
                .cities(h)
                .map(|i| self.available_slots(h, i))
                .sum::<usize>()
    }

    /// City#tokenable? with free: true and the company's unused tokens.
    pub fn city_tokenable_free(&self, h: usize, i: usize, c: usize) -> bool {
        self.has_unused_token(c) && self.tokenable_with(h, i, c)
    }

    /// City#tokenable? for one token the company holds, ignoring its price.
    pub fn tokenable_with(&self, h: usize, i: usize, c: usize) -> bool {
        if self.get_slot(h, i, c).is_none() {
            return false;
        }
        if self.cities(h).any(|j| self.tokened_by(h, j, c)) {
            return false;
        }
        self.find_reservation(h, i, c).is_some() || !self.blocked_by_reservation(h, c)
    }

    pub fn has_unused_token(&self, c: usize) -> bool {
        self.next_token(c).is_some()
    }

    /// Operator#next_token: the first token not on the map.
    pub fn next_token(&self, c: usize) -> Option<usize> {
        let k = &self.corps[c];
        k.tok_hex[..k.ntokens as usize]
            .iter()
            .position(|&x| x == NONE)
    }

    /// City#add_reservation! at a slot: Array#insert, which shifts later entries and pads
    /// with nil past the end.
    pub fn insert_reservation(&mut self, h: usize, i: usize, slot: usize, c: usize) {
        let hs = &mut self.hexes[h];
        let n = hs.nres[i] as usize;
        if slot >= n {
            hs.res[i][n..slot].fill(NONE);
            hs.res[i][slot] = c as u8;
            hs.nres[i] = slot as u8 + 1;
        } else {
            for j in (slot + 1..=n).rev() {
                hs.res[i][j] = hs.res[i][j - 1];
            }
            hs.res[i][slot] = c as u8;
            hs.nres[i] = n as u8 + 1;
        }
    }

    /// City#add_reservation! without a slot: appended.
    pub fn push_reservation(&mut self, h: usize, i: usize, c: usize) {
        let n = self.hexes[h].nres[i] as usize;
        self.insert_reservation(h, i, n, c);
    }

    /// City#remove_reservation!: the entry becomes nil, keeping the array's length.
    pub fn remove_reservation(&mut self, h: usize, i: usize, c: usize) {
        if let Some(j) = self.find_reservation(h, i, c) {
            self.hexes[h].res[i][j] = NONE;
        }
    }

    /// Tile#reservations.delete.
    pub fn remove_tile_reservation(&mut self, h: usize, c: usize) {
        let tr = &mut self.hexes[h].tile_res;
        let kept: Vec<u8> = tr
            .iter()
            .copied()
            .filter(|&x| x != NONE && x != c as u8)
            .collect();
        *tr = [NONE; 2];
        tr[..kept.len()].copy_from_slice(&kept);
    }

    pub fn push_tile_reservation(&mut self, h: usize, c: usize) {
        let tr = &mut self.hexes[h].tile_res;
        let k = tr.iter().position(|&x| x == NONE).unwrap();
        tr[k] = c as u8;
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
            && let Some(slot) = self.get_slot(h, i, c)
        {
            self.insert_reservation(h, i, slot, c);
            return;
        }
        self.push_tile_reservation(h, c);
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

    /// City#tokenable? paying for the cheapest unused token.
    pub fn city_tokenable(&self, h: usize, i: usize, c: usize) -> bool {
        match self.next_token(c) {
            Some(t) => {
                self.corps[c].tok_price[t] as i32 <= self.corps[c].cash
                    && self.tokenable_with(h, i, c)
            }
            None => false,
        }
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
