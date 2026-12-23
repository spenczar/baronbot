//! Finished games from 18xx.games as traces, with the simulator as referee:
//!     cargo run --release -p sim --example import -- --seats --out traces/human.txt.gz games/human/*.json
//! Every move a player made must be legal here, and each player's final worth must match the
//! site's result; a game that fails either is reported and left out. The site's file does
//! not say which major and teleport private the game drew, so every setup is tried and the
//! one that replays is kept. --seats names players A, B, C, D instead of by user name.

#[path = "../tests/common/mod.rs"]
mod common;

use std::collections::HashMap;
use std::io::Write as _;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

use json::Json;
use sim::data::{CORP_NAMES, HEX_NAMES, TILES};
use sim::{Move, NMINORS, NORD, Setup, State};

/// G1894::Game::FRENCH_REGULAR_CORPORATIONS, one of which the game draws as its major.
const MAJORS: [&str; 5] = ["PLM", "Ouest", "Nord", "Est", "CFOR"];
/// The two privates worth 50, one of which the game removes.
const TELEPORTS: [&str; 2] = ["GLG", "SAC"];

fn main() {
    let mut seats = false;
    let mut out = None;
    let mut files = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--seats" => seats = true,
            "--out" => out = args.next(),
            _ => files.push(a),
        }
    }
    let Some(out) = out else {
        eprintln!("usage: import [--seats] --out FILE GAME.json...");
        std::process::exit(2);
    };

    let next = AtomicUsize::new(0);
    let mut results: Vec<Option<Result<String, String>>> = vec![None; files.len()];
    let done: Vec<(usize, Result<String, String>)> = std::thread::scope(|sc| {
        let workers: Vec<_> = (0..std::thread::available_parallelism().map_or(4, |n| n.get()))
            .map(|_| {
                sc.spawn(|| {
                    let mut mine = Vec::new();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        if i >= files.len() {
                            return mine;
                        }
                        mine.push((i, import(Path::new(&files[i]), seats)));
                    }
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|w| w.join().unwrap())
            .collect()
    });
    for (i, r) in done {
        results[i] = Some(r);
    }

    let mut text = String::new();
    let (mut games, mut failed) = (0, 0);
    for (f, r) in files.iter().zip(results) {
        match r.unwrap() {
            Ok(t) => {
                text.push_str(&t);
                games += 1;
            }
            Err(e) => {
                eprintln!("{f} failed: {e}");
                failed += 1;
            }
        }
    }
    let file = std::fs::File::create(&out).unwrap();
    if out.ends_with(".gz") {
        let mut gz = flate2::write::GzEncoder::new(file, flate2::Compression::default());
        gz.write_all(text.as_bytes()).unwrap();
        gz.finish().unwrap();
    } else {
        std::io::BufWriter::new(file)
            .write_all(text.as_bytes())
            .unwrap();
    }
    let positions = text
        .lines()
        .filter(|l| l.starts_with(|c: char| c.is_ascii_digit()))
        .count();
    let tail = if failed > 0 {
        format!(", {failed} failed")
    } else {
        String::new()
    };
    println!("{games} games, {positions} positions, {out}{tail}");
    std::process::exit(if failed == 0 { 0 } else { 1 });
}

/// One finished game as trace text, or why it does not replay.
fn import(path: &Path, seats: bool) -> Result<String, String> {
    let raw = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let d = json::parse(&raw)?;
    let players: Vec<&Json> = d.get("players").map_or(&[][..], Json::arr).iter().collect();
    let seat: HashMap<String, usize> = players
        .iter()
        .enumerate()
        .map(|(i, p)| (p.get("id").map(Json::key).unwrap_or_default(), i))
        .collect();
    let names: Vec<String> = players
        .iter()
        .enumerate()
        .map(|(i, p)| {
            if seats {
                ["A", "B", "C", "D"][i].to_string()
            } else {
                p.get("name")
                    .and_then(Json::str)
                    .unwrap_or("")
                    .replace(char::is_whitespace, "_")
            }
        })
        .collect();
    let result: Vec<(usize, i64)> = match d.get("result") {
        Some(Json::Obj(kv)) => kv
            .iter()
            .map(|(k, v)| Ok((*seat.get(k).ok_or("result for an unknown player")?, v.int())))
            .collect::<Result<_, String>>()?,
        _ => return Err("no result".into()),
    };
    let actions = moves(d.get("actions").map_or(&[][..], Json::arr))?;
    let seed = d
        .get("settings")
        .and_then(|s| s.get("seed"))
        .map(Json::key)
        .unwrap_or_default();
    let name = path.file_stem().unwrap().to_string_lossy();

    let mut fits = Vec::new();
    let mut furthest: (usize, String) = (0, String::new());
    for major in MAJORS {
        for teleport in TELEPORTS {
            let setup = format!("major={major} teleport={teleport}");
            let s = Setup::parse(&names, &setup).unwrap();
            match replay(&actions, &s, &seat, &result) {
                Ok(rows) => fits.push((setup, rows)),
                Err((at, why)) if at >= furthest.0 => furthest = (at, format!("{setup}: {why}")),
                Err(_) => {}
            }
        }
    }
    match fits.len() {
        0 => Err(furthest.1),
        1 => {
            let (setup, rows) = fits.pop().unwrap();
            let players = names.join(",");
            Ok(format!(
                "game {name}\nseed {seed}\nplayers {players}\nsetup {setup}\n{rows}\n"
            ))
        }
        _ => Err(format!(
            "the game ended before its setup shows: {} setups replay ({})",
            fits.len(),
            fits.iter()
                .map(|f| f.0.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        )),
    }
}

/// The moves a game consists of: Game::Base.filtered_actions drops what was undone, then each
/// action is followed by the actions it triggered automatically. Programmed actions, chat
/// and log lines are not moves.
fn moves(all: &[Json]) -> Result<Vec<&Json>, String> {
    fn ty(a: &Json) -> &str {
        a.get("type").and_then(Json::str).unwrap_or("")
    }
    let mut kept: Vec<Option<&Json>> = vec![None; all.len()];
    let mut undone: Vec<Vec<(&Json, usize)>> = Vec::new();
    for (i, a) in all.iter().enumerate() {
        match ty(a) {
            "undo" => {
                let to = match a.get("action_id").and_then(Json::as_int) {
                    Some(0) => 0,
                    Some(id) => {
                        all.iter()
                            .position(|x| x.get("id").and_then(Json::as_int) == Some(id))
                            .ok_or_else(|| format!("undo to a missing action {id}"))?
                            + 1
                    }
                    None => kept
                        .iter()
                        .rposition(|x| x.is_some_and(|x| ty(x) != "message"))
                        .unwrap_or(0),
                };
                let mut group = Vec::new();
                for (j, k) in kept.iter_mut().enumerate().take(i).skip(to) {
                    if let Some(x) = *k
                        && ty(x) != "message"
                    {
                        group.push((x, j));
                        *k = None;
                    }
                }
                undone.push(group);
            }
            "redo" => {
                for (x, j) in undone.pop().unwrap_or_default() {
                    kept[j] = Some(x);
                }
            }
            "message" => kept[i] = Some(a),
            _ => {
                undone.clear();
                kept[i] = Some(a);
            }
        }
    }
    let junk = |a: &Json| {
        let t = ty(a);
        t.starts_with("program") || t.contains("message") || t.contains("log")
    };
    Ok(kept
        .into_iter()
        .flatten()
        .flat_map(|a| std::iter::once(a).chain(a.get("auto_actions").map_or(&[][..], Json::arr)))
        .filter(|a| !junk(a))
        .collect())
}

/// Who holds a share certificate, as the engine's share holders.
#[derive(Clone, Copy, PartialEq)]
enum Holder {
    Corp,
    Market,
    Player(usize),
}

/// One corporation's certificates by holder. Each list keeps the engine's order: a
/// certificate joins the end of its new holder's list (SharePool#move_share), and a
/// president's swap takes the first two of the new president's.
#[derive(Clone)]
struct Certs {
    corp: Vec<u32>,
    market: Vec<u32>,
    players: Vec<Vec<u32>>,
}

impl Certs {
    fn new(n: usize) -> Certs {
        Certs {
            corp: (0..9).collect(),
            market: Vec::new(),
            players: vec![Vec::new(); n],
        }
    }
    fn give(&mut self, id: u32, to: Holder) {
        self.corp.retain(|&x| x != id);
        self.market.retain(|&x| x != id);
        for l in &mut self.players {
            l.retain(|&x| x != id);
        }
        match to {
            Holder::Corp => self.corp.push(id),
            Holder::Market => self.market.push(id),
            Holder::Player(p) => self.players[p].push(id),
        }
    }
    fn percent(&self, p: usize) -> u32 {
        self.players[p].iter().map(|&k| cert_percent(k)).sum()
    }
}

/// Share 0 is the president's certificate.
fn cert_percent(k: u32) -> u32 {
    if k == 0 { 20 } else { 10 }
}

/// What the site's actions refer to by id and the simulator does not track: which share
/// certificate is where, where each tile instance lies, and who owns each train.
struct Ids {
    certs: Vec<Certs>,
    tiles: HashMap<String, usize>,
    trains: HashMap<String, String>,
    nminors: bool,
}

fn corp_index(name: &str) -> Option<usize> {
    CORP_NAMES.iter().position(|x| *x == name)
}

/// The rows of one game under one setup, or the first move that does not fit.
fn replay(
    actions: &[&Json],
    setup: &Setup,
    seat: &HashMap<String, usize>,
    result: &[(usize, i64)],
) -> Result<String, (usize, String)> {
    let mut s = State::new(setup);
    let n = setup.players.len();
    let mut ids = Ids {
        certs: vec![Certs::new(n); CORP_NAMES.len()],
        tiles: HashMap::new(),
        trains: HashMap::new(),
        nminors: false,
    };
    // G1894::Game#setup: each player gets the last IPO share of the major and of Belge;
    // with three players one more of each goes to the market
    let firsts = [setup.major as usize, corp_index("Belge").unwrap()];
    for to in (0..n)
        .map(Holder::Player)
        .chain((n == 3).then_some(Holder::Market))
    {
        for c in firsts {
            let id = *ids.certs[c].corp.last().unwrap();
            ids.certs[c].give(id, to);
        }
    }
    let mut rows = String::new();
    let mut buf = Vec::new();
    let row = |rows: &mut String, s: &State, i: usize, mv: &str| {
        let (legal, n) = common::legal_text(s);
        rows.push_str(&format!(
            "{i} {} {} {n} {mv}\n",
            common::fingerprint(&s.text(setup)),
            common::fingerprint(&legal)
        ));
    };
    for (i, a) in actions.iter().enumerate() {
        let t = a.get("type").and_then(Json::str).unwrap_or("");
        // players can agree to end a game early; that is not a move, so the trace stops
        if t == "end_game" {
            row(&mut rows, &s, i, "end");
            return check_result(&s, result, i).map(|()| rows);
        }
        let text = move_text(a, &ids, &s).map_err(|e| (i, e))?;
        let m = Move::parse(&text).ok_or_else(|| (i, format!("cannot read {text}")))?;
        buf.clear();
        s.legal(&mut buf);
        if !buf.iter().any(|l| l.covers(m)) {
            return Err((i, format!("move {i} ({text}) is not legal")));
        }
        row(&mut rows, &s, i, &text);
        let before: Vec<Option<usize>> = (0..CORP_NAMES.len()).map(|c| s.owner(c)).collect();
        s.apply(m);
        note(a, &mut ids, seat, &before, &s);
        // a bankruptcy ends the game and sells shares the site's action does not list
        for (c, name) in CORP_NAMES.iter().enumerate().filter(|_| !s.over()) {
            let k = &ids.certs[c];
            let held = (0..n).all(|p| k.percent(p) == s.percent(p, c));
            if k.market.len() != s.corps[c].market as usize || !held {
                return Err((
                    i,
                    format!(
                        "after move {i} ({text}) {name}'s shares are not where the simulator has them"
                    ),
                ));
            }
        }
    }
    row(&mut rows, &s, actions.len(), "end");
    check_result(&s, result, actions.len()).map(|()| rows)
}

fn check_result(s: &State, result: &[(usize, i64)], at: usize) -> Result<(), (usize, String)> {
    for &(p, v) in result {
        if s.worth(p) as i64 != v {
            return Err((
                at,
                format!("player {p} ends worth {}, the site says {v}", s.worth(p)),
            ));
        }
    }
    Ok(())
}

/// The move text for one of the site's actions.
fn move_text(a: &Json, ids: &Ids, s: &State) -> Result<String, String> {
    let f = |k: &str| a.get(k).and_then(Json::str).unwrap_or("");
    let n = |k: &str| a.get(k).map_or(0, Json::int);
    let by = if f("entity_type") == "company" {
        format!("{} ", a.get("entity").map(Json::key).unwrap_or_default())
    } else {
        String::new()
    };
    let shares: Vec<&str> = a
        .get("shares")
        .map_or(&[][..], Json::arr)
        .iter()
        .filter_map(Json::str)
        .collect();
    let corp_of = |id: &str| id.split('_').next().unwrap_or("").to_string();
    let train_name = |id: &str| id.split('-').next().unwrap_or("").to_string();
    Ok(match f("type") {
        "pass" => "pass".into(),
        "bid" => format!("bid {} {}", f("company"), n("price")),
        "par" => {
            let price = f("share_price").split(',').next().unwrap_or("");
            format!("par {} {price}", f("corporation"))
        }
        "choose" => {
            let c = f("choice");
            let hex = c
                .split_once('(')
                .and_then(|(_, r)| r.split_once(')'))
                .map(|x| x.0)
                .ok_or("a choice without a hex")?;
            format!("home {hex}")
        }
        "buy_shares" if f("entity_type") == "corporation" => format!("redeem {}", shares.len()),
        "buy_shares" => {
            let id = shares.first().ok_or("a purchase of no shares")?;
            let c = corp_of(id);
            let k = share_index(id)?;
            let ci = corp_index(&c).ok_or_else(|| format!("a share of {c}"))?;
            let from = if ids.certs[ci].market.contains(&k) {
                "market"
            } else {
                "ipo"
            };
            format!("buy {c} {from}")
        }
        "sell_shares" if f("entity_type") == "corporation" => "reissue".into(),
        "sell_shares" => {
            let id = shares.first().ok_or("a sale of no shares")?;
            format!("sell {} {}", corp_of(id), n("percent") / 10)
        }
        "lay_tile" => {
            let tile = f("tile").split('-').next().unwrap_or("");
            format!("{by}lay {tile} {} {}", n("rotation"), f("hex"))
        }
        "place_token" => {
            let (tile, city) = f("city")
                .rsplit_once('-')
                .ok_or("a city without an index")?;
            format!("{by}token {} {city}", HEX_NAMES[tile_hex(tile, ids, s)?])
        }
        "special_buy" => "ferry".into(),
        "run_routes" => {
            let routes = a.get("routes").map_or(&[][..], Json::arr);
            let total: i64 = routes
                .iter()
                .map(|r| r.get("revenue").map_or(0, Json::int))
                .sum();
            format!("run {total}")
        }
        "dividend" if f("kind") == "payout" => "pay".into(),
        "dividend" => "hold".into(),
        "buy_company" => format!("private {} {}", f("company"), n("price")),
        "bankrupt" => "bankrupt".into(),
        "discard_train" => format!("discard {}", train_name(f("train"))),
        "buy_train" => {
            let id = f("train");
            if let Some(x) = a.get("exchange").and_then(Json::str) {
                format!("trade {}", train_name(x))
            } else if let Some(owner) = ids.trains.get(id) {
                format!("train {owner} {} {}", train_name(id), n("price"))
            } else {
                "train depot".into()
            }
        }
        t => return Err(format!("an action of type {t}")),
    })
}

/// "PLM_3" is share 3 of PLM; share 0 is the president's certificate.
fn share_index(id: &str) -> Result<u32, String> {
    id.rsplit_once('_')
        .and_then(|(_, k)| k.parse().ok())
        .ok_or_else(|| format!("a share id {id}"))
}

/// The hex a tile instance lies on. A laid tile is wherever it was laid last; a preprinted
/// tile is named after its hex, as "A12-0".
fn tile_hex(tile: &str, ids: &Ids, s: &State) -> Result<usize, String> {
    let name = tile.rsplit_once('-').map_or(tile, |x| x.0);
    let shows = |h: usize| TILES[s.hexes[h].tile as usize].name == name;
    if let Some(&h) = ids.tiles.get(tile)
        && shows(h)
    {
        return Ok(h);
    }
    if let Some(h) = HEX_NAMES.iter().position(|x| *x == name) {
        return Ok(h);
    }
    let mut on = (0..HEX_NAMES.len()).filter(|&h| shows(h));
    match (on.next(), on.next()) {
        (Some(h), None) => Ok(h),
        _ => Err(format!("cannot tell where tile {tile} lies")),
    }
}

/// Keeps `Ids` up to date after an action is played. `before` has each corporation's
/// president before it; the simulator has already played the move.
fn note(
    a: &Json,
    ids: &mut Ids,
    seat: &HashMap<String, usize>,
    before: &[Option<usize>],
    s: &State,
) {
    let f = |k: &str| a.get(k).and_then(Json::str).unwrap_or("");
    let who = a.get("entity").map(Json::key).unwrap_or_default();
    let player = seat.get(&who).copied();
    let listed: Vec<u32> = a
        .get("shares")
        .map_or(&[][..], Json::arr)
        .iter()
        .filter_map(|x| share_index(x.str()?).ok())
        .collect();
    let share_corp = a
        .get("shares")
        .map_or(&[][..], Json::arr)
        .first()
        .and_then(Json::str)
        .and_then(|id| corp_index(id.split('_').next()?));
    match (f("type"), player, share_corp) {
        ("par", Some(p), _) => {
            if let Some(c) = corp_index(f("corporation")) {
                ids.certs[c].give(0, Holder::Player(p));
            }
        }
        // a corporation redeems shares from the market; reissuing leaves them where they are
        // (G1894::Step::RedeemShares#process_sell_shares)
        ("buy_shares", None, Some(c)) => {
            for &k in &listed {
                ids.certs[c].give(k, Holder::Corp);
            }
        }
        (t @ ("buy_shares" | "sell_shares"), Some(p), Some(c)) => {
            let buy = t == "buy_shares";
            let k = &mut ids.certs[c];
            for &id in &listed {
                k.give(
                    id,
                    if buy {
                        Holder::Player(p)
                    } else {
                        Holder::Market
                    },
                );
            }
            // SharePool#transfer_shares: the new president takes the certificate and hands
            // their first two shares to the old one, or to the market if the old one is left
            // with too little; a sale of part of the certificate takes the rest back
            if let (Some(old), Some(new)) = (before[c], s.owner(c))
                && old != new
            {
                let to = if k.percent(old) >= 20 {
                    Holder::Player(old)
                } else {
                    Holder::Market
                };
                let two: Vec<u32> = k.players[new].iter().copied().take(2).collect();
                for id in two {
                    k.give(id, to);
                }
                k.give(0, Holder::Player(new));
                if !buy {
                    let sold: u32 = listed.iter().map(|&x| cert_percent(x)).sum();
                    let percent = a.get("percent").map_or(0, Json::int) as u32;
                    for _ in 0..sold.saturating_sub(percent) / 10 {
                        let id = k.market[0];
                        k.give(id, Holder::Player(p));
                    }
                }
            }
        }
        ("lay_tile", _, _) => {
            if let Some(h) = HEX_NAMES.iter().position(|x| *x == f("hex")) {
                ids.tiles.insert(f("tile").to_string(), h);
            }
        }
        ("buy_train", _, _) => {
            ids.trains.insert(f("train").to_string(), who);
            if let Some(x) = a.get("exchange").and_then(Json::str) {
                ids.trains.remove(x);
            }
        }
        ("discard_train", _, _) => {
            ids.trains.remove(f("train"));
        }
        _ => {}
    }
    // G1894::Game#after_buy_company: the Nord minor shareholding brings Nord's last IPO share
    let owner = s.companies[NMINORS as usize].owner as usize;
    if !ids.nminors && owner < s.n() {
        ids.nminors = true;
        let k = &mut ids.certs[NORD as usize];
        let id = *k.corp.last().unwrap();
        k.give(id, Holder::Player(owner));
    }
}

/// Just enough JSON for the site's game files.
mod json {
    #[derive(Debug)]
    pub enum Json {
        Null,
        Bool(#[allow(dead_code)] bool),
        Num(f64),
        Str(String),
        Arr(Vec<Json>),
        Obj(Vec<(String, Json)>),
    }

    impl Json {
        pub fn get(&self, k: &str) -> Option<&Json> {
            match self {
                Json::Obj(kv) => kv.iter().find(|(x, _)| x == k).map(|(_, v)| v),
                _ => None,
            }
        }
        pub fn str(&self) -> Option<&str> {
            match self {
                Json::Str(s) => Some(s),
                _ => None,
            }
        }
        pub fn as_int(&self) -> Option<i64> {
            match self {
                Json::Num(x) if x.fract() == 0.0 => Some(*x as i64),
                _ => None,
            }
        }
        pub fn int(&self) -> i64 {
            self.as_int().unwrap_or(0)
        }
        pub fn arr(&self) -> &[Json] {
            match self {
                Json::Arr(v) => v,
                _ => &[],
            }
        }
        /// An id that may be a number (players) or a string (companies), as text.
        pub fn key(&self) -> String {
            match self {
                Json::Str(s) => s.clone(),
                Json::Num(_) => self.int().to_string(),
                _ => String::new(),
            }
        }
    }

    pub fn parse(text: &str) -> Result<Json, String> {
        let mut p = Parser {
            b: text.as_bytes(),
            i: 0,
        };
        let v = p.value()?;
        p.ws();
        if p.i != p.b.len() {
            return Err(format!("JSON: trailing text at {}", p.i));
        }
        Ok(v)
    }

    struct Parser<'a> {
        b: &'a [u8],
        i: usize,
    }

    impl Parser<'_> {
        fn ws(&mut self) {
            while self.i < self.b.len() && self.b[self.i].is_ascii_whitespace() {
                self.i += 1;
            }
        }
        fn err<T>(&self, what: &str) -> Result<T, String> {
            Err(format!("JSON: {what} at {}", self.i))
        }
        fn eat(&mut self, word: &str) -> bool {
            if self.b[self.i..].starts_with(word.as_bytes()) {
                self.i += word.len();
                true
            } else {
                false
            }
        }
        fn value(&mut self) -> Result<Json, String> {
            self.ws();
            match self.b.get(self.i) {
                None => self.err("end of text"),
                Some(b'{') => {
                    self.i += 1;
                    let mut kv = Vec::new();
                    self.ws();
                    if self.eat("}") {
                        return Ok(Json::Obj(kv));
                    }
                    loop {
                        self.ws();
                        let k = self.string()?;
                        self.ws();
                        if !self.eat(":") {
                            return self.err("expected :");
                        }
                        kv.push((k, self.value()?));
                        self.ws();
                        if self.eat("}") {
                            return Ok(Json::Obj(kv));
                        }
                        if !self.eat(",") {
                            return self.err("expected , or }");
                        }
                    }
                }
                Some(b'[') => {
                    self.i += 1;
                    let mut v = Vec::new();
                    self.ws();
                    if self.eat("]") {
                        return Ok(Json::Arr(v));
                    }
                    loop {
                        v.push(self.value()?);
                        self.ws();
                        if self.eat("]") {
                            return Ok(Json::Arr(v));
                        }
                        if !self.eat(",") {
                            return self.err("expected , or ]");
                        }
                    }
                }
                Some(b'"') => Ok(Json::Str(self.string()?)),
                _ if self.eat("null") => Ok(Json::Null),
                _ if self.eat("true") => Ok(Json::Bool(true)),
                _ if self.eat("false") => Ok(Json::Bool(false)),
                _ => {
                    let start = self.i;
                    while self.i < self.b.len()
                        && matches!(
                            self.b[self.i],
                            b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9'
                        )
                    {
                        self.i += 1;
                    }
                    std::str::from_utf8(&self.b[start..self.i])
                        .ok()
                        .and_then(|s| s.parse().ok())
                        .map(Json::Num)
                        .map_or_else(|| self.err("bad value"), Ok)
                }
            }
        }
        fn hex4(&mut self) -> Result<u32, String> {
            let h = self
                .b
                .get(self.i..self.i + 4)
                .and_then(|h| u32::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok());
            self.i += 4;
            h.map_or_else(|| self.err("bad \\u escape"), Ok)
        }
        fn string(&mut self) -> Result<String, String> {
            if !self.eat("\"") {
                return self.err("expected a string");
            }
            let mut out = Vec::new();
            loop {
                let Some(&c) = self.b.get(self.i) else {
                    return self.err("unterminated string");
                };
                self.i += 1;
                match c {
                    b'"' => break,
                    b'\\' => {
                        let Some(&e) = self.b.get(self.i) else {
                            return self.err("unterminated escape");
                        };
                        self.i += 1;
                        let ch = match e {
                            b'"' => '"',
                            b'\\' => '\\',
                            b'/' => '/',
                            b'b' => '\u{8}',
                            b'f' => '\u{c}',
                            b'n' => '\n',
                            b'r' => '\r',
                            b't' => '\t',
                            b'u' => {
                                let mut u = self.hex4()?;
                                if (0xD800..0xDC00).contains(&u) && self.eat("\\u") {
                                    let lo = self.hex4()?;
                                    u = 0x10000
                                        + ((u - 0xD800) << 10)
                                        + (lo.wrapping_sub(0xDC00) & 0x3FF);
                                }
                                char::from_u32(u).unwrap_or('\u{FFFD}')
                            }
                            _ => return self.err("bad escape"),
                        };
                        let mut tmp = [0; 4];
                        out.extend_from_slice(ch.encode_utf8(&mut tmp).as_bytes());
                    }
                    _ => out.push(c),
                }
            }
            String::from_utf8(out).map_or_else(|_| self.err("bad UTF-8"), Ok)
        }
    }
}
