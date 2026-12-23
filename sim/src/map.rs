//! Tile geometry derived from the generated tables: what a tile connects at each rotation.

use crate::data::{LAID_TILES, TILES, TileDef};

/// Path ends as bin/gen-data writes them.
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
