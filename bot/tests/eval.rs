//! The evaluation's caches must never change an answer.

use std::collections::HashMap;
use std::path::Path;

use bot::eval::{company_map_key, company_runs, ors_left, settled};
use bot::plans;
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

/// Track plans are cached by what they are found from (`plans::find`). Found in a thread that
/// has seen nothing, in the order a game is played and again backwards, they must be the
/// same. Keyed by only the part of the map a company reached, plans cut by another
/// company's lay beside it, or found for other rounds left, came back from the cache, and a
/// fair test's results depended on which games each thread had played before.
#[test]
fn track_plans_do_not_depend_on_what_was_found_before() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../traces/human.txt.gz");
    let mut positions = Vec::new();
    for g in read_trace(&path).unwrap().iter().take(12) {
        let mut s = g.position(0).unwrap();
        for (i, mv) in g.moves.iter().enumerate() {
            if i % 7 == 0 && !s.over() {
                positions.push(s);
            }
            s.apply(sim::Move::parse(mv).unwrap());
        }
    }
    let find_all = |order: Vec<usize>| {
        let positions = &positions;
        std::thread::scope(|sc| {
            sc.spawn(move || {
                let mut out = vec![String::new(); positions.len()];
                for i in order {
                    let s = &positions[i];
                    let rounds = ors_left(s, 2.5);
                    out[i] = (0..sim::NCORPS)
                        .map(|c| format!("{:?}", plans::find(s, c, 4, rounds).list()))
                        .collect();
                }
                out
            })
            .join()
            .unwrap()
        })
    };
    let n = positions.len();
    let forward = find_all((0..n).collect());
    let backward = find_all((0..n).rev().collect());
    let differ = (0..n).filter(|&i| forward[i] != backward[i]).count();
    assert!(n > 1000, "only {n} positions");
    assert_eq!(differ, 0, "{differ} of {n} positions found other plans");
}

/// With `plan_upgrades`, a city a company already reaches is a plan's target, upgraded, and
/// with `plan_trains` plans count the trains to come. Found at positions of the human games,
/// some plans upgrade a city the company reaches, none splits one (its tokens cannot be
/// seated on a planned map), and the trains to come run in order within the rounds left.
#[test]
fn plans_aim_at_upgrades_and_count_the_trains_to_come() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../traces/human.txt.gz");
    let (mut upgrades, mut splits) = (0, 0);
    for g in read_trace(&path).unwrap().iter().take(12) {
        let mut s = g.position(0).unwrap();
        for (i, mv) in g.moves.iter().enumerate() {
            if i % 5 == 0 && !s.over() {
                let rounds = ors_left(&s, 2.5);
                for c in 0..sim::NCORPS {
                    let sched = bot::eval::schedule(&s, c, rounds, 2.5);
                    for w in sched.windows(2) {
                        assert!(w[0].until <= w[1].from);
                    }
                    assert!(sched.iter().all(|x| 0.0 <= x.from && x.until <= rounds));
                    let opts = plans::Opts {
                        sched: &sched,
                        upgrades: true,
                    };
                    let reached = s.graph(c).nodes;
                    for p in plans::find_with(&s, c, 4, rounds, opts).list() {
                        for l in p.lays() {
                            let (old, new) = (
                                &sim::data::TILES[l.old as usize],
                                &sim::data::TILES[l.tile as usize],
                            );
                            if reached[l.hex as usize] != 0 && !old.cities.is_empty() {
                                upgrades += 1;
                            }
                            if !old.cities.is_empty() && new.cities.len() != old.cities.len() {
                                splits += 1;
                            }
                        }
                    }
                }
            }
            s.apply(sim::Move::parse(mv).unwrap());
        }
    }
    assert!(upgrades > 100, "{upgrades}");
    assert_eq!(splits, 0);
}
