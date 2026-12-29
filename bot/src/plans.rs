//! Track plans (docs/05-track-plans.md): for each company, a few lays that would let it run
//! for more, found at the search's root and valued again at each position it scores.

use std::cell::RefCell;
use std::collections::{BinaryHeap, HashMap};

use sim::data::{COMPANY_BLOCKS, NEIGHBORS, NONE, PHASE_TILES, TILES};
use sim::map::{CITY, OFFBOARD, TOWN, is_edge, joins_table, paths};
use sim::{BY_CORP, CONNECTED, NCORPS, NHEXES, NTRAINS, Routes, State};

use crate::rng::mix;

/// The most lays a plan may hold: `plan_lays` is at most this.
pub const MAX_LAYS: usize = 6;
/// Plans a company keeps, each to a different target.
pub const NPLANS: usize = 3;
/// Targets routed for each company, the best by what their stop is worth.
const ROUTED: usize = 8;
/// The 7, which stands in for a D: a D's unlimited routes are slow to find.
const SEVEN: u8 = 5;
const D: u8 = 6;

/// A tile a plan lays: where, which tile and rotation, and the tile it replaces.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Lay {
    pub hex: u8,
    pub tile: u8,
    pub rot: u8,
    pub old: u8,
}

/// Lays that would take a company's track to a stop its routes cannot reach now.
#[derive(Clone, Copy, Default, Debug)]
pub struct Plan {
    pub nlays: u8,
    pub lays: [Lay; MAX_LAYS],
    /// the hex of the stop the plan reaches
    pub target: u8,
    /// terrain on the hexes it lays on
    pub cost: u16,
    /// the company's best run once every lay is down, at the root
    pub run: f64,
}

impl Lay {
    const EMPTY: Lay = Lay {
        hex: 0,
        tile: 0,
        rot: 0,
        old: 0,
    };
}

impl Plan {
    const EMPTY: Plan = Plan {
        nlays: 0,
        lays: [Lay::EMPTY; MAX_LAYS],
        target: 0,
        cost: 0,
        run: 0.0,
    };

    pub fn lays(&self) -> &[Lay] {
        &self.lays[..self.nlays as usize]
    }
}

/// A company's plans, best first.
#[derive(Clone, Copy, Default, Debug)]
pub struct Plans {
    pub n: u8,
    pub plans: [Plan; NPLANS],
}

impl Plans {
    /// No plans, as every company has when nothing asks for them.
    pub const EMPTY: Plans = Plans {
        n: 0,
        plans: [Plan::EMPTY; NPLANS],
    };

    pub fn list(&self) -> &[Plan] {
        &self.plans[..self.n as usize]
    }
}

/// The trains plans route: the company's own, a 7 for a D, or the cheapest in the depot if
/// it has none, as income uses.
pub fn planning_trains(s: &State, c: usize) -> ([u8; 4], usize) {
    let k = &s.corps[c];
    let mut out = [NONE; 4];
    let n = (k.ntrains as usize).max(1);
    if k.ntrains == 0 {
        out[0] = (0..NTRAINS).find(|&t| s.depot[t] > 0).unwrap_or(D as usize) as u8;
    } else {
        out[..n].copy_from_slice(&k.trains[..n]);
    }
    for t in &mut out[..n] {
        if *t == D {
            *t = SEVEN;
        }
    }
    (out, n)
}

/// The trains a company runs from `from` to `until` operating rounds from now, as
/// `eval::schedule` foresees them: those it has until they rust, then the one it must buy,
/// a 7 standing in for a D.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Segment {
    pub from: f64,
    pub until: f64,
    pub trains: [u8; 4],
    pub n: u8,
}

impl Segment {
    fn trains(&self) -> &[u8] {
        &self.trains[..self.n as usize]
    }

    /// The rounds of the window from `a` to `b` that fall in this segment.
    fn overlap(&self, a: f64, b: f64) -> f64 {
        (self.until.min(b) - self.from.max(a)).max(0.0)
    }
}

/// How plans are found beyond the first planner's way: train by train as `sched` foresees
/// the company's trains (`plan_trains`), empty for the trains it has; and with `upgrades`,
/// a city the company already reaches, upgraded to its most valuable tile, is a target too
/// (`plan_upgrades`).
#[derive(Clone, Copy, Debug, Default)]
pub struct Opts<'a> {
    pub sched: &'a [Segment],
    pub upgrades: bool,
}

/// A plan's gain over the rounds from `a` to `b`, train by train as `sched` has them: each
/// segment's run with the plan's lays down less without, for the rounds of it in the window.
fn scheduled_gain(
    sched: &[Segment],
    a: f64,
    b: f64,
    mut run: impl FnMut(&[u8], bool) -> f64,
) -> f64 {
    sched
        .iter()
        .map(|seg| {
            let rounds = seg.overlap(a, b);
            if rounds == 0.0 {
                0.0
            } else {
                (run(seg.trains(), true) - run(seg.trains(), false)) * rounds
            }
        })
        .sum()
}

/// What a stop on tile `t` is worth in the current phase: its best city, town or offboard.
fn stop_value(s: &State, t: usize) -> u16 {
    let level = PHASE_TILES[s.phase as usize] as usize - 1;
    let x = &TILES[t];
    x.cities
        .iter()
        .map(|c| c.revenue[level])
        .chain(x.towns.iter().map(|v| v[level]))
        .chain(x.offboards.iter().map(|v| v[level]))
        .max()
        .unwrap_or(0)
}

/// Whether the track on hex `h` as it stands takes a route of company `c` from side `a` to
/// side `b`: a path between them, or two through a town or a city that does not block it.
fn passes(s: &State, c: usize, h: usize, a: u8, b: u8) -> bool {
    let hs = &s.hexes[h];
    // by stop, whether a path joins it to side a and to side b
    let mut via = [[false; 2]; (OFFBOARD - CITY) as usize];
    for (x, y) in paths(hs.tile as usize, hs.rot) {
        if (x, y) == (a, b) || (x, y) == (b, a) {
            return true;
        }
        for (e, n) in [(x, y), (y, x)] {
            if is_edge(e) && (CITY..OFFBOARD).contains(&n) {
                let slot = (n - CITY) as usize;
                if e == a {
                    via[slot][0] = true;
                }
                if e == b {
                    via[slot][1] = true;
                }
            }
        }
    }
    (CITY..OFFBOARD).any(|n| {
        let v = via[(n - CITY) as usize];
        v[0] && v[1] && (n >= TOWN || !s.node_blocks(h, n, c))
    })
}

/// Whether a route of company `c` could pass hex `h` once tile `t` replaces what is there:
/// the tile has a free slot for it or the company has a token there. The walk only proposes;
/// the router judges the planned map.
fn passes_laid(s: &State, c: usize, h: usize, t: usize) -> bool {
    let hs = &s.hexes[h];
    let mut others = 0;
    let mut own = false;
    for city in &hs.tokens {
        for &x in city {
            if x == c as u8 {
                own = true;
            } else if x != NONE {
                others += 1;
            }
        }
    }
    let slots: u8 = TILES[t].cities.iter().map(|x| x.slots).sum();
    own || TILES[t].cities.is_empty() || others < slots
}

/// A stop the walk reached and the lays on the way.
struct Target {
    hex: u8,
    lays: [Lay; MAX_LAYS],
    nlays: u8,
    cost: u16,
    stop: u16,
}

/// Cheapest-first over hex sides, out from everywhere the company's track could go on from:
/// the fewest lays, then the least terrain, to each stop its routes cannot reach now.
fn walk(s: &State, c: usize, max_lays: u8, upgrades: bool) -> Vec<Target> {
    const UNSEEN: (u8, u16) = (u8::MAX, u16::MAX);
    let g = s.graph(c);
    let joins = joins_table();
    let state = |h: usize, a: u8| h * 6 + a as usize;
    let mut best = vec![UNSEEN; NHEXES * 6];
    // how each state was reached: the state before and the lay on the way, if any
    let mut from: Vec<(u16, Option<Lay>)> = vec![(u16::MAX, None); NHEXES * 6];
    let mut heap = BinaryHeap::new();
    for (h, &edges) in g.hexes.iter().enumerate() {
        if edges & CONNECTED == 0 {
            continue;
        }
        for a in (0..6u8).filter(|&a| edges & (1 << a) != 0) {
            best[state(h, a)] = (0, 0);
            heap.push(std::cmp::Reverse((0u8, 0u16, h as u8, a)));
        }
    }
    // by target hex: the cost, the state it was reached from, the lay there if any, and the
    // stop's worth
    struct Reached {
        cost: (u8, u16),
        at: usize,
        last: Option<Lay>,
        stop: u16,
    }
    let mut found: HashMap<u8, Reached> = HashMap::new();
    let mut note = |h: usize, cost: (u8, u16), at: usize, last: Option<Lay>, stop: u16| {
        let e = found.entry(h as u8).or_insert(Reached {
            cost: UNSEEN,
            at: 0,
            last: None,
            stop: 0,
        });
        if cost < e.cost {
            *e = Reached {
                cost,
                at,
                last,
                stop,
            };
        }
    };
    while let Some(std::cmp::Reverse((lays, cost, h8, a))) = heap.pop() {
        let (h, at) = (h8 as usize, state(h8 as usize, a));
        if best[at] < (lays, cost) {
            continue;
        }
        let hs = &s.hexes[h];
        let tile = hs.tile as usize;
        let reached = g.nodes[h] != 0;
        // A city the company reaches, upgraded to the tile that makes it worth most. Not a
        // split into two cities: its tokens come off until the layer's turn is over, which a
        // planned map does not play, and the search tries every split anyway.
        if reached && upgrades && lays < max_lays && !TILES[tile].cities.is_empty() {
            let reach = g.hexes[h] & 0x3f;
            let best = s
                .lays_on(c, h, reach)
                .into_iter()
                .filter(|&(t, _)| TILES[t].cities.len() == TILES[tile].cities.len())
                .map(|(t, r)| (stop_value(s, t), t, r))
                .filter(|x| x.0 > stop_value(s, tile))
                .max_by_key(|x| (x.0, std::cmp::Reverse((x.1, x.2))));
            if let Some((stop, t, r)) = best {
                let lay = Lay {
                    hex: h8,
                    tile: t as u8,
                    rot: r,
                    old: tile as u8,
                };
                let more = (lays + 1, cost + s.upgrade_cost(h) as u16);
                note(h, more, at, Some(lay), stop);
            }
        }
        // a stop here, on the track as it stands or on a tile laid toward it
        if !reached {
            if joins[tile * 6 + hs.rot as usize].stops & (1 << a) != 0 {
                note(h, (lays, cost), at, None, stop_value(s, tile));
            } else if lays < max_lays
                && let Some((t, r)) = s.lay_joining(c, h, a, None)
            {
                let lay = Lay {
                    hex: h8,
                    tile: t as u8,
                    rot: r,
                    old: tile as u8,
                };
                let more = (lays + 1, cost + s.upgrade_cost(h) as u16);
                note(h, more, at, Some(lay), stop_value(s, t));
            }
        }
        for b in (0..6u8).filter(|&b| b != a) {
            let nb = NEIGHBORS[h][b as usize];
            if nb == NONE {
                continue;
            }
            let next = state(nb as usize, (b + 3) % 6);
            let mut push = |more: (u8, u16), lay: Option<Lay>| {
                if more < best[next] {
                    best[next] = more;
                    from[next] = (at as u16, lay);
                    heap.push(std::cmp::Reverse((more.0, more.1, nb, (b + 3) % 6)));
                }
            };
            if passes(s, c, h, a, b) {
                push((lays, cost), None);
            } else if lays < max_lays
                && let Some((t, r)) = s.lay_joining(c, h, a, Some(b))
                && passes_laid(s, c, h, t)
            {
                let lay = Lay {
                    hex: h8,
                    tile: t as u8,
                    rot: r,
                    old: tile as u8,
                };
                push((lays + 1, cost + s.upgrade_cost(h) as u16), Some(lay));
            }
        }
    }
    let mut out = Vec::new();
    let mut hexes: Vec<_> = found.into_iter().collect();
    hexes.sort_by_key(|&(h, _)| h);
    'target: for (h, r) in hexes {
        let Reached {
            cost: (_, cost),
            at,
            last,
            stop,
        } = r;
        let mut lays = [Lay::default(); MAX_LAYS];
        let mut n = 0;
        let mut push = |lay: Lay, n: &mut usize| -> bool {
            if *n == MAX_LAYS || lays[..*n].iter().any(|x| x.hex == lay.hex) {
                return false;
            }
            lays[*n] = lay;
            *n += 1;
            true
        };
        if let Some(lay) = last
            && !push(lay, &mut n)
        {
            continue;
        }
        let mut x = at;
        while from[x].0 != u16::MAX {
            if let Some(lay) = from[x].1
                && !push(lay, &mut n)
            {
                continue 'target;
            }
            x = from[x].0 as usize;
        }
        if n == 0 {
            continue;
        }
        lays[..n].reverse();
        out.push(Target {
            hex: h,
            lays,
            nlays: n as u8,
            cost,
            stop,
        });
    }
    out
}

/// The position with the lays placed that can still go down in order: the hex still holds
/// the tile each replaces and a copy is left. None if one cannot.
pub fn planned(s: &State, lays: &[Lay]) -> Option<State> {
    let mut u = *s;
    for l in lays {
        let h = l.hex as usize;
        if u.hexes[h].tile != l.old || u.supply[l.tile as usize] == 0 {
            return None;
        }
        u.place_tile(h, l.tile as usize, l.rot);
    }
    Some(u)
}

/// The company's best run on a map with its planning trains.
fn run(s: &State, c: usize) -> f64 {
    let (trains, n) = planning_trains(s, c);
    Routes::new(s).revenue(c, &trains[..n]) as f64
}

/// The company's best run on a map with these trains.
fn run_with(s: &State, c: usize, trains: &[u8]) -> f64 {
    Routes::new(s).revenue(c, trains) as f64
}

thread_local! {
    /// Plans already found, by what they depend on: the part of the map the company reaches,
    /// its planning trains, the supply and the most lays.
    static FOUND: RefCell<HashMap<u64, Plans>> = RefCell::new(HashMap::new());
}

/// Company `c`'s plans at `s`, the root of a search: up to three, to different stops, each
/// at most `max_lays` lays, best first by their run's gain over what the company runs now,
/// for the operating rounds `rounds` left once it is built.
pub fn find(s: &State, c: usize, max_lays: usize, rounds: f64) -> Plans {
    find_with(s, c, max_lays, rounds, Opts::default())
}

/// `find`, the planner's later ways as `opts` asks.
pub fn find_with(s: &State, c: usize, max_lays: usize, rounds: f64, opts: Opts) -> Plans {
    let sched = opts.sched;
    let k = &s.corps[c];
    if !k.floated || !k.tok_hex[..k.ntokens as usize].iter().any(|&h| h != NONE) {
        return Plans::default();
    }
    let max_lays = max_lays.min(MAX_LAYS) as u8;
    let (trains, n) = planning_trains(s, c);
    // Everything the plans are found from. The walk lays tiles beyond the hexes the company
    // reaches now, where another company's track or token, or a private's blocker, can stop
    // it, and which plans are kept depends on the rounds left. Keyed by the part of the map
    // the company reaches, plans cut by a lay next to it were found again from the cache,
    // and a thread's earlier games decided some of them.
    let mut key = mix(
        crate::eval::map_key(s),
        (c as u64) << 16 | (s.corps[c].ferry as u64) << 8 | max_lays as u64,
    );
    key = mix(key, rounds.to_bits());
    for &t in &trains[..n] {
        key = mix(key, t as u64);
    }
    key = mix(key, opts.upgrades as u64);
    for seg in sched {
        key = mix(key, seg.from.to_bits());
        key = mix(key, seg.until.to_bits());
        for &t in seg.trains() {
            key = mix(key, t as u64);
        }
    }
    for (t, &x) in s.supply.iter().enumerate() {
        key = mix(key, (t as u64) << 8 | x as u64);
    }
    for (co, x) in s.companies.iter().enumerate() {
        if COMPANY_BLOCKS[co] != NONE {
            let gone = x.closed || (x.owner != NONE && x.owner >= BY_CORP);
            key = mix(key, (co as u64) << 8 | gone as u64);
        }
    }
    if let Some(p) = FOUND.with(|f| f.borrow().get(&key).copied()) {
        return p;
    }
    let now = run(s, c);
    let mut targets = walk(s, c, max_lays, opts.upgrades);
    targets.sort_by_key(|t| (std::cmp::Reverse(t.stop), t.nlays, t.cost, t.hex));
    let mut routed: Vec<(f64, Plan)> = Vec::new();
    for t in targets.iter().take(ROUTED) {
        let lays = &t.lays[..t.nlays as usize];
        let Some(u) = planned(s, lays) else { continue };
        let ran = run(&u, c);
        let plan = Plan {
            nlays: t.nlays,
            lays: t.lays,
            target: t.hex,
            cost: t.cost,
            run: ran,
        };
        let finish = rounds_to_finish(&progress(s, &plan));
        if sched.is_empty() {
            let value = (ran - now) * (rounds - finish).max(0.0) - t.cost as f64;
            if ran > now && value > 0.0 {
                routed.push((value, plan));
            }
        } else {
            let gain = scheduled_gain(sched, finish, rounds, |trains, laid| {
                run_with(if laid { &u } else { s }, c, trains)
            });
            let value = gain - t.cost as f64;
            if value > 0.0 {
                routed.push((value, plan));
            }
        }
    }
    routed.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.target.cmp(&b.1.target)));
    // plans with the same lays are one plan, whatever stop the walk was after
    let mut out = Plans::default();
    for (_, p) in routed {
        if out.n as usize == NPLANS {
            break;
        }
        if out.list().iter().any(|q| q.lays() == p.lays()) {
            continue;
        }
        out.plans[out.n as usize] = p;
        out.n += 1;
    }
    FOUND.with(|f| {
        let mut f = f.borrow_mut();
        if f.len() > 20_000 {
            f.clear();
        }
        f.insert(key, out);
    });
    out
}

/// Every stop the walk reached for company `c` at `s`, best first by what the stop is
/// worth, as `find` ranks them, with its lays and terrain, and for each whether `find` routes
/// it (the best `ROUTED`), the run once its lays are down, and the value `find` gives it:
/// why a plan was kept or not.
pub fn explain(s: &State, c: usize, max_lays: usize, rounds: f64, opts: Opts) -> Vec<String> {
    use sim::data::HEX_NAMES;
    let sched = opts.sched;
    let k = &s.corps[c];
    if !k.floated || !k.tok_hex[..k.ntokens as usize].iter().any(|&h| h != NONE) {
        return vec!["no plans: not floated, or no token on the map".to_string()];
    }
    let now = run(s, c);
    let mut targets = walk(s, c, max_lays.min(MAX_LAYS) as u8, opts.upgrades);
    targets.sort_by_key(|t| (std::cmp::Reverse(t.stop), t.nlays, t.cost, t.hex));
    targets
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let lays: Vec<String> = t.lays[..t.nlays as usize]
                .iter()
                .map(|l| {
                    format!(
                        "{} {}r{}",
                        HEX_NAMES[l.hex as usize], TILES[l.tile as usize].name, l.rot
                    )
                })
                .collect();
            let routed = match planned(s, &t.lays[..t.nlays as usize]) {
                None => "cannot be laid in order".to_string(),
                Some(u) => {
                    let ran = run(&u, c);
                    let plan = Plan {
                        nlays: t.nlays,
                        lays: t.lays,
                        target: t.hex,
                        cost: t.cost,
                        run: ran,
                    };
                    let finish = rounds_to_finish(&progress(s, &plan));
                    let value = if sched.is_empty() {
                        (ran - now) * (rounds - finish).max(0.0) - t.cost as f64
                    } else {
                        scheduled_gain(sched, finish, rounds, |trains, laid| {
                            run_with(if laid { &u } else { s }, c, trains)
                        }) - t.cost as f64
                    };
                    format!("runs {ran} for {now} now, value {value:.0}")
                }
            };
            format!(
                "{}{:4} stop {:3}: {} | terrain {} | {routed}",
                if i < ROUTED { "*" } else { " " },
                HEX_NAMES[t.hex as usize],
                t.stop,
                lays.join(", "),
                t.cost,
            )
        })
        .collect()
}

/// Every company's plans at a root.
pub fn find_all(s: &State, max_lays: usize, rounds: f64) -> [Plans; NCORPS] {
    std::array::from_fn(|c| find(s, c, max_lays, rounds))
}

/// Every company's plans at a root, each with its schedule of trains (`find_with`).
pub fn find_all_with(
    s: &State,
    max_lays: usize,
    rounds: f64,
    scheds: &[Vec<Segment>; NCORPS],
    upgrades: bool,
) -> [Plans; NCORPS] {
    std::array::from_fn(|c| {
        let opts = Opts {
            sched: &scheds[c],
            upgrades,
        };
        find_with(s, c, max_lays, rounds, opts)
    })
}

/// Where a plan stands at a position.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Progress {
    /// lays still to make, and how many of them are upgrades
    pub to_do: u8,
    pub upgrades: u8,
    /// a lay can no longer go down: the hex holds a tile without its track, or no copy is
    /// left
    pub cut: bool,
}

/// Whether hex `h` already has every path lay `l` would give it.
fn done(s: &State, l: &Lay) -> bool {
    let joins = joins_table();
    let hs = &s.hexes[l.hex as usize];
    let have = joins[hs.tile as usize * 6 + hs.rot as usize];
    let want = joins[l.tile as usize * 6 + l.rot as usize];
    hs.tile != l.old
        && have.sides & want.sides == want.sides
        && have.stops & want.stops == want.stops
}

/// How far a plan has come at `s`.
pub fn progress(s: &State, p: &Plan) -> Progress {
    let mut out = Progress::default();
    let mut supply = s.supply;
    for l in p.lays() {
        if done(s, l) {
            continue;
        }
        let h = l.hex as usize;
        if s.hexes[h].tile != l.old || supply[l.tile as usize] == 0 {
            out.cut = true;
            return out;
        }
        supply[l.tile as usize] -= 1;
        out.to_do += 1;
        if TILES[l.old as usize].color != 0 {
            out.upgrades += 1;
        }
    }
    out
}

/// The operating rounds until a plan with this much still to lay could be finished, at two
/// lays a round and one upgrade.
pub fn rounds_to_finish(p: &Progress) -> f64 {
    (p.to_do as f64 / 2.0).ceil().max(p.upgrades as f64)
}

thread_local! {
    /// Runs on planned maps, by the position's map, the company, its trains and the lays still
    /// to make. Most positions a search scores leave the map alone.
    static PLANNED: RefCell<HashMap<u64, f64>> = RefCell::new(HashMap::new());
}

/// The company's best run once the lays still to make go down, on a position whose map has
/// key `map`.
fn planned_run(s: &State, map: u64, c: usize, to_do: &[Lay]) -> f64 {
    let (trains, n) = planning_trains(s, c);
    planned_run_with(s, map, c, &trains[..n], to_do)
}

/// `planned_run` with these trains.
fn planned_run_with(s: &State, map: u64, c: usize, trains: &[u8], to_do: &[Lay]) -> f64 {
    let mut key = mix(map, c as u64 | (s.corps[c].ferry as u64) << 8);
    for &t in trains {
        key = mix(key, t as u64);
    }
    for l in to_do {
        key = mix(
            key,
            (l.hex as u64) << 16 | (l.tile as u64) << 8 | l.rot as u64,
        );
    }
    if let Some(r) = PLANNED.with(|p| p.borrow().get(&key).copied()) {
        return r;
    }
    let r = match planned(s, to_do) {
        Some(u) => run_with(&u, c, trains),
        None => 0.0,
    };
    PLANNED.with(|p| {
        let mut p = p.borrow_mut();
        if p.len() > 200_000 {
            p.clear();
        }
        p.insert(key, r);
    });
    r
}

/// What a company's best plan is worth at `s`, a position whose map has key `map`: the gain
/// of its run over the run now, from the round it could be finished to the end of the `left`
/// operating rounds the company still runs in, at `pay`, less the terrain still to pay, and
/// never below 0. `building_over` says the company has passed its track this round but not
/// yet run. A plan already built is worth nothing here: income counts it. With `sched`,
/// the gain is counted train by train as it foresees them (`plan_trains`).
#[allow(clippy::too_many_arguments)]
pub fn value(
    s: &State,
    map: u64,
    c: usize,
    plans: &Plans,
    left: f64,
    pay: f64,
    building_over: bool,
    sched: &[Segment],
) -> f64 {
    if plans.n == 0 {
        return 0.0;
    }
    let now = planned_run(s, map, c, &[]);
    let mut best: f64 = 0.0;
    for p in plans.list() {
        let g = progress(s, p);
        if g.cut || g.to_do == 0 {
            continue;
        }
        let to_do: Vec<Lay> = p.lays().iter().copied().filter(|l| !done(s, l)).collect();
        let terrain: f64 = to_do
            .iter()
            .map(|l| TILES[l.old as usize].cost as f64)
            .sum();
        // track comes before the run, so a plan finished in a round earns in it
        let from = rounds_to_finish(&g) - 1.0 + if building_over { 1.0 } else { 0.0 };
        if sched.is_empty() {
            let gain = planned_run(s, map, c, &to_do) - now;
            best = best.max(gain * (left - from).max(0.0) * pay - terrain);
        } else {
            let gain = scheduled_gain(sched, from, left, |trains, laid| {
                planned_run_with(s, map, c, trains, if laid { &to_do } else { &[] })
            });
            best = best.max(gain * pay - terrain);
        }
    }
    best
}

/// A plan's run at `s` once its lays still to make go down, 0 if it is cut: what a block
/// takes from it shows here.
pub fn plan_run(s: &State, c: usize, p: &Plan) -> f64 {
    if progress(s, p).cut {
        return 0.0;
    }
    let to_do: Vec<Lay> = p.lays().iter().copied().filter(|l| !done(s, l)).collect();
    planned(s, &to_do).map_or(0.0, |u| run(&u, c))
}

/// A line for each of a company's plans: its lays, its target, its run and where it stands.
pub fn describe(s: &State, c: usize, plans: &Plans) -> Vec<String> {
    use sim::data::HEX_NAMES;
    let now = run(s, c);
    plans
        .list()
        .iter()
        .map(|p| {
            let lays: Vec<String> = p
                .lays()
                .iter()
                .map(|l| {
                    format!(
                        "{} {}r{}",
                        HEX_NAMES[l.hex as usize], TILES[l.tile as usize].name, l.rot
                    )
                })
                .collect();
            let g = progress(s, p);
            format!(
                "to {}: {} | runs {} for {} now, {} to lay{}{}",
                HEX_NAMES[p.target as usize],
                lays.join(", "),
                p.run,
                now,
                g.to_do,
                if p.cost > 0 {
                    format!(", terrain {}", p.cost)
                } else {
                    String::new()
                },
                if g.cut { ", cut" } else { "" },
            )
        })
        .collect()
}
