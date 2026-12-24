//! The bot's bids and passes in the private auction.
//!
//! The spec lets a bid be an exception to searching the turn, because its result shows only
//! when the other players have answered (docs/02-fair-test.md, "The bot"). Searched like any
//! other move, the auction went wrong three ways. A pass cost nothing, since the game's clock
//! stands still in the auction and every round of passes pays the privates' owners, so a bot
//! holding privates passed for ever. A bid counted as won at once, so two bots that valued a
//! private alike raised each other by 5 up to its full value, and the winner gained nothing:
//! SQG went for 445 against 90 in people's games, and its buyer lost. And every game played
//! the same auction, so one seat's mistake became a seat that almost never won.
//!
//! So here a bot buys the cheapest private, or bids on another, only while the price leaves
//! it a margin below what the private is worth to it (`eval::private_values`), and passes
//! otherwise. Of those, it takes the one that leaves it the most: a bid on a later private
//! reserves it before it comes up at its face for whoever is next. The margin is drawn
//! afresh at each decision, so bots differ in what they chase.

use sim::data::{COMPANY_VALUE, NONE};
use sim::{Kind, LRC, Move, NCOMPANIES, State};

use crate::eval::{horizon, private_values};
use crate::player::decider;
use crate::rng::Rng;
use crate::search::Bot;

/// The share of a private's worth a bot keeps back, drawn evenly from this range.
const MARGIN: (f64, f64) = (0.05, 0.35);

/// A bid or pass, or None for a decision the search should make (a par, say).
pub fn choose(s: &State, legal: &[Move], bot: &Bot, rng: &mut Rng) -> Option<Move> {
    if legal
        .iter()
        .any(|m| !matches!(m.kind(), Kind::Bid | Kind::Pass))
    {
        return None;
    }
    let pass = legal.iter().copied().find(|m| m.kind() == Kind::Pass);
    let me = decider(s);
    let worth = private_values(s, &bot.weights, horizon(s, &bot.weights));
    let keep = MARGIN.0 + (MARGIN.1 - MARGIN.0) * rng.float();
    let cheapest = (0..NCOMPANIES)
        .find(|&co| s.companies[co].owner == NONE && !s.companies[co].closed)
        .unwrap_or(NCOMPANIES);
    let mut best: Option<(f64, Move)> = None;
    for &m in legal.iter().filter(|m| m.kind() == Kind::Bid) {
        let co = m.a() as usize;
        let bids = &s.bids[co][..s.n()];
        let top = bids.iter().copied().max().unwrap_or(0);
        if top > 0 && bids[me] == top {
            // raising one's own top bid buys nothing
            continue;
        }
        let price = m.lo() as f64;
        let room = worth[co] * (1.0 - keep) - price;
        if room < 0.0 {
            continue;
        }
        // on a tie, buying the cheapest moves the auction on
        let better = best
            .is_none_or(|(r, b)| room > r || (room == r && co == cheapest && b.a() as usize != co));
        if better {
            best = Some((room, m.amount(m.lo())));
        }
    }
    let buy_cheapest = || {
        legal
            .iter()
            .find(|m| m.kind() == Kind::Bid && m.a() as usize == cheapest)
            .map(|m| m.amount(m.lo()))
    };
    match (best, pass) {
        (Some((_, m)), _) => Some(m),
        (None, Some(_)) if must_end_passing(s, me, cheapest) => buy_cheapest().or(pass),
        (None, Some(p)) => Some(p),
        // nothing worth the price and no pass: the cheapest at whatever it costs
        (None, None) => legal.first().map(|m| m.amount(m.lo())),
    }
}

/// Whether the bot should buy the cheapest private at its cost rather than pass. Once LRC is
/// sold, a round of passes makes nothing cheaper and pays each private's owner (rules 5.1),
/// so when nobody thinks the cheapest worth its cost the passing never ends. Of those who
/// can pay for it, whoever's privates pay least gains least from another round, so they buy.
fn must_end_passing(s: &State, me: usize, cheapest: usize) -> bool {
    if s.companies[LRC as usize].owner == NONE || cheapest == NCOMPANIES {
        return false;
    }
    let cost = COMPANY_VALUE[cheapest] as i32 - s.companies[cheapest].discount as i32;
    let can_pay = |p: usize| {
        let bid: i32 = (0..NCOMPANIES).map(|co| s.bids[co][p] as i32).sum();
        s.players[p].cash - bid >= cost
    };
    let income = |p: usize| -> u32 {
        (0..NCOMPANIES)
            .filter(|&co| s.companies[co].owner as usize == p && !s.companies[co].closed)
            .map(|co| s.company_revenue(co))
            .sum()
    };
    let mine = income(me);
    can_pay(me) && (0..s.n()).all(|p| !can_pay(p) || income(p) >= mine)
}
