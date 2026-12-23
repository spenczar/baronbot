//! The static data against facts the engine derives (data_check.txt, written with data.rs by
//! the retired bin/gen-data).

use sim::data::{HEX_NAMES, LAID_TILES, NEIGHBORS, NONE, TILES};
use sim::map;

fn mask_list(m: u8) -> String {
    (0..6)
        .filter(|e| m & 1 << e != 0)
        .map(|e| e.to_string())
        .collect::<Vec<_>>()
        .join(",")
}

#[test]
fn matches_engine() {
    let text = include_str!("data_check.txt");
    let mut checked = 0;
    for line in text.lines() {
        let f: Vec<&str> = line.split(' ').collect();
        match f[0] {
            "tile" => {
                let mut found = TILES
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| t.name == f[1])
                    .map(|(i, _)| i);
                let t = found.next().unwrap_or_else(|| panic!("no tile {}", f[1]));
                assert!(found.next().is_none(), "two tiles named {}", f[1]);
                let r: u8 = f[2].parse().unwrap();
                let exits = mask_list(map::exits(t, r));
                let ct: Vec<String> = map::city_town_edges(t, r)
                    .iter()
                    .map(|(_, m)| mask_list(*m).replace(',', "."))
                    .collect();
                let ours = format!("exits={} ct={}", exits, ct.join(","));
                assert_eq!(
                    ours,
                    format!("{} {}", f[3], f[4]),
                    "tile {} rotation {}",
                    f[1],
                    r
                );
            }
            "hex" => {
                let h = HEX_NAMES.iter().position(|x| *x == f[1]).unwrap();
                let n: Vec<String> = (0..6)
                    .filter(|&e| NEIGHBORS[h][e] != NONE)
                    .map(|e| e.to_string())
                    .collect();
                assert_eq!(format!("neighbors={}", n.join(",")), f[2], "hex {}", f[1]);
                assert_eq!(
                    format!("tile={}", TILES[map::preprinted(h)].name),
                    f[3],
                    "hex {}",
                    f[1]
                );
            }
            "tiles" => {
                let total: usize = TILES[..LAID_TILES].iter().map(|t| t.count as usize).sum();
                assert_eq!(total.to_string(), f[1], "tiles in the supply");
            }
            _ => panic!("unknown line {line}"),
        }
        checked += 1;
    }
    assert!(checked > 400, "only {checked} facts");
}

#[test]
fn neighbors_agree() {
    // each edge's neighbour points back across the opposite edge
    for h in 0..HEX_NAMES.len() {
        for e in 0..6 {
            let n = NEIGHBORS[h][e];
            if n != NONE {
                let back = NEIGHBORS[n as usize][(e + 3) % 6];
                assert!(
                    back == h as u8 || back == NONE,
                    "{} edge {}",
                    HEX_NAMES[h],
                    e
                );
            }
        }
    }
}
