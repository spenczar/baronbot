//! Moves, packed into a u64, and their text (docs/01-simulator.md, "Move text").

use std::fmt;

use crate::data::{COMPANY_NAMES, CORP_NAMES, HEX_NAMES, LAID_TILES, NONE, TILES, TRAIN_NAMES};

/// Kinds of move. The names follow the move text.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Kind {
    Pass,
    Bid,
    Par,
    Home,
    BuyIpo,
    BuyMarket,
    Sell,
    Redeem,
    Reissue,
    Lay,
    Token,
    Run,
    Pay,
    Hold,
    TrainDepot,
    TrainFrom,
    Trade,
    Private,
    Ferry,
    Discard,
    Bankrupt,
}

const KINDS: [Kind; 21] = [
    Kind::Pass,
    Kind::Bid,
    Kind::Par,
    Kind::Home,
    Kind::BuyIpo,
    Kind::BuyMarket,
    Kind::Sell,
    Kind::Redeem,
    Kind::Reissue,
    Kind::Lay,
    Kind::Token,
    Kind::Run,
    Kind::Pay,
    Kind::Hold,
    Kind::TrainDepot,
    Kind::TrainFrom,
    Kind::Trade,
    Kind::Private,
    Kind::Ferry,
    Kind::Discard,
    Kind::Bankrupt,
];

/// A move. Bits: kind 0-4, by 5-8 (the private acting for the company, or 15), a 9-16,
/// b 17-24, then either c 25-32 or an amount: the amount or low end 25-43, the high end
/// 44-62, ranged 63. Only a lay uses c, and a lay has no amount. A ranged move is a
/// legal-list entry covering every amount from low to high; `apply` takes one amount.
///
/// Amounts get 19 bits because cash has no ceiling: once LRC is sold, every round of
/// passes in the auction pays the privates again, and bids follow the cash up.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Move(pub u64);

/// kind, by, a and b: everything but c or the amount
const ARGS: u64 = (1 << 25) - 1;
const AMOUNT: u32 = 1 << 19;
const NOBODY: u64 = 15;

impl Move {
    pub fn new(kind: Kind, a: u8, b: u8, c: u8) -> Move {
        Move(kind as u64 | NOBODY << 5 | (a as u64) << 9 | (b as u64) << 17 | (c as u64) << 25)
    }
    pub fn pass() -> Move {
        Move::new(Kind::Pass, 0, 0, 0)
    }
    /// Done by a private company owned by the acting company: "LRC lay ...".
    pub fn by(self, company: u8) -> Move {
        Move(self.0 & !(NOBODY << 5) | (company as u64 & NOBODY) << 5)
    }
    pub fn amount(self, n: u32) -> Move {
        assert!(n < AMOUNT, "amount {n} does not fit in a move");
        Move(self.0 & ARGS | (n as u64) << 25 | (n as u64) << 44)
    }
    pub fn range(self, lo: u32, hi: u32) -> Move {
        assert!(
            lo < AMOUNT && hi < AMOUNT,
            "amounts {lo}..{hi} do not fit in a move"
        );
        Move(self.0 & ARGS | (lo as u64) << 25 | (hi as u64) << 44 | 1 << 63)
    }
    pub fn kind(self) -> Kind {
        KINDS[(self.0 & 31) as usize]
    }
    /// The private company acting, or NONE.
    pub fn company(self) -> u8 {
        match (self.0 >> 5) & NOBODY {
            NOBODY => NONE,
            c => c as u8,
        }
    }
    pub fn a(self) -> u8 {
        (self.0 >> 9) as u8
    }
    pub fn b(self) -> u8 {
        (self.0 >> 17) as u8
    }
    pub fn c(self) -> u8 {
        (self.0 >> 25) as u8
    }
    pub fn lo(self) -> u32 {
        ((self.0 >> 25) as u32) & (AMOUNT - 1)
    }
    pub fn hi(self) -> u32 {
        ((self.0 >> 44) as u32) & (AMOUNT - 1)
    }
    pub fn ranged(self) -> bool {
        self.0 >> 63 != 0
    }
    /// The move without its amount, for matching a played move to a legal-list entry.
    pub fn stem(self) -> u64 {
        self.0 & ARGS
    }
    /// A ranged entry's amounts go up from the low end in steps of this. A bid must
    /// raise the minimum by a multiple of 5 (MUST_BID_INCREMENT_MULTIPLE in
    /// G1894::Game, checked in Step::Auctioner#add_bid), which the range text leaves out.
    pub fn step(self) -> u32 {
        if self.kind() == Kind::Bid { 5 } else { 1 }
    }
    /// Whether a played move is an instance of this legal-list entry.
    pub fn covers(self, m: Move) -> bool {
        if !self.ranged() {
            return self == m;
        }
        self.stem() == m.stem()
            && (self.lo()..=self.hi()).contains(&m.lo())
            && (m.lo() - self.lo()).is_multiple_of(self.step())
    }

    pub fn parse(text: &str) -> Option<Move> {
        let mut w: Vec<&str> = text.split(' ').collect();
        let mut by = NONE;
        if let Some(i) = COMPANY_NAMES.iter().position(|x| *x == w[0]) {
            by = i as u8;
            w.remove(0);
        }
        let company = |s: &str| COMPANY_NAMES.iter().position(|x| *x == s).map(|i| i as u8);
        let corp = |s: &str| CORP_NAMES.iter().position(|x| *x == s).map(|i| i as u8);
        let hex = |s: &str| HEX_NAMES.iter().position(|x| *x == s).map(|i| i as u8);
        let train = |s: &str| TRAIN_NAMES.iter().position(|x| *x == s).map(|i| i as u8);
        let tile = |s: &str| {
            TILES[..LAID_TILES]
                .iter()
                .position(|t| t.name == s)
                .map(|i| i as u8)
        };
        let num = |s: &str| s.parse::<u32>().ok();
        let m = match w.as_slice() {
            ["pass"] => Move::pass(),
            ["bid", c, n] => Move::new(Kind::Bid, company(c)?, 0, 0).amount(num(n)?),
            ["par", c, n] => Move::new(Kind::Par, corp(c)?, 0, 0).amount(num(n)?),
            ["home", h] => Move::new(Kind::Home, hex(h)?, 0, 0),
            ["buy", c, "ipo"] => Move::new(Kind::BuyIpo, corp(c)?, 0, 0),
            ["buy", c, "market"] => Move::new(Kind::BuyMarket, corp(c)?, 0, 0),
            ["sell", c, n] => Move::new(Kind::Sell, corp(c)?, num(n)? as u8, 0),
            ["redeem", n] => Move::new(Kind::Redeem, num(n)? as u8, 0, 0),
            ["reissue"] => Move::new(Kind::Reissue, 0, 0, 0),
            ["lay", t, r, h] => Move::new(Kind::Lay, tile(t)?, num(r)? as u8, hex(h)?),
            ["token", h, c] => Move::new(Kind::Token, hex(h)?, num(c)? as u8, 0),
            ["run", n] => Move::new(Kind::Run, 0, 0, 0).amount(num(n)?),
            ["pay"] => Move::new(Kind::Pay, 0, 0, 0),
            ["hold"] => Move::new(Kind::Hold, 0, 0, 0),
            ["train", "depot"] => Move::new(Kind::TrainDepot, 0, 0, 0),
            ["train", c, t, n] => {
                Move::new(Kind::TrainFrom, corp(c)?, train(t)?, 0).amount(num(n)?)
            }
            ["trade", t] => Move::new(Kind::Trade, train(t)?, 0, 0),
            ["private", c, n] => Move::new(Kind::Private, company(c)?, 0, 0).amount(num(n)?),
            ["ferry"] => Move::new(Kind::Ferry, 0, 0, 0),
            ["discard", t] => Move::new(Kind::Discard, train(t)?, 0, 0),
            ["bankrupt"] => Move::new(Kind::Bankrupt, 0, 0, 0),
            _ => return None,
        };
        Some(if by == NONE { m } else { m.by(by) })
    }
}

impl fmt::Display for Move {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        if self.company() != NONE {
            write!(f, "{} ", COMPANY_NAMES[self.company() as usize])?;
        }
        let amount = |f: &mut fmt::Formatter| {
            if self.ranged() {
                write!(f, "{}..{}", self.lo(), self.hi())
            } else {
                write!(f, "{}", self.lo())
            }
        };
        let (a, b, c) = (self.a() as usize, self.b() as usize, self.c() as usize);
        match self.kind() {
            Kind::Pass => write!(f, "pass"),
            Kind::Bid => {
                write!(f, "bid {} ", COMPANY_NAMES[a])?;
                amount(f)
            }
            Kind::Par => {
                write!(f, "par {} ", CORP_NAMES[a])?;
                amount(f)
            }
            Kind::Home => write!(f, "home {}", HEX_NAMES[a]),
            Kind::BuyIpo => write!(f, "buy {} ipo", CORP_NAMES[a]),
            Kind::BuyMarket => write!(f, "buy {} market", CORP_NAMES[a]),
            Kind::Sell => write!(f, "sell {} {}", CORP_NAMES[a], b),
            Kind::Redeem => write!(f, "redeem {a}"),
            Kind::Reissue => write!(f, "reissue"),
            Kind::Lay => write!(f, "lay {} {} {}", TILES[a].name, b, HEX_NAMES[c]),
            Kind::Token => write!(f, "token {} {}", HEX_NAMES[a], b),
            Kind::Run => {
                write!(f, "run ")?;
                amount(f)
            }
            Kind::Pay => write!(f, "pay"),
            Kind::Hold => write!(f, "hold"),
            Kind::TrainDepot => write!(f, "train depot"),
            Kind::TrainFrom => {
                write!(f, "train {} {} ", CORP_NAMES[a], TRAIN_NAMES[b])?;
                amount(f)
            }
            Kind::Trade => write!(f, "trade {}", TRAIN_NAMES[a]),
            Kind::Private => {
                write!(f, "private {} ", COMPANY_NAMES[a])?;
                amount(f)
            }
            Kind::Ferry => write!(f, "ferry"),
            Kind::Discard => write!(f, "discard {}", TRAIN_NAMES[a]),
            Kind::Bankrupt => write!(f, "bankrupt"),
        }
    }
}

impl fmt::Debug for Move {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "Move({self})")
    }
}
