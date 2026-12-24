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
#[derive(Clone, Copy)]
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
    /// `map::laid_table`
    laid: &'static [map::Laid],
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

/// A graph already found, and everything it was found from: the track and tokens on the map
/// (`same_track`), and the company's ferry marker. Nothing else goes into a graph, so one
/// found again is never stale.
struct Found {
    corp: usize,
    ferry: bool,
    hexes: [HexState; NHEXES],
    graph: Graph,
}

const FOUND_SIZE: usize = 8;

struct FoundList {
    list: Vec<Found>,
    /// where the next one goes once the list is full
    next: usize,
}

thread_local! {
    /// The last graphs found. Playing one move asks for the same company's graph several
    /// times over, on a map that the move may not even have changed, and bots ask again
    /// when they look at the position.
    static FOUND: std::cell::RefCell<FoundList> =
        const { std::cell::RefCell::new(FoundList { list: Vec::new(), next: 0 }) };
}

impl State {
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
        let ferry = self.corps[c].ferry;
        FOUND.with(|f| {
            let mut f = f.borrow_mut();
            let hit = f
                .list
                .iter()
                .find(|x| x.corp == c && x.ferry == ferry && same_track(&x.hexes, &self.hexes));
            if let Some(x) = hit {
                return x.graph;
            }
            let g = self.walk_graph(c);
            let found = Found {
                corp: c,
                ferry,
                hexes: self.hexes,
                graph: g,
            };
            // the oldest makes way
            if f.list.len() < FOUND_SIZE {
                f.list.push(found);
            } else {
                let i = f.next;
                f.list[i] = found;
            }
            f.next = (f.next + 1) % FOUND_SIZE;
            g
        })
    }

    fn walk_graph(&self, c: usize) -> Graph {
        let mut w = Walk {
            s: self,
            laid: map::laid_table(),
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
    /// leaving out hexes where it already reaches a stop, each with those sides as a mask.
    /// These are where its next lays could take it.
    pub fn frontier(&self, c: usize) -> Vec<(usize, u8)> {
        let g = self.graph(c);
        (0..NHEXES)
            .filter_map(|h| {
                let edges = g.hexes[h];
                if edges & CONNECTED == 0 || g.nodes[h] != 0 {
                    return None;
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
                let open = edges & 0x3f & !built;
                (open != 0).then_some((h, open))
            })
            .collect()
    }
}

impl Walk<'_> {
    /// The paths on hex `h`, as laid.
    fn laid(&self, h: usize) -> &'static map::Laid {
        let hs = &self.s.hexes[h];
        &self.laid[hs.tile as usize * 6 + hs.rot as usize]
    }

    fn walk_node(&mut self, h: usize, n: u8, converging_path: bool) {
        let bit = node_bit(n);
        if self.visited_nodes[h] & bit != 0 {
            return;
        }
        self.visited_nodes[h] |= bit;
        let t = self.laid(h);
        for (p, &(a, b)) in t.ends[..t.npaths].iter().enumerate() {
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
        let t = self.laid(h);
        let (a, b) = t.ends[p];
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
            let conv = converging || t.converging & (1 << e) != 0;
            // the neighbour's paths that meet this edge, in tile order
            let mut paths = self.laid(nb).at_edge[ne as usize];
            while paths != 0 {
                let np = paths.trailing_zeros() as usize;
                paths &= paths - 1;
                self.walk_path(nb, np, ne, conv, origin, node_converging);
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
