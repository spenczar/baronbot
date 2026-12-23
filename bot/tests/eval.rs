//! The evaluation's caches must never change an answer.

use std::collections::HashMap;
use std::path::Path;

use bot::eval::company_map_key;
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
