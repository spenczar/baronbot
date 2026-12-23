//! Engine::Graph's caches.
//!
//! The engine walks a company's track once and keeps the answers until something clears
//! them. Laying a tile or placing a token clears them, but some changes to the map do not:
//! the home tokens of G1894's two-home companies, and of a company whose reserved home
//! city has already turned brown (G1894::Game#place_home_token), and the reservation a
//! late company's home choice adds (#late_corporation_home_hex). Until the next clear the
//! engine answers from the map as it stood when each answer was cached, so a company may
//! see track through a city that has just filled up, or a city it can no longer token. We
//! record each such change and when each cache was filled, and answer from the old map
//! where the engine would.
//!
//! The caches fill when the engine or the oracle asks a question, so operating.rs mirrors
//! the questions each position asks (State::note_queries).

use crate::data::*;
use crate::graph::Graph;
use crate::state::*;

/// A cache that holds nothing. Otherwise a cache holds the number of uncleared tokens
/// that were down when it was filled.
pub const EMPTY: u8 = NONE;
const MAX_GHOSTS: usize = 10;

/// A change to the map without a clear: the hex, as it was before.
#[derive(Clone, Copy, Debug)]
pub struct Ghost {
    pub hex: u8,
    pub before: HexState,
}

#[derive(Clone, Copy, Debug)]
pub struct GraphCache {
    pub ghosts: [Ghost; MAX_GHOSTS],
    pub nghosts: u8,
    /// connected_hexes, connected_nodes, reachable_hexes and route_info: a walk from
    /// every root fills them all at once
    pub hexes: [u8; NCORPS],
    /// tokenable_cities, which is kept only when some city is tokenable
    pub cities: [u8; NCORPS],
    /// can_token?, with its answers as a bit set
    pub can_token: [u8; NCORPS],
    pub token_ok: u16,
    /// route_info found route_train_purchase. Graph#clear keeps these.
    pub sticky: u16,
}

impl GraphCache {
    pub const fn new() -> GraphCache {
        let blank = HexState {
            tile: 0,
            rot: 0,
            tokens: [[NONE; 4]; 2],
            nslots: [0; 2],
            res: [[NONE; 4]; 2],
            nres: [0; 2],
            tile_res: [NONE; 2],
        };
        GraphCache {
            ghosts: [Ghost {
                hex: NONE,
                before: blank,
            }; MAX_GHOSTS],
            nghosts: 0,
            hexes: [EMPTY; NCORPS],
            cities: [EMPTY; NCORPS],
            can_token: [EMPTY; NCORPS],
            token_ok: 0,
            sticky: 0,
        }
    }
}

impl Default for GraphCache {
    fn default() -> Self {
        Self::new()
    }
}

impl State {
    /// The map as it stood when a cache with stamp `k` was filled.
    fn as_of(&self, k: u8) -> State {
        let mut s = *self;
        let c = &self.cache;
        for g in c.ghosts[k as usize..c.nghosts as usize].iter().rev() {
            s.hexes[g.hex as usize] = g.before;
        }
        s
    }

    fn stale(&self, k: u8) -> bool {
        k != EMPTY && k < self.cache.nghosts
    }

    // ---- what the engine answers ----------------------------------------------

    /// Graph#connected_hexes, #connected_nodes and #reachable_hexes.
    pub(crate) fn connected(&self, c: usize) -> Graph {
        let k = self.cache.hexes[c];
        if self.stale(k) {
            self.as_of(k).graph(c)
        } else {
            self.graph(c)
        }
    }

    /// Graph#route_info's route_train_purchase. Every stop in 1894 is mandatory, so this is
    /// also route_available.
    pub(crate) fn route_info(&self, c: usize) -> bool {
        self.cache.sticky & (1 << c) != 0 || self.connected(c).route_train_purchase
    }

    /// Graph#can_token?.
    pub(crate) fn can_token(&self, c: usize) -> bool {
        if self.cache.can_token[c] != EMPTY {
            return self.cache.token_ok & (1 << c) != 0;
        }
        self.can_token_now(c)
    }

    /// Graph#tokenable_cities, as a bit per city by hex.
    pub(crate) fn tokenable_cities(&self, c: usize) -> [u8; NHEXES] {
        let k = self.cache.cities[c];
        if self.stale(k) {
            self.as_of(k).tokenable_now(c)
        } else {
            self.tokenable_now(c)
        }
    }

    fn can_token_now(&self, c: usize) -> bool {
        self.tokenable_now(c).iter().any(|&x| x != 0)
    }

    fn tokenable_now(&self, c: usize) -> [u8; NHEXES] {
        self.tokenable_in(c, &self.graph(c))
    }

    fn tokenable_in(&self, c: usize, g: &Graph) -> [u8; NHEXES] {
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

    // ---- asking fills the caches -----------------------------------------------

    /// Graph#compute walked from every root, which fills all of its caches afresh.
    fn computed(&mut self, c: usize, g: &Graph) {
        self.cache.hexes[c] = self.cache.nghosts;
        if g.route_train_purchase {
            self.cache.sticky |= 1 << c;
        }
    }

    pub(crate) fn fill_connected(&mut self, c: usize) {
        if self.cache.hexes[c] == EMPTY {
            let g = self.graph(c);
            self.computed(c, &g);
        }
    }

    /// Graph#route_info. It stops walking at the first root that finds
    /// route_train_purchase, and then fills nothing else.
    pub(crate) fn fill_route_info(&mut self, c: usize) {
        if self.cache.sticky & (1 << c) != 0 || self.cache.hexes[c] != EMPTY {
            return;
        }
        let g = self.graph(c);
        if g.route_train_purchase && g.route_root + 1 < g.roots {
            self.cache.sticky |= 1 << c;
            return;
        }
        self.computed(c, &g);
    }

    /// Graph#can_token? stops at the first tokenable city, and then fills nothing else.
    pub(crate) fn fill_can_token(&mut self, c: usize) {
        if self.cache.can_token[c] != EMPTY {
            return;
        }
        self.cache.can_token[c] = self.cache.nghosts;
        let g = self.graph(c);
        if self.tokenable_in(c, &g).iter().any(|&x| x != 0) {
            self.cache.token_ok |= 1 << c;
        } else {
            self.cache.token_ok &= !(1 << c);
            self.computed(c, &g);
        }
    }

    pub(crate) fn fill_tokenable_cities(&mut self, c: usize) {
        if self.cache.cities[c] != EMPTY {
            return;
        }
        let g = self.graph(c);
        if self.tokenable_in(c, &g).iter().any(|&x| x != 0) {
            self.cache.cities[c] = self.cache.nghosts;
        }
        self.computed(c, &g);
    }

    // ---- clearing ----------------------------------------------------------------

    /// Graph#clear.
    pub(crate) fn clear_graph(&mut self) {
        let sticky = self.cache.sticky;
        self.cache = GraphCache::new();
        self.cache.sticky = sticky;
    }

    /// Graph#clear_graph_for_all, which forgets route_info too.
    pub(crate) fn clear_graph_for_all(&mut self) {
        self.cache = GraphCache::new();
    }

    /// Hex `h` is about to change without a clear.
    pub(crate) fn ghost(&mut self, h: usize) {
        let n = self.cache.nghosts as usize;
        assert!(
            n < MAX_GHOSTS,
            "too many tokens placed without a graph clear"
        );
        self.cache.ghosts[n] = Ghost {
            hex: h as u8,
            before: self.hexes[h],
        };
        self.cache.nghosts += 1;
    }
}
