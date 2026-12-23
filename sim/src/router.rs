//! The best revenue a company's trains can earn: lib/router.rb in exact mode, which the
//! oracle uses for the `run 0..best` move.
//!
//! Stops are nodes on track; a chain is plain track joining two of them, and carries the
//! hexsides it crosses. A route grows from one of the company's tokens in both directions,
//! and no two chains of a route, or routes of a run, may share a hexside.

use crate::data::*;
use crate::map::{self, CITY, OFFBOARD, TOWN};
use crate::state::*;

/// A set of hexsides.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default)]
struct Sides([u64; 8]);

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

    /// Router#routes: the best revenue for each set of hexsides one train could use.
    fn routes(&self, c: usize, limit: (u8, u8)) -> Vec<(Sides, u32)> {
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
        let mut results: std::collections::HashMap<Sides, u32> = std::collections::HashMap::new();
        for (ti, &token) in tokens.iter().enumerate() {
            let mut g = Grow {
                r: self,
                c,
                limit,
                ferry,
                bonus,
                token,
                banned: &tokens[..ti],
                paris: &paris,
                front: Vec::new(),
                back: Vec::new(),
                seen: vec![token],
                results: &mut results,
            };
            g.grow(Sides::default(), false);
        }
        let mut list: Vec<(Sides, u32)> = results.into_iter().collect();
        list.sort_by_key(|x| std::cmp::Reverse(x.1));
        list
    }
}

struct Grow<'r, 'a> {
    r: &'r Router<'a>,
    c: usize,
    limit: (u8, u8),
    ferry: bool,
    bonus: bool,
    token: usize,
    banned: &'r [usize],
    paris: &'r [usize],
    front: Vec<usize>,
    back: Vec<usize>,
    seen: Vec<usize>,
    results: &'r mut std::collections::HashMap<Sides, u32>,
}

impl Grow<'_, '_> {
    fn grow(&mut self, mask: Sides, second: bool) {
        let size = self.seen.len();
        if size > 1 {
            let mut ids: Vec<usize> = self.front.iter().rev().copied().collect();
            ids.push(self.token);
            ids.extend_from_slice(&self.back);
            if self.r.fits(&ids, self.limit) {
                let rev = self.r.value(&ids, self.bonus);
                let e = self.results.entry(mask).or_insert(0);
                if *e < rev {
                    *e = rev;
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
            for ch in &self.r.chains[tip] {
                let nxt = ch.to;
                if ch.mask.meets(&mask) || self.seen.contains(&nxt) || self.banned.contains(&nxt) {
                    continue;
                }
                let h = self.r.nodes[nxt].hex as u8;
                if h == LONDON_HEX && !self.ferry {
                    continue;
                }
                if h == PARIS_HEX && self.paris.iter().any(|x| self.seen.contains(x)) {
                    continue;
                }
                self.seen.push(nxt);
                if is_front {
                    self.front.push(nxt);
                    self.grow(mask.or(&ch.mask), false);
                    self.front.pop();
                } else {
                    self.back.push(nxt);
                    self.grow(mask.or(&ch.mask), true);
                    self.back.pop();
                }
                self.seen.pop();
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
        let mut trains: Vec<(u8, u8)> = kinds.iter().map(|&t| TRAIN_STOPS[t as usize]).collect();
        if trains.is_empty() {
            return 0;
        }
        trains.sort_by_key(|x| std::cmp::Reverse(x.0));
        let r = Router::new(self);
        let lists: Vec<Vec<(Sides, u32)>> = trains.iter().map(|&l| r.routes(c, l)).collect();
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
    lists: &[Vec<(Sides, u32)>],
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
    for &(mask, rev) in &lists[i] {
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
