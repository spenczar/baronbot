//! Stock rounds: Engine::Round::Stock and G1894::Step::BuySellParShares.

use crate::data::*;
use crate::moves::{Kind, Move};
use crate::state::*;

impl State {
    pub(crate) fn start_stock(&mut self) {
        for p in 0..self.n() {
            self.players[p].passed = false;
        }
        self.round = Round::Stock;
        let mut k = 0;
        for i in 0..self.n() {
            let p = self.order[i];
            if !self.players[p as usize].bankrupt {
                self.entities[k] = p;
                k += 1;
            }
        }
        self.nentities = k as u8;
        self.entity_index = 0;
        self.npass_order = 0;
        self.sold = [0; MAX_PLAYERS];
        self.reset_turn();
        // Round::Stock#setup
        if !self.stock_has_actions(self.stock_entity()) {
            self.stock_skip();
            self.stock_next_entity();
        }
    }

    fn reset_turn(&mut self) {
        self.acted = false;
        self.bought = false;
        self.parred = false;
        self.bought_corp = NONE;
        self.bought_count = 0;
    }

    pub(crate) fn stock_entity(&self) -> usize {
        self.entities[self.entity_index as usize] as usize
    }

    /// BuySellParShares#pass!: a player who did something this turn is not passed.
    fn stock_skip(&mut self) {
        let p = self.stock_entity();
        let n = self.npass_order as usize;
        if self.acted {
            if let Some(i) = self.pass_order[..n].iter().position(|&x| x as usize == p) {
                self.pass_order.copy_within(i + 1..n, i);
                self.npass_order -= 1;
            }
            self.players[p].passed = false;
        } else {
            if !self.pass_order[..n].contains(&(p as u8)) {
                self.pass_order[n] = p as u8;
                self.npass_order += 1;
            }
            self.players[p].passed = true;
        }
    }

    /// Round::Stock#next_entity!: on to the next player with something to do, or the end.
    fn stock_next_entity(&mut self) {
        loop {
            let all = (0..self.nentities as usize)
                .all(|i| self.players[self.entities[i] as usize].passed);
            self.entity_index = (self.entity_index + 1) % self.nentities;
            if all {
                self.finish_stock();
                return;
            }
            self.reset_turn();
            if self.stock_has_actions(self.stock_entity()) {
                return;
            }
            self.stock_skip();
        }
    }

    fn finish_stock(&mut self) {
        self.sold_out_movement();
        if self.max_reached || self.out_of_turns() {
            self.finished = true;
            return;
        }
        for p in 0..self.n() {
            self.players[p].passed = false;
        }
        // NEXT_SR_PLAYER_ORDER = :first_to_pass
        if self.npass_order > 0 {
            let n = self.npass_order as usize;
            let mut order = self.order;
            order[..n].copy_from_slice(&self.pass_order[..n]);
            self.order = order;
        }
        self.ors = PHASE_ORS[self.phase as usize];
        // G1894::Game#next_round!: after a D, the set after the next stock round is the last,
        // and it skips track and tokens
        if self.last_set {
            self.skip_track = true;
        }
        self.start_operating(1);
    }

    /// G1894::Round::Stock#sold_out_stock_movement, at the end of a stock round: each
    /// sold-out company's price rises a row, one more if its president and treasury hold 80%,
    /// and one more if it starts in the gray area.
    pub fn sold_out_movement(&mut self) {
        let mut list: Vec<usize> = self
            .corporations()
            .filter(|&c| self.corps[c].floated)
            .collect();
        list.sort_by_key(|&c| self.sort_key(c));
        for c in list {
            if !self.corps[c].has_price || !self.sold_out(c) {
                continue;
            }
            self.sold_out_rise(c);
        }
    }

    /// The prices `sold_out_movement` leaves, without working out the order the companies
    /// move in. Each company's rise depends only on its own price and holders, so the order
    /// decides nothing but the order of arrival on shared market spaces. Bots play the market
    /// forward on copies, to see how soon a price will reach 450 and end the game, and there
    /// only the prices matter.
    pub fn sold_out_prices(&mut self) {
        for c in self.corporations() {
            let k = &self.corps[c];
            if k.floated && k.has_price && self.sold_out(c) {
                self.sold_out_rise(c);
            }
        }
    }

    fn sold_out_rise(&mut self, c: usize) {
        if self.unlimited(c) {
            self.move_up(c);
        }
        self.move_up(c);
        let owner = self.owner(c).map_or(0, |p| self.num_shares(p, c));
        if owner + self.corps[c].reserved as u32 >= 8 {
            self.move_up(c);
        }
    }

    /// Every share is held by players or redeemed.
    fn sold_out(&self, c: usize) -> bool {
        let players: u32 = (0..self.n()).map(|p| self.percent(p, c)).sum();
        players + self.corps[c].reserved as u32 * 10 == 100
    }

    // ---- what a player may do ------------------------------------------------

    fn stock_has_actions(&self, p: usize) -> bool {
        if self.pending_home != NONE {
            return true;
        }
        self.can_sell_any(p) || self.can_buy_any(p) || self.can_ipo_any(p)
    }

    fn must_sell(&self, p: usize) -> bool {
        self.can_sell_any(p) && self.num_certs(p) > self.cert_limit()
    }

    /// Game::Base#check_sale_timing?: no sales in the first stock round.
    fn sale_timing(&self) -> bool {
        self.turn > 1 || self.round == Round::Operating
    }

    /// Whether `p` may sell `n` shares of `c`, the bundle the engine lists for that size.
    pub(crate) fn can_sell(&self, p: usize, c: usize, n: u32) -> bool {
        if !self.corps[c].ipoed || !self.sale_timing() {
            return false;
        }
        let ordinary = self.players[p].shares[c] as u32;
        let pres = self.corps[c].pres == p as u8;
        let max = ordinary + if pres { 2 } else { 0 };
        if n == 0 || n > max {
            return false;
        }
        // SharePool#fit_in_bank?
        if (n + self.corps[c].market as u32) * 10 > MARKET_SHARE_LIMIT as u32 {
            return false;
        }
        // ShareBundle#can_dump?: the certificate needs another player with 20%
        if n > ordinary {
            let other = (0..self.n())
                .filter(|&o| o != p)
                .map(|o| self.percent(o, c))
                .max()
                .unwrap_or(0);
            if other < 20 {
                return false;
            }
        }
        true
    }

    fn can_sell_any(&self, p: usize) -> bool {
        self.corporations().any(|c| {
            let max = self.players[p].shares[c] as u32
                + if self.corps[c].pres == p as u8 { 2 } else { 0 };
            (1..=max).any(|n| self.can_sell(p, c, n))
        })
    }

    /// BuySellParShares#can_buy_multiple? with G1894's limits.
    fn can_buy_multiple(&self, p: usize, c: usize) -> bool {
        self.unlimited(c)
            && !self.parred
            && (self.bought_corp == NONE || self.bought_corp as usize == c)
            && self.owner(c) == Some(p)
            && self.bought_count < 2
    }

    /// ShareBuying#can_gain? for one ordinary share.
    fn can_gain(&self, p: usize, c: usize, percent: u32) -> bool {
        let holding_ok = self.unlimited(c) || self.percent(p, c) + percent <= 60;
        holding_ok && (self.unlimited(c) || self.num_certs(p) < self.cert_limit())
    }

    /// BuySellParShares#can_buy? for one ordinary share from the company or the market.
    pub(crate) fn can_buy(&self, p: usize, c: usize, from_market: bool) -> bool {
        let k = &self.corps[c];
        let available = if from_market { k.market } else { k.ipo };
        if available == 0 {
            return false;
        }
        let price = if from_market {
            self.price(c)
        } else {
            self.par_price(c)
        };
        self.players[p].cash >= price as i32
            && self.sold[p] & 1 << c == 0
            && (self.can_buy_multiple(p, c) || !self.bought)
            && self.can_gain(p, c, 10)
    }

    fn can_buy_any(&self, p: usize) -> bool {
        self.corporations()
            .any(|c| self.corps[c].ipoed && (self.can_buy(p, c, true) || self.can_buy(p, c, false)))
    }

    /// Whether `p` may buy a president's certificate at the lowest par price.
    fn can_par(&self, p: usize, c: usize) -> bool {
        !self.corps[c].ipoed
            && self.players[p].cash >= (min_par() * 2) as i32
            && self.sold[p] & 1 << c == 0
            && !self.bought
            && self.can_gain(p, c, 20)
    }

    fn can_ipo_any(&self, p: usize) -> bool {
        !self.bought && self.corporations().any(|c| self.can_par(p, c))
    }

    pub(crate) fn stock_legal(&self, buf: &mut Vec<Move>) {
        let p = self.stock_entity();
        if self.pending_home != NONE {
            for h in self.home_choices(self.pending_home as usize) {
                buf.push(Move::new(Kind::Home, h as u8, 0, 0));
            }
            return;
        }
        let must = self.must_sell(p);
        let buy = !must && self.can_buy_any(p);
        let sell = self.can_sell_any(p);
        let ipo = !must && self.can_ipo_any(p);
        for c in self.corporations() {
            if !self.corps[c].ipoed {
                continue;
            }
            if buy {
                if self.can_buy(p, c, false) {
                    buf.push(Move::new(Kind::BuyIpo, c as u8, 0, 0));
                }
                if self.can_buy(p, c, true) {
                    buf.push(Move::new(Kind::BuyMarket, c as u8, 0, 0));
                }
            }
            if sell {
                let max = self.players[p].shares[c] as u32
                    + if self.corps[c].pres == p as u8 { 2 } else { 0 };
                for n in 1..=max {
                    if self.can_sell(p, c, n) {
                        buf.push(Move::new(Kind::Sell, c as u8, n as u8, 0));
                    }
                }
            }
        }
        if ipo {
            for c in self.corporations() {
                if !self.can_par(p, c) {
                    continue;
                }
                for (r, col) in par_spaces() {
                    let price = MARKET[r][col] as u32;
                    // G1894::Game#par_prices leaves out 100
                    if price != 100 && price * 2 <= self.players[p].cash as u32 {
                        buf.push(Move::new(Kind::Par, c as u8, 0, 0).amount(price));
                    }
                }
            }
        }
        if !must && (buy || sell || ipo) {
            buf.push(Move::pass());
        }
    }

    pub(crate) fn stock_apply(&mut self, m: Move) {
        let p = self.stock_entity();
        match m.kind() {
            Kind::Pass => {
                self.stock_skip();
                self.stock_next_entity();
                return;
            }
            Kind::Home => {
                let c = self.pending_home as usize;
                self.set_late_home(c, m.a() as usize);
                self.pending_home = NONE;
            }
            Kind::BuyIpo | Kind::BuyMarket => {
                let c = m.a() as usize;
                self.buy_share(p, c, m.kind() == Kind::BuyMarket);
                self.acted = true;
                self.bought = true;
                self.bought_corp = c as u8;
                self.bought_count += 1;
            }
            Kind::Sell => {
                let c = m.a() as usize;
                self.sold[p] |= 1 << c;
                self.sell_shares(p, c, m.b() as u32);
                self.acted = true;
            }
            Kind::Par => {
                let c = m.a() as usize;
                let (r, col) = par_spaces()
                    .find(|&(r, col)| MARKET[r][col] as u32 == m.lo())
                    .unwrap();
                self.par(c, r as u8, col as u8);
                self.corps[c].ipoed = true;
                self.corps[c].pres = p as u8;
                self.players[p].cash -= (m.lo() * 2) as i32;
                self.check_float(c);
                self.acted = true;
                self.bought = true;
                self.parred = true;
                if c as u8 == LF || c as u8 == LB {
                    self.pending_home = c as u8;
                }
            }
            _ => unreachable!("{m} in a stock round"),
        }
        if self.max_reached {
            self.finished = true;
            return;
        }
        if !self.stock_has_actions(p) {
            self.stock_skip();
            self.stock_next_entity();
        }
    }

    /// G1894::Game#late_corporation_possible_home_hexes, except that a home of a company
    /// that has not yet operated is never offered. Rules 11.3.3 exclude it; the engine checks
    /// only the tile's reservations, which miss a home reserved in a city, so LB could
    /// choose AG's D15 before AG ran, and once both cities there filled, LB had nowhere to
    /// put its home token and the game could not go on.
    pub(crate) fn home_choices(&self, c: usize) -> Vec<usize> {
        let list: &[u8] = if c as u8 == LF {
            &FRENCH_LATE_CORPORATIONS_HOME_HEXES
        } else {
            &BELGIAN_LATE_CORPORATIONS_HOME_HEXES
        };
        let ok: Vec<usize> = list
            .iter()
            .map(|&h| h as usize)
            .filter(|&h| {
                self.hexes[h].tile_res[0] == NONE
                    && !self.home_of_one_yet_to_operate(h, c)
                    && self.cities(h).any(|i| self.city_tokenable_free(h, i, c))
            })
            .collect();
        let white: Vec<usize> = ok
            .iter()
            .copied()
            .filter(|&h| TILES[self.hexes[h].tile as usize].color == 0)
            .collect();
        if white.is_empty() { ok } else { white }
    }

    /// Whether `h` is a home of a company other than `c` that has not yet operated.
    fn home_of_one_yet_to_operate(&self, h: usize, c: usize) -> bool {
        (0..NCORPS).any(|d| {
            d != c
                && !self.corps[d].operated
                && (CORP_HOMES[d].contains(&(h as u8)) || self.corps[d].home == h as u8)
        })
    }
}
