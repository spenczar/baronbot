//! Rules that surprised us, each pinned to a trace position where it shows. Games from the
//! large ignored runs live in sim/tests/games.

mod common;

use common::{legal_text, read, root, setup_of};
use sim::data::HEX_NAMES;
use sim::{BELGE, CFOR, Move, NORD, OUEST, PLM, State};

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

/// Nord places both home tokens at the start of its turn and fills the one-slot city on
/// G14, so Belge's track no longer runs through G14 to H15. G1894::Game#place_home_token
/// (engine/lib/engine/game/g_1894/game.rb) does not clear the engine's graph, which goes on
/// offering H15 from what it cached in the previous operating round. We answer from the map
/// as it is (docs/engine-quirks.md).
#[test]
fn two_home_tokens_block_track_at_once() {
    let s = position("traces/random.txt.gz", "random-52", 418);
    let moves = legal(&s);
    assert_eq!(s.operator(), BELGE as usize);
    assert!(moves.iter().any(|x| x == "lay 8 0 H7"));
    assert!(!moves.iter().any(|x| x.ends_with(" H15")), "{moves:?}");
}

/// LF chose H9 for its home in the stock round and later put its home token on the brown
/// tile there, which leaves CFOR no city to token. Neither change clears the engine's graph
/// (G1894::Game#late_corporation_home_hex and #place_home_token_brown_tile), so the engine
/// opens CFOR's token step from a stale list and then refuses the token. From the map as it
/// is, CFOR has nothing to token and skips the step; with no trains it cannot run, so it
/// withholds and goes on to buy a train.
#[test]
fn a_late_home_closes_the_token_step_at_once() {
    let s = position(
        "sim/tests/games/random-1000894.txt.gz",
        "random-1000894",
        1198,
    );
    assert_eq!(s.operator(), CFOR as usize);
    assert_eq!(s.turn_of().1, "train");
    assert!(!legal(&s).iter().any(|m| m.starts_with("token")));
}

/// Both of Nord's homes are brown when it first operates. One has a city reserved for it,
/// so a token goes straight there, while G14 waits for Nord to pick a city.
/// G1894::Game#place_home_token_brown_tile (engine/lib/engine/game/g_1894/game.rb) takes
/// the company's next unused token for each, which is the same token both times: it goes
/// on the reserved city, G14 waits for a token that is already down, and the engine cannot
/// go on. Here each home gets its own token, as rules 7.3.1 say: a marker on each home
/// hexagon.
#[test]
fn two_brown_homes_get_a_token_each() {
    let file = "sim/tests/games/random-1002707.txt.gz";
    let mut s = position(file, "random-1002707", 377);
    let hex = |name: &str| HEX_NAMES.iter().position(|x| *x == name).unwrap() as u8;
    let nord = NORD as usize;
    assert_eq!(s.operator(), nord);
    assert_eq!(s.turn_of().1, "home_token");
    assert_eq!(legal(&s), ["token G14 0", "token G14 1"]);
    s.apply(Move::parse("token G14 0").unwrap());
    assert_ne!(s.turn_of().1, "home_token");
    let down = s.corps[nord].tok_hex;
    assert!(
        down.contains(&hex("G14")) && down.contains(&hex("D9")),
        "{down:?}"
    );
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

/// Rules 11.3.3: a late company's home "is not a home hexagon of another public company that
/// has not yet operated". G1894::Game#late_corporation_possible_home_hexes
/// (engine/lib/engine/game/g_1894/game.rb) checks only reservations on the tile, which miss
/// a home reserved in a city, so the site offers Paris before PLM has run, and AG's D15 to
/// LB before AG has, which can leave LB nowhere to put its home token
/// (docs/engine-quirks.md). Here PLM has not operated, so LF may not choose Paris (G6).
#[test]
fn a_late_home_is_never_a_home_of_one_yet_to_operate() {
    let s = position("traces/human.txt.gz", "269212", 347);
    assert!(!s.corps[PLM as usize].operated);
    assert_eq!(legal(&s), ["home D11", "home E2"]);
}
