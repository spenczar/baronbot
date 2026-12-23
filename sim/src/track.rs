//! Laying tiles: which tiles upgrade which (Game#upgrades_to?), which rotations are legal
//! (Step::Tracker#legal_tile_rotation? and the G1894 overrides), and what laying one does
//! to the map (Hex#lay).

use crate::data::*;
use crate::map::{self, CITY, OFFBOARD, TOWN};
use crate::state::*;

const WHITE: u8 = 0;
const GREEN: u8 = 2;
const BROWN: u8 = 3;

/// A path end's class for Path#<=: an edge is itself, a node only its kind.
fn end_class(e: u8) -> u8 {
    match e {
        0..6 => e,
        CITY..TOWN => CITY,
        TOWN..OFFBOARD => TOWN,
        _ => OFFBOARD,
    }
}

/// Path#<=: every end of `p` matches some end of `q`.
fn path_le(p: (u8, u8), q: (u8, u8)) -> bool {
    let (qa, qb) = (end_class(q.0), end_class(q.1));
    [p.0, p.1]
        .iter()
        .all(|&e| end_class(e) == qa || end_class(e) == qb)
}

fn rotate_path(p: (u8, u8), ticks: u8) -> (u8, u8) {
    (map::rotate(p.0, ticks), map::rotate(p.1, ticks))
}

/// Every old path is kept by some new path, as laid (Tracker#old_paths_maintained?).
fn paths_kept(old: &[(u8, u8)], new: &[(u8, u8)]) -> bool {
    old.iter().all(|&p| new.iter().any(|&q| path_le(p, q)))
}

fn tile_paths(t: usize, r: u8) -> Vec<(u8, u8)> {
    map::paths(t, r).collect()
}

impl State {
    pub fn tile_of(&self, h: usize) -> usize {
        self.hexes[h].tile as usize
    }

    pub fn color_of(&self, h: usize) -> u8 {
        TILES[self.tile_of(h)].color
    }

    /// Game#upgrade_cost: the terrain on the tile being replaced.
    pub fn upgrade_cost(&self, h: usize) -> i32 {
        TILES[self.tile_of(h)].cost as i32
    }

    /// G1894::Game#upgrades_to?, then Game::Base#upgrades_to?. `special` is the teleport
    /// case, which skips the label and city checks.
    pub fn upgrades_to(&self, h: usize, to: usize, special: bool) -> bool {
        let from = self.tile_of(h);
        let fname = TILES[from].name;
        if GREEN_CITY_TILES.contains(&(from as u8)) && PHASE_NAMES[self.phase as usize] == "Purple"
        {
            return false;
        }
        let to8 = to as u8;
        if from as u8 == GREEN_CITY_14_TILE {
            return BROWN_CITY_14_UPGRADE_TILES.contains(&to8);
        }
        if from as u8 == GREEN_CITY_15_TILE {
            return BROWN_CITY_15_UPGRADE_TILES.contains(&to8);
        }
        if from as u8 == GREEN_CITY_619_TILE {
            return BROWN_CITY_619_UPGRADE_TILES.contains(&to8);
        }
        let _ = fname;
        let (f, t) = (&TILES[from], &TILES[to]);
        if t.color != f.color + 1 {
            return false;
        }
        // Tile#paths_are_subset_of?, in any rotation
        let old = tile_paths(from, self.hexes[h].rot);
        let new = tile_paths(to, 0);
        if !(0..6).any(|k| {
            old.iter()
                .all(|&p| new.iter().any(|&q| path_le(rotate_path(p, k), q)))
        }) {
            return false;
        }
        if special {
            return true;
        }
        if f.label != t.label {
            return false;
        }
        // upgrades_to_correct_city_town?
        if f.towns.len() != t.towns.len() {
            return false;
        }
        if f.label == 0 && f.cities.len() != t.cities.len() {
            return false;
        }
        if f.cities.len() > 1 && t.cities.len() > 1 {
            let a = map::city_town_edges(from, self.hexes[h].rot);
            let b = map::city_town_edges(to, 0);
            let subset = (0..6).any(|k| {
                a.iter().all(|&(_, m)| {
                    let m = rotate_mask(m, k);
                    b.iter().any(|&(_, n)| m & n == m)
                })
            });
            if !subset {
                return false;
            }
        }
        !(f.label != 0 && !f.cities.is_empty() && t.cities.is_empty())
    }

    /// Hex#city_map_for: the city on the new tile each old city's tokens and reservations
    /// go to.
    pub fn city_map(&self, h: usize, t: usize, r: u8) -> [usize; 2] {
        let old = self.tile_of(h);
        let orot = self.hexes[h].rot;
        let nold = TILES[old].cities.len();
        let nnew = TILES[t].cities.len();
        let city_exits = |tile: usize, rot: u8, i: usize| -> u8 {
            let mut m = 0;
            for (a, b) in map::paths(tile, rot) {
                if a == CITY + i as u8 || b == CITY + i as u8 {
                    for e in [a, b] {
                        if map::is_edge(e) {
                            m |= 1 << e;
                        }
                    }
                }
            }
            m
        };
        let mut out = [NONE as usize; 2];
        let blank = (0..nold).all(|i| city_exits(old, orot, i) == 0);
        if blank && nold == nnew {
            for (i, o) in out.iter_mut().enumerate().take(nold) {
                *o = i;
            }
            return out;
        }
        for (i, o) in out.iter_mut().enumerate().take(nold) {
            let oe = city_exits(old, orot, i);
            if oe == 0 {
                continue;
            }
            if let Some(j) = (0..nnew).find(|&j| oe & !city_exits(t, r, j) == 0) {
                *o = j;
            }
        }
        for i in 0..nold {
            if out[i] != NONE as usize {
                continue;
            }
            let used = |j: usize| (0..nold).any(|k| out[k] == j);
            let mut j = i;
            if used(j) {
                j = (0..nnew).find(|&x| !used(x)).unwrap_or(NONE as usize);
            }
            out[i] = j;
        }
        out
    }

    /// Step::Tracker#legal_tile_rotation?, with `reach` the edges Tracker#hex_neighbors
    /// allows.
    pub fn tracker_rotation_ok(&self, h: usize, t: usize, r: u8, reach: u8) -> bool {
        let old = self.tile_of(h);
        let orot = self.hexes[h].rot;
        let old_ct = map::city_town_edges(old, orot);
        let new_ct = map::city_town_edges(t, r);
        let new_exits = map::exits(t, r);
        if new_exits & !crate::graph::neighbor_mask(h) != 0 {
            return false;
        }
        if new_exits & reach == 0 {
            return false;
        }
        if !paths_kept(&tile_paths(old, orot), &tile_paths(t, r)) {
            return false;
        }
        let added = new_ct.len().saturating_sub(old_ct.len());
        let new_cities = new_ct
            .iter()
            .filter(|&&(_, n)| old_ct.iter().all(|&(_, o)| n & o == 0))
            .count();
        if added < new_cities {
            return false;
        }
        let multi = TILES[t].cities.len() > 1 && TILES[old].cities.len() > 1;
        if multi
            && !old_ct
                .iter()
                .all(|&(_, o)| new_ct.iter().filter(|&&(_, n)| o & n == o).count() == 1)
        {
            return false;
        }
        // city_sizes_maintained
        let oc = TILES[old].cities;
        if oc.iter().any(|c| c.slots != oc[0].slots) {
            let m = self.city_map(h, t, r);
            for (i, c) in oc.iter().enumerate() {
                if TILES[t].cities[m[i]].slots < c.slots {
                    return false;
                }
            }
        }
        true
    }

    /// Tracker#check_track_restrictions! under 1894's permissive track, which runs when the
    /// tile is laid: each old city or town keeps all its exits on one new city or town.
    /// G1894::Tracker skips it for the tiles that split a city. On Paris it refuses lays
    /// that the rotation rule allows (docs/engine-quirks.md).
    pub fn track_kept(&self, h: usize, t: usize, r: u8) -> bool {
        if BROWN_CITY_TILES.contains(&(t as u8)) {
            return true;
        }
        let hs = &self.hexes[h];
        let new = map::city_town_edges(t, r);
        map::city_town_edges(hs.tile as usize, hs.rot)
            .iter()
            .all(|&(_, old)| new.iter().any(|&(_, n)| n & old == old))
    }

    /// G1894::Step::Track#legal_tile_rotation?, then G1894::Tracker's, then Tracker's.
    pub fn track_rotation_ok(&self, c: usize, h: usize, t: usize, r: u8, reach: u8) -> bool {
        let cur = self.tile_of(h);
        let crot = self.hexes[h].rot;
        let new_exits = map::exits(t, r);
        if GREEN_CITY_TILES.contains(&(cur as u8)) {
            if map::exits(cur, crot) != new_exits {
                return false;
            }
            if self.tokened_by(h, 0, c) {
                return true;
            }
            if self.saved_hex == h as u8
                && self.saved[..self.nsaved as usize]
                    .iter()
                    .any(|x| x.corp == c as u8)
            {
                return true;
            }
            if new_exits & reach == 0 {
                return false;
            }
        }
        if h as u8 != PARIS_HEX || TILES[cur].color != GREEN {
            if BROWN_CITY_TILES.contains(&(t as u8)) {
                return new_exits & !crate::graph::neighbor_mask(h) == 0
                    && paths_kept(&tile_paths(cur, crot), &tile_paths(t, r))
                    && new_exits == map::exits(cur, crot);
            }
            return self.tracker_rotation_ok(h, t, r, reach);
        }
        // a green Paris tile turns so that PLM keeps its city
        let plm0 = self.find_reservation(h, 0, PLM as usize).is_some()
            || self.tokened_by(h, 0, PLM as usize);
        if plm0 { r == crot } else { r == (crot + 3) % 6 }
    }

    /// Tiles in the supply that `h` could take now (Tracker#potential_tiles), for a
    /// company's own lay.
    pub fn potential_tiles(&self, h: usize) -> impl Iterator<Item = usize> + '_ {
        let colors = PHASE_TILES[self.phase as usize];
        (0..LAID_TILES).filter(move |&t| {
            self.supply[t] > 0 && TILES[t].color <= colors && self.upgrades_to(h, t, false)
        })
    }

    /// Hex#lay and Game#update_tile_lists: the tile goes down, the old one back to the
    /// supply, and tokens and reservations move to the matching cities.
    pub fn place_tile(&mut self, h: usize, t: usize, r: u8) {
        let old = self.tile_of(h);
        self.supply[t] -= 1;
        if !TILES[old].preprinted {
            self.supply[old] += 1;
        }
        let m = self.city_map(h, t, r);
        let nold = TILES[old].cities.len();
        let prev = self.hexes[h];

        let hs = &mut self.hexes[h];
        hs.tile = t as u8;
        hs.rot = r;
        hs.tokens = [[NONE; 4]; 2];
        hs.res = [[NONE; 4]; 2];
        hs.nres = [0; 2];
        hs.nslots = [0; 2];
        for (j, city) in TILES[t].cities.iter().enumerate() {
            hs.nslots[j] = city.slots;
        }
        // reservations first, each new city taking those of the old cities that map to it
        for i in 0..nold {
            let j = m[i];
            if j == NONE as usize {
                continue;
            }
            for &rc in &prev.res[i][..prev.nres[i] as usize] {
                let n = self.hexes[h].nres[j] as usize;
                self.hexes[h].res[j][n] = rc;
                self.hexes[h].nres[j] += 1;
            }
        }
        // then tokens
        if nold == 1 {
            let j = m[0];
            for (k, &c) in prev.tokens[0][..prev.nslots[0] as usize].iter().enumerate() {
                if c != NONE {
                    let cheater = k >= TILES[old].cities[0].slots as usize;
                    self.exchange_token(h, j, c as usize, cheater);
                }
            }
        } else if nold > 1 {
            for j in 0..TILES[t].cities.len() {
                let reserved = self.hexes[h].nres[j] as usize;
                let mut index = 0;
                for i in 0..nold {
                    if m[i] != j {
                        continue;
                    }
                    for &c in &prev.tokens[i][..prev.nslots[i] as usize] {
                        if c != NONE {
                            let cheater = reserved + index >= TILES[t].cities[j].slots as usize;
                            self.exchange_token(h, j, c as usize, cheater);
                            index += 1;
                        }
                    }
                }
            }
        }
    }

    /// City#exchange_token: company `c`'s token on hex `h` goes into city `i`.
    pub fn exchange_token(&mut self, h: usize, i: usize, c: usize, cheater: bool) {
        let slot = if cheater {
            self.cheater_slot(h, i)
        } else {
            self.get_slot(h, i, c).expect("a slot for the token")
        };
        let hs = &mut self.hexes[h];
        hs.tokens[i][slot] = c as u8;
        if slot >= hs.nslots[i] as usize {
            hs.nslots[i] = slot as u8 + 1;
        }
        let k = &mut self.corps[c];
        for t in 0..k.ntokens as usize {
            if k.tok_hex[t] == h as u8 {
                k.tok_city[t] = i as u8;
            }
        }
    }

    /// City#place_token once the checks have passed: the token goes in, and the company's
    /// reservations on the city and tile go.
    pub fn place_token(&mut self, h: usize, i: usize, c: usize, tok: usize, cheater: bool) {
        self.corps[c].tok_hex[tok] = h as u8;
        self.corps[c].tok_city[tok] = i as u8;
        self.exchange_token(h, i, c, cheater);
        self.remove_tile_reservation(h, c);
        self.remove_reservation(h, i, c);
    }

    /// Token#remove!: the slot empties but stays.
    pub fn remove_token(&mut self, c: usize, tok: usize) {
        let h = self.corps[c].tok_hex[tok] as usize;
        let i = self.corps[c].tok_city[tok] as usize;
        for x in self.hexes[h].tokens[i].iter_mut() {
            if *x == c as u8 {
                *x = NONE;
            }
        }
        self.corps[c].tok_hex[tok] = NONE;
    }

    /// The company's token on hex `h`, if any.
    pub fn token_on(&self, c: usize, h: usize) -> Option<usize> {
        let k = &self.corps[c];
        (0..k.ntokens as usize).find(|&t| k.tok_hex[t] == h as u8)
    }

    pub fn is_white(&self, h: usize) -> bool {
        self.color_of(h) == WHITE
    }

    pub fn is_brown(&self, h: usize) -> bool {
        self.color_of(h) == BROWN
    }
}

fn rotate_mask(m: u8, k: u8) -> u8 {
    let mut out = 0;
    for e in 0..6 {
        if m & (1 << e) != 0 {
            out |= 1 << ((e + k) % 6);
        }
    }
    out
}
