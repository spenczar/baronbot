//! Engine::Graph: what a company's track reaches from its tokens.
//!
//! The walk follows Graph#compute, Node#walk and Path#walk step for step. Which paths a
//! walk finds can depend on the order it tries them in, because a path walked outside a
//! "converging" stretch stays marked as visited, so the order here is the engine's: roots
//! in Game#hexes order, a node's paths and a hex's paths in tile order.

use crate::data::*;
use crate::map::{self, CITY, OFFBOARD, TOWN};
use crate::state::*;

/// What Graph#compute finds for one company.
pub struct Graph {
    /// connected_hexes: edges by hex, as a mask; bit 7 marks a hex as connected at all
    pub hexes: [u8; NHEXES],
    /// reachable_hexes: hexes holding a path the company reaches
    pub reachable: u128,
    /// connected_nodes, by hex: see `node_bit`
    pub nodes: [u16; NHEXES],
    /// route_info: some token reaches two stops on its own
    pub route_train_purchase: bool,
}

pub const CONNECTED: u8 = 0x80;

/// A node's bit in a per-hex mask: cities 0-3, towns 4-7, offboards 8-11.
pub fn node_bit(end: u8) -> u16 {
    match end {
        CITY..TOWN => 1 << (end - CITY),
        TOWN..OFFBOARD => 1 << (4 + end - TOWN),
        _ => 1 << (8 + end - OFFBOARD),
    }
}

fn is_node(end: u8) -> bool {
    end >= CITY
}

/// Edges with a neighbouring hex, as a mask: Hex#neighbors.keys.
pub fn neighbor_mask(h: usize) -> u8 {
    let mut m = 0;
    for (e, &n) in NEIGHBORS[h].iter().enumerate() {
        if n != NONE {
            m |= 1 << e;
        }
    }
    m
}

struct Walk<'a> {
    s: &'a State,
    corp: usize,
    visited_nodes: [u16; NHEXES],
    visited_paths: [u8; NHEXES],
    /// Path#walk's counter: how often each hex edge is on the stack
    counter: [[u8; 6]; NHEXES],
    /// paths any token's walk has found
    found: [u8; NHEXES],
    /// nodes on the paths this token's walk found first
    local: [u16; NHEXES],
    g: Graph,
}

impl State {
    /// The path ends of path `p` on hex `h`, as laid.
    fn path_ends(&self, h: usize, p: usize) -> (u8, u8) {
        let hs = &self.hexes[h];
        let (a, b) = TILES[hs.tile as usize].paths[p];
        (map::rotate(a, hs.rot), map::rotate(b, hs.rot))
    }

    fn npaths(&self, h: usize) -> usize {
        TILES[self.hexes[h].tile as usize].paths.len()
    }

    /// Tile#converging_exit?: more than one path leaves the tile by this edge.
    fn converging_exit(&self, h: usize, e: u8) -> bool {
        let mut n = 0;
        for p in 0..self.npaths(h) {
            let (a, b) = self.path_ends(h, p);
            n += (a == e) as u32 + (b == e) as u32;
        }
        n > 1
    }

    /// Node#blocks?: a full city without this company's token, an offboard, or London
    /// without a ferry marker (G1894::Game#block_london).
    pub fn node_blocks(&self, h: usize, end: u8, c: usize) -> bool {
        match end {
            CITY..TOWN => {
                if h as u8 == LONDON_HEX {
                    return !self.corps[c].ferry;
                }
                let i = (end - CITY) as usize;
                !self.tokened_by(h, i, c)
                    && !self.hexes[h].tokens[i][..self.slots(h, i)].contains(&NONE)
            }
            TOWN..OFFBOARD => false,
            _ => true,
        }
    }

    /// Graph#compute for company `c`.
    pub fn graph(&self, c: usize) -> Graph {
        let mut w = Walk {
            s: self,
            corp: c,
            visited_nodes: [0; NHEXES],
            visited_paths: [0; NHEXES],
            counter: [[0; 6]; NHEXES],
            found: [0; NHEXES],
            local: [0; NHEXES],
            g: Graph {
                hexes: [0; NHEXES],
                reachable: 0,
                nodes: [0; NHEXES],
                route_train_purchase: false,
            },
        };
        let mut roots: Vec<(usize, u8)> = Vec::new();
        for &h in HEX_ORDER.iter() {
            let h = h as usize;
            for i in self.cities(h) {
                if self.tokened_by(h, i, c) {
                    w.g.hexes[h] |= CONNECTED | neighbor_mask(h);
                    w.g.nodes[h] |= 1 << i;
                    roots.push((h, CITY + i as u8));
                }
            }
        }
        for k in 0..roots.len() {
            w.visited_nodes = [0; NHEXES];
            for (j, &(h, n)) in roots.iter().enumerate() {
                if j != k {
                    w.visited_nodes[h] |= node_bit(n);
                }
            }
            w.visited_paths = [0; NHEXES];
            w.counter = [[0; 6]; NHEXES];
            w.local = [0; NHEXES];
            let (h, n) = roots[k];
            w.walk_node(h, n, false);
            // every stop in 1894 is mandatory (checked when data.rs was generated), so two make a route
            if !w.g.route_train_purchase {
                let stops: u32 = w.local.iter().map(|x| x.count_ones()).sum();
                if stops > 1 {
                    w.g.route_train_purchase = true;
                }
            }
        }
        w.g
    }

    /// Graph#route_info's route_train_purchase. Every stop in 1894 is mandatory, so this is
    /// also route_available.
    pub(crate) fn route_info(&self, c: usize) -> bool {
        self.graph(c).route_train_purchase
    }

    /// Graph#tokenable_cities, as a bit per city by hex.
    pub(crate) fn tokenable_cities(&self, c: usize) -> [u8; NHEXES] {
        let g = self.graph(c);
        let mut out = [0; NHEXES];
        for (h, bits) in out.iter_mut().enumerate() {
            for i in self.cities(h) {
                if g.nodes[h] & (1 << i) != 0 && self.city_tokenable_free(h, i, c) {
                    *bits |= 1 << i;
                }
            }
        }
        out
    }

    /// Graph#can_token?.
    pub(crate) fn can_token(&self, c: usize) -> bool {
        self.tokenable_cities(c).iter().any(|&x| x != 0)
    }
}

impl State {
    /// The hexes the company's track points into on a side that has no track there yet,
    /// leaving out hexes where it already reaches a stop. These are where its next lays
    /// could take it.
    pub fn frontier(&self, c: usize) -> Vec<usize> {
        let g = self.graph(c);
        (0..NHEXES)
            .filter(|&h| {
                let edges = g.hexes[h];
                if edges & CONNECTED == 0 || g.nodes[h] != 0 {
                    return false;
                }
                let hs = &self.hexes[h];
                let mut built = 0u8;
                for (a, b) in map::paths(hs.tile as usize, hs.rot) {
                    for e in [a, b] {
                        if map::is_edge(e) {
                            built |= 1 << e;
                        }
                    }
                }
                edges & 0x3f & !built != 0
            })
            .collect()
    }
}

impl Walk<'_> {
    fn walk_node(&mut self, h: usize, n: u8, converging_path: bool) {
        let bit = node_bit(n);
        if self.visited_nodes[h] & bit != 0 {
            return;
        }
        self.visited_nodes[h] |= bit;
        for p in 0..self.s.npaths(h) {
            let (a, b) = self.s.path_ends(h, p);
            if a == n || b == n {
                self.walk_path(h, p, NONE, converging_path, (h, n), converging_path);
            }
        }
        if converging_path {
            self.visited_nodes[h] &= !bit;
        }
    }

    /// Path#walk, with Node#walk's block folded in: `origin` is the node whose walk this
    /// is, and `node_converging` its converging_path.
    fn walk_path(
        &mut self,
        h: usize,
        p: usize,
        skip: u8,
        converging: bool,
        origin: (usize, u8),
        node_converging: bool,
    ) {
        if self.visited_paths[h] & (1 << p) != 0 {
            return;
        }
        let (a, b) = self.s.path_ends(h, p);
        for e in [a, b] {
            if map::is_edge(e) && self.counter[h][e as usize] > 0 {
                return;
            }
        }
        self.visited_paths[h] |= 1 << p;

        self.found_path(h, p, a, b);
        for n in [a, b] {
            if !is_node(n) || (h, n) == origin || self.s.node_blocks(h, n, self.corp) {
                continue;
            }
            self.walk_node(h, n, node_converging || converging);
        }

        for e in [a, b] {
            if !map::is_edge(e) || e == skip {
                continue;
            }
            let nb = NEIGHBORS[h][e as usize];
            if nb == NONE {
                continue;
            }
            let nb = nb as usize;
            self.counter[h][e as usize] += 1;
            let ne = (e + 3) % 6;
            let conv = converging || self.s.converging_exit(h, e);
            for np in 0..self.s.npaths(nb) {
                let (x, y) = self.s.path_ends(nb, np);
                if x == ne || y == ne {
                    self.walk_path(nb, np, ne, conv, origin, node_converging);
                }
            }
            self.counter[h][e as usize] -= 1;
        }

        if converging {
            self.visited_paths[h] &= !(1 << p);
        }
    }

    /// Graph#compute's block: record a path the first time any walk finds it.
    fn found_path(&mut self, h: usize, p: usize, a: u8, b: u8) {
        if self.found[h] & (1 << p) != 0 {
            return;
        }
        self.found[h] |= 1 << p;
        self.g.reachable |= 1 << h;
        for e in [a, b] {
            if is_node(e) {
                self.g.nodes[h] |= node_bit(e);
                self.local[h] |= node_bit(e);
            } else {
                self.g.hexes[h] |= CONNECTED | 1 << e;
                let nb = NEIGHBORS[h][e as usize];
                if nb != NONE {
                    self.g.hexes[nb as usize] |= CONNECTED | 1 << ((e + 3) % 6);
                }
            }
        }
    }
}
