//! Rules that surprised us, each pinned to a trace position where it shows.

mod common;

use common::{legal_text, read, root, setup_of};
use sim::{BELGE, Move, OUEST, State};

/// The position before move `n` of a trace game.
fn position(file: &str, game: &str, n: usize) -> State {
    let games = read(&root().join("traces").join(file));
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
    let s = position("random.txt.gz", "random-52", 418);
    let moves = legal(&s);
    assert_eq!(s.operator(), BELGE as usize);
    for m in ["lay 7 1 H15", "lay 8 0 H15", "lay 9 5 H15"] {
        assert!(moves.iter().any(|x| x == m), "{m} missing");
    }
}

/// A bankrupt president keeps any shares that cannot be sold. Selling Ouest, the company
/// that must buy the train, would hand its presidency to C, and the market was full for
/// PLM and LF (engine/lib/engine/step/emergency_money.rb). The player's cash goes to the
/// bank, not to the company (Bankrupt#process_bankrupt, engine/lib/engine/step/bankrupt.rb).
#[test]
fn bankrupt_president_keeps_unsellable_shares() {
    let before = position("random.txt.gz", "random-3", 892);
    let after = position("random.txt.gz", "random-3", 893);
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
    let before = position("random.txt.gz", "random-1", 131);
    let after = position("random.txt.gz", "random-1", 132);
    let (a, b) = (&before.corps[OUEST as usize], &after.corps[OUEST as usize]);
    assert_eq!(a.ntrains, 0);
    assert_eq!((b.row, b.col), (a.row, a.col - 1));
}
