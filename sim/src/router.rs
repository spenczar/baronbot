//! The best revenue a company's trains can earn: lib/router.rb in exact mode, which the
//! oracle uses for the `run 0..best` move.
//!
//! Stops are nodes on track; a chain is plain track joining two of them, and carries the
//! hexsides it crosses. A route grows from one of the company's tokens in both directions,
//! and no two chains of a route, or routes of a run, may share a hexside.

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
        for &x in &self.0 {
            h.write_u64(x);
        }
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
        self.0.iter().zip(o.0.iter()).any(|(a, b)| a & b != 0)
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
    nodes: Vec<Node>,
    /// node index by hex and node bit
    index: Vec<[usize; 12]>,
    chains: Vec<Vec<Chain>>,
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
        for i in 0..r.nodes.len() {
            let c = r.chains_from(i);
            r.chains.push(c);
        }
        r
    }

    fn node_end(&self, i: usize) -> u8 {
        let h = self.nodes[i].hex;
        let k = self.index[h].iter().position(|&x| x == i).unwrap();
        match k {
            0..4 => CITY + k as u8,
            4..8 => TOWN + (k - 4) as u8,
            _ => OFFBOARD + (k - 8) as u8,
        }
    }

    fn paths_of(&self, h: usize) -> Vec<(u8, u8)> {
        let hs = &self.s.hexes[h];
        map::paths(hs.tile as usize, hs.rot).collect()
    }

    /// Router#chains_from.
    fn chains_from(&self, i: usize) -> Vec<Chain> {
        let h = self.nodes[i].hex;
        let end = self.node_end(i);
        let mut out = Vec::new();
        for (p, (a, b)) in self.paths_of(h).into_iter().enumerate() {
            if a != end && b != end {
                continue;
            }
            let edges: Vec<u8> = [a, b].into_iter().filter(|&e| map::is_edge(e)).collect();
            if edges.len() != 1 {
                continue;
            }
            let e = edges[0];
            let mut seen = vec![(h, p)];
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
        for (p, (a, b)) in self.paths_of(other).into_iter().enumerate() {
            if a != entry && b != entry {
                continue;
            }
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

    fn fits(&self, ids: &[usize], limit: (u8, u8)) -> bool {
        let n = ids.len();
        let (l0, l1) = (limit.0 as usize, limit.1 as usize);
        if n > l0 {
            return false;
        }
        if l1 >= l0 {
            return true;
        }
        let towns = ids.iter().filter(|&&i| self.nodes[i].town).count();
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

    fn blocked(&self, i: usize, c: usize) -> bool {
        let n = &self.nodes[i];
        n.offboard
            || (n.slots > 0 && n.ntokens >= n.slots && !n.tokens[..n.ntokens].contains(&(c as u8)))
    }

    /// Router#routes: the best revenue for each set of hexsides one train could use, best
    /// first. `results` is scratch space, kept between calls to save allocating it.
    fn routes(&self, c: usize, limit: (u8, u8), results: &mut SidesMap) -> Vec<(Sides, u32)> {
        results.clear();
        self.grow_all(c, limit, Some(results));
        let mut list: Vec<(Sides, u32)> = Vec::with_capacity(results.len());
        list.extend(results.drain());
        // only the best total over these lists is ever used, which their order cannot change
        list.sort_unstable_by_key(|x| Reverse(x.1));
        list
    }

    /// The best revenue one train could earn: `routes(..)[0]` without keeping the routes.
    fn best_route(&self, c: usize, limit: (u8, u8)) -> u32 {
        self.grow_all(c, limit, None)
    }

    /// Grows every route from every token of the company, recording each set of hexsides in
    /// `results` if given, and returns the best revenue.
    fn grow_all(&self, c: usize, limit: (u8, u8), mut results: Option<&mut SidesMap>) -> u32 {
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
                results: results.as_deref_mut(),
                best,
            };
            g.grow(Sides::default(), false);
            best = g.best;
            banned.add(token);
        }
        best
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
    /// the route being scored, kept to save allocating one per step
    ids: Vec<usize>,
    results: Option<&'r mut SidesMap>,
    best: u32,
}

impl Grow<'_, '_> {
    fn grow(&mut self, mask: Sides, second: bool) {
        let size = self.nseen;
        if size > 1 {
            let mut ids = std::mem::take(&mut self.ids);
            ids.clear();
            ids.extend(self.front.iter().rev());
            ids.push(self.token);
            ids.extend_from_slice(&self.back);
            if self.r.fits(&ids, self.limit) {
                let rev = self.r.value(&ids, self.bonus);
                self.best = self.best.max(rev);
                if let Some(results) = self.results.as_deref_mut() {
                    let e = results.entry(mask).or_insert(0);
                    if *e < rev {
                        *e = rev;
                    }
                }
            }
            self.ids = ids;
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
            for ch in &self.r.chains[tip] {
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
                if is_front {
                    self.front.push(nxt);
                    self.grow(mask.or(&ch.mask), false);
                    self.front.pop();
                } else {
                    self.back.push(nxt);
                    self.grow(mask.or(&ch.mask), true);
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
    scratch: SidesMap,
}

impl<'a> Routes<'a> {
    pub fn new(s: &'a State) -> Routes<'a> {
        Routes {
            r: Router::new(s),
            lists: vec![None; NCORPS * NTRAINS],
            best: vec![None; NCORPS * NTRAINS],
            scratch: SidesMap::default(),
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
        for &t in &sorted {
            let i = c * NTRAINS + t as usize;
            if self.lists[i].is_none() {
                self.lists[i] = Some(self.r.routes(c, TRAIN_STOPS[t as usize], &mut self.scratch));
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
    for &(mask, rev) in lists[i] {
        if total + rev + rest <= *best {
            break;
        }
        if mask.meets(&used) {
            continue;
        }
        pick(lists, tops, i + 1, used.or(&mask), total + rev, best);
    }
    pick(lists, tops, i + 1, used, total, best);
}
