//! The opening auction: Engine::Step::WaterfallAuction and CompanyPendingPar.

use crate::data::*;
use crate::moves::{Kind, Move};
use crate::state::*;

impl State {
    pub(crate) fn start_auction(&mut self) {
        self.round = Round::Auction;
        self.nentities = self.nplayers;
        let n = self.n();
        self.entities[..n].copy_from_slice(&self.order[..n]);
        self.entity_index = 0;
    }

    /// Privates for sale, cheapest first (the step sorts them by value).
    pub(crate) fn sale_order(&self) -> impl Iterator<Item = usize> + '_ {
        let mut list: Vec<usize> = (0..NCOMPANIES)
            .filter(|&c| self.for_sale & 1 << c != 0)
            .collect();
        list.sort_by_key(|&c| COMPANY_VALUE[c]);
        list.into_iter()
    }

    fn cheapest_for_sale(&self) -> Option<usize> {
        self.sale_order().next()
    }

    fn nbids(&self, co: usize) -> usize {
        self.bids[co][..self.n()].iter().filter(|&&b| b > 0).count()
    }

    /// The company up for auction, when two or more players bid on it.
    pub(crate) fn live_auction(&self) -> Option<usize> {
        let co = self.auctioning;
        (co != NONE && self.nbids(co as usize) > 1).then_some(co as usize)
    }

    fn lowest_bidder(&self, co: usize) -> usize {
        (0..self.n())
            .filter(|&p| self.bids[co][p] > 0)
            .min_by_key(|&p| self.bids[co][p])
            .unwrap()
    }

    /// Who acts in the auction round.
    pub(crate) fn auction_entity(&self) -> usize {
        if self.npending_par > 0 {
            return self.companies[self.pending_par[0] as usize].owner as usize;
        }
        match self.live_auction() {
            Some(co) => self.lowest_bidder(co),
            None => self.entities[self.entity_index as usize] as usize,
        }
    }

    fn company_min_bid(&self, co: usize) -> i32 {
        COMPANY_VALUE[co] as i32 - self.companies[co].discount as i32
    }

    fn may_purchase(&self, co: usize) -> bool {
        self.live_auction().is_none() && self.cheapest_for_sale() == Some(co)
    }

    fn min_bid(&self, co: usize) -> i32 {
        if self.may_purchase(co) {
            return self.company_min_bid(co);
        }
        let high = self.bids[co][..self.n()].iter().copied().max().unwrap_or(0);
        (if high > 0 {
            high as i32
        } else {
            self.company_min_bid(co)
        }) + MIN_BID_INCREMENT as i32
    }

    fn committed(&self, p: usize) -> i32 {
        (0..NCOMPANIES).map(|co| self.bids[co][p] as i32).sum()
    }

    fn max_bid(&self, p: usize, co: usize) -> i32 {
        self.players[p].cash - self.committed(p) + self.bids[co][p] as i32
    }

    pub(crate) fn auction_legal(&self, buf: &mut Vec<Move>) {
        if self.npending_par > 0 {
            // CompanyPendingPar offers every par price on the market, 100 included
            let co = self.pending_par[0] as usize;
            let corp = COMPANY_MAJOR[co];
            for (r, c) in par_spaces() {
                buf.push(Move::new(Kind::Par, corp, 0, 0).amount(MARKET[r][c] as u32));
            }
            return;
        }
        let e = self.auction_entity();
        let live = self.auctioning;
        let list: Vec<usize> = if live != NONE {
            vec![live as usize]
        } else {
            self.sale_order().collect()
        };
        for co in list {
            let lo = self.min_bid(co);
            let mut hi = self.max_bid(e, co);
            if self.may_purchase(co) && lo <= hi {
                hi = lo; // the cheapest private is bought at its price
            }
            if hi != lo {
                hi -= hi.rem_euclid(5);
            }
            if lo <= hi {
                buf.push(Move::new(Kind::Bid, co as u8, 0, 0).range(lo as u32, hi as u32));
            }
        }
        buf.push(Move::pass());
    }

    pub(crate) fn auction_apply(&mut self, m: Move) {
        if self.npending_par > 0 {
            let co = self.pending_par[0] as usize;
            let corp = COMPANY_MAJOR[co] as usize;
            let p = self.companies[co].owner as usize;
            let (r, c) = par_spaces()
                .find(|&(r, c)| MARKET[r][c] as u32 == m.lo())
                .unwrap();
            self.par(corp, r as u8, c as u8);
            self.corps[corp].ipoed = true;
            self.corps[corp].pres = p as u8;
            self.check_float(corp);
            self.pending_par[0] = self.pending_par[1];
            self.npending_par -= 1;
            self.end_auction_if_done();
            return;
        }
        let e = self.auction_entity();
        match m.kind() {
            Kind::Pass => {
                if self.live_auction().is_some() {
                    let co = self.auctioning as usize;
                    self.bids[co][e] = 0;
                    self.resolve_bids();
                } else {
                    self.players[e].passed = true;
                    if (0..self.n()).all(|i| self.players[self.entities[i] as usize].passed) {
                        self.all_passed();
                    }
                    self.next_entity_index();
                }
            }
            Kind::Bid => {
                let co = m.a() as usize;
                let price = m.lo() as u16;
                self.players[e].passed = false;
                if self.live_auction().is_some() {
                    self.bids[co][e] = price;
                } else {
                    if self.may_purchase(co) {
                        self.buy_company(e, co, price as i32);
                        self.resolve_bids();
                    } else {
                        self.bids[co][e] = price;
                    }
                    self.next_entity_index();
                }
            }
            _ => unreachable!("{m} in the auction"),
        }
        self.end_auction_if_done();
    }

    fn next_entity_index(&mut self) {
        self.entity_index = (self.entity_index + 1) % self.nentities;
    }

    fn resolve_bids(&mut self) {
        while let Some(co) = self.cheapest_for_sale() {
            self.auctioning = NONE;
            match self.nbids(co) {
                1 => {
                    let p = (0..self.n()).find(|&p| self.bids[co][p] > 0).unwrap();
                    let price = self.bids[co][p] as i32;
                    self.bids[co] = [0; MAX_PLAYERS];
                    self.buy_company(p, co, price);
                }
                0 => break,
                _ => {
                    self.auctioning = co as u8;
                    break;
                }
            }
        }
    }

    fn all_passed(&mut self) {
        if self.for_sale & 1 << LRC != 0 {
            // nobody bought anything: the cheapest private gets cheaper, and is given away
            // to the next player once it is free
            self.companies[LRC as usize].discount += 5;
            if self.company_min_bid(LRC as usize) <= 0 {
                self.next_entity_index();
                let p = self.entities[self.entity_index as usize] as usize;
                self.buy_company(p, LRC as usize, 0);
                self.resolve_bids();
            }
        } else {
            self.payout_companies();
        }
        for i in 0..self.n() {
            self.players[self.entities[i] as usize].passed = false;
        }
    }

    fn buy_company(&mut self, p: usize, co: usize, price: i32) {
        self.companies[co].owner = p as u8;
        self.players[p].cash -= price;
        self.for_sale &= !(1 << co);
        self.bids[co] = [0; MAX_PLAYERS];
        // G1894::Game#after_buy_company: the Nord minor shareholding brings a Nord share,
        // with no change of president
        if co == NMINORS as usize {
            self.corps[NORD as usize].ipo -= 1;
            self.players[p].shares[NORD as usize] += 1;
        }
        if COMPANY_MAJOR[co] != NONE {
            self.pending_par[self.npending_par as usize] = co as u8;
            self.npending_par += 1;
        }
    }

    /// Game::Base#payout_companies: players in order, then companies.
    pub(crate) fn payout_companies(&mut self) {
        let mut list: Vec<(u32, u32, &str, usize)> = Vec::new();
        for co in 0..NCOMPANIES {
            let owner = self.companies[co].owner;
            let rev = self.company_revenue(co);
            if owner == NONE || rev == 0 {
                continue;
            }
            let key = if owner < BY_CORP {
                self.order.iter().position(|&x| x == owner).unwrap() as u32
            } else {
                1000 + (owner - BY_CORP) as u32
            };
            list.push((key, rev, COMPANY_NAMES[co], co));
        }
        list.sort();
        for (_, rev, _, co) in list {
            let owner = self.companies[co].owner;
            if owner < BY_CORP {
                self.players[owner as usize].cash += rev as i32;
            } else {
                self.corps[(owner - BY_CORP) as usize].cash += rev as i32;
            }
        }
    }

    /// A private's income now.
    pub fn company_revenue(&self, co: usize) -> u32 {
        let co8 = co as u8;
        if co8 == AR && self.companies[co].owner != NONE && self.companies[co].owner >= BY_CORP {
            return 10;
        }
        if co8 == SQG {
            // 70 once Saint-Quentin is green, 100 once brown
            let t = self.hexes[SQ_HEX as usize].tile as usize;
            return match TILES[t].color {
                2 => 70,
                c if c >= 3 => 100,
                _ => 0,
            };
        }
        COMPANY_REVENUE[co] as u32
    }

    fn end_auction_if_done(&mut self) {
        if self.for_sale == 0 && self.npending_par == 0 {
            // G1894::Game#init_round_finished rotates the players to the next in turn
            let k = self.entity_index as usize;
            let n = self.n();
            let old = self.order;
            for i in 0..n {
                self.order[i] = old[(i + k) % n];
            }
            self.start_stock();
        }
    }
}
