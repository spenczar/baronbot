//! The best revenue a company's trains can earn, which tops the `run 0..best` move.
//!
//! Stops are nodes on track; a chain is plain track joining two of them, and carries the
//! hexsides it crosses. A route grows from one of the company's tokens in both directions,
//! and no two chains of a route, or routes of a run, may share a hexside.

use std::cell::{OnceCell, RefCell};
use std::cmp::Reverse;
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hash, Hasher};

use crate::data::*;
use crate::map::{self, CITY, OFFBOARD, TOWN};
use crate::state::*;

/// A set of hexsides.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
struct Sides([u64; 8]);

impl Hash for Sides {
    fn hash<H: Hasher>(&self, h: &mut H) {
        // the words folded apart from each other, so the processor can work on all of them at
        // once, and then mixed as one
        let mut x = 0u64;
        for (i, &w) in self.0.iter().enumerate() {
            x = x.wrapping_add(
                (w ^ i as u64)
                    .wrapping_mul(0x9e37_79b9_7f4a_7c15)
                    .rotate_left(29),
            );
        }
        h.write_u64(x);
    }
}

/// A quick hash for sets of hexsides. The standard one guards against keys chosen to
/// collide, which nothing here needs, and it was a tenth of a bot's time.
#[derive(Default)]
struct SidesHasher(u64);

impl Hasher for SidesHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for chunk in bytes.chunks(8) {
            let mut b = [0u8; 8];
            b[..chunk.len()].copy_from_slice(chunk);
            self.write_u64(u64::from_le_bytes(b));
        }
    }
    fn write_u64(&mut self, x: u64) {
        self.0 = (self.0.rotate_left(5) ^ x).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}

type SidesMap = HashMap<Sides, u32, BuildHasherDefault<SidesHasher>>;

/// The routes found for one train: the best revenue for each set of hexsides.
struct Record {
    limit: (u8, u8),
    map: SidesMap,
}

/// A set of node indexes.
#[derive(Clone)]
struct Nodes(Vec<u64>);

impl Nodes {
    fn new(n: usize) -> Nodes {
        Nodes(vec![0; n.div_ceil(64)])
    }
    fn has(&self, i: usize) -> bool {
        self.0[i / 64] & (1 << (i % 64)) != 0
    }
    fn add(&mut self, i: usize) {
        self.0[i / 64] |= 1 << (i % 64);
    }
    fn remove(&mut self, i: usize) {
        self.0[i / 64] &= !(1 << (i % 64));
    }
}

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
                    r.nodes.push(node);
                }
            }
        }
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
                    out.push(Chain { to, mask });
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

    /// Router#value, with G1894's Luxembourg, Netherlands and London bonuses.
    fn value(&self, ids: &[usize], bonus: bool) -> u32 {
        let mut sum = 0;
        let mut max = 0;
        let (mut lux, mut neth, mut far) = (false, false, false);
        let mut london = None;
        for &i in ids {
            let n = &self.nodes[i];
            sum += n.value;
            max = max.max(n.value);
            let h = n.hex as u8;
            if h == LUXEMBOURG_HEX {
                lux = true;
                far = true;
            } else if h == NETHERLANDS_HEX {
                neth = true;
            } else if h == CENTRE_BOURGOGNE_HEX || h == GREAT_BRITAIN_HEX {
                far = true;
            } else if h == LONDON_HEX {
                london = Some(i);
            }
        }
        if lux {
            sum += max;
        }
        if neth && far {
            sum += 100;
        }
        if let Some(l) = london
            && bonus
        {
            sum += ids
                .iter()
                .map(|&i| if i == l { 0 } else { self.nodes[i].value })
                .max()
                .unwrap_or(0);
        }
        sum
    }

    /// `value` from a route's running totals; None for the case they do not cover.
    fn value_of(t: &Tally, bonus: bool) -> Option<u32> {
        let mut sum = t.sum;
        if t.lux {
            sum += t.max;
        }
        if t.neth && t.far {
            sum += 100;
        }
        if bonus && t.londons > 0 {
            if t.londons > 1 {
                return None;
            }
            sum += t.max_outside_london;
        }
        Some(sum)
    }

    fn blocked(&self, i: usize, c: usize) -> bool {
        let n = &self.nodes[i];
        n.offboard
            || (n.slots > 0 && n.ntokens >= n.slots && !n.tokens[..n.ntokens].contains(&(c as u8)))
    }

    /// Router#routes for each record's train: the best revenue for each set of hexsides one
    /// train could use. Every route a shorter train runs is one a longer train also grows
    /// on its way, so one search, as far as the longest train goes, finds them all.
    fn routes(&self, c: usize, records: &mut [Record]) {
        let longest = records.iter().map(|x| x.limit).max_by_key(|l| l.0).unwrap();
        for x in records.iter_mut() {
            x.map.clear();
        }
        self.grow_all(c, longest, records);
    }

    /// The best revenue one train could earn: `routes(..)[0]` without keeping the routes.
    fn best_route(&self, c: usize, limit: (u8, u8)) -> u32 {
        self.grow_all(c, limit, &mut [])
    }

    /// Grows every route from every token of the company, as far as `limit` allows,
    /// recording each set of hexsides in the records whose trains could run it, and returns
    /// the best revenue a train with `limit` could earn.
    fn grow_all(&self, c: usize, limit: (u8, u8), records: &mut [Record]) -> u32 {
        let k = &self.s.corps[c];
        let ferry = k.ferry;
        let bonus = {
            let h = LONDON_BONUS_FERRY_SUPPLY_HEX as usize;
            self.s.tokened_by(h, 0, c)
        };
        let tokens: Vec<usize> = (0..self.nodes.len())
            .filter(|&i| {
                self.nodes[i].tokens[..self.nodes[i].ntokens].contains(&(c as u8))
                    && self.nodes[i].hex as u8 != LONDON_BONUS_FERRY_SUPPLY_HEX
            })
            .collect();
        let paris: Vec<usize> = (0..self.nodes.len())
            .filter(|&i| self.nodes[i].hex as u8 == PARIS_HEX)
            .collect();
        // routes from earlier tokens have already been found from those tokens
        let mut banned = Nodes::new(self.nodes.len());
        let mut best = 0;
        for &token in &tokens {
            let mut seen = Nodes::new(self.nodes.len());
            seen.add(token);
            let mut g = Grow {
                r: self,
                c,
                limit,
                ferry,
                bonus,
                token,
                banned: &banned,
                paris: &paris,
                front: Vec::new(),
                back: Vec::new(),
                seen,
                nseen: 1,
                ids: Vec::new(),
                records: &mut *records,
                best,
            };
            g.grow(
                Sides::default(),
                false,
                Tally::default().with(&self.nodes[token]),
            );
            best = g.best;
            banned.add(token);
        }
        best
    }
}

/// A route's stops as running totals, so that scoring a route as it grows does not go
/// over all its stops again: the router scores every route it grows.
#[derive(Clone, Copy, Default)]
struct Tally {
    towns: usize,
    sum: u32,
    max: u32,
    /// the best stop outside London, which the London bonus adds
    max_outside_london: u32,
    londons: u8,
    lux: bool,
    neth: bool,
    far: bool,
}

impl Tally {
    /// The totals with one more stop, counted as `Router::value` counts it.
    fn with(mut self, n: &Node) -> Tally {
        self.towns += n.town as usize;
        self.sum += n.value;
        self.max = self.max.max(n.value);
        let h = n.hex as u8;
        if h == LONDON_HEX {
            self.londons += 1;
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
}

struct Grow<'r, 'a> {
    r: &'r Router<'a>,
    c: usize,
    limit: (u8, u8),
    ferry: bool,
    bonus: bool,
    token: usize,
    banned: &'r Nodes,
    paris: &'r [usize],
    front: Vec<usize>,
    back: Vec<usize>,
    seen: Nodes,
    nseen: usize,
    /// the route being scored when its totals cannot say, kept to save allocating one
    ids: Vec<usize>,
    records: &'r mut [Record],
    best: u32,
}

impl Grow<'_, '_> {
    fn grow(&mut self, mask: Sides, second: bool, tally: Tally) {
        let size = self.nseen;
        let fits = |limit| Router::fits(size, tally.towns, limit);
        let longest = fits(self.limit);
        if size > 1 && (longest || self.records.iter().any(|x| fits(x.limit))) {
            let rev = Router::value_of(&tally, self.bonus).unwrap_or_else(|| {
                let mut ids = std::mem::take(&mut self.ids);
                ids.clear();
                ids.extend(self.front.iter().rev());
                ids.push(self.token);
                ids.extend_from_slice(&self.back);
                let rev = self.r.value(&ids, self.bonus);
                self.ids = ids;
                rev
            });
            if longest {
                self.best = self.best.max(rev);
            }
            for x in self.records.iter_mut() {
                if fits(x.limit) {
                    let e = x.map.entry(mask).or_insert(0);
                    if *e < rev {
                        *e = rev;
                    }
                }
            }
        }
        if size >= self.limit.0 as usize {
            return;
        }
        for is_front in [true, false] {
            if is_front && second {
                continue;
            }
            let arm = if is_front { &self.front } else { &self.back };
            let tip = *arm.last().unwrap_or(&self.token);
            if !arm.is_empty() && self.r.blocked(tip, self.c) {
                continue;
            }
            for ch in self.r.chains(tip) {
                let nxt = ch.to;
                if ch.mask.meets(&mask) || self.seen.has(nxt) || self.banned.has(nxt) {
                    continue;
                }
                let h = self.r.nodes[nxt].hex as u8;
                if h == LONDON_HEX && !self.ferry {
                    continue;
                }
                if h == PARIS_HEX && self.paris.iter().any(|&x| self.seen.has(x)) {
                    continue;
                }
                self.seen.add(nxt);
                self.nseen += 1;
                let more = tally.with(&self.r.nodes[nxt]);
                if is_front {
                    self.front.push(nxt);
                    self.grow(mask.or(&ch.mask), false, more);
                    self.front.pop();
                } else {
                    self.back.push(nxt);
                    self.grow(mask.or(&ch.mask), true, more);
                    self.back.pop();
                }
                self.seen.remove(nxt);
                self.nseen -= 1;
            }
        }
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

/// One map's routes, for asking several questions about the same map: each company's
/// routes for each kind of train are found once, the first time they are needed.
pub struct Routes<'a> {
    r: Router<'a>,
    /// by company and train kind
    lists: Vec<Option<Vec<(Sides, u32)>>>,
    /// a train's best run alone, by company and train kind
    best: Vec<Option<u32>>,
}

thread_local! {
    /// Maps to record routes in, kept from one search to the next: growing a fresh one to
    /// hold thousands of routes took longer than the search that filled it.
    static SPARE: RefCell<Vec<SidesMap>> = const { RefCell::new(Vec::new()) };
}

/// Spare maps kept, and the most routes a kept map may have had room for. A map grown
/// for a D's routes can take a lot of memory, which is better given back.
const SPARES: usize = 4;
const SPARE_ROOM: usize = 1 << 16;

impl<'a> Routes<'a> {
    pub fn new(s: &'a State) -> Routes<'a> {
        Routes {
            r: Router::new(s),
            lists: vec![None; NCORPS * NTRAINS],
            best: vec![None; NCORPS * NTRAINS],
        }
    }

    /// `State::revenue_with` on this map.
    pub fn revenue(&mut self, c: usize, kinds: &[u8]) -> u32 {
        if kinds.is_empty() {
            return 0;
        }
        if let [t] = kinds {
            // one train needs no record of which hexsides its routes use
            let i = c * NTRAINS + *t as usize;
            if let Some(list) = &self.lists[i] {
                return list.first().map_or(0, |x| x.1);
            }
            let r = &self.r;
            return *self.best[i].get_or_insert_with(|| r.best_route(c, TRAIN_STOPS[*t as usize]));
        }
        let mut sorted = kinds.to_vec();
        sorted.sort_by_key(|&t| Reverse(TRAIN_STOPS[t as usize].0));
        let mut missing: Vec<u8> = Vec::new();
        for &t in &sorted {
            if self.lists[c * NTRAINS + t as usize].is_none() && !missing.contains(&t) {
                missing.push(t);
            }
        }
        if !missing.is_empty() {
            let mut records: Vec<Record> = missing
                .iter()
                .map(|&t| Record {
                    limit: TRAIN_STOPS[t as usize],
                    map: SPARE.with(|x| x.borrow_mut().pop()).unwrap_or_default(),
                })
                .collect();
            self.r.routes(c, &mut records);
            for (&t, mut x) in missing.iter().zip(records) {
                self.lists[c * NTRAINS + t as usize] = Some(best_first(&mut x.map));
                SPARE.with(|spare| {
                    let mut spare = spare.borrow_mut();
                    if spare.len() < SPARES && x.map.capacity() <= SPARE_ROOM {
                        spare.push(x.map);
                    }
                });
            }
        }
        let lists: Vec<&[(Sides, u32)]> = sorted
            .iter()
            .map(|&t| self.lists[c * NTRAINS + t as usize].as_deref().unwrap())
            .collect();
        if lists.len() == 1 {
            return lists[0].first().map_or(0, |x| x.1);
        }
        let tops: Vec<u32> = lists.iter().map(|l| l.first().map_or(0, |x| x.1)).collect();
        let mut best = 0;
        pick(&lists, &tops, 0, Sides::default(), 0, &mut best);
        best
    }
}

/// The routes in a record, best first, leaving it empty.
fn best_first(map: &mut SidesMap) -> Vec<(Sides, u32)> {
    // Only the best total over these lists is ever used, which the order of routes with the
    // same revenue cannot change. Revenues are small numbers, so long lists are counted into
    // place rather than sorted.
    let raw: Vec<(Sides, u32)> = map.drain().collect();
    let top = raw.iter().map(|x| x.1).max().unwrap_or(0) as usize;
    if raw.len() < 256 || top > 8 * raw.len() {
        let mut order: Vec<(Reverse<u32>, u32)> = (0..raw.len())
            .map(|i| (Reverse(raw[i].1), i as u32))
            .collect();
        order.sort_unstable();
        return order.iter().map(|&(_, i)| raw[i as usize]).collect();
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

/// Router#best's search over one route per train, with no shared hexsides.
fn pick(
    lists: &[&[(Sides, u32)]],
    tops: &[u32],
    i: usize,
    used: Sides,
    total: u32,
    best: &mut u32,
) {
    if total > *best {
        *best = total;
    }
    if i == lists.len() || total + tops[i..].iter().sum::<u32>() <= *best {
        return;
    }
    let rest: u32 = tops[i + 1..].iter().sum();
    for (mask, rev) in lists[i] {
        if total + rev + rest <= *best {
            break;
        }
        if mask.meets(&used) {
            continue;
        }
        pick(lists, tops, i + 1, used.or(mask), total + rev, best);
    }
    pick(lists, tops, i + 1, used, total, best);
}
