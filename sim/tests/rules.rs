//! Rules that surprised us, each pinned to a trace position where it shows. Games from the
//! large ignored runs live in sim/tests/games.

mod common;

use common::{legal_text, read, root, setup_of};
use sim::{BELGE, CFOR, Move, OUEST, PLM, State};

/// The position before move `n` of a trace game.
fn position(file: &str, game: &str, n: usize) -> State {
    let games = read(&root().join(file));
    let g = games.iter().find(|g| g.name == game).unwrap();
    let mut s = State::new(&setup_of(g));
    for row in &g.rows[..n] {
        s.apply(Move::parse(&row.mv).unwrap());
    }
    s
}

fn legal(s: &State) -> Vec<String> {
    legal_text(s).0.lines().map(String::from).collect()
}

/// Nord placed both home tokens at the start of its turn, filling the one-slot city on
/// G14, but G1894::Game#place_home_token (engine/lib/engine/game/g_1894/game.rb) places
/// them without clearing the graph. Belge's connected hexes were cached in the previous
/// operating round, so Belge still reaches H15 through G14 (engine/lib/engine/graph.rb).
#[test]
fn two_home_tokens_leave_the_graph_stale() {
    let s = position("traces/random.txt.gz", "random-52", 418);
    let moves = legal(&s);
    assert_eq!(s.operator(), BELGE as usize);
    for m in ["lay 7 1 H15", "lay 8 0 H15", "lay 9 5 H15"] {
        assert!(moves.iter().any(|x| x == m), "{m} missing");
    }
}

/// LF chose H9 for its home in the stock round, and later put its home token on the brown
/// tile there. Neither change clears the graph: G1894::Game#late_corporation_home_hex adds
/// the reservation with Tile#add_reservation!, and #place_home_token_brown_tile places the
/// token with City#place_token (engine/lib/engine/game/g_1894/game.rb). CFOR's tokenable
/// cities were cached in the operating round before, so the engine still opens its token
/// step and its graph still lists the city. But City#place_token checks the city afresh,
/// finds no slot and refuses (engine/lib/engine/part/city.rb), so the token is not a legal
/// move and CFOR can only pass.
#[test]
fn a_late_home_leaves_tokenable_cities_stale() {
    let s = position(
        "sim/tests/games/random-1000894.txt.gz",
        "random-1000894",
        1198,
    );
    assert_eq!(s.operator(), CFOR as usize);
    assert_eq!(s.turn_of().1, "token");
    assert_eq!(legal(&s), ["pass"]);
}

/// On Paris, G1894::Step::Track#legal_tile_rotation? lets a brown tile through at the one
/// rotation that keeps PLM's city in place, but Tracker#check_track_restrictions! then
/// refuses the lay if a city loses an exit (engine/lib/engine/step/tracker.rb). Here both
/// brown Paris tiles would drop the track on two edges, so neither may be laid, though the
/// engine's own tile picker offers them.
#[test]
fn paris_refuses_brown_tiles_that_drop_track() {
    let s = position(
        "sim/tests/games/random-1008808.txt.gz",
        "random-1008808",
        550,
    );
    assert_eq!(s.operator(), PLM as usize);
    assert!(
        !legal(&s)
            .iter()
            .any(|m| m.starts_with("lay ") && m.ends_with(" G6"))
    );
}

/// A bankrupt president keeps any shares that cannot be sold. Selling Ouest, the company
/// that must buy the train, would hand its presidency to C, and the market was full for
/// PLM and LF (engine/lib/engine/step/emergency_money.rb). The player's cash goes to the
/// bank, not to the company (Bankrupt#process_bankrupt, engine/lib/engine/step/bankrupt.rb).
#[test]
fn bankrupt_president_keeps_unsellable_shares() {
    let before = position("traces/random.txt.gz", "random-3", 892);
    let after = position("traces/random.txt.gz", "random-3", 893);
    let d = 3;
    assert_eq!(before.operator(), OUEST as usize);
    assert!(after.players[d].bankrupt);
    assert_eq!(after.players[d].cash, 0);
    assert_eq!(after.players[d].shares, before.players[d].shares);
    assert_eq!(after.corps[OUEST as usize].pres, d as u8);
    assert_eq!(
        after.corps[OUEST as usize].cash,
        before.corps[OUEST as usize].cash
    );
    assert!(after.finished);
}

/// A company with no trains skips its run, and skipping Dividend withholds nothing, which
/// still moves the share price left (Dividend#skip!, engine/lib/engine/step/dividend.rb).
#[test]
fn a_company_without_trains_still_withholds() {
    let before = position("traces/random.txt.gz", "random-1", 131);
    let after = position("traces/random.txt.gz", "random-1", 132);
    let (a, b) = (&before.corps[OUEST as usize], &after.corps[OUEST as usize]);
    assert_eq!(a.ntrains, 0);
    assert_eq!((b.row, b.col), (a.row, a.col - 1));
}

/// Game::Base#process_action (engine/lib/engine/game/base.rb): when a round finishes in turn
/// 100 or later, the game ends unfinished instead of starting the next round. Bots that
/// mostly pass reach it; here SR100 ends and no operating round follows.
#[test]
fn a_round_finished_in_turn_100_ends_the_game() {
    let file = "sim/tests/games/bot-1-546.txt.gz";
    let before = position(file, "bot-1-546", 2015);
    assert_eq!(before.label(), "SR100");
    assert!(!before.over());
    let after = position(file, "bot-1-546", 2016);
    assert!(after.over());
    assert!(legal(&after).is_empty());
}

/// Once LRC is sold, a round of passes in the auction pays the privates again
/// (Step::WaterfallAuction#all_passed!, engine/lib/engine/step/waterfall_auction.rb), so cash has no ceiling
/// and neither do bids. After 2,791 moves the bids run past 32,767.
#[test]
fn bids_follow_cash_past_32767() {
    let s = position("sim/tests/games/bot-1-275.txt.gz", "bot-1-275", 2791);
    let moves = legal(&s);
    assert!(moves.iter().any(|m| m == "bid BMS 330..32795"), "{moves:?}");
}
