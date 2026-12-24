//! Tile geometry derived from the generated tables: what a tile connects at each rotation.

use crate::data::{LAID_TILES, TILES, TileDef};

/// Path ends as data.rs encodes them.
pub const CITY: u8 = 10;
pub const TOWN: u8 = 20;
pub const OFFBOARD: u8 = 30;

pub fn tile(t: usize) -> &'static TileDef {
    &TILES[t]
}

/// The preprinted tile a hex starts with.
pub fn preprinted(hex: usize) -> usize {
    LAID_TILES + hex
}

pub fn is_edge(end: u8) -> bool {
    end < 6
}

pub fn rotate(end: u8, rotation: u8) -> u8 {
    if is_edge(end) {
        (end + rotation) % 6
    } else {
        end
    }
}

/// Paths of a tile at a rotation, in the tile's own order.
pub fn paths(t: usize, rotation: u8) -> impl Iterator<Item = (u8, u8)> {
    TILES[t]
        .paths
        .iter()
        .map(move |&(a, b)| (rotate(a, rotation), rotate(b, rotation)))
}

/// The most paths any tile has.
pub const MAX_PATHS: usize = 6;

/// A tile's paths at one rotation, worked out once. A graph walk asks the same questions of
/// the same few hexes over and over, and answering them from the tile each time was much of
/// its cost.
pub struct Laid {
    /// the path ends, rotated, in the tile's order
    pub ends: [(u8, u8); MAX_PATHS],
    pub npaths: usize,
    /// by edge, the paths with an end there, a bit each
    pub at_edge: [u8; 6],
    /// edges that more than one path leaves by (Tile#converging_exit?), a bit each
    pub converging: u8,
}

/// `Laid` for every tile at every rotation, at `tile * 6 + rotation`.
pub fn laid_table() -> &'static [Laid] {
    static TABLE: std::sync::OnceLock<Vec<Laid>> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        let mut v = Vec::with_capacity(TILES.len() * 6);
        for (t, tile) in TILES.iter().enumerate() {
            for r in 0..6 {
                let mut x = Laid {
                    ends: [(0, 0); MAX_PATHS],
                    npaths: tile.paths.len(),
                    at_edge: [0; 6],
                    converging: 0,
                };
                assert!(x.npaths <= MAX_PATHS, "tile {} has too many paths", t);
                let mut leaving = [0; 6];
                for (p, (a, b)) in paths(t, r).enumerate() {
                    x.ends[p] = (a, b);
                    for e in [a, b] {
                        if is_edge(e) {
                            x.at_edge[e as usize] |= 1 << p;
                            leaving[e as usize] += 1;
                        }
                    }
                }
                for (e, &n) in leaving.iter().enumerate() {
                    if n > 1 {
                        x.converging |= 1 << e;
                    }
                }
                v.push(x);
            }
        }
        v
    })
}

/// Edges with track, as a bit mask.
pub fn exits(t: usize, rotation: u8) -> u8 {
    let mut m = 0;
    for (a, b) in paths(t, rotation) {
        for e in [a, b] {
            if is_edge(e) {
                m |= 1 << e;
            }
        }
    }
    m
}

/// Tile#city_town_edges: for each city or town with track, the edges its paths reach, in
/// the order the tile's paths first meet them. (node end, edge mask)
pub fn city_town_edges(t: usize, rotation: u8) -> Vec<(u8, u8)> {
    let mut out: Vec<(u8, u8)> = Vec::new();
    for (a, b) in paths(t, rotation) {
        // Path#city or #town: the stop at either end; a path joins at most one
        let Some(ct) = [a, b].into_iter().find(|&e| (CITY..OFFBOARD).contains(&e)) else {
            continue;
        };
        let edges = [a, b]
            .into_iter()
            .filter(|&e| is_edge(e))
            .fold(0u8, |m, e| m | 1 << e);
        match out.iter_mut().find(|(n, _)| *n == ct) {
            Some(x) => x.1 |= edges,
            None => out.push((ct, edges)),
        }
    }
    out
}

/// What a tile's track joins at one rotation, for planning track that is not yet laid.
#[derive(Clone, Copy, Default)]
pub struct Joins {
    /// pairs of edges joined by a path, or by two paths through one city or town, a bit at
    /// `a * 6 + b` for each way round
    pub sides: u64,
    /// edges with a path to a city, town or offboard, a bit each
    pub stops: u8,
}

/// `Joins` for every tile at every rotation, at `tile * 6 + rotation`.
pub fn joins_table() -> &'static [Joins] {
    static TABLE: std::sync::OnceLock<Vec<Joins>> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        let mut v = Vec::with_capacity(TILES.len() * 6);
        for t in 0..TILES.len() {
            for r in 0..6 {
                let mut j = Joins::default();
                // by node, the edges with a path to it; offboards end routes
                let mut at: Vec<(u8, u8)> = Vec::new();
                for (a, b) in paths(t, r) {
                    let pair = |x: u8, y: u8| 1u64 << (x * 6 + y) | 1u64 << (y * 6 + x);
                    match (is_edge(a), is_edge(b)) {
                        (true, true) => j.sides |= pair(a, b),
                        (true, false) | (false, true) => {
                            let (e, n) = if is_edge(a) { (a, b) } else { (b, a) };
                            j.stops |= 1 << e;
                            if n < OFFBOARD {
                                match at.iter_mut().find(|x| x.0 == n) {
                                    Some(x) => x.1 |= 1 << e,
                                    None => at.push((n, 1 << e)),
                                }
                            }
                        }
                        _ => {}
                    }
                }
                for &(_, m) in &at {
                    for x in 0..6u8 {
                        for y in 0..6u8 {
                            if x != y && m & (1 << x) != 0 && m & (1 << y) != 0 {
                                j.sides |= 1u64 << (x * 6 + y);
                            }
                        }
                    }
                }
                v.push(j);
            }
        }
        v
    })
}
