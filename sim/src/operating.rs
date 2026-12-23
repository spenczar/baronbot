//! Operating rounds: Engine::Round::Operating and the steps G1894::Game#operating_round
//! lists, in the same order. A step is active, blocks, and offers actions to an entity the
//! way the engine's does; the active step is the first that is active and blocking.

use crate::data::*;
use crate::graph::CONNECTED;
use crate::moves::{Kind, Move};
use crate::state::*;

// Steps, in G1894::Game#operating_round order.
const BANKRUPT: usize = 0;
const SPECIAL_TRACK: usize = 1;
const SPECIAL_TOKEN: usize = 2;
const ASSIGN: usize = 3;
const BUY_COMPANY: usize = 4;
const SPECIAL_BUY: usize = 5;
const HOME_TOKEN: usize = 6;
const REDEEM: usize = 7;
const TRACK: usize = 8;
const TOKEN: usize = 9;
const ROUTE: usize = 10;
const DIVIDEND: usize = 11;
const DISCARD: usize = 12;
const BUY_TRAIN: usize = 13;
const BUY_COMPANY_BLOCKING: usize = 14;
const UPDATE_TOKENS: usize = 15;
const NSTEPS: usize = 16;

// Action types a step offers.
const A_PASS: u32 = 1;
const A_LAY: u32 = 2;
const A_TOKEN: u32 = 4;
const A_BUY_SHARES: u32 = 8;
const A_SELL_SHARES: u32 = 16;
const A_RUN: u32 = 32;
const A_DIVIDEND: u32 = 64;
const A_DISCARD: u32 = 128;
const A_BUY_TRAIN: u32 = 256;
const A_BUY_COMPANY: u32 = 512;
const A_SPECIAL_BUY: u32 = 1024;
const A_BANKRUPT: u32 = 2048;

/// Who acts.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ent {
    Corp(usize),
    Company(usize),
    Player(usize),
}

/// What a private's special ability is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Special {
    TileLay,
    Teleport,
}

const D: usize = NTRAINS - 1;

impl State {
    // ---- the round ---------------------------------------------------------

    /// Round::Operating#setup.
    pub(crate) fn start_operating(&mut self, n: u8) {
        self.round = Round::Operating;
        self.round_num = n;
        self.payout_companies();
        let mut list: Vec<usize> = self
            .corporations()
            .filter(|&c| self.corps[c].floated)
            .collect();
        list.sort_by_key(|&c| self.sort_key(c));
        for (i, &c) in list.iter().enumerate() {
            self.entities[i] = c as u8;
            self.corps[c].ran = 0;
        }
        self.nentities = list.len() as u8;
        self.entity_index = 0;
        self.or = Turn::new();
        if self.nentities > 0 {
            self.begin_turn();
        }
        if self.active_step().is_none() {
            self.finish_operating();
        }
    }

    /// The company whose operating turn it is.
    pub fn operator(&self) -> usize {
        self.entities[self.entity_index as usize] as usize
    }

    /// Round::Operating#start_operating.
    fn begin_turn(&mut self) {
        let c = self.operator();
        self.place_home_token(c);
        self.skip_steps();
        if self.note_active_step().is_none() {
            self.next_entity();
        }
    }

    /// Round::Operating#next_entity!.
    fn next_entity(&mut self) {
        if self.entity_index + 1 >= self.nentities {
            return;
        }
        self.entity_index += 1;
        // Step#unpass! and #setup for every step
        let saved_teleport = self.or.teleported;
        self.or = Turn::new();
        // SpecialToken's teleported is round state that no setup resets
        self.or.teleported = saved_teleport;
        self.begin_turn();
    }

    /// The round is over: the next one, or the end of the game (Game::Base#next_round! and
    /// #end_now?).
    fn finish_operating(&mut self) {
        if self.finished {
            return;
        }
        let last_in_set = self.round_num >= self.ors;
        if self.final_turn != 0 && last_in_set && self.turn == self.final_turn
            || self.out_of_turns()
        {
            self.finished = true;
            return;
        }
        if !last_in_set {
            self.start_operating(self.round_num + 1);
        } else {
            self.turn += 1;
            self.start_stock();
        }
    }

    // ---- steps -------------------------------------------------------------

    fn passed(&self, s: usize) -> bool {
        self.or.passed & (1 << s) != 0
    }

    fn pass_step(&mut self, s: usize) {
        self.or.passed |= 1 << s;
        if s == BUY_TRAIN {
            self.or.sold_price = 0;
        }
    }

    /// Game#ability_blocking_step, which decides when abilities may be used.
    fn timing_step(&self) -> Option<usize> {
        [TRACK, TOKEN, ROUTE, DIVIDEND, BUY_TRAIN]
            .into_iter()
            .find(|&s| !self.passed(s))
    }

    fn step_active(&self, s: usize) -> bool {
        match s {
            HOME_TOKEN => self.or.npending > 0,
            UPDATE_TOKENS => self.nsaved > 0,
            DISCARD => self.crowded().is_some(),
            _ => !self.passed(s),
        }
    }

    fn step_blocks(&self, s: usize) -> bool {
        match s {
            BANKRUPT | SPECIAL_TRACK | BUY_COMPANY | SPECIAL_BUY => false,
            SPECIAL_TOKEN => self.teleport_can_token(),
            _ => true,
        }
    }

    fn step_entity(&self, s: usize) -> Ent {
        match s {
            HOME_TOKEN => Ent::Corp(self.or.pending[0].corp as usize),
            UPDATE_TOKENS => Ent::Corp(self.saved_sorted()[0].corp as usize),
            DISCARD => Ent::Corp(self.crowded().unwrap()),
            SPECIAL_TOKEN if self.or.teleported != NONE => {
                Ent::Company(self.or.teleported as usize)
            }
            _ => Ent::Corp(self.operator()),
        }
    }

    /// Step#actions(entity).
    fn step_actions(&self, s: usize, e: Ent) -> u32 {
        let op = Ent::Corp(self.operator());
        match s {
            BANKRUPT => {
                if e == op {
                    A_BANKRUPT
                } else {
                    0
                }
            }
            SPECIAL_TRACK => match e {
                Ent::Company(co) if self.special_track(co).is_some() => A_LAY | A_PASS,
                _ => 0,
            },
            SPECIAL_TOKEN => match e {
                Ent::Company(co)
                    if self.special_token(co) && self.has_unused_token(self.company_corp(co)) =>
                {
                    A_TOKEN
                        | if self.or.teleported == co as u8 {
                            A_PASS
                        } else {
                            0
                        }
                }
                _ => 0,
            },
            ASSIGN => 0,
            BUY_COMPANY => match e {
                Ent::Corp(c) if e == op && self.can_buy_company(c) => A_BUY_COMPANY,
                _ => 0,
            },
            SPECIAL_BUY => match e {
                Ent::Corp(c) if e == op && self.can_buy_ferry(c) => A_SPECIAL_BUY,
                _ => 0,
            },
            HOME_TOKEN => {
                if e == Ent::Corp(self.or.pending[0].corp as usize) {
                    A_TOKEN
                } else {
                    0
                }
            }
            REDEEM => match e {
                Ent::Corp(c) if e == op && !self.starting_corp(c) => {
                    let mut a = 0;
                    if !self.redeemable(c).is_empty() {
                        a |= A_BUY_SHARES;
                    }
                    if self.issuable(c) {
                        a |= A_SELL_SHARES;
                    }
                    if a != 0 {
                        a |= A_PASS;
                    }
                    a
                }
                _ => 0,
            },
            TRACK => match e {
                Ent::Corp(c) if e == op && !self.skip_track && self.can_lay_tile(c) => {
                    A_LAY | A_PASS
                }
                _ => 0,
            },
            TOKEN => match e {
                Ent::Corp(c) if e == op && !self.skip_track && self.can_place_token(c) => {
                    A_TOKEN | A_PASS
                }
                _ => 0,
            },
            ROUTE => match e {
                Ent::Corp(c) if e == op && self.runnable(c) != 0 && self.route_info(c) => A_RUN,
                _ => 0,
            },
            DIVIDEND => {
                if e == op && self.or.revenue > 0 {
                    A_DIVIDEND
                } else {
                    0
                }
            }
            DISCARD => match e {
                Ent::Corp(c) if self.over_limit(c) => A_DISCARD,
                _ => 0,
            },
            BUY_TRAIN => match e {
                Ent::Corp(c) if e == op => {
                    if self.must_buy_train(c) {
                        A_SELL_SHARES | A_BUY_TRAIN
                    } else if self.can_buy_train(c) {
                        A_BUY_TRAIN | A_PASS
                    } else {
                        0
                    }
                }
                Ent::Player(p) if self.owner(self.operator()) == Some(p) => A_SELL_SHARES,
                _ => 0,
            },
            BUY_COMPANY_BLOCKING => match e {
                Ent::Corp(c) if e == op && self.can_buy_company(c) => A_BUY_COMPANY | A_PASS,
                Ent::Corp(c) if self.has_active_ability(c) => A_PASS,
                _ => 0,
            },
            UPDATE_TOKENS => {
                if e == self.step_entity(UPDATE_TOKENS) {
                    A_TOKEN
                } else {
                    0
                }
            }
            _ => unreachable!(),
        }
    }

    fn current_actions(&self, s: usize) -> u32 {
        self.step_actions(s, self.step_entity(s))
    }

    fn blocking(&self, s: usize) -> bool {
        self.step_blocks(s) && self.current_actions(s) != 0
    }

    /// Round::Base#active_step.
    fn active_step(&self) -> Option<usize> {
        if self.nentities == 0 {
            return None;
        }
        (0..NSTEPS).find(|&s| self.step_active(s) && self.blocking(s))
    }

    /// Round::Base#actions_for.
    fn actions_for(&self, e: Ent) -> u32 {
        let mut a = 0;
        for s in 0..NSTEPS {
            if !self.step_active(s) {
                continue;
            }
            a |= self.step_actions(s, e);
            if self.blocking(s) {
                break;
            }
        }
        a
    }

    /// Round::Base#skip_steps.
    fn skip_steps(&mut self) {
        for s in 0..NSTEPS {
            if !self.step_active(s) || !self.step_blocks(s) {
                continue;
            }
            let e = self.step_entity(s);
            self.note_step(s, e);
            if self.blocking(s) {
                break;
            }
            if s == DIVIDEND {
                self.dividend(false);
            } else {
                self.pass_step(s);
            }
        }
    }

    // ---- the questions each position asks the graph (cache.rs) -----------------

    /// The graph questions Step#actions(e) asks for step `s`, filling the caches.
    fn note_step(&mut self, s: usize, e: Ent) {
        let op = self.operator();
        match (s, e) {
            // SpecialBuy#buyable_items asks can_buy_ferry_marker? of whoever it is given
            (SPECIAL_BUY, Ent::Corp(c)) => {
                if self.ferries > 0
                    && !self.corps[c].ferry
                    && self.corps[c].cash >= self.ferry_cost(c)
                {
                    self.fill_connected(c);
                }
            }
            (TOKEN, Ent::Corp(c)) if c == op && !self.skip_track && self.may_place_token(c) => {
                self.fill_can_token(c)
            }
            (ROUTE, Ent::Corp(c)) if c == op && self.runnable(c) != 0 => self.fill_route_info(c),
            // Game::Base#must_buy_train?
            (BUY_TRAIN, Ent::Corp(c)) if c == op && self.corps[c].ntrains == 0 => {
                self.fill_route_info(c)
            }
            _ => {}
        }
    }

    /// Round::Base#active_step, filling the caches as it asks.
    fn note_active_step(&mut self) -> Option<usize> {
        if self.nentities == 0 {
            return None;
        }
        for s in 0..NSTEPS {
            if self.step_active(s) && self.step_blocks(s) {
                let e = self.step_entity(s);
                self.note_step(s, e);
                if self.current_actions(s) != 0 {
                    return Some(s);
                }
            }
        }
        None
    }

    /// Round::Base#actions_for, filling the caches as it asks.
    fn note_actions_for(&mut self, e: Ent) -> u32 {
        let mut a = 0;
        for s in 0..NSTEPS {
            if !self.step_active(s) {
                continue;
            }
            self.note_step(s, e);
            a |= self.step_actions(s, e);
            if self.step_blocks(s) {
                let cur = self.step_entity(s);
                self.note_step(s, cur);
                if self.current_actions(s) != 0 {
                    break;
                }
            }
        }
        a
    }

    /// The graph questions Oracle#legal asks here, so that the caches fill as they did
    /// when the trace was written. Every position in a trace had its moves listed before
    /// one was played.
    fn note_queries(&mut self) {
        let Some(s) = self.note_active_step() else {
            return;
        };
        let e = self.step_entity(s);
        let can = self.note_actions_for(e);
        if s == HOME_TOKEN || s == UPDATE_TOKENS {
            return;
        }
        // Oracle#ability for each private the company owns, or the private acting
        for co in 0..NCOMPANIES {
            let mine = match e {
                Ent::Corp(c) => self.companies[co].owner == BY_CORP + c as u8,
                Ent::Company(x) => x == co,
                Ent::Player(_) => false,
            };
            if !mine {
                continue;
            }
            let a = self.note_actions_for(Ent::Company(co));
            if a & A_LAY != 0 && matches!(self.special_track(co), Some(Special::TileLay)) {
                self.fill_connected(self.company_corp(co));
            }
        }
        let Ent::Corp(c) = e else {
            return;
        };
        match s {
            TRACK if self.tile_lay_allowed().is_some() => self.fill_connected(c),
            TOKEN if can & A_TOKEN != 0 => {
                if let Some(tok) = self.next_token(c)
                    && self.corps[c].tok_price[tok] as i32 <= self.corps[c].cash
                {
                    self.fill_tokenable_cities(c);
                }
            }
            _ => {}
        }
    }

    /// Who acts now and the kind of decision, for the state text.
    pub(crate) fn operating_turn(&self) -> (Ent, &'static str) {
        let Some(s) = self.active_step() else {
            return (Ent::Corp(self.operator()), "?");
        };
        let kind = match s {
            SPECIAL_TOKEN => "teleport_token",
            BUY_COMPANY | BUY_COMPANY_BLOCKING => "private",
            HOME_TOKEN => "home_token",
            REDEEM => "capital",
            TRACK => "track",
            TOKEN => "token",
            ROUTE => "run",
            DIVIDEND => "dividend",
            DISCARD => "discard",
            BUY_TRAIN => "train",
            UPDATE_TOKENS => "replace_token",
            _ => "?",
        };
        (self.step_entity(s), kind)
    }

    // ---- legal moves (Oracle#operating) --------------------------------------

    pub(crate) fn operating_legal(&self, buf: &mut Vec<Move>) {
        let Some(s) = self.active_step() else {
            return;
        };
        let e = self.step_entity(s);
        if s == HOME_TOKEN || s == UPDATE_TOKENS {
            self.replace_moves(s, buf);
            return;
        }
        let can = self.actions_for(e);
        if let Ent::Corp(c) = e {
            if can & A_SPECIAL_BUY != 0 && self.can_buy_ferry(c) {
                buf.push(Move::new(Kind::Ferry, 0, 0, 0));
            }
            if can & A_BUY_COMPANY != 0 {
                self.private_moves(c, buf);
            }
            for co in 0..NCOMPANIES {
                if self.companies[co].owner == BY_CORP + c as u8 {
                    self.ability_moves(e, co, buf);
                }
            }
        }
        if let Ent::Company(co) = e {
            self.ability_moves(e, co, buf);
        }
        if let Ent::Corp(c) = e {
            match s {
                REDEEM => {
                    if can & A_BUY_SHARES != 0 {
                        for n in self.redeemable(c) {
                            buf.push(Move::new(Kind::Redeem, n as u8, 0, 0));
                        }
                    }
                    if can & A_SELL_SHARES != 0 && self.issuable(c) {
                        buf.push(Move::new(Kind::Reissue, 0, 0, 0));
                    }
                }
                TRACK => self.lay_moves(c, buf),
                TOKEN => self.token_moves(c, buf),
                ROUTE => buf.push(Move::new(Kind::Run, 0, 0, 0).range(0, self.best_revenue(c))),
                DIVIDEND => {
                    buf.push(Move::new(Kind::Pay, 0, 0, 0));
                    buf.push(Move::new(Kind::Hold, 0, 0, 0));
                }
                BUY_TRAIN => self.train_moves(c, buf),
                DISCARD => {
                    let k = &self.corps[c];
                    let mut seen = 0u32;
                    for &t in &k.trains[..k.ntrains as usize] {
                        if seen & (1 << t) == 0 {
                            seen |= 1 << t;
                            buf.push(Move::new(Kind::Discard, t, 0, 0));
                        }
                    }
                }
                _ => {}
            }
        }
        if can & A_PASS != 0 && !buf.contains(&Move::pass()) {
            buf.push(Move::pass());
        }
    }

    /// Oracle#replace: a token that must go back on a split tile, or a home token.
    fn replace_moves(&self, s: usize, buf: &mut Vec<Move>) {
        let (corp, hex, token) = if s == HOME_TOKEN {
            let p = self.or.pending[0];
            (p.corp as usize, p.hex as usize, p.token as usize)
        } else {
            let p = self.saved_sorted()[0];
            (p.corp as usize, p.hex as usize, p.token as usize)
        };
        // Oracle#stuck?: both homes of a two-home company turned brown, and the engine
        // queued one token for both
        if self.corps[corp].tok_hex[token] != NONE {
            return;
        }
        for i in self.cities(hex) {
            if s == HOME_TOKEN && !self.tokenable_with(hex, i, corp) {
                continue;
            }
            buf.push(Move::new(Kind::Token, hex as u8, i as u8, 0));
        }
    }

    fn private_moves(&self, c: usize, buf: &mut Vec<Move>) {
        for co in self.purchasable_companies(c) {
            let lo = COMPANY_VALUE[co].div_ceil(2) as i32;
            let hi = (COMPANY_VALUE[co] as i32 * 2).min(self.corps[c].cash);
            if lo <= hi {
                buf.push(Move::new(Kind::Private, co as u8, 0, 0).range(lo as u32, hi as u32));
            }
        }
    }

    /// Oracle#ability: LRC's extra tile, a teleport, the London token.
    fn ability_moves(&self, e: Ent, co: usize, buf: &mut Vec<Move>) {
        let can = self.actions_for(Ent::Company(co));
        let corp = self.company_corp(co);
        if can & A_LAY != 0 {
            match self.special_track(co) {
                Some(Special::TileLay) => {
                    let g = self.connected(corp);
                    for (h, &edges) in g.hexes.iter().enumerate() {
                        if edges & CONNECTED == 0 || self.blocked_hex(h, Ent::Company(co)) {
                            continue;
                        }
                        if self.upgrade_cost(h) + LRC_COST as i32 > self.corps[corp].cash {
                            continue;
                        }
                        let near = edges & 0x3f;
                        for &t in LRC_TILES.iter() {
                            let t = t as usize;
                            if !self.special_tile_ok(h, t, false) {
                                continue;
                            }
                            for r in 0..6 {
                                // the new track has to join the company's own once it is down
                                if self.tracker_rotation_ok(h, t, r, crate::graph::neighbor_mask(h))
                                    && crate::map::exits(t, r) & near != 0
                                {
                                    buf.push(
                                        Move::new(Kind::Lay, t as u8, r, h as u8).by(co as u8),
                                    );
                                }
                            }
                        }
                    }
                }
                Some(Special::Teleport) => {
                    let h = COMPANY_TELEPORT[co] as usize;
                    if let Some((lay, upgrade, no_reuse)) = self.tile_lay_allowed()
                        && !(no_reuse && self.laid_here(h))
                        && (if self.is_white(h) { lay } else { upgrade })
                        && !self.blocked_hex(h, Ent::Company(co))
                        && self.upgrade_cost(h) <= self.corps[corp].cash
                    {
                        for &t in TELEPORT_TILES.iter() {
                            let t = t as usize;
                            if !self.special_tile_ok(h, t, false) {
                                continue;
                            }
                            for r in 0..6 {
                                if self.tracker_rotation_ok(h, t, r, crate::graph::neighbor_mask(h))
                                {
                                    buf.push(
                                        Move::new(Kind::Lay, t as u8, r, h as u8).by(co as u8),
                                    );
                                }
                            }
                        }
                    }
                }
                None => {}
            }
        }
        if can & A_TOKEN != 0 {
            let h = if self.or.teleported == co as u8 {
                COMPANY_TELEPORT[co]
            } else {
                LONDON_BONUS_FERRY_SUPPLY_HEX
            } as usize;
            for i in self.cities(h) {
                if self.city_tokenable_free(h, i, corp) {
                    buf.push(Move::new(Kind::Token, h as u8, i as u8, 0).by(co as u8));
                }
            }
        }
        if e == Ent::Company(co) && can & A_PASS != 0 {
            buf.push(Move::pass());
        }
    }

    /// SpecialTrack#potential_tiles for one named tile: the first copy in the supply, if it
    /// suits the phase and the hex.
    fn special_tile_ok(&self, h: usize, t: usize, special: bool) -> bool {
        self.supply[t] > 0
            && TILES[t].color <= PHASE_TILES[self.phase as usize]
            && self.upgrades_to(h, t, special)
    }

    /// Oracle#lays for the company's own lays (G1894::Step::Track).
    fn lay_moves(&self, c: usize, buf: &mut Vec<Move>) {
        let Some((lay, upgrade, no_reuse)) = self.tile_lay_allowed() else {
            return;
        };
        let g = self.connected(c);
        for (h, &edges) in g.hexes.iter().enumerate() {
            if edges & CONNECTED == 0 {
                continue;
            }
            let white = self.is_white(h);
            if (white && !lay) || (!white && !upgrade) {
                continue;
            }
            if no_reuse && self.laid_here(h) {
                continue;
            }
            if self.blocked_hex(h, Ent::Corp(c)) {
                continue;
            }
            if self.upgrade_cost(h) > self.corps[c].cash {
                continue;
            }
            let reach = edges & 0x3f;
            for t in self.potential_tiles(h) {
                for r in 0..6 {
                    if self.track_rotation_ok(c, h, t, r, reach) && self.track_kept(h, t, r) {
                        buf.push(Move::new(Kind::Lay, t as u8, r, h as u8));
                    }
                }
            }
        }
    }

    fn token_moves(&self, c: usize, buf: &mut Vec<Move>) {
        if self.actions_for(Ent::Corp(c)) & A_TOKEN == 0 {
            return;
        }
        let Some(tok) = self.next_token(c) else {
            return;
        };
        if self.corps[c].tok_price[tok] as i32 > self.corps[c].cash {
            return;
        }
        let cities = self.tokenable_cities(c);
        for h in 0..NHEXES {
            if h as u8 == LONDON_HEX {
                continue;
            }
            if h as u8 == self.saved_hex
                && (self.nsaved == 2 || (self.nsaved == 1 && self.hexes[h].tile_res[0] != NONE))
            {
                continue;
            }
            for i in self.cities(h) {
                // the cached list can be stale, and Tokener#place_token checks the city
                // afresh (docs/engine-quirks.md)
                if cities[h] & (1 << i) != 0 && self.city_tokenable_free(h, i, c) {
                    buf.push(Move::new(Kind::Token, h as u8, i as u8, 0));
                }
            }
        }
    }

    /// Oracle#trains.
    fn train_moves(&self, c: usize, buf: &mut Vec<Move>) {
        let can = self.actions_for(Ent::Corp(c));
        let must = self.must_buy_train(c);
        let owner = self.owner(c);
        let cash = self.corps[c].cash;
        let funds = cash
            + if must {
                owner.map_or(0, |p| self.players[p].cash)
            } else {
                0
            };
        if can & A_BUY_TRAIN != 0 {
            let room = self.room(c);
            let depot = self.depot_train();
            if room && TRAIN_PRICE[depot] as i32 <= funds {
                buf.push(Move::new(Kind::TrainDepot, 0, 0, 0));
            }
            if !self.or.exchanged {
                for (old, price) in self.trades(c) {
                    if price as i32 <= cash {
                        buf.push(Move::new(Kind::Trade, old as u8, 0, 0));
                    }
                }
            }
            if room {
                for (seller, t) in self.other_trains(c) {
                    let (lo, mut hi) = self.spend_minmax(c, t);
                    if !must {
                        hi = hi.min(cash);
                    }
                    if lo <= hi {
                        buf.push(
                            Move::new(Kind::TrainFrom, seller as u8, t as u8, 0)
                                .range(lo as u32, hi as u32),
                        );
                    }
                }
            }
        }
        if !must {
            return;
        }
        let Some(p) = owner else {
            return;
        };
        for k in self.corporations() {
            if !self.corps[k].ipoed {
                continue;
            }
            let max = self.players[p].shares[k] as u32
                + if self.corps[k].pres == p as u8 { 2 } else { 0 };
            for n in 1..=max {
                if self.can_emergency_sell(p, k, n) {
                    buf.push(Move::new(Kind::Sell, k as u8, n as u8, 0));
                }
            }
        }
        if self.can_go_bankrupt(p, c) {
            buf.push(Move::new(Kind::Bankrupt, 0, 0, 0));
        }
    }

    // ---- playing a move ------------------------------------------------------

    pub(crate) fn operating_apply(&mut self, m: Move) {
        self.note_queries();
        let s = self.active_step().expect("an active step");
        let mut laid: Option<usize> = None;
        let mut tokened: Option<usize> = None;
        match m.kind() {
            Kind::Lay if m.company() != NONE => {
                let h = m.c() as usize;
                self.special_lay(m.company() as usize, m.a() as usize, m.b(), h);
                laid = Some(h);
            }
            Kind::Lay => {
                let h = m.c() as usize;
                self.track_lay(self.operator(), m.a() as usize, m.b(), h);
                if !self.can_lay_tile(self.operator()) {
                    self.pass_step(TRACK);
                }
                laid = Some(h);
            }
            Kind::Token if m.company() != NONE => {
                let h = m.a() as usize;
                self.special_place_token(m.company() as usize, h, m.b() as usize);
                tokened = Some(h);
            }
            Kind::Token => {
                let (h, i) = (m.a() as usize, m.b() as usize);
                match s {
                    HOME_TOKEN => self.home_token_place(h, i),
                    UPDATE_TOKENS => self.update_token_place(h, i),
                    _ => self.token_place(self.operator(), h, i),
                }
                tokened = Some(h);
            }
            Kind::Pass => {
                if let Ent::Company(_) = self.step_entity(s) {
                    self.teleport_complete();
                } else {
                    self.pass_step(s);
                }
            }
            Kind::Redeem => self.redeem(self.operator(), m.a() as u32),
            Kind::Reissue => self.reissue(self.operator()),
            Kind::Run => {
                let n = m.lo();
                self.or.ran = n > 0;
                self.or.revenue = n as u16;
                self.pass_step(ROUTE);
            }
            Kind::Pay => self.dividend(true),
            Kind::Hold => self.dividend(false),
            Kind::TrainDepot => {
                let c = self.operator();
                let t = self.depot_train();
                self.buy_train_from_depot(c, t, TRAIN_PRICE[t] as i32, None);
                self.after_train_buy(c);
            }
            Kind::Trade => {
                let c = self.operator();
                let old = m.a() as usize;
                let t = self.depot_train();
                let price = self.trade_price(old, t);
                self.buy_train_from_depot(c, t, price as i32, Some(old));
                self.or.exchanged = true;
                self.after_train_buy(c);
            }
            Kind::TrainFrom => {
                let c = self.operator();
                self.buy_train_from_corp(c, m.a() as usize, m.b() as usize, m.lo() as i32);
                self.after_train_buy(c);
            }
            Kind::Discard => {
                let c = self.crowded().unwrap();
                let k = &self.corps[c];
                let i = (0..k.ntrains as usize)
                    .find(|&i| k.trains[i] == m.a())
                    .unwrap();
                self.remove_train(c, i);
            }
            Kind::Private => self.corp_buy_company(self.operator(), m.a() as usize, m.lo() as i32),
            Kind::Ferry => self.buy_ferry(self.operator()),
            Kind::Sell => self.emergency_sell(m.a() as usize, m.b() as u32),
            Kind::Bankrupt => self.bankrupt(self.operator()),
            _ => panic!("not an operating move: {m}"),
        }
        self.skip_steps();
        // Round::Operating#after_process
        if self.note_active_step().is_none() {
            self.next_entity();
        }
        // G1894::Game#action_processed
        if let Some(h) = tokened {
            self.after_token(h);
        }
        if let Some(h) = laid {
            self.after_lay(h);
        }
        if self.max_reached || (0..self.n()).any(|p| self.players[p].bankrupt) {
            self.finished = true;
            return;
        }
        if self.active_step().is_none() {
            self.finish_operating();
        }
    }

    // ---- track ---------------------------------------------------------------

    /// Tracker#get_tile_lay: (lay, upgrade, cannot_reuse_same_hex) for the next lay.
    fn tile_lay_allowed(&self) -> Option<(bool, bool, bool)> {
        match self.or.laid {
            0 => Some((true, true, false)),
            1 => Some((true, !self.or.upgraded, true)),
            _ => None,
        }
    }

    fn laid_here(&self, h: usize) -> bool {
        self.or.laid_hexes.contains(&(h as u8))
    }

    fn add_laid_hex(&mut self, h: usize) {
        if let Some(x) = self.or.laid_hexes.iter_mut().find(|x| **x == NONE) {
            *x = h as u8;
        }
    }

    /// Tracker#can_lay_tile?.
    fn can_lay_tile(&self, c: usize) -> bool {
        // tile_lay_abilities_should_block?: LRC's extra lay, while it may be used
        if self.timing_step() == Some(TRACK) && self.owns_ability(c, LRC as usize) {
            return true;
        }
        // can_buy_tile_laying_company?: LRC is for sale and affordable
        let lrc = &self.companies[LRC as usize];
        if PHASE_BUY_COMPANIES[self.phase as usize]
            && !lrc.closed
            && lrc.owner < BY_CORP
            && lrc.ability == UNUSED
            && (COMPANY_VALUE[LRC as usize].div_ceil(2) as i32) <= self.corps[c].cash
        {
            return true;
        }
        let Some((lay, upgrade, _)) = self.tile_lay_allowed() else {
            return false;
        };
        lay || upgrade
    }

    /// The company owns private `co` and its ability is unused.
    fn owns_ability(&self, c: usize, co: usize) -> bool {
        let x = &self.companies[co];
        !x.closed && x.owner == BY_CORP + c as u8 && x.ability == UNUSED
    }

    fn company_corp(&self, co: usize) -> usize {
        (self.companies[co].owner - BY_CORP) as usize
    }

    fn corp_owned(&self, co: usize) -> bool {
        let o = self.companies[co].owner;
        !self.companies[co].closed && o != NONE && o >= BY_CORP
    }

    /// SpecialTrack#abilities: LRC's lay or an unused teleport, during its owner's track
    /// step.
    fn special_track(&self, co: usize) -> Option<Special> {
        if !self.corp_owned(co) || self.timing_step() != Some(TRACK) {
            return None;
        }
        if self.company_corp(co) != self.operator() {
            return None;
        }
        let a = self.companies[co].ability;
        if co as u8 == LRC && a == UNUSED {
            return Some(Special::TileLay);
        }
        if COMPANY_TELEPORT[co] != NONE && a == UNUSED {
            return Some(Special::Teleport);
        }
        None
    }

    /// SpecialToken#ability: LS's token while its owner operates, or a teleport that has
    /// just laid track.
    fn special_token(&self, co: usize) -> bool {
        if !self.corp_owned(co) {
            return false;
        }
        let c = self.company_corp(co);
        if c != self.operator() {
            return false;
        }
        let a = self.companies[co].ability;
        if COMPANY_TOKEN[co] != NONE && a == UNUSED {
            // Game#ability_usable?: a token to place, and none in the hex yet
            return self.has_unused_token(c)
                && self.token_on(c, COMPANY_TOKEN[co] as usize).is_none();
        }
        COMPANY_TELEPORT[co] != NONE && a == USED && self.timing_step() == Some(TRACK)
    }

    /// SpecialToken#can_token_after_teleport?.
    fn teleport_can_token(&self) -> bool {
        let co = self.or.teleported;
        co != NONE
            && self.corp_owned(co as usize)
            && self.has_unused_token(self.company_corp(co as usize))
    }

    /// Step::Tracker#ability_blocking_hex: a private a player owns blocks its hex.
    fn blocked_hex(&self, h: usize, who: Ent) -> bool {
        (0..NCOMPANIES).any(|co| {
            let x = &self.companies[co];
            COMPANY_BLOCKS[co] == h as u8
                && !x.closed
                && (x.owner == NONE || x.owner < BY_CORP)
                && who != Ent::Company(co)
        })
    }

    /// A company's own lay: G1894::Step::Track#lay_tile and Tracker#lay_tile_action.
    fn track_lay(&mut self, c: usize, t: usize, r: u8, h: usize) {
        let upgrade = !self.is_white(h);
        self.lay_tile(c, t, r, h, 0, true);
        if upgrade {
            self.or.upgraded = true;
        }
        self.or.laid += 1;
        self.add_laid_hex(h);
    }

    /// A private's lay: SpecialTrack#process_lay_tile.
    fn special_lay(&mut self, co: usize, t: usize, r: u8, h: usize) {
        let c = self.company_corp(co);
        match self.special_track(co) {
            Some(Special::Teleport) => {
                let upgrade = !self.is_white(h);
                self.lay_tile(c, t, r, h, 0, false);
                if upgrade {
                    self.or.upgraded = true;
                }
                self.or.laid += 1;
                self.add_laid_hex(h);
                self.companies[co].ability = USED;
                if self.has_unused_token(c) {
                    self.or.teleported = co as u8;
                } else {
                    self.companies[co].ability = GONE;
                }
            }
            Some(Special::TileLay) => {
                self.lay_tile(c, t, r, h, LRC_COST as i32, false);
                self.add_laid_hex(h);
                self.companies[co].ability = GONE;
            }
            None => panic!("{} has no tile lay", COMPANY_NAMES[co]),
        }
    }

    /// G1894::Step::Track#lay_tile, Tracker#lay_tile and G1894's update_token!. `own` is
    /// a lay through the company's track step, the only one G1894's overrides apply to.
    fn lay_tile(&mut self, c: usize, t: usize, r: u8, h: usize, extra: i32, own: bool) {
        let old = self.tile_of(h);
        if own && BROWN_CITY_TILES.contains(&(t as u8)) {
            // the city splits: a reservation goes to the whole tile, tokens come off
            let first = self.hexes[h].res[0][..self.hexes[h].nres[0] as usize]
                .iter()
                .copied()
                .find(|&x| x != NONE);
            if let Some(rc) = first {
                self.hexes[h].nres[0] = 0;
                self.hexes[h].res[0] = [NONE; 4];
                self.push_tile_reservation(h, rc as usize);
            }
            let mut saved = Vec::new();
            for i in self.cities(h) {
                for j in 0..self.slots(h, i) {
                    let k = self.hexes[h].tokens[i][j];
                    if k != NONE {
                        let tok = self.token_on(k as usize, h).unwrap();
                        saved.push(Pending {
                            corp: k,
                            hex: h as u8,
                            token: tok as u8,
                        });
                    }
                }
            }
            self.nsaved = saved.len() as u8;
            self.saved = [Pending::NONE; 4];
            self.saved[..saved.len()].copy_from_slice(&saved);
            self.saved_hex = h as u8;
            for p in saved {
                self.corps[p.corp as usize].tok_price[p.token as usize] = 0;
                self.remove_token(p.corp as usize, p.token as usize);
            }
        }
        let cost = self.upgrade_cost(h) + extra;
        self.place_tile(h, t, r);
        self.clear_graph();
        self.corps[c].cash -= cost;
        if !own {
            return self.base_update_token(h, old);
        }
        // G1894::Step::Track#update_token!
        if TILES[old].name == HEX_NAMES[PARIS_HEX as usize] && TILES[old].paths.is_empty() {
            if let Some(tok) = self.token_on(PLM as usize, h) {
                self.remove_token(PLM as usize, tok);
                self.place_token(h, 0, PLM as usize, tok, false);
            }
        } else if self.nsaved > 0 {
            let list = self.saved_sorted();
            if let Some(k) = list.iter().position(|p| p.corp == c as u8) {
                let p = list[k];
                self.push_pending(p);
                self.remove_saved(k);
            }
        } else {
            self.base_update_token(h, old);
        }
    }

    /// Tracker#update_token!: tokens on a blank tile with several cities wait for a city
    /// once track goes down. (The engine has the operator place them; no 1894 tile gets
    /// here, as Paris has its own rule.)
    fn base_update_token(&mut self, h: usize, old: usize) {
        let t = self.tile_of(h);
        if !TILES[old].paths.is_empty() || TILES[t].paths.is_empty() || TILES[t].cities.len() < 2 {
            return;
        }
        let mut list = Vec::new();
        for i in self.cities(h) {
            for j in 0..self.slots(h, i) {
                let k = self.hexes[h].tokens[i][j];
                if k != NONE {
                    let tok = self.token_on(k as usize, h).unwrap();
                    list.push(Pending {
                        corp: k,
                        hex: h as u8,
                        token: tok as u8,
                    });
                }
            }
        }
        for p in list {
            self.push_pending(p);
            self.remove_token(p.corp as usize, p.token as usize);
        }
    }

    fn push_pending(&mut self, p: Pending) {
        let n = self.or.npending as usize;
        self.or.pending[n] = p;
        self.or.npending += 1;
    }

    fn shift_pending(&mut self) {
        self.or.pending.copy_within(1.., 0);
        self.or.pending[1] = Pending::NONE;
        self.or.npending -= 1;
    }

    /// G1894::Game#saved_tokens: in operating order.
    fn saved_sorted(&self) -> Vec<Pending> {
        let order = self.operating_order();
        let mut v: Vec<Pending> = self.saved[..self.nsaved as usize].to_vec();
        v.sort_by_key(|p| order.iter().position(|&c| c == p.corp as usize));
        v
    }

    /// Removes entry `k` of the sorted list, keeping the others in sorted order.
    fn remove_saved(&mut self, k: usize) {
        let mut v = self.saved_sorted();
        v.remove(k);
        self.nsaved = v.len() as u8;
        self.saved = [Pending::NONE; 4];
        self.saved[..v.len()].copy_from_slice(&v);
        if v.is_empty() {
            self.saved_hex = NONE;
        }
    }

    /// Game::Base#operating_order: floated companies by share price.
    fn operating_order(&self) -> Vec<usize> {
        let mut list: Vec<usize> = self
            .corporations()
            .filter(|&c| self.corps[c].floated)
            .collect();
        list.sort_by_key(|&c| self.sort_key(c));
        list
    }

    /// G1894::Game#action_processed for a lay.
    fn after_lay(&mut self, h: usize) {
        if BROWN_CITY_TILES.contains(&self.hexes[h].tile) {
            self.clear_graph_for_all();
            let first = self.hexes[h].res[0][..self.hexes[h].nres[0] as usize]
                .first()
                .copied();
            if let Some(rc) = first
                && rc != NONE
            {
                self.hexes[h].nres[0] = 0;
                self.hexes[h].res[0] = [NONE; 4];
                self.push_tile_reservation(h, rc as usize);
            }
        }
    }

    // ---- tokens --------------------------------------------------------------

    /// G1894::Game#place_home_token.
    fn place_home_token(&mut self, c: usize) {
        if self.corps[c].tok_hex[0] != NONE {
            return;
        }
        self.place_home_tokens(c);
        // the last set skips track, so the engine clears here to see the new token
        if self.skip_track {
            self.clear_graph();
        }
    }

    fn place_home_tokens(&mut self, c: usize) {
        let homes: Vec<usize> = if self.corps[c].home != NONE {
            vec![self.corps[c].home as usize]
        } else {
            CORP_HOMES[c].iter().map(|&h| h as usize).collect()
        };
        if [OUEST, NORD, CFOR].contains(&(c as u8)) {
            for h in homes {
                if !self.is_brown(h) {
                    // the first token not already waiting for a city
                    let k = &self.corps[c];
                    let tok = (0..k.ntokens as usize)
                        .find(|&t| {
                            k.tok_hex[t] == NONE
                                && !self.or.pending[..self.or.npending as usize]
                                    .iter()
                                    .any(|p| p.corp == c as u8 && p.token as usize == t)
                        })
                        .unwrap();
                    // no graph clear here
                    self.ghost(h);
                    self.place_token(h, 0, c, tok, false);
                } else {
                    self.home_token_brown(c, h);
                }
            }
            return;
        }
        let h = homes[0];
        if self.is_brown(h) {
            return self.home_token_brown(c, h);
        }
        // Game::Base#place_home_token
        let Some(tok) = self.next_token(c) else {
            return;
        };
        let has_paths = !TILES[self.tile_of(h)].paths.is_empty();
        if self.hexes[h].tile_res.contains(&(c as u8)) && has_paths {
            if self.or.pending[..self.or.npending as usize]
                .iter()
                .any(|p| p.corp == c as u8)
            {
                return;
            }
            self.push_pending(Pending {
                corp: c as u8,
                hex: h as u8,
                token: tok as u8,
            });
            return;
        }
        let i = self
            .cities(h)
            .find(|&i| self.find_reservation(h, i, c).is_some())
            .unwrap_or(0);
        if self.corps[c].tok_price[tok] as i32 <= self.corps[c].cash && self.tokenable_with(h, i, c)
        {
            self.place_token(h, i, c, tok, false);
            self.clear_graph();
        }
    }

    /// G1894::Game#place_home_token_brown_tile.
    fn home_token_brown(&mut self, c: usize, h: usize) {
        let tok = self.next_token(c).unwrap();
        if let Some(i) = self
            .cities(h)
            .find(|&i| self.find_reservation(h, i, c).is_some())
        {
            // no graph clear here either
            self.ghost(h);
            self.place_token(h, i, c, tok, false);
        } else {
            self.push_pending(Pending {
                corp: c as u8,
                hex: h as u8,
                token: tok as u8,
            });
        }
    }

    /// HomeToken#process_place_token.
    fn home_token_place(&mut self, h: usize, i: usize) {
        let p = self.or.pending[0];
        let c = p.corp as usize;
        let tok = p.token as usize;
        let price = self.corps[c].tok_price[tok] as i32;
        self.place_token(h, i, c, tok, false);
        self.clear_graph();
        if price > 0 {
            self.corps[c].cash -= price;
        }
        self.shift_pending();
    }

    /// G1894::Step::UpdateTokens#process_place_token: back in, squeezed in if need be.
    fn update_token_place(&mut self, h: usize, i: usize) {
        let p = self.saved_sorted()[0];
        self.place_token(h, i, p.corp as usize, p.token as usize, true);
        self.clear_graph();
        self.remove_saved(0);
    }

    /// G1894::Step::Token#process_place_token.
    fn token_place(&mut self, c: usize, h: usize, i: usize) {
        let tok = self.next_token(c).unwrap();
        // Tokener#adjust_token_price_ability!: LS's token ability prices A12 at nothing
        let ls = LS as usize;
        if h as u8 == COMPANY_TOKEN[ls] && self.owns_ability(c, ls) {
            self.corps[c].tok_price[tok] = 0;
            self.companies[ls].ability = GONE;
        }
        let price = self.corps[c].tok_price[tok] as i32;
        self.place_token(h, i, c, tok, false);
        self.clear_graph();
        self.corps[c].cash -= price;
        self.or.tokened = true;
        self.pass_step(TOKEN);
        self.move_tile_reservation(h);
    }

    /// A private places its owner's token: SpecialToken#process_place_token.
    fn special_place_token(&mut self, co: usize, h: usize, i: usize) {
        let c = self.company_corp(co);
        let tok = self.next_token(c).unwrap();
        self.corps[c].tok_price[tok] = 0;
        self.place_token(h, i, c, tok, false);
        self.clear_graph();
        if self.or.teleported == co as u8 {
            // a teleport token counts as the turn's token
            self.or.tokened = true;
            self.teleport_complete();
        } else {
            self.companies[co].ability = GONE;
        }
    }

    /// SpecialToken#teleport_complete.
    fn teleport_complete(&mut self) {
        let co = self.or.teleported as usize;
        self.companies[co].ability = GONE;
        self.or.teleported = NONE;
    }

    /// After a token on a split tile, a whole-tile reservation settles on the city its
    /// company can still use (G1894::Step::Token#process_place_token).
    fn move_tile_reservation(&mut self, h: usize) {
        let rc = self.hexes[h].tile_res[0];
        if !BROWN_CITY_TILES.contains(&self.hexes[h].tile) || rc == NONE {
            return;
        }
        for i in self.cities(h) {
            if self.city_tokenable(h, i, rc as usize) {
                self.push_reservation(h, i, rc as usize);
                self.hexes[h].tile_res = [NONE; 2];
                break;
            }
        }
    }

    /// G1894::Game#action_processed for a token: on a split tile, a whole-tile reservation
    /// goes to the only city its company could still use.
    fn after_token(&mut self, h: usize) {
        if h as u8 == LONDON_BONUS_FERRY_SUPPLY_HEX {
            return;
        }
        let rc = self.hexes[h].tile_res[0];
        if !BROWN_CITY_TILES.contains(&self.hexes[h].tile) || rc == NONE {
            return;
        }
        let rc = rc as usize;
        // after the round has moved on, and with no graph clear
        self.ghost(h);
        if !self.city_tokenable(h, 0, rc) {
            self.push_reservation(h, 1, rc);
        } else if !self.city_tokenable(h, 1, rc) {
            self.push_reservation(h, 0, rc);
        } else {
            return;
        }
        self.hexes[h].tile_res = [NONE; 2];
    }

    /// Tokener#can_place_token?.
    fn can_place_token(&self, c: usize) -> bool {
        self.may_place_token(c) && self.can_token(c)
    }

    /// Tokener#can_place_token? short of asking the graph.
    fn may_place_token(&self, c: usize) -> bool {
        let Some(tok) = self.next_token(c) else {
            return false;
        };
        if self.or.tokened {
            return false;
        }
        let mut price = self.corps[c].tok_price[tok] as i32;
        if self.owns_ability(c, LS as usize)
            && self
                .token_on(c, COMPANY_TOKEN[LS as usize] as usize)
                .is_none()
        {
            price = 0;
        }
        price <= self.corps[c].cash
    }

    // ---- share capital ---------------------------------------------------------

    /// The Belge and the French major may not redeem shares.
    fn starting_corp(&self, c: usize) -> bool {
        c as u8 == BELGE || c as u8 == self.major
    }

    /// G1894::Game#redeemable_shares: sizes of market bundles the company can buy back.
    fn redeemable(&self, c: usize) -> Vec<u32> {
        let max = if self.round_num == 1 { 2 } else { 1 };
        let k = &self.corps[c];
        (1..=(k.market as u32).min(max))
            .filter(|&n| (n * self.price(c)) as i32 <= k.cash)
            .collect()
    }

    /// G1894::Game#issuable_shares: more shares redeemed than left for sale.
    fn issuable(&self, c: usize) -> bool {
        let k = &self.corps[c];
        let ipo = k.ipo as u32 + k.reserved as u32 + if k.pres == IPO { 2 } else { 0 };
        k.reserved as u32 > ipo - k.reserved as u32
    }

    fn redeem(&mut self, c: usize, n: u32) {
        let price = self.price(c) as i32;
        let k = &mut self.corps[c];
        k.cash -= price * n as i32;
        k.market -= n as u8;
        k.reserved += n as u8;
        self.pass_step(REDEEM);
    }

    /// G1894::Step::RedeemShares#process_sell_shares: every redeemed share goes back on
    /// sale at 100, which becomes the par price.
    fn reissue(&mut self, c: usize) {
        let k = &mut self.corps[c];
        k.cash += 100 * k.reserved as i32;
        k.ipo += k.reserved;
        k.reserved = 0;
        let (r, col) = par_spaces()
            .find(|&(r, col)| MARKET[r][col] == 100)
            .unwrap();
        k.par_row = r as u8;
        k.par_col = col as u8;
        self.pass_step(REDEEM);
    }

    // ---- dividends -----------------------------------------------------------

    /// Dividend#process_dividend: pay out, or withhold (also what skipping does).
    fn dividend(&mut self, pay: bool) {
        let c = self.operator();
        let revenue = if self.or.ran {
            self.or.revenue as i32
        } else {
            0
        };
        let first = !self.corps[c].operated;
        self.corps[c].operated = true;
        let n = self.corps[c].ntrains;
        self.corps[c].ran = (1u8 << n) - 1;
        if pay && revenue > 0 {
            for p in 0..self.n() {
                let shares = self.num_shares(p, c) as i32;
                self.players[p].cash += (shares * revenue + 9) / 10;
            }
            let k = &self.corps[c];
            let own = k.ipo as i32 + k.reserved as i32 + if k.pres == IPO { 2 } else { 0 };
            self.corps[c].cash += (own * revenue + 9) / 10;
            self.move_right(c);
        } else {
            self.corps[c].cash += revenue;
            self.move_left(c);
        }
        self.or.ran = false;
        self.or.revenue = 0;
        // Dividend#pass!: a major shareholding closes when its company first operates
        if first {
            for co in 0..NCOMPANIES {
                if COMPANY_MAJOR[co] == c as u8 && !self.companies[co].closed {
                    self.close_company(co);
                }
            }
        }
        self.pass_step(DIVIDEND);
    }

    pub(crate) fn close_company(&mut self, co: usize) {
        self.companies[co].closed = true;
        self.companies[co].owner = NONE;
    }

    // ---- privates ------------------------------------------------------------

    /// Game::Base#purchasable_companies: privates players own that may be sold.
    fn purchasable_companies(&self, _c: usize) -> impl Iterator<Item = usize> + '_ {
        (0..NCOMPANIES).filter(|&co| {
            let x = &self.companies[co];
            !x.closed && x.owner != NONE && x.owner < BY_CORP && COMPANY_MAJOR[co] == NONE
        })
    }

    /// BuyCompany#can_buy_company?.
    fn can_buy_company(&self, c: usize) -> bool {
        PHASE_BUY_COMPANIES[self.phase as usize]
            && self
                .purchasable_companies(c)
                .map(|co| COMPANY_VALUE[co].div_ceil(2) as i32)
                .min()
                .is_some_and(|lo| lo <= self.corps[c].cash)
    }

    fn corp_buy_company(&mut self, c: usize, co: usize, price: i32) {
        let p = self.companies[co].owner as usize;
        self.players[p].cash += price;
        self.corps[c].cash -= price;
        self.companies[co].owner = BY_CORP + c as u8;
    }

    /// The company has an ability it could still use this turn (Game#abilities with
    /// passive_ok false): only LS's token qualifies once track and trains are done.
    fn has_active_ability(&self, c: usize) -> bool {
        let ls = LS as usize;
        self.owns_ability(c, ls)
            && c == self.operator()
            && self.has_unused_token(c)
            && self.token_on(c, COMPANY_TOKEN[ls] as usize).is_none()
    }

    // ---- ferry ---------------------------------------------------------------

    fn ferry_cost(&self, c: usize) -> i32 {
        if self.companies[LS as usize].owner == BY_CORP + c as u8
            && !self.companies[LS as usize].closed
        {
            LS_FERRY_MARKER_COST as i32
        } else {
            FERRY_MARKER_COST as i32
        }
    }

    /// G1894::Game#can_buy_ferry_marker?.
    fn can_buy_ferry(&self, c: usize) -> bool {
        self.ferries > 0
            && !self.corps[c].ferry
            && self.corps[c].cash >= self.ferry_cost(c)
            && self.connected(c).reachable & (1 << LONDON_HEX) != 0
    }

    fn buy_ferry(&mut self, c: usize) {
        self.corps[c].cash -= self.ferry_cost(c);
        self.corps[c].ferry = true;
        self.ferries -= 1;
        self.clear_graph();
    }

    // ---- trains --------------------------------------------------------------

    /// Depot#min_depot_train: the next train on sale.
    pub(crate) fn depot_train(&self) -> usize {
        (0..D).find(|&t| self.depot[t] > 0).unwrap_or(D)
    }

    fn train_limit(&self) -> usize {
        PHASE_TRAIN_LIMIT[self.phase as usize] as usize
    }

    fn room(&self, c: usize) -> bool {
        (self.corps[c].ntrains as usize) < self.train_limit()
    }

    fn over_limit(&self, c: usize) -> bool {
        self.corps[c].ntrains as usize > self.train_limit()
    }

    /// Game::Base#crowded_corps: the first company over its train limit.
    fn crowded(&self) -> Option<usize> {
        self.corporations().find(|&c| self.over_limit(c))
    }

    /// Trains that have not run this round, as a mask over the company's trains.
    fn runnable(&self, c: usize) -> u8 {
        let k = &self.corps[c];
        ((1u16 << k.ntrains) - 1) as u8 & !k.ran
    }

    /// Game::Base#must_buy_train?.
    fn must_buy_train(&self, c: usize) -> bool {
        self.corps[c].ntrains == 0 && self.route_info(c)
    }

    /// Train#can_buy_train?: room and money for the cheapest train, or a trade-in.
    fn can_buy_train(&self, c: usize) -> bool {
        let cash = self.corps[c].cash;
        let others = !self.other_trains(c).is_empty();
        let min = if others {
            1
        } else {
            TRAIN_PRICE[self.depot_train()] as i32
        };
        if self.room(c) && cash >= min {
            return true;
        }
        !self.or.exchanged && self.trades(c).iter().any(|&(_, p)| p as i32 <= cash)
    }

    /// Trains other companies hold, one per (company, kind).
    fn other_trains(&self, c: usize) -> Vec<(usize, usize)> {
        let mut v = Vec::new();
        for k in self.corporations() {
            if k == c {
                continue;
            }
            let x = &self.corps[k];
            for &t in &x.trains[..x.ntrains as usize] {
                let t = t as usize;
                if !v.contains(&(k, t)) {
                    v.push((k, t));
                }
            }
        }
        v
    }

    /// Game::Base#discountable_trains_for: (old train, price) for each kind the company
    /// could trade in toward the train on sale.
    fn trades(&self, c: usize) -> Vec<(usize, u16)> {
        let new = self.depot_train();
        let mut v = Vec::new();
        let k = &self.corps[c];
        for &old in &k.trains[..k.ntrains as usize] {
            let old = old as usize;
            if v.iter().any(|&(o, _)| o == old) {
                continue;
            }
            if let Some(&(_, d)) = TRAIN_DISCOUNT[new]
                .iter()
                .find(|&&(o, _)| o as usize == old)
            {
                v.push((old, TRAIN_PRICE[new] - d));
            }
        }
        v
    }

    fn trade_price(&self, old: usize, new: usize) -> u16 {
        let d = TRAIN_DISCOUNT[new]
            .iter()
            .find(|&&(o, _)| o as usize == old)
            .map_or(0, |x| x.1);
        TRAIN_PRICE[new] - d
    }

    /// Train#spend_minmax for another company's train.
    fn spend_minmax(&self, c: usize, t: usize) -> (i32, i32) {
        let cash = self.corps[c].cash;
        let price = TRAIN_PRICE[t] as i32;
        if cash < price {
            let owner_cash = self.owner(c).map_or(0, |p| self.players[p].cash);
            let max_possible = cash + owner_cash;
            let lo = if self.or.sold_price > 0 {
                max_possible - self.or.sold_price as i32 + 1
            } else {
                1
            };
            (lo, price.min(max_possible))
        } else {
            (1, cash)
        }
    }

    fn add_train(&mut self, c: usize, t: usize, idx: u8, ran: bool) {
        let k = &mut self.corps[c];
        let i = k.ntrains as usize;
        k.trains[i] = t as u8;
        k.tidx[i] = idx;
        if ran {
            k.ran |= 1 << i;
        } else {
            k.ran &= !(1 << i);
        }
        k.ntrains += 1;
    }

    /// Takes train `i` off the company, keeping the order of the rest.
    fn remove_train(&mut self, c: usize, i: usize) -> (usize, u8, bool) {
        let k = &mut self.corps[c];
        let n = k.ntrains as usize;
        let out = (k.trains[i] as usize, k.tidx[i], k.ran & (1 << i) != 0);
        k.trains.copy_within(i + 1..n, i);
        k.tidx.copy_within(i + 1..n, i);
        let low = k.ran & ((1 << i) - 1);
        let high = (k.ran >> (i + 1)) << i;
        k.ran = low | high;
        k.ntrains -= 1;
        k.trains[n - 1] = NONE;
        out
    }

    /// Buys the train on sale; `old` is a train traded in.
    fn buy_train_from_depot(&mut self, c: usize, t: usize, price: i32, old: Option<usize>) {
        let cash = self.corps[c].cash;
        if price > cash
            && self.must_buy_train(c)
            && let Some(p) = self.owner(c)
        {
            self.players[p].cash -= price - cash;
            self.corps[c].cash += price - cash;
        }
        if let Some(o) = old {
            let k = &self.corps[c];
            let i = (0..k.ntrains as usize)
                .find(|&i| k.trains[i] as usize == o)
                .unwrap();
            self.remove_train(c, i);
        }
        self.corps[c].cash -= price;
        let idx = if t == D {
            self.d_sold += 1;
            self.d_sold - 1
        } else {
            self.depot[t] -= 1;
            TRAIN_COUNT[t] - self.depot[t] - 1
        };
        self.add_train(c, t, idx, false);
        self.bought_train(t, idx == 0);
    }

    /// Buys another company's train: the lowest-numbered copy of that kind.
    fn buy_train_from_corp(&mut self, c: usize, seller: usize, t: usize, price: i32) {
        let cash = self.corps[c].cash;
        if price > cash
            && let Some(p) = self.owner(c)
        {
            self.players[p].cash -= price - cash;
            self.corps[c].cash += price - cash;
        }
        let k = &self.corps[seller];
        let i = (0..k.ntrains as usize)
            .filter(|&i| k.trains[i] as usize == t)
            .min_by_key(|&i| k.tidx[i])
            .unwrap();
        let (_, idx, ran) = self.remove_train(seller, i);
        self.corps[c].cash -= price;
        self.corps[seller].cash += price;
        self.add_train(c, t, idx, ran);
    }

    /// Phase#buying_train!: the phase may change, older trains rust, and the first of a
    /// kind fires its events.
    fn bought_train(&mut self, t: usize, first: bool) {
        while (self.phase as usize) + 1 < PHASE_ON.len()
            && PHASE_ON[self.phase as usize + 1] as usize == t
        {
            self.phase += 1;
            self.start_phase();
        }
        for c in 0..NCORPS {
            let mut i = 0;
            while i < self.corps[c].ntrains as usize {
                if TRAIN_RUSTS_ON[self.corps[c].trains[i] as usize] as usize == t {
                    self.remove_train(c, i);
                } else {
                    i += 1;
                }
            }
        }
        if first {
            for &ev in TRAIN_EVENTS[t] {
                match ev {
                    "late_corporations_available" => self.late_available = true,
                    "close_companies" => self.close_companies_event(),
                    "last_or_set_triggered" => self.last_set = true,
                    _ => panic!("unknown event {ev}"),
                }
            }
        }
    }

    /// Phase#setup_phase!: SQG closes when purple arrives, and the game's end is set.
    fn start_phase(&mut self) {
        if PHASE_NAMES[self.phase as usize] == "Purple" {
            let sqg = SQG as usize;
            if self.companies[sqg].owner != NONE && !self.companies[sqg].closed {
                self.close_company(sqg);
            }
            // GAME_END_CHECK final_phase: one more full set of operating rounds
            if self.final_turn == 0 {
                self.final_turn = self.turn + 1;
            }
        }
    }

    /// Game::Base#event_close_companies!: all privates close, but SQG waits for purple.
    fn close_companies_event(&mut self) {
        for co in 0..NCOMPANIES {
            if co as u8 == SQG && PHASE_NAMES[self.phase as usize] != "Purple" {
                continue;
            }
            if !self.companies[co].closed {
                self.close_company(co);
            }
        }
    }

    fn after_train_buy(&mut self, c: usize) {
        if !self.can_buy_train(c) {
            self.pass_step(BUY_TRAIN);
        }
    }

    // ---- emergency money and bankruptcy (EmergencyMoney) -------------------------

    /// EmergencyMoney#can_sell?: what the president may sell toward a forced train.
    fn can_emergency_sell(&self, p: usize, k: usize, n: u32) -> bool {
        if !self.can_sell(p, k, n) {
            return false;
        }
        let c = self.operator();
        let price = self.price(k) as i32;
        // causes_president_swap?: the president may not hand over the company buying
        if k == c && self.corps[k].pres == p as u8 {
            let remaining = self.percent(p, k) as i32 - n as i32 * 10;
            let next = (0..self.n())
                .filter(|&o| o != p)
                .map(|o| self.percent(o, k) as i32)
                .max()
                .unwrap_or(0);
            if remaining < next {
                return false;
            }
        }
        // selling_minimum_shares?: the bundle one share smaller must fall short of the need
        let needed =
            TRAIN_PRICE[self.depot_train()] as i32 - (self.players[p].cash + self.corps[c].cash);
        let ordinary = self.players[p].shares[k] as u32;
        // the cheapest certificate in the bundle: an ordinary share, or the president's
        let cheapest = if n > ordinary && ordinary == 0 {
            2 * price
        } else {
            price
        };
        n as i32 * price - cheapest < needed
    }

    /// The largest bundle the president may sell of company `k`, by size.
    fn max_emergency_sale(&self, p: usize, k: usize) -> Option<u32> {
        let max =
            self.players[p].shares[k] as u32 + if self.corps[k].pres == p as u8 { 2 } else { 0 };
        (1..=max).rev().find(|&n| self.can_emergency_sell(p, k, n))
    }

    fn emergency_sell(&mut self, k: usize, n: u32) {
        let p = self.owner(self.operator()).unwrap();
        self.or.sold_price = self.price(k) as u16;
        self.sell_shares(p, k, n);
        self.recalculate_order();
    }

    /// Round::Operating#recalculate_order: the companies still to come, by share price.
    fn recalculate_order(&mut self) {
        let start = self.entity_index as usize + 1;
        let n = self.nentities as usize;
        let mut rest: Vec<usize> = self.entities[start..n]
            .iter()
            .map(|&c| c as usize)
            .collect();
        rest.sort_by_key(|&c| self.sort_key(c));
        for (i, c) in rest.into_iter().enumerate() {
            self.entities[start + i] = c as u8;
        }
    }

    /// Game::Base#can_go_bankrupt?: even selling the most allowed of each holding leaves
    /// too little for the train on sale.
    fn can_go_bankrupt(&self, p: usize, c: usize) -> bool {
        let mut power = self.players[p].cash + self.corps[c].cash;
        for k in self.corporations() {
            if let Some(n) = self.max_emergency_sale(p, k) {
                power += (n * self.price(k)) as i32;
            }
        }
        power < TRAIN_PRICE[self.depot_train()] as i32
    }

    /// Bankrupt#process_bankrupt: everything sellable is sold and the game ends.
    fn bankrupt(&mut self, c: usize) {
        let p = self.owner(c).unwrap();
        // ShareHolder#shares_by_corporation(sorted: true): in operating order
        let mut list: Vec<usize> = self
            .corporations()
            .filter(|&k| self.corps[k].has_price)
            .collect();
        list.sort_by_key(|&k| self.sort_key(k));
        for k in list {
            while let Some(n) = self.max_emergency_sale(p, k) {
                self.sell_shares(p, k, n);
            }
        }
        self.recalculate_order();
        self.players[p].cash = 0;
        self.players[p].bankrupt = true;
    }
}
