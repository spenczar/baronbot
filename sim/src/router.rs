//! The best revenue a company's trains can earn, which tops the `run 0..best` move.
//!
//! Stops are nodes on track; a chain is plain track joining two of them, and carries the
//! hexsides it crosses. No two chains of a route, or routes of a run, may share a hexside.
//!
//! A route runs through one of the company's tokens and leaves it in at most two directions.
//! An arm is the stops on one side: a route is a token and one arm, or a token and two arms
//! that share no stop or hexside. A D train has no limit on stops, and in a big network has
//! hundreds of thousands of routes but only thousands of arms. So the router lists each
//! token's arms once, as a tree in which every arm is followed by the arms that go on from
//! it, and pairs them up. An arm that clashes with another rules out every arm that goes on
//! from it, and a bound on what each branch could add rules out the rest of what cannot beat
//! the best found. Every route is still considered, so the answer is exact.
//!
//! Several trains list their routes and choose one each with no hexside in common. Only
//! routes within reach of the best run can be part of it, so the lists leave out the rest.

use std::cell::{OnceCell, RefCell};
use std::cmp::Reverse;
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::hash::{BuildHasherDefault, Hasher};

use crate::data::*;
use crate::map::{self, CITY, OFFBOARD, TOWN};
use crate::state::*;

/// A set of hexsides.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
struct Sides([u64; 8]);

impl Sides {
    fn bit(id: usize) -> Sides {
        let mut s = Sides::default();
        s.0[id / 64] = 1 << (id % 64);
        s
    }
    fn meets(&self, o: &Sides) -> bool {
        // every word, without stopping early, which the processor does faster
        let mut x = 0;
        for (a, b) in self.0.iter().zip(o.0.iter()) {
            x |= a & b;
        }
        x != 0
    }
    fn or(&self, o: &Sides) -> Sides {
        let mut s = *self;
        for (a, b) in s.0.iter_mut().zip(o.0.iter()) {
            *a |= b;
        }
        s
    }
}

/// A set of node indexes.
#[derive(Clone, Copy, Default)]
struct Stops([u64; 3]);

/// No tile has more than two stops (`Router::new` checks), so this many is enough.
const MAX_NODES: usize = 192;
const _: () = assert!(2 * NHEXES <= MAX_NODES && 6 * NHEXES <= 64 * 8);

impl Stops {
    fn one(i: usize) -> Stops {
        let mut s = Stops::default();
        s.0[i / 64] = 1 << (i % 64);
        s
    }
    fn has(&self, i: usize) -> bool {
        self.0[i / 64] & (1 << (i % 64)) != 0
    }
    fn meets(&self, o: &Stops) -> bool {
        (self.0[0] & o.0[0]) | (self.0[1] & o.0[1]) | (self.0[2] & o.0[2]) != 0
    }
    fn or(&self, o: &Stops) -> Stops {
        Stops([self.0[0] | o.0[0], self.0[1] | o.0[1], self.0[2] | o.0[2]])
    }
}

/// A fixed, well-mixed number for each `i` (SplitMix64).
const fn mix(i: u64) -> u64 {
    let mut z = i.wrapping_add(1).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

const fn keys<const N: usize>(from: u64) -> [u64; N] {
    let mut k = [0; N];
    let mut i = 0;
    while i < N {
        k[i] = mix(from + i as u64);
        i += 1;
    }
    k
}

/// Numbers for each hexside, stop and last stop, to fingerprint a partial route by
/// exclusive-or: two arms with the same track, stops and last stop get the same one.
const SIDE_KEYS: [u64; 512] = keys(0);
const STOP_KEYS: [u64; MAX_NODES] = keys(512);
const TIP_KEYS: [u64; MAX_NODES] = keys(1024);

/// Fingerprints are already well mixed, so they serve as their own hashes.
#[derive(Default)]
struct KeyHasher(u64);

impl Hasher for KeyHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, _: &[u8]) {
        unreachable!("only fingerprints are hashed")
    }
    fn write_u64(&mut self, x: u64) {
        self.0 = x;
    }
}

/// One id per hexside, shared by the hexes on either side (Router.side).
fn side(h: usize, e: u8) -> usize {
    let nb = NEIGHBORS[h][e as usize];
    if nb != NONE && (nb as usize) < h {
        nb as usize * 6 + ((e + 3) % 6) as usize
    } else {
        h * 6 + e as usize
    }
}

struct Node {
    hex: usize,
    /// its end on the tile: CITY, TOWN or OFFBOARD plus its index
    end: u8,
    value: u32,
    offboard: bool,
    town: bool,
    /// companies with a token here, and the slots
    tokens: [u8; 4],
    ntokens: usize,
    slots: usize,
}

struct Chain {
    to: usize,
    mask: Sides,
    /// the hexsides' `SIDE_KEYS`, combined
    key: u64,
}

struct Router<'a> {
    s: &'a State,
    /// `map::laid_table`
    laid: &'static [map::Laid],
    nodes: Vec<Node>,
    /// node index by hex and node bit
    index: Vec<[usize; 12]>,
    /// the chains from each node, found the first time a route reaches it: a company's
    /// routes reach only its own part of the map
    chains: Vec<OnceCell<Vec<Chain>>>,
    /// the most any stop is worth, which bounds what a bonus adds
    top_stop: u32,
}

fn node_slot(end: u8) -> usize {
    match end {
        CITY..TOWN => (end - CITY) as usize,
        TOWN..OFFBOARD => 4 + (end - TOWN) as usize,
        _ => 8 + (end - OFFBOARD) as usize,
    }
}

impl<'a> Router<'a> {
    fn new(s: &'a State) -> Router<'a> {
        let level = PHASE_TILES[s.phase as usize] as usize - 1;
        let mut r = Router {
            s,
            laid: map::laid_table(),
            nodes: Vec::new(),
            index: vec![[usize::MAX; 12]; NHEXES],
            chains: Vec::new(),
            top_stop: 0,
        };
        for &h in HEX_ORDER.iter() {
            let h = h as usize;
            let hs = &s.hexes[h];
            let t = &TILES[hs.tile as usize];
            if t.paths.is_empty() {
                continue;
            }
            // Tile#nodes: in the order the paths meet them
            for (a, b) in map::paths(hs.tile as usize, hs.rot) {
                for end in [a, b] {
                    if map::is_edge(end) || r.index[h][node_slot(end)] != usize::MAX {
                        continue;
                    }
                    r.index[h][node_slot(end)] = r.nodes.len();
                    let mut node = Node {
                        hex: h,
                        end,
                        value: 0,
                        offboard: false,
                        town: false,
                        tokens: [NONE; 4],
                        ntokens: 0,
                        slots: 0,
                    };
                    match end {
                        CITY..TOWN => {
                            let i = (end - CITY) as usize;
                            node.value = t.cities[i].revenue[level] as u32;
                            node.slots = s.slots(h, i);
                            for &c in &hs.tokens[i][..node.slots] {
                                if c != NONE {
                                    node.tokens[node.ntokens] = c;
                                    node.ntokens += 1;
                                }
                            }
                        }
                        TOWN..OFFBOARD => {
                            node.value = t.towns[(end - TOWN) as usize][level] as u32;
                            node.town = true;
                        }
                        _ => {
                            node.value = t.offboards[(end - OFFBOARD) as usize][level] as u32;
                            node.offboard = true;
                        }
                    }
                    r.top_stop = r.top_stop.max(node.value);
                    r.nodes.push(node);
                }
            }
        }
        assert!(r.nodes.len() <= MAX_NODES);
        r.chains = (0..r.nodes.len()).map(|_| OnceCell::new()).collect();
        r
    }

    /// The paths on hex `h`, as laid.
    fn laid(&self, h: usize) -> &'static map::Laid {
        let hs = &self.s.hexes[h];
        &self.laid[hs.tile as usize * 6 + hs.rot as usize]
    }

    fn chains(&self, i: usize) -> &[Chain] {
        self.chains[i].get_or_init(|| self.chains_from(i))
    }

    /// Router#chains_from.
    fn chains_from(&self, i: usize) -> Vec<Chain> {
        let h = self.nodes[i].hex;
        let end = self.nodes[i].end;
        let mut out = Vec::new();
        let mut seen = Vec::new();
        let t = self.laid(h);
        for (p, &(a, b)) in t.ends[..t.npaths].iter().enumerate() {
            if a != end && b != end {
                continue;
            }
            // the path from the node must leave by an edge
            let e = match (map::is_edge(a), map::is_edge(b)) {
                (true, false) => a,
                (false, true) => b,
                _ => continue,
            };
            seen.clear();
            seen.push((h, p));
            self.walk(i, h, e, Sides::bit(side(h, e)), &mut seen, &mut out);
        }
        for ch in &mut out {
            for (w, &word) in ch.mask.0.iter().enumerate() {
                let mut x = word;
                while x != 0 {
                    ch.key ^= SIDE_KEYS[w * 64 + x.trailing_zeros() as usize];
                    x &= x - 1;
                }
            }
        }
        out
    }

    fn walk(
        &self,
        start: usize,
        h: usize,
        e: u8,
        mask: Sides,
        seen: &mut Vec<(usize, usize)>,
        out: &mut Vec<Chain>,
    ) {
        let other = NEIGHBORS[h][e as usize];
        if other == NONE {
            return;
        }
        let other = other as usize;
        let entry = (e + 3) % 6;
        let t = self.laid(other);
        // the paths that meet the edge, in tile order
        let mut paths = t.at_edge[entry as usize];
        while paths != 0 {
            let p = paths.trailing_zeros() as usize;
            paths &= paths - 1;
            let (a, b) = t.ends[p];
            if seen.contains(&(other, p)) {
                continue;
            }
            if let Some(&n) = [a, b].iter().find(|&&x| !map::is_edge(x)) {
                let to = self.index[other][node_slot(n)];
                if to != start {
                    out.push(Chain { to, mask, key: 0 });
                }
            } else {
                let exit = if a == entry { b } else { a };
                let bit = Sides::bit(side(other, exit));
                if mask.meets(&bit) {
                    continue;
                }
                seen.push((other, p));
                self.walk(start, other, exit, mask.or(&bit), seen, out);
                seen.pop();
            }
        }
    }

    /// Whether a route of `n` stops, `towns` of them towns, fits a train.
    fn fits(n: usize, towns: usize, limit: (u8, u8)) -> bool {
        let (l0, l1) = (limit.0 as usize, limit.1 as usize);
        if n > l0 {
            return false;
        }
        if l1 >= l0 {
            return true;
        }
        n - towns + towns.saturating_sub(l0 - l1) <= l1
    }

    /// Router#value, with G1894's Luxembourg, Netherlands and London bonuses, from a route's
    /// totals. London has one city, so a route has at most one London stop, and the best
    /// stop outside London is the best stop other than it.
    fn value(t: &Tally, bonus: bool) -> u32 {
        let mut sum = t.sum;
        if t.lux {
            sum += t.max;
        }
        if t.neth && t.far {
            sum += 100;
        }
        if bonus && t.london {
            sum += t.max_outside_london;
        }
        sum
    }

    fn blocked(&self, i: usize, c: usize) -> bool {
        let n = &self.nodes[i];
        n.offboard
            || (n.slots > 0 && n.ntokens >= n.slots && !n.tokens[..n.ntokens].contains(&(c as u8)))
    }

    /// Every arm of up to `len` stops from each of the company's tokens. A route through two
    /// tokens is found from the first, so arms from later tokens leave the earlier ones out.
    fn arms(&self, c: usize, len: usize) -> Vec<Arms> {
        let ferry = self.s.corps[c].ferry;
        let bonus = self.bonus(c);
        let mut paris = Stops::default();
        let mut paris_print = 0;
        for (i, n) in self.nodes.iter().enumerate() {
            if n.hex as u8 == PARIS_HEX {
                paris = paris.or(&Stops::one(i));
                paris_print ^= STOP_KEYS[i];
            }
        }
        let mut banned = Stops::default();
        let mut out = Vec::new();
        let mut prints = PRINTS.with(|p| std::mem::take(&mut *p.borrow_mut()));
        for token in 0..self.nodes.len() {
            let n = &self.nodes[token];
            if !n.tokens[..n.ntokens].contains(&(c as u8))
                || n.hex as u8 == LONDON_BONUS_FERRY_SUPPLY_HEX
            {
                continue;
            }
            // A route visits Paris once, whichever of its two cities, so a stop in Paris
            // counts as both of them.
            let own = if n.hex as u8 == PARIS_HEX {
                paris
            } else {
                Stops::one(token)
            };
            let t = Tally::default().with(n);
            let mut g = Grow {
                r: self,
                c,
                ferry,
                len,
                own,
                banned,
                paris,
                paris_print,
                bump: self.bump(bonus),
                list: Vec::new(),
                seen: &mut prints,
            };
            let start = Arm {
                mask: Sides::default(),
                stops: Stops::default(),
                t: Tally::default(),
                n: 0,
                key: 0,
                end: 0,
                reach: 0,
                tip: token as u8,
                print: 0,
            };
            g.grow(token, &start);
            let list = g.list;
            prints.clear();
            let firsts = (0..list.len()).filter(|&i| list[i].n == 1).collect();
            let base = t.sum + if bonus && t.london { self.top_stop } else { 0 };
            out.push(Arms {
                t,
                base,
                list,
                firsts,
            });
            banned = banned.or(&Stops::one(token));
        }
        PRINTS.with(|p| *p.borrow_mut() = prints);
        out
    }

    /// Whether the company's routes earn the London bonus: it has a token on the bonus hex.
    fn bonus(&self, c: usize) -> bool {
        self.s
            .tokened_by(LONDON_BONUS_FERRY_SUPPLY_HEX as usize, 0, c)
    }

    /// The most each kind of special stop adds to a route besides its own value: see
    /// `Arm::key`.
    fn bump(&self, bonus: bool) -> Bump {
        Bump {
            lux: self.top_stop,
            neth: 100,
            london: if bonus { self.top_stop } else { 0 },
        }
    }
}

/// What a route's special stops could add to it, at most: Luxembourg and the London bonus
/// add the value of some other stop, and the Netherlands 100 with another offboard.
#[derive(Clone, Copy)]
struct Bump {
    lux: u32,
    neth: u32,
    london: u32,
}

/// A route's stops as running totals, so that scoring a route does not go over all its
/// stops again.
#[derive(Clone, Copy, Default)]
struct Tally {
    towns: u8,
    sum: u32,
    max: u32,
    /// the best stop outside London, which the London bonus adds
    max_outside_london: u32,
    london: bool,
    lux: bool,
    neth: bool,
    far: bool,
}

impl Tally {
    /// The totals with one more stop, counted as `Router::value` counts it.
    fn with(mut self, n: &Node) -> Tally {
        self.towns += n.town as u8;
        self.sum += n.value;
        self.max = self.max.max(n.value);
        let h = n.hex as u8;
        if h == LONDON_HEX {
            self.london = true;
        } else {
            self.max_outside_london = self.max_outside_london.max(n.value);
        }
        if h == LUXEMBOURG_HEX {
            self.lux = true;
            self.far = true;
        } else if h == NETHERLANDS_HEX {
            self.neth = true;
        } else if h == CENTRE_BOURGOGNE_HEX || h == GREAT_BRITAIN_HEX {
            self.far = true;
        }
        self
    }

    /// The totals of two parts of a route with no stop in common.
    fn plus(&self, o: &Tally) -> Tally {
        Tally {
            towns: self.towns + o.towns,
            sum: self.sum + o.sum,
            max: self.max.max(o.max),
            max_outside_london: self.max_outside_london.max(o.max_outside_london),
            london: self.london || o.london,
            lux: self.lux || o.lux,
            neth: self.neth || o.neth,
            far: self.far || o.far,
        }
    }
}

/// The stops on one side of a token, in the order a route reaches them, and the track to
/// them.
#[derive(Clone, Copy)]
struct Arm {
    mask: Sides,
    /// its stops, with both of Paris's cities for either
    stops: Stops,
    t: Tally,
    /// how many stops
    n: u8,
    /// the most the arm can add to a route: its stops, and for each special stop on it the
    /// most that stop's bonus could add, wherever on the route the stops it counts lie
    key: u32,
    /// the arms that go on from this one follow it in the list, up to here
    end: u32,
    /// the best key of this arm and those that go on from it
    reach: u32,
    /// its last stop
    tip: u8,
    /// its hexsides' and stops' `SIDE_KEYS` and `STOP_KEYS`, combined
    print: u64,
}

impl Arm {
    /// Whether two arms of the same token can make one route. If not, no arms that go on
    /// from them can either.
    fn fits_with(&self, o: &Arm) -> bool {
        !self.mask.meets(&o.mask) && !self.stops.meets(&o.stops)
    }
}

/// One token's arms, each followed by the arms that go on from it.
struct Arms {
    /// the token's own stop
    t: Tally,
    /// the most the token adds to a route
    base: u32,
    list: Vec<Arm>,
    /// the arms of one stop, which start the others
    firsts: Vec<usize>,
}

impl Arms {
    /// Whether a route of the token and `n` more stops, `towns` of them towns, fits a
    /// train. A route that does not fit, nothing longer does.
    fn fits(&self, n: u8, towns: u8, limit: (u8, u8)) -> bool {
        Router::fits(1 + n as usize, (self.t.towns + towns) as usize, limit)
    }

    /// Calls `found` with each arm that makes a route on its own for a train with `limit`
    /// worth more than `floor()`, at most, as `found` may raise it.
    fn alone(&self, limit: (u8, u8), floor: impl Fn() -> u32, mut found: impl FnMut(&Arm)) {
        let mut i = 0;
        while i < self.list.len() {
            let a = &self.list[i];
            if self.base + a.reach <= floor() || !self.fits(a.n, a.t.towns, limit) {
                i = a.end as usize;
                continue;
            }
            if self.base + a.key > floor() {
                found(a);
            }
            i += 1;
        }
    }

    /// Calls `found` with each pair of arms that make a route for a train with `limit`
    /// worth more than `floor()`, at most, as `found` may raise it. Arms that go on from
    /// ones that clash, or that are too long, or that cannot make enough, are skipped
    /// together.
    fn pairs(&self, limit: (u8, u8), floor: impl Fn() -> u32, mut found: impl FnMut(&Arm, &Arm)) {
        let list = &self.list;
        for (k, &r1) in self.firsts.iter().enumerate() {
            for &r2 in &self.firsts[k + 1..] {
                let (e1, e2, top) = (list[r1].end as usize, list[r2].end as usize, list[r2].reach);
                let mut i = r1;
                while i < e1 {
                    let a = &list[i];
                    // the other arm adds a stop, a town at the least
                    if self.base + a.reach + top <= floor()
                        || !self.fits(a.n + 1, a.t.towns + 1, limit)
                    {
                        i = a.end as usize;
                        continue;
                    }
                    i += 1;
                    let mut j = r2;
                    while j < e2 {
                        let b = &list[j];
                        if self.base + a.key + b.reach <= floor()
                            || !a.fits_with(b)
                            || !self.fits(a.n + b.n, a.t.towns + b.t.towns, limit)
                        {
                            j = b.end as usize;
                            continue;
                        }
                        found(a, b);
                        j += 1;
                    }
                }
            }
        }
    }

    /// The best route from this token for a train with `limit`, if it beats `best`.
    fn best(&self, limit: (u8, u8), bonus: bool, best: u32) -> u32 {
        // `pairs` reads the best so far while `found` raises it
        let best = std::cell::Cell::new(best);
        self.alone(
            limit,
            || best.get(),
            |a| {
                let v = Router::value(&self.t.plus(&a.t), bonus);
                best.set(best.get().max(v));
            },
        );
        self.pairs(
            limit,
            || best.get(),
            |a, b| {
                let v = Router::value(&self.t.plus(&a.t).plus(&b.t), bonus);
                best.set(best.get().max(v));
            },
        );
        best.get()
    }

    /// Every route from this token for a train with `limit` worth at least `floor`, with
    /// its hexsides. Routes worth nothing may be left out: running one is no better than
    /// not running the train.
    fn routes(&self, limit: (u8, u8), bonus: bool, floor: u32, out: &mut Vec<(Sides, u32)>) {
        let below = floor.saturating_sub(1);
        self.alone(
            limit,
            || below,
            |a| {
                let v = Router::value(&self.t.plus(&a.t), bonus);
                if v >= floor {
                    out.push((a.mask, v));
                }
            },
        );
        self.pairs(
            limit,
            || below,
            |a, b| {
                let v = Router::value(&self.t.plus(&a.t).plus(&b.t), bonus);
                if v >= floor {
                    out.push((a.mask.or(&b.mask), v));
                }
            },
        );
    }
}

/// Lists the arms from one token.
type Prints = HashMap<u64, u32, BuildHasherDefault<KeyHasher>>;

thread_local! {
    /// The table of arms by fingerprint, kept from one token to the next: growing a fresh
    /// one for every token took as long as listing the arms.
    static PRINTS: RefCell<Prints> = RefCell::new(Prints::default());
}

struct Grow<'r, 'a> {
    r: &'r Router<'a>,
    c: usize,
    ferry: bool,
    /// the most stops an arm may have
    len: usize,
    /// the token's stop, as `Arm::stops` counts it
    own: Stops,
    banned: Stops,
    paris: Stops,
    /// Paris's cities' `STOP_KEYS`, combined
    paris_print: u64,
    bump: Bump,
    list: Vec<Arm>,
    /// the arms listed, by fingerprint
    seen: &'r mut Prints,
}

impl Grow<'_, '_> {
    /// Lists every arm that goes on from `arm`, whose last stop is `tip`, each followed by
    /// those that go on from it, and returns the best of their keys.
    fn grow(&mut self, tip: usize, arm: &Arm) -> u32 {
        let r = self.r;
        let mut reach = 0;
        for ch in r.chains(tip) {
            let nxt = ch.to;
            if ch.mask.meets(&arm.mask)
                || self.own.has(nxt)
                || arm.stops.has(nxt)
                || self.banned.has(nxt)
            {
                continue;
            }
            let node = &r.nodes[nxt];
            let h = node.hex as u8;
            if h == LONDON_HEX && !self.ferry {
                continue;
            }
            let stop = if h == PARIS_HEX {
                self.paris
            } else {
                Stops::one(nxt)
            };
            let mut key = arm.key + node.value;
            if h == LUXEMBOURG_HEX {
                key += self.bump.lux;
            } else if h == NETHERLANDS_HEX {
                key += self.bump.neth;
            } else if h == LONDON_HEX {
                key += self.bump.london;
            }
            let print = arm.print
                ^ ch.key
                ^ if h == PARIS_HEX {
                    self.paris_print
                } else {
                    STOP_KEYS[nxt]
                };
            let next = Arm {
                mask: arm.mask.or(&ch.mask),
                stops: arm.stops.or(&stop),
                t: arm.t.with(node),
                n: arm.n + 1,
                key,
                end: 0,
                reach: key,
                tip: nxt as u8,
                print,
            };
            // Track that loops through junctions can reach the same stops over the same
            // hexsides in another order. Such an arm is the same as one listed already,
            // and so is everything that goes on from it.
            let at = self.list.len();
            match self.seen.entry(print ^ TIP_KEYS[nxt]) {
                Entry::Occupied(e) => {
                    let o = &self.list[*e.get() as usize];
                    if o.tip == next.tip && o.mask == next.mask && o.stops.0 == next.stops.0 {
                        continue;
                    }
                }
                Entry::Vacant(e) => {
                    e.insert(at as u32);
                }
            }
            self.list.push(next);
            let mut more = 0;
            if (next.n as usize) < self.len && !r.blocked(nxt, self.c) {
                more = self.grow(nxt, &next);
            }
            let end = self.list.len() as u32;
            let x = &mut self.list[at];
            x.end = end;
            x.reach = key.max(more);
            reach = reach.max(x.reach);
        }
        reach
    }
}

impl State {
    /// Router#best in exact mode, summed: the most the company's unrun trains can earn.
    pub fn best_revenue(&self, c: usize) -> u32 {
        let k = &self.corps[c];
        let kinds: Vec<u8> = (0..k.ntrains as usize)
            .filter(|&i| k.ran & (1 << i) == 0)
            .map(|i| k.trains[i])
            .collect();
        self.revenue_with(c, &kinds)
    }

    /// The most a company could earn on the map as it stands with trains of these kinds,
    /// whether or not it owns them. Bots use it to judge trains not yet bought.
    pub fn revenue_with(&self, c: usize, kinds: &[u8]) -> u32 {
        Routes::new(self).revenue(c, kinds)
    }
}

/// One map's routes, for asking several questions about the same map: each company's arms
/// for each kind of train, and its best run with one train of each kind, are found once,
/// the first time they are needed.
pub struct Routes<'a> {
    r: Router<'a>,
    /// by company, the arms of up to this many stops: they serve any shorter train too
    arms: Vec<(usize, Vec<Arms>)>,
    /// a train's best run alone, by company and train kind
    best: Vec<Option<u32>>,
}

/// How far below its best a train's routes are listed at first, for each other train it
/// runs with: most runs are within this of the sum of each train's best.
const FIRST_GAP: u32 = 150;

impl<'a> Routes<'a> {
    pub fn new(s: &'a State) -> Routes<'a> {
        Routes {
            r: Router::new(s),
            arms: (0..NCORPS).map(|_| (0, Vec::new())).collect(),
            best: vec![None; NCORPS * NTRAINS],
        }
    }

    /// The company's arms, long enough for trains of kind `t`.
    fn arms(&mut self, c: usize, t: u8) -> &[Arms] {
        let len = TRAIN_STOPS[t as usize].0 as usize - 1;
        if self.arms[c].0 < len {
            self.arms[c] = (len, self.r.arms(c, len));
        }
        &self.arms[c].1
    }

    /// The best run of one train of kind `t`.
    fn best(&mut self, c: usize, t: u8) -> u32 {
        let i = c * NTRAINS + t as usize;
        if let Some(b) = self.best[i] {
            return b;
        }
        let bonus = self.r.bonus(c);
        let limit = TRAIN_STOPS[t as usize];
        let b = self
            .arms(c, t)
            .iter()
            .fold(0, |best, a| a.best(limit, bonus, best));
        self.best[i] = Some(b);
        b
    }

    /// Every route for a train of kind `t` worth at least `floor`, best first.
    fn routes(&mut self, c: usize, t: u8, floor: u32) -> Listed {
        let bonus = self.r.bonus(c);
        let limit = TRAIN_STOPS[t as usize];
        let mut out = Vec::new();
        for a in self.arms(c, t) {
            a.routes(limit, bonus, floor, &mut out);
        }
        Listed::new(best_first(out))
    }

    /// `State::revenue_with` on this map.
    pub fn revenue(&mut self, c: usize, kinds: &[u8]) -> u32 {
        if kinds.is_empty() {
            return 0;
        }
        let mut sorted = kinds.to_vec();
        // trains of a kind next to each other, so that `pick` can take their routes in order
        sorted.sort_by_key(|&t| (Reverse(TRAIN_STOPS[t as usize].0), t));
        let tops: Vec<u32> = sorted.iter().map(|&t| self.best(c, t)).collect();
        if let [top] = tops[..] {
            return top;
        }
        // In a run worth `best` or more, each train earns at least `best` less what the
        // others could earn at most, so routes worth less than that can be left out. Listing
        // the routes near each train's best usually finds a run good enough to leave out the
        // rest; if not, a second listing takes everything that run does not rule out.
        let total: u32 = tops.iter().sum();
        let mut gap = FIRST_GAP * (sorted.len() as u32 - 1);
        loop {
            let mut kinds: Vec<u8> = Vec::new();
            let mut lists: Vec<Listed> = Vec::new();
            for (&t, &top) in sorted.iter().zip(&tops) {
                if !kinds.contains(&t) {
                    kinds.push(t);
                    lists.push(self.routes(c, t, top.saturating_sub(gap)));
                }
            }
            let trains: Vec<&Listed> = sorted
                .iter()
                .map(|t| &lists[kinds.iter().position(|k| k == t).unwrap()])
                .collect();
            let mut best = 0;
            pick(&trains, 0, 0, Sides::default(), 0, &mut best);
            if best + gap >= total {
                return best;
            }
            gap = total - best;
        }
    }
}

/// One train's routes, for `pick`.
struct Listed {
    /// best first
    routes: Vec<(Sides, u32)>,
    top: u32,
    /// for long lists, by hexside, the most a route that does not use it earns
    avoid: Vec<u32>,
    /// for long lists, a bit for each route that uses each hexside, by row; the rows of
    /// the hexsides most routes use come first
    users: Vec<u64>,
    /// each hexside's row in `users`, or `NO_ROW`
    row: Vec<u16>,
}

/// Lists at least this long get `avoid`, `users` and `row`.
const INDEXED: usize = 1024;
const NO_ROW: u16 = u16::MAX;

impl Listed {
    fn new(routes: Vec<(Sides, u32)>) -> Listed {
        let mut x = Listed {
            top: routes.first().map_or(0, |x| x.1),
            routes,
            avoid: Vec::new(),
            users: Vec::new(),
            row: Vec::new(),
        };
        if x.routes.len() >= INDEXED {
            x.index();
        }
        x
    }

    fn blocks(&self) -> usize {
        self.routes.len().div_ceil(64)
    }

    /// Works out `avoid`, `users` and `row`.
    fn index(&mut self) {
        // a hexside no route uses, every route avoids
        self.avoid = vec![self.top; 64 * 8];
        // the hexsides every route so far uses, waiting for the first route without them
        let mut open = self
            .routes
            .iter()
            .fold(Sides::default(), |all, (mask, _)| all.or(mask));
        for (mask, rev) in &self.routes {
            let mut left = 0;
            for (w, word) in open.0.iter_mut().enumerate() {
                let mut x = *word & !mask.0[w];
                while x != 0 {
                    self.avoid[w * 64 + x.trailing_zeros() as usize] = *rev;
                    x &= x - 1;
                }
                *word &= mask.0[w];
                left |= *word;
            }
            if left == 0 {
                break;
            }
        }
        for_each_side(&open, |h| self.avoid[h] = 0);
        let mut count = vec![0u32; 64 * 8];
        for (mask, _) in &self.routes {
            for_each_side(mask, |h| count[h] += 1);
        }
        let mut order: Vec<usize> = (0..count.len()).filter(|&h| count[h] > 0).collect();
        order.sort_by_key(|&h| Reverse(count[h]));
        self.row = vec![NO_ROW; 64 * 8];
        for (r, &h) in order.iter().enumerate() {
            self.row[h] = r as u16;
        }
        let blocks = self.blocks();
        let mut users = vec![0u64; order.len() * blocks];
        for (k, (mask, _)) in self.routes.iter().enumerate() {
            for_each_side(mask, |h| {
                users[self.row[h] as usize * blocks + k / 64] |= 1 << (k % 64);
            });
        }
        self.users = users;
    }

    /// The first route from `start` up to `end` that uses none of these hexsides.
    fn first_clear(&self, used: &Sides, start: usize, end: usize) -> Option<usize> {
        let mut rows = [0u16; 64 * 8];
        let mut n = 0;
        for_each_side(used, |h| {
            if self.row[h] != NO_ROW {
                rows[n] = self.row[h];
                n += 1;
            }
        });
        let rows = &mut rows[..n];
        // the hexsides most routes use first: they rule out a block soonest
        rows.sort_unstable();
        let blocks = self.blocks();
        for b in start / 64..end.div_ceil(64) {
            // routes before `start` and from `end` on count as used
            let mut hit = 0u64;
            if b == start / 64 {
                hit |= (1u64 << (start % 64)) - 1;
            }
            if b == (end - 1) / 64 && !end.is_multiple_of(64) {
                hit |= !((1u64 << (end % 64)) - 1);
            }
            for &r in rows.iter() {
                if hit == !0 {
                    break;
                }
                hit |= self.users[r as usize * blocks + b];
            }
            if hit != !0 {
                return Some(b * 64 + (!hit).trailing_zeros() as usize);
            }
        }
        None
    }

    /// The most a route that uses none of these hexsides earns, at most. Short lists are
    /// quicker to search than to bound.
    fn cap(&self, used: &Sides) -> u32 {
        let mut cap = self.top;
        if !self.avoid.is_empty() {
            for_each_side(used, |h| cap = cap.min(self.avoid[h]));
        }
        cap
    }
}

/// Calls `f` with each hexside in a set.
fn for_each_side(s: &Sides, mut f: impl FnMut(usize)) {
    for (w, &word) in s.0.iter().enumerate() {
        let mut x = word;
        while x != 0 {
            f(w * 64 + x.trailing_zeros() as usize);
            x &= x - 1;
        }
    }
}

/// Routes best first.
fn best_first(raw: Vec<(Sides, u32)>) -> Vec<(Sides, u32)> {
    // Only the best total over these lists is ever used, which the order of routes with the
    // same revenue cannot change. Revenues are small numbers, so long lists are counted into
    // place rather than sorted.
    let top = raw.iter().map(|x| x.1).max().unwrap_or(0) as usize;
    if raw.len() < 256 || top > 8 * raw.len() {
        let mut raw = raw;
        raw.sort_unstable_by_key(|x| Reverse(x.1));
        return raw;
    }
    // where each revenue's routes start, best first
    let mut at = vec![0; top + 2];
    for x in &raw {
        at[top - x.1 as usize + 1] += 1;
    }
    for i in 1..at.len() {
        at[i] += at[i - 1];
    }
    let mut out = vec![(Sides::default(), 0); raw.len()];
    for x in raw {
        let i = &mut at[top - x.1 as usize];
        out[*i] = x;
        *i += 1;
    }
    out
}

/// Router#best's search over one route per train, with no shared hexsides. Trains of the
/// same kind share a list and take their routes from it in order, from `from` on: which of
/// them runs which route makes no difference.
fn pick(trains: &[&Listed], i: usize, from: usize, used: Sides, total: u32, best: &mut u32) {
    if total > *best {
        *best = total;
    }
    let Some(this) = trains.get(i) else {
        return;
    };
    let cap = this.cap(&used);
    let rest: u32 = trains[i + 1..].iter().map(|x| x.cap(&used)).sum();
    if total + cap + rest <= *best {
        return;
    }
    let next_same = trains.get(i + 1).is_some_and(|x| std::ptr::eq(*x, *this));
    // every route worth more than the cap uses one of the hexsides
    let skip = from.max(this.routes.partition_point(|x| x.1 > cap));
    if i + 1 == trains.len() && !this.users.is_empty() {
        // the last train: the first route that clears the others' is the best it can do
        let end = this.routes.partition_point(|x| total + x.1 > *best);
        if skip < end
            && let Some(k) = this.first_clear(&used, skip, end)
        {
            *best = total + this.routes[k].1;
        }
        return;
    }
    for (k, (mask, rev)) in this.routes.iter().enumerate().skip(skip) {
        if total + rev + rest <= *best {
            break;
        }
        if mask.meets(&used) {
            continue;
        }
        let next = if next_same { k + 1 } else { 0 };
        pick(trains, i + 1, next, used.or(mask), total + rev, best);
    }
    // the train runs nowhere
    pick(trains, i + 1, 0, used, total, best);
}
