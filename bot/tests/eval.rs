//! The evaluation's caches must never change an answer.

use std::collections::HashMap;
use std::path::Path;

use bot::eval::{company_map_key, company_runs, settled};
use bot::starts::read_trace;

/// Runs are cached by a fingerprint of the hexes a company's track reaches
/// (`company_map_key`), on the grounds that its routes cannot leave them. Every position of
/// the human games with the same fingerprint must give the same best runs.
#[test]
fn a_company_map_key_settles_its_runs() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../traces/human.txt.gz");
    let mut seen: HashMap<(u64, u8), u32> = HashMap::new();
    let mut repeats = 0;
    for g in read_trace(&path).unwrap() {
        let mut s = g.position(0).unwrap();
        for (i, mv) in g.moves.iter().enumerate() {
            if i % 3 == 0 {
                for c in 0..sim::NCORPS {
                    if !s.corps[c].ipoed {
                        continue;
                    }
                    let key = company_map_key(&s, c);
                    // every kind but the D, whose unlimited routes are slow to find
                    for kind in 0..6u8 {
                        let r = s.revenue_with(c, &[kind]);
                        if let Some(old) = seen.insert((key, kind), r) {
                            repeats += 1;
                            assert_eq!(
                                old,
                                r,
                                "{} {}: company {c}, train {kind}",
                                g.name,
                                s.label()
                            );
                        }
                    }
                }
            }
            s.apply(sim::Move::parse(mv).unwrap());
        }
    }
    assert!(repeats > 10_000, "only {repeats} repeated keys");
}

/// A brown split takes the other companies' tokens off the city until the layer's turn is
/// over (G1894::Step::Track#update_token!), and the search scores the line on the first of
/// those owners' decisions. `settled` puts every waiting token back. A company may still run
/// less for it, when another's token goes back in the half it ran through, but in the human
/// games far more run more.
#[test]
fn a_split_city_is_scored_with_its_tokens_back() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../traces/human.txt.gz");
    let (mut waits, mut gains, mut losses) = (0, 0, 0);
    for g in read_trace(&path).unwrap() {
        let mut s = g.position(0).unwrap();
        for mv in &g.moves {
            if s.turn_of().1 == "replace_token" && s.nsaved > 0 {
                waits += 1;
                let t = settled(&s).unwrap();
                assert_eq!(t.nsaved, 0, "{} {}", g.name, s.label());
                let (before, after) = (company_runs(&s), company_runs(&t));
                for c in 0..sim::NCORPS {
                    let back = (0..4).any(|i| s.corps[c].tok_hex[i] != t.corps[c].tok_hex[i]);
                    if back {
                        gains += (after[c] > before[c]) as u32;
                        losses += (after[c] < before[c]) as u32;
                    }
                }
            }
            s.apply(sim::Move::parse(mv).unwrap());
        }
    }
    println!("{waits} waits, {gains} gains, {losses} losses");
    assert!(
        waits > 100 && gains > 10 * losses,
        "{waits} waits, {gains} gains, {losses} losses"
    );
}
