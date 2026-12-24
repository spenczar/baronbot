//! Finished games from 18xx.games, read from the JSON the site gives ("Copy Game Data" on
//! a game's Tools tab, or its API). Every move a player made must be legal in the
//! simulator, and each player's final worth must match the site's result. The file does
//! not say which major and teleport private the game drew, so every setup is tried and the
//! one that replays is kept.
//!
//! A game still being played is read the same way under a setup the caller knows (`live`),
//! and `Live::action` turns a move back into the site's action, for the bridge that plays
//! bots on a local copy of the site.

use std::collections::HashMap;

use json::Json;

use crate::data::{
    COMPANY_NAMES, CORP_NAMES, HEX_NAMES, MARKET, NONE, TILES, TRAIN_COUNT, TRAIN_NAMES,
    TRAIN_PRICE,
};
use crate::{BY_CORP, Ent, Kind, Move, NMINORS, NORD, Setup, State, par_spaces};

/// G1894::Game::FRENCH_REGULAR_CORPORATIONS, one of which the game draws as its major.
const MAJORS: [&str; 5] = ["PLM", "Ouest", "Nord", "Est", "CFOR"];
/// The two privates worth 50, one of which the game removes.
const TELEPORTS: [&str; 2] = ["GLG", "SAC"];

/// A finished game: its players in seat order, the site's seed, the setup as a trace
/// header gives it (`major=PLM teleport=SAC`), and the moves played.
pub struct Game {
    pub players: Vec<String>,
    pub seed: String,
    pub setup: String,
    pub moves: Vec<String>,
}

impl Game {
    pub fn setup(&self) -> Setup {
        Setup::parse(&self.players, &self.setup).expect("a setup the importer made")
    }
}

/// The players in seat order: their names, the site's ids, and each id's seat. `seats`
/// names them A, B, C, D instead of by user name.
fn players(d: &Json, seats: bool) -> (Vec<String>, Vec<String>, HashMap<String, usize>) {
    let players = d.get("players").map_or(&[][..], Json::arr);
    let ids: Vec<String> = players
        .iter()
        .map(|p| p.get("id").map(Json::key).unwrap_or_default())
        .collect();
    let seat = ids
        .iter()
        .enumerate()
        .map(|(i, id)| (id.clone(), i))
        .collect();
    let names = players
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
    (names, ids, seat)
}

/// Reads a site game. `seats` names the players A, B, C, D instead of by user name.
pub fn game(text: &str, seats: bool) -> Result<Game, String> {
    let d = json::parse(text)?;
    let (names, _, seat) = players(&d, seats);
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
    let mut fits = Vec::new();
    let mut furthest: (usize, String) = (0, String::new());
    for major in MAJORS {
        for teleport in TELEPORTS {
            let setup = format!("major={major} teleport={teleport}");
            let s = Setup::parse(&names, &setup).unwrap();
            let checked = replay(&actions, &s, &seat)
                .and_then(|r| check_result(&r.state, &result, r.read).map(|()| r.moves));
            match checked {
                Ok(moves) => fits.push((setup, moves)),
                Err((at, why)) if at >= furthest.0 => furthest = (at, format!("{setup}: {why}")),
                Err(_) => {}
            }
        }
    }
    match fits.len() {
        0 => Err(furthest.1),
        1 => {
            let (setup, moves) = fits.pop().unwrap();
            Ok(Game {
                players: names,
                seed,
                setup,
                moves,
            })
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

/// A game on the site that may still be going, replayed under the setup the site drew.
pub struct Live {
    /// the players' names in seat order
    pub players: Vec<String>,
    /// the site's id for each seat
    pub player_ids: Vec<String>,
    pub setup: Setup,
    pub moves: Vec<String>,
    pub state: State,
    /// The players agreed to end the game.
    pub ended: bool,
    ids: Ids,
}

/// Reads a site game, finished or not, under a setup the caller knows (`major=PLM
/// teleport=SAC`): the file does not show it until the game is well under way. An action
/// that does not fit is reported with the position before it.
pub fn live(text: &str, setup: &str) -> Result<Live, String> {
    let d = json::parse(text)?;
    let (names, player_ids, seat) = players(&d, false);
    let setup = Setup::parse(&names, setup).ok_or_else(|| format!("bad setup {setup}"))?;
    let actions = moves(d.get("actions").map_or(&[][..], Json::arr))?;
    match replay(&actions, &setup, &seat) {
        Ok(r) => Ok(Live {
            players: names,
            player_ids,
            setup,
            moves: r.moves,
            state: r.state,
            ended: r.read < actions.len(),
            ids: r.ids,
        }),
        Err((i, why)) => {
            let at = replay(&actions[..i], &setup, &seat)
                .map(|r| format!("{} after {} moves", r.state.label(), r.moves.len()))
                .unwrap_or_default();
            Err(format!("site action {} at {at}: {why}", actions[i]))
        }
    }
}

impl Live {
    /// The site's action for a legal move, as JSON. A run is not here: the site wants each
    /// train's route, and the simulator knows only the revenue.
    pub fn action(&self, m: Move) -> Result<String, String> {
        Position {
            state: &self.state,
            ids: &self.ids,
            player_ids: &self.player_ids,
        }
        .action(m)
    }
}

/// A position and the site's ids in it, for writing the site's actions.
struct Position<'a> {
    state: &'a State,
    ids: &'a Ids,
    player_ids: &'a [String],
}

impl Position<'_> {
    fn action(&self, m: Move) -> Result<String, String> {
        let s = self.state;
        let who = s.turn_of().0;
        let corp = || match who {
            Ent::Corp(c) => Ok(c),
            _ => Err(format!("{m} with no company acting")),
        };
        // the player who sells: in the operating round, the president raising cash for a train
        let seller = match who {
            Ent::Player(p) => Some(p),
            Ent::Corp(c) => s.owner(c),
            Ent::Company(_) => None,
        };
        let (entity_type, entity) = match (who, m.kind()) {
            _ if m.company() != NONE => ("company", quoted(COMPANY_NAMES[m.company() as usize])),
            (Ent::Corp(_), Kind::Sell) | (Ent::Player(_), _) => {
                let p = seller.ok_or("a sale with nobody to sell")?;
                ("player", self.player_id(p))
            }
            (Ent::Corp(c), _) => ("corporation", quoted(CORP_NAMES[c])),
            (Ent::Company(co), _) => ("company", quoted(COMPANY_NAMES[co])),
        };
        let (a, n) = (m.a() as usize, m.lo());
        let certs = |c: usize, list: &[u32]| {
            let v: Vec<String> = list
                .iter()
                .map(|k| format!("\"{}_{k}\"", CORP_NAMES[c]))
                .collect();
            v.join(",")
        };
        let (kind, args) = match m.kind() {
            Kind::Pass => ("pass", String::new()),
            Kind::Bid => (
                "bid",
                format!(",\"company\":\"{}\",\"price\":{n}", COMPANY_NAMES[a]),
            ),
            Kind::Par => {
                // a share price's id is "price,row,column" (Engine::SharePrice#id)
                let (r, col) = par_spaces()
                    .find(|&(r, col)| MARKET[r][col] as u32 == n)
                    .ok_or_else(|| format!("no par space at {n}"))?;
                (
                    "par",
                    format!(
                        ",\"corporation\":\"{}\",\"share_price\":\"{n},{r},{col}\"",
                        CORP_NAMES[a]
                    ),
                )
            }
            // G1894::Step::BuySellParShares#process_choose reads only the hex in brackets
            Kind::Home => ("choose", format!(",\"choice\":\"({})\"", HEX_NAMES[a])),
            Kind::BuyIpo | Kind::BuyMarket => {
                let k = &self.ids.certs[a];
                let id = if m.kind() == Kind::BuyIpo {
                    k.corp.iter().find(|&&x| x != 0 && !k.reserved.contains(&x))
                } else {
                    k.market.iter().find(|&&x| x != 0)
                };
                let id = *id.ok_or_else(|| format!("no certificate for {m}"))?;
                (
                    "buy_shares",
                    format!(",\"shares\":[{}],\"percent\":10", certs(a, &[id])),
                )
            }
            Kind::Sell => {
                // ordinary certificates first, then the president's, of which part may come
                // back (Game::Base#partial_bundles_for_presidents_share)
                let p = seller.ok_or("a sale with nobody to sell")?;
                let held = &self.ids.certs[a].players[p];
                let want = m.b() as usize;
                let mut list: Vec<u32> = held.iter().copied().filter(|&k| k != 0).collect();
                if want <= list.len() {
                    list.truncate(want);
                } else if held.contains(&0) {
                    list.push(0);
                } else {
                    return Err(format!("too few certificates for {m}"));
                }
                (
                    "sell_shares",
                    format!(
                        ",\"shares\":[{}],\"percent\":{}",
                        certs(a, &list),
                        want * 10
                    ),
                )
            }
            Kind::Redeem => {
                let c = corp()?;
                let list = self.ids.certs[c]
                    .market
                    .get(..a)
                    .ok_or_else(|| format!("too few shares in the market for {m}"))?;
                (
                    "buy_shares",
                    format!(",\"shares\":[{}],\"percent\":{}", certs(c, list), a * 10),
                )
            }
            Kind::Reissue => {
                // G1894::Game#issuable_shares: the whole treasury at 100
                let c = corp()?;
                let list = &self.ids.certs[c].reserved;
                (
                    "sell_shares",
                    format!(
                        ",\"shares\":[{}],\"percent\":{},\"share_price\":100",
                        certs(c, list),
                        list.len() * 10
                    ),
                )
            }
            Kind::Lay => (
                "lay_tile",
                format!(
                    ",\"hex\":\"{}\",\"tile\":\"{}\",\"rotation\":{}",
                    HEX_NAMES[m.c() as usize],
                    self.free_tile(a)?,
                    m.b()
                ),
            ),
            Kind::Token => {
                // the company whose token it is: a private's owner, or whoever acts
                let tokener = match m.company() {
                    NONE => corp()?,
                    co => (s.companies[co as usize].owner - BY_CORP) as usize,
                };
                (
                    "place_token",
                    format!(
                        ",\"city\":\"{}-{}\",\"tokener\":\"{}\"",
                        self.tile_on(a)?,
                        m.b(),
                        CORP_NAMES[tokener]
                    ),
                )
            }
            Kind::Run => return Err("a run needs its routes from the site's auto-router".into()),
            Kind::Pay => ("dividend", ",\"kind\":\"payout\"".into()),
            Kind::Hold => ("dividend", ",\"kind\":\"withhold\"".into()),
            Kind::TrainDepot => {
                let t = s.depot_train();
                (
                    "buy_train",
                    format!(
                        ",\"train\":\"{}\",\"price\":{},\"variant\":\"{}\"",
                        self.depot_train_id(t),
                        TRAIN_PRICE[t],
                        TRAIN_NAMES[t]
                    ),
                )
            }
            Kind::Trade => {
                let c = corp()?;
                let t = s.depot_train();
                (
                    "buy_train",
                    format!(
                        ",\"train\":\"{}\",\"price\":{},\"variant\":\"{}\",\"exchange\":\"{}\"",
                        self.depot_train_id(t),
                        s.trade_price(a, t),
                        TRAIN_NAMES[t],
                        self.train_id(c, a, false)?
                    ),
                )
            }
            Kind::TrainFrom => (
                "buy_train",
                format!(
                    ",\"train\":\"{}\",\"price\":{n}",
                    self.train_id(a, m.b() as usize, true)?
                ),
            ),
            Kind::Private => (
                "buy_company",
                format!(",\"company\":\"{}\",\"price\":{n}", COMPANY_NAMES[a]),
            ),
            Kind::Ferry => (
                "special_buy",
                format!(
                    ",\"description\":\"Ferry marker\",\"cost\":{}",
                    s.ferry_cost(corp()?)
                ),
            ),
            Kind::Discard => (
                "discard_train",
                format!(",\"train\":\"{}\"", self.train_id(corp()?, a, false)?),
            ),
            Kind::Bankrupt => ("bankrupt", String::new()),
        };
        Ok(format!(
            "{{\"type\":\"{kind}\",\"entity\":{entity},\"entity_type\":\"{entity_type}\"{args}}}"
        ))
    }

    /// A seat's id as the site writes it: a number for a user, text for a hotseat name.
    fn player_id(&self, p: usize) -> String {
        let id = &self.player_ids[p];
        if !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()) {
            id.clone()
        } else {
            quoted(id)
        }
    }

    /// A copy of tile `t` that is not on the map: "57-1" is the second 57.
    fn free_tile(&self, t: usize) -> Result<String, String> {
        let name = TILES[t].name;
        (0..TILES[t].count)
            .map(|i| format!("{name}-{i}"))
            .find(|id| {
                !self
                    .ids
                    .tiles
                    .get(id)
                    .is_some_and(|&h| TILES[self.state.hexes[h].tile as usize].name == name)
            })
            .ok_or_else(|| format!("every {name} tile is on the map"))
    }

    /// The id of the tile on a hex: a laid tile's own, or the hex's for a preprinted one.
    fn tile_on(&self, h: usize) -> Result<String, String> {
        let tile = &TILES[self.state.hexes[h].tile as usize];
        if tile.preprinted {
            return Ok(format!("{}-0", HEX_NAMES[h]));
        }
        self.ids
            .tiles
            .iter()
            .find(|&(id, &at)| at == h && id.rsplit_once('-').is_some_and(|x| x.0 == tile.name))
            .map(|(id, _)| id.clone())
            .ok_or_else(|| format!("cannot tell which {} lies on {}", tile.name, HEX_NAMES[h]))
    }

    /// The next train of kind `t` in the depot, which sells each kind in order of id.
    fn depot_train_id(&self, t: usize) -> String {
        let s = self.state;
        let i = if TRAIN_COUNT[t] == 0 {
            s.d_sold
        } else {
            TRAIN_COUNT[t] - s.depot[t]
        };
        format!("{}-{i}", TRAIN_NAMES[t])
    }

    /// The id of one of company `c`'s trains of kind `t`: the one the simulator takes (the
    /// lowest-numbered, or the first bought), if the site agrees `c` holds it.
    fn train_id(&self, c: usize, t: usize, lowest: bool) -> Result<String, String> {
        let k = &self.state.corps[c];
        let mut copies = (0..k.ntrains as usize)
            .filter(|&i| k.trains[i] as usize == t)
            .map(|i| k.tidx[i] as u32);
        let want = if lowest { copies.min() } else { copies.next() };
        let mut held: Vec<u32> = self
            .ids
            .trains
            .iter()
            .filter(|&(id, owner)| {
                owner == CORP_NAMES[c] && id.rsplit_once('-').is_some_and(|x| x.0 == TRAIN_NAMES[t])
            })
            .filter_map(|(id, _)| id.rsplit_once('-')?.1.parse().ok())
            .collect();
        held.sort_unstable();
        let i = want
            .filter(|w| held.contains(w))
            .or(held.first().copied())
            .ok_or_else(|| format!("{} holds no {} train", CORP_NAMES[c], TRAIN_NAMES[t]))?;
        Ok(format!("{}-{i}", TRAIN_NAMES[t]))
    }
}

fn quoted(s: &str) -> String {
    let mut out = String::new();
    json::write_str(&mut out, s);
    out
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
    /// The corporation's certificates it redeemed, which it holds in its treasury and nobody
    /// may buy until they are reissued (G1894::Step::RedeemShares).
    reserved: Vec<u32>,
}

impl Certs {
    fn new(n: usize) -> Certs {
        Certs {
            corp: (0..9).collect(),
            market: Vec::new(),
            players: vec![Vec::new(); n],
            reserved: Vec::new(),
        }
    }
    fn give(&mut self, id: u32, to: Holder) {
        self.reserved.retain(|&x| x != id);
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

/// A game replayed under one setup: its moves, where they lead, and the site's ids there.
struct Replay {
    moves: Vec<String>,
    state: State,
    ids: Ids,
    /// how many of the actions were read: all of them, or those before an agreed end
    read: usize,
}

impl Replay {
    fn new(setup: &Setup) -> Replay {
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
        Replay {
            moves: Vec::new(),
            state: State::new(setup),
            ids,
            read: 0,
        }
    }

    /// Plays action `i`, or says why it does not fit.
    fn step(&mut self, i: usize, a: &Json, seat: &HashMap<String, usize>) -> Result<(), String> {
        let s = &mut self.state;
        let text = move_text(a, &self.ids, s)?;
        let m = Move::parse(&text).ok_or_else(|| format!("cannot read {text}"))?;
        let mut buf = Vec::new();
        s.legal(&mut buf);
        if !buf.iter().any(|l| l.covers(m)) {
            return Err(format!("move {i} ({text}) is not legal"));
        }
        let before: Vec<Option<usize>> = (0..CORP_NAMES.len()).map(|c| s.owner(c)).collect();
        s.apply(m);
        note(a, &mut self.ids, seat, &before, s);
        // a bankruptcy ends the game and sells shares the site's action does not list
        for (c, name) in CORP_NAMES.iter().enumerate().filter(|_| !s.over()) {
            let k = &self.ids.certs[c];
            let held = (0..s.n()).all(|p| k.percent(p) == s.percent(p, c));
            let market = k.market.len() == s.corps[c].market as usize;
            let treasury = k.reserved.len() == s.corps[c].reserved as usize;
            if !(held && market && treasury) {
                return Err(format!(
                    "after move {i} ({text}) {name}'s shares are not where the simulator has them"
                ));
            }
        }
        self.moves.push(text);
        Ok(())
    }
}

/// The moves of one game under one setup, or the first one that does not fit.
fn replay(
    actions: &[&Json],
    setup: &Setup,
    seat: &HashMap<String, usize>,
) -> Result<Replay, (usize, String)> {
    let mut r = Replay::new(setup);
    for (i, a) in actions.iter().enumerate() {
        // players can agree to end a game early; that is not a move, so the trace stops
        if a.get("type").and_then(Json::str) == Some("end_game") {
            r.read = i;
            return Ok(r);
        }
        r.step(i, a, seat).map_err(|e| (i, e))?;
    }
    r.read = actions.len();
    Ok(r)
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
        // a corporation redeems shares from the market into its treasury; reissuing leaves
        // them where they are, for sale again (G1894::Step::RedeemShares#process_sell_shares)
        ("buy_shares", None, Some(c)) => {
            for &k in &listed {
                ids.certs[c].give(k, Holder::Corp);
                ids.certs[c].reserved.push(k);
            }
        }
        ("sell_shares", None, Some(c)) => {
            ids.certs[c].reserved.retain(|k| !listed.contains(k));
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

/// Just enough JSON for the site's game files and its API.
pub mod json {
    use std::fmt;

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

    /// Compact JSON, as the site would read it back.
    impl fmt::Display for Json {
        fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
            match self {
                Json::Null => write!(f, "null"),
                Json::Bool(b) => write!(f, "{b}"),
                Json::Num(x) => match self.as_int() {
                    Some(i) => write!(f, "{i}"),
                    None => write!(f, "{x}"),
                },
                Json::Str(s) => {
                    let mut out = String::new();
                    write_str(&mut out, s);
                    f.write_str(&out)
                }
                Json::Arr(v) => {
                    f.write_str("[")?;
                    for (i, x) in v.iter().enumerate() {
                        if i > 0 {
                            f.write_str(",")?;
                        }
                        write!(f, "{x}")?;
                    }
                    f.write_str("]")
                }
                Json::Obj(kv) => {
                    f.write_str("{")?;
                    for (i, (k, v)) in kv.iter().enumerate() {
                        if i > 0 {
                            f.write_str(",")?;
                        }
                        let mut key = String::new();
                        write_str(&mut key, k);
                        write!(f, "{key}:{v}")?;
                    }
                    f.write_str("}")
                }
            }
        }
    }

    /// Appends a string as a JSON string literal.
    pub fn write_str(out: &mut String, s: &str) {
        out.push('"');
        for c in s.chars() {
            match c {
                '"' => out.push_str("\\\""),
                '\\' => out.push_str("\\\\"),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\t' => out.push_str("\\t"),
                c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
                c => out.push(c),
            }
        }
        out.push('"');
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Each move of a recorded game, written as the site's action, reads back as that move
    /// from the same entity: the certificates, tiles and trains it names are where it says.
    /// Finished site games in games/human/, when present, are checked too.
    #[test]
    fn actions_read_back_as_their_moves() {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/..");
        let mut files = vec![format!("{root}/games/278947.json")];
        if let Ok(dir) = std::fs::read_dir(format!("{root}/games/human")) {
            files.extend(dir.flatten().map(|e| e.path().display().to_string()));
        }
        for file in files.iter().filter(|f| f.ends_with(".json")) {
            let text = std::fs::read_to_string(file).unwrap();
            let Ok(g) = game(&text, false) else { continue };
            let d = json::parse(&text).unwrap();
            let (_, player_ids, seat) = players(&d, false);
            let actions = moves(d.get("actions").map_or(&[][..], Json::arr)).unwrap();
            let mut r = Replay::new(&g.setup());
            for (i, a) in actions.iter().enumerate() {
                if a.get("type").and_then(Json::str) == Some("end_game") {
                    break;
                }
                let want = move_text(a, &r.ids, &r.state).unwrap();
                let m = Move::parse(&want).unwrap();
                if m.kind() != Kind::Run {
                    let at = Position {
                        state: &r.state,
                        ids: &r.ids,
                        player_ids: &player_ids,
                    };
                    let ours = at
                        .action(m)
                        .unwrap_or_else(|e| panic!("{file} move {i} ({want}): {e}"));
                    let back = json::parse(&ours).unwrap();
                    let got = move_text(&back, &r.ids, &r.state).unwrap();
                    assert_eq!(got, want, "{file} move {i}: {ours}");
                    let who = |x: &Json| x.get("entity").map(Json::key);
                    assert_eq!(who(&back), who(a), "{file} move {i}: {ours}");
                }
                r.step(i, a, &seat).unwrap();
            }
        }
    }
}
