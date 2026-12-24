//! What planning track rests on agrees with the legal moves.

mod common;

use std::collections::HashSet;

use common::{read, root, setup_of};
use sim::{CONNECTED, Ent, Kind, Move, State};

/// `lay_joining` finds a lay joining two sides of a hex, or a side to a stop, whenever some
/// legal lay there does, and only legal lays. Checked at every first lay of an operating turn
/// in the human games, where a lay and an upgrade are both allowed, on every hex the
/// company's track reaches that it can pay for.
#[test]
fn lay_joining_agrees_with_the_legal_lays() {
    let joins = sim::map::joins_table();
    let (mut found, mut positions) = (0, 0);
    for g in read(&root().join("traces/human.txt.gz")) {
        let mut s = State::new(&setup_of(&g));
        let mut buf = Vec::new();
        for row in &g.rows {
            let c = s.operator();
            if s.round == sim::Round::Operating
                && s.or.laid == 0
                && s.turn_of() == (Ent::Corp(c), "track")
            {
                buf.clear();
                s.legal(&mut buf);
                let legal: HashSet<(u8, u8, u8)> = buf
                    .iter()
                    .filter(|m| m.kind() == Kind::Lay)
                    .map(|m| (m.a(), m.b(), m.c()))
                    .collect();
                positions += 1;
                let graph = s.graph(c);
                for (h, &edges) in graph.hexes.iter().enumerate() {
                    if edges & CONNECTED == 0 || s.upgrade_cost(h) > s.corps[c].cash {
                        continue;
                    }
                    for a in (0..6u8).filter(|&a| edges & (1 << a) != 0) {
                        for to in (0..6u8).filter(|&b| b != a).map(Some).chain([None]) {
                            let some_legal = legal.iter().any(|&(t, r, hh)| {
                                let j = joins[t as usize * 6 + r as usize];
                                hh as usize == h
                                    && match to {
                                        Some(b) => j.sides & (1 << (a * 6 + b)) != 0,
                                        None => j.stops & (1 << a) != 0,
                                    }
                            });
                            let ours = s.lay_joining(c, h, a, to);
                            let at = format!("{} {} hex {h} side {a} to {to:?}", g.name, s.label());
                            assert_eq!(ours.is_some(), some_legal, "{at}");
                            if let Some((t, r)) = ours {
                                assert!(legal.contains(&(t as u8, r, h as u8)), "{at}: {t} {r}");
                                found += 1;
                            }
                        }
                    }
                }
            }
            if row.mv == "end" {
                break;
            }
            s.apply(Move::parse(&row.mv).unwrap());
        }
    }
    assert!(
        positions > 1000 && found > 10_000,
        "{positions} positions, {found} lays"
    );
}
