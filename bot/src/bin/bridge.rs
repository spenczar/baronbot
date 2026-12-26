//! Plays bots in a game on a local copy of 18xx.games, through the site's API, so a person
//! can play against them in the site's own UI (README.md, "Play in the site's UI").
//!     target/release/bridge new --you NAME --password PW [--players 3] [--seed N]
//!     target/release/bridge new --players 4                  every seat a bot
//!     target/release/bridge play GAME [--bots Bot1,Bot2]
//! `new` makes the accounts it needs (yours, and Bot1, Bot2... for the rest), creates the
//! game with auto-routing on, starts it and plays it; `play` plays the bot seats of a game
//! already started, by default the players named Bot and a number. Other options: --bot SPEC
//! (default `base`, as fairtest takes it), --server URL (default http://localhost:9292),
//! --container NAME (the site's web container, default 18xx-local-rack-1), --save FILE (the
//! game's JSON once it ends), --pause SECONDS (the least time a bot move takes, so a person
//! can follow the bots' moves one by one; default 2, or 0 when every seat is a bot).
//!
//! Each bot move is chosen on the simulator's replay of the site's game, then posted as
//! that bot's action. Runs come from the engine's own auto-router, as the UI's Auto button
//! finds them, through `bridge.rb` in the site's container. Anything the simulator and the
//! site disagree on stops the bridge with the position and the action.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

use bot::player::{Player, choose, decider, decision_rng};
use bot::table::actor;
use sim::data::CORP_NAMES;
use sim::import::json::{self, Json};
use sim::import::{self, Live};
use sim::{Ent, Kind, Move};

const HELPER: &str = include_str!("bridge.rb");

fn fail(msg: &str) -> ! {
    eprintln!("bridge: {msg}");
    std::process::exit(2);
}

/// The site, spoken to in plain HTTP/1.1, one connection per request.
struct Site {
    host: String,
    port: u16,
}

impl Site {
    fn parse(url: &str) -> Result<Site, String> {
        let rest = url
            .strip_prefix("http://")
            .ok_or("the server URL must start with http://")?
            .trim_end_matches('/');
        let (host, port) = match rest.rsplit_once(':') {
            Some((h, p)) => (h, p.parse().map_err(|_| format!("bad port in {url}"))?),
            None => (rest, 80),
        };
        // the bots are for a copy of the site on this machine, never the public one
        if host.contains("18xx.games") {
            return Err("the bridge plays only on a local copy of the site".into());
        }
        Ok(Site {
            host: host.to_string(),
            port,
        })
    }

    /// The body of a successful answer, or the site's error.
    fn request(
        &self,
        method: &str,
        path: &str,
        token: Option<&str>,
        body: Option<&str>,
    ) -> Result<String, String> {
        let err = |e: std::io::Error| format!("{}:{}: {e}", self.host, self.port);
        let mut conn = TcpStream::connect((self.host.as_str(), self.port)).map_err(err)?;
        // late in a game the site replays a thousand actions for every one posted
        conn.set_read_timeout(Some(Duration::from_secs(300)))
            .map_err(err)?;
        let mut head = format!(
            "{method} {path} HTTP/1.1\r\nHost: {}:{}\r\nConnection: close\r\nAccept: application/json\r\n",
            self.host, self.port
        );
        if let Some(t) = token {
            head.push_str(&format!("Cookie: auth_token={t}\r\n"));
        }
        let body = body.unwrap_or("");
        if method == "POST" {
            head.push_str(&format!(
                "Content-Type: application/json\r\nContent-Length: {}\r\n",
                body.len()
            ));
        }
        head.push_str("\r\n");
        conn.write_all(head.as_bytes()).map_err(err)?;
        conn.write_all(body.as_bytes()).map_err(err)?;
        let mut raw = Vec::new();
        conn.read_to_end(&mut raw).map_err(err)?;
        let split = raw
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .ok_or("an answer without headers")?;
        let head = String::from_utf8_lossy(&raw[..split]).to_lowercase();
        let mut content = raw[split + 4..].to_vec();
        if head.contains("transfer-encoding: chunked") {
            content = dechunk(&content)?;
        }
        let text = String::from_utf8(content).map_err(|_| "an answer that is not UTF-8")?;
        let status: u16 = head
            .split(' ')
            .nth(1)
            .and_then(|s| s.parse().ok())
            .ok_or("an answer without a status")?;
        if status == 200 {
            return Ok(text);
        }
        let why = json::parse(&text)
            .ok()
            .and_then(|d| d.get("error").and_then(Json::str).map(String::from))
            .unwrap_or(text);
        Err(format!("{method} {path}: {status} {why}"))
    }

    fn get(&self, path: &str) -> Result<String, String> {
        self.request("GET", path, None, None)
    }

    fn post(&self, path: &str, token: &str, body: &str) -> Result<String, String> {
        self.request("POST", path, Some(token), Some(body))
    }
}

fn dechunk(mut b: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    loop {
        let eol = b
            .windows(2)
            .position(|w| w == b"\r\n")
            .ok_or("a bad chunk")?;
        let size = std::str::from_utf8(&b[..eol])
            .ok()
            .and_then(|s| usize::from_str_radix(s.split(';').next()?.trim(), 16).ok())
            .ok_or("a bad chunk size")?;
        if size == 0 {
            return Ok(out);
        }
        let start = eol + 2;
        out.extend_from_slice(b.get(start..start + size).ok_or("a short chunk")?);
        b = b.get(start + size + 2..).unwrap_or_default();
    }
}

/// `bridge.rb`, running in the site's container for as long as the bridge runs.
struct Helper {
    _child: Child,
    to: ChildStdin,
    from: BufReader<ChildStdout>,
}

impl Helper {
    fn start(container: &str) -> Result<Helper, String> {
        let args = [
            "exec", "-i", container, "bundle", "exec", "ruby", "-e", HELPER,
        ];
        // Docker Desktop puts docker in /usr/local/bin, which a shell may not have on its path
        let spawn = |docker: &str| {
            Command::new(docker)
                .args(args)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
        };
        let mut child = spawn("docker")
            .or_else(|_| spawn("/usr/local/bin/docker"))
            .map_err(|e| format!("cannot run docker: {e}"))?;
        let mut h = Helper {
            to: child.stdin.take().unwrap(),
            from: BufReader::new(child.stdout.take().unwrap()),
            _child: child,
        };
        h.answer()
            .map_err(|e| format!("the helper in {container} did not start: {e}"))?;
        Ok(h)
    }

    fn answer(&mut self) -> Result<Json, String> {
        let mut line = String::new();
        self.from
            .read_line(&mut line)
            .map_err(|e| format!("the helper: {e}"))?;
        if line.is_empty() {
            return Err("the helper stopped (is the site running?)".into());
        }
        match json::parse(&line)? {
            Json::Obj(mut kv) => match kv.iter().position(|(k, _)| k == "ok") {
                Some(i) => Ok(kv.swap_remove(i).1),
                None => Err(kv
                    .iter()
                    .find(|(k, _)| k == "error")
                    .and_then(|(_, v)| v.str())
                    .unwrap_or("an answer without ok or error")
                    .to_string()),
            },
            _ => Err(format!("the helper said {line}")),
        }
    }

    fn ask(&mut self, request: &str) -> Result<Json, String> {
        writeln!(self.to, "{request}")
            .and_then(|()| self.to.flush())
            .map_err(|e| format!("the helper: {e}"))?;
        self.answer()
    }

    /// A verified account, made if missing when `create`, and a new session for it: (user
    /// id, token).
    fn user(
        &mut self,
        name: &str,
        email: &str,
        password: Option<&str>,
        create: bool,
    ) -> Result<(String, String), String> {
        let mut req = format!("{{\"op\":\"user\",\"create\":{create},\"name\":");
        json::write_str(&mut req, name);
        req.push_str(",\"email\":");
        json::write_str(&mut req, email);
        if let Some(p) = password {
            req.push_str(",\"password\":");
            json::write_str(&mut req, p);
        }
        req.push('}');
        let a = self.ask(&req)?;
        let id = a.get("id").map(Json::key).unwrap_or_default();
        let token = a.get("token").and_then(Json::str).unwrap_or_default();
        Ok((id, token.to_string()))
    }
}

/// A made-up address for an account on the local site, under the reserved .localhost name.
fn email(name: &str, kind: &str) -> String {
    let local: String = name
        .to_lowercase()
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect();
    format!("{local}@{kind}.localhost")
}

/// A bot seat as `new` names them: Bot1, Bot2...
fn bot_name(name: &str) -> bool {
    name.strip_prefix("Bot")
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

struct Bridge {
    site: Site,
    helper: Helper,
    game: i64,
    bot: Player,
    save: Option<String>,
    /// the least time from seeing a position to posting the bot's move there
    pause: Duration,
    /// the setup the site drew, which the game's actions do not show at first
    setup: Option<String>,
}

impl Bridge {
    fn game_path(&self) -> String {
        format!("/api/game/{}", self.game)
    }

    /// Creates a game with the person's seat, if any, and bots in the rest, and starts it.
    fn create(
        &mut self,
        you: Option<(&str, &str)>,
        players: usize,
        seed: Option<u64>,
    ) -> Result<Vec<String>, String> {
        let mut users = Vec::new();
        if let Some((name, password)) = you {
            let (id, token) =
                self.helper
                    .user(name, &email(name, "player"), Some(password), true)?;
            users.push((name.to_string(), id, token));
        }
        for k in 1..=players - users.len() {
            let name = format!("Bot{k}");
            let (id, token) = self.helper.user(&name, &email(&name, "bot"), None, true)?;
            users.push((name, id, token));
        }
        let owner = users[0].2.clone();
        let seed = seed.map_or(String::new(), |s| format!(",\"seed\":{s}"));
        let body = format!(
            "{{\"title\":\"1894\",\"description\":\"against the bots\",\"min_players\":{players},\"max_players\":{players},\"auto_routing\":true{seed}}}"
        );
        let created = json::parse(&self.site.post("/api/game", &owner, &body)?)?;
        self.game = created.get("id").map_or(0, Json::int);
        for (_, _, token) in &users[1..] {
            self.site
                .post(&format!("{}/join", self.game_path()), token, "{}")?;
        }
        self.site
            .post(&format!("{}/start", self.game_path()), &owner, "{}")?;
        Ok(users
            .into_iter()
            .filter(|u| bot_name(&u.0))
            .map(|u| u.0)
            .collect())
    }

    /// A session for each bot seat, by seat.
    fn sessions(&mut self, d: &Json, bots: &[String]) -> Result<Vec<Option<String>>, String> {
        let players = d.get("players").map_or(&[][..], Json::arr);
        let mut tokens = vec![None; players.len()];
        for name in bots {
            let (id, token) = self.helper.user(name, &email(name, "bot"), None, false)?;
            let seat = players
                .iter()
                .position(|p| p.get("id").map(Json::key) == Some(id.clone()))
                .ok_or_else(|| format!("{name} does not play in game {}", self.game))?;
            tokens[seat] = Some(token);
        }
        Ok(tokens)
    }

    fn ask_setup(&mut self, d: &Json) -> Result<String, String> {
        let a = self
            .helper
            .ask(&format!("{{\"op\":\"setup\",\"game\":{d}}}"))?;
        let get = |k: &str| a.get(k).and_then(Json::str).unwrap_or_default().to_string();
        Ok(format!(
            "major={} teleport={}",
            get("major"),
            get("teleport")
        ))
    }

    /// Plays every bot seat until the game ends. `bots` names them; empty means every
    /// player named Bot and a number.
    fn play(&mut self, bots: &[String]) -> Result<(), String> {
        let mut tokens: Option<Vec<Option<String>>> = None;
        // the move the bridge last posted, to check the site recorded that move: its number
        // among the moves, the move, and how many actions the site had before it
        let mut posted: Option<(usize, String, usize)> = None;
        let mut waiting = String::new();
        loop {
            let text = self.site.get(&self.game_path())?;
            let d = json::parse(&text)?;
            let status = d.get("status").and_then(Json::str).unwrap_or("");
            if status == "new" {
                say_once(&mut waiting, format!("game {} has not started", self.game));
                std::thread::sleep(Duration::from_secs(1));
                continue;
            }
            if self.setup.is_none() {
                self.setup = Some(self.ask_setup(&d)?);
                println!(
                    "game {}: {}, bots play as {}",
                    self.game,
                    self.setup.as_deref().unwrap_or(""),
                    self.bot.describe()
                );
            }
            let setup = self.setup.clone().unwrap();
            let live = import::live(&text, &setup)
                .map_err(|e| format!("the simulator cannot follow the site: {e}"))?;
            if tokens.is_none() {
                let names: Vec<String> = if bots.is_empty() {
                    live.players
                        .iter()
                        .filter(|n| bot_name(n))
                        .cloned()
                        .collect()
                } else {
                    bots.to_vec()
                };
                if names.is_empty() {
                    return Err("no bot seats in this game; name them with --bots".into());
                }
                tokens = Some(self.sessions(&d, &names)?);
            }
            if let Some((k, want, before)) = posted.take()
                && live.moves.get(k) != Some(&want)
            {
                // An undo is an action of its own on the site, and it may take back the
                // bot's move along with a person's. The game then goes on from there.
                if undone_since(&d, before) {
                    println!("  moves were undone; choosing again");
                } else {
                    return Err(format!(
                        "the bot played {want} as move {k}, but the site's record reads as {}",
                        live.moves.get(k).map_or("nothing", String::as_str)
                    ));
                }
            }
            if live.ended || live.state.over() || status == "finished" {
                return self.finish(&text, &live);
            }
            let s = &live.state;
            let mut legal = Vec::new();
            s.legal(&mut legal);
            if legal.is_empty() {
                return Err(format!(
                    "no legal moves at {} after {} moves (docs/engine-quirks.md)",
                    s.label(),
                    live.moves.len()
                ));
            }
            let p = decider(s);
            let who = match s.turn_of().0 {
                Ent::Player(_) => live.players[p].clone(),
                _ => format!("{} ({})", actor(s, &live.players), live.players[p]),
            };
            let Some(token) = tokens.as_ref().unwrap()[p].clone() else {
                say_once(
                    &mut waiting,
                    format!("{} waiting for {who}: {}", s.label(), s.turn_of().1),
                );
                std::thread::sleep(Duration::from_secs(1));
                continue;
            };
            waiting.clear();
            let seed = d
                .get("settings")
                .and_then(|x| x.get("seed"))
                .map_or(0, Json::int) as u64;
            let thinking = Instant::now();
            let mut rng = decision_rng(seed, live.moves.len(), self.bot.salt);
            let m = choose(s, &legal, &self.bot, &mut rng);
            let (action, text_move) = if m.kind() == Kind::Run {
                self.run(&d, &live, m, &legal)?
            } else {
                let a = live.action(m).map_err(|e| {
                    format!("{} after {} moves: {m}: {e}", s.label(), live.moves.len())
                })?;
                (a, m.to_string())
            };
            std::thread::sleep(self.pause.saturating_sub(thinking.elapsed()));
            println!("{} {who}: {text_move}", s.label());
            match self.post_action(&d, &action, &token) {
                Ok(()) => posted = Some((live.moves.len(), text_move, actions(&d).len())),
                Err(e) => {
                    // someone else may have moved first, which makes the bot's move stale
                    let now = json::parse(&self.site.get(&self.game_path())?)?;
                    if actions(&now).len() == actions(&d).len() {
                        return Err(format!(
                            "the site refused the bot's move at {} after {} moves, {who}: {text_move}\n  action {action}\n  {e}",
                            s.label(),
                            live.moves.len()
                        ));
                    }
                    println!("  the game moved on before the bot's move; choosing again");
                }
            }
        }
    }

    /// Posts an action. If a player has programmed actions the site wants the automatic
    /// actions that follow listed too, and the site's engine works them out.
    fn post_action(&mut self, d: &Json, action: &str, token: &str) -> Result<(), String> {
        let path = format!("{}/action", self.game_path());
        match self.site.post(&path, token, action) {
            Err(e) if e.contains("Auto actions do not match") => {
                let a = self.helper.ask(&format!(
                    "{{\"op\":\"auto\",\"game\":{d},\"action\":{action}}}"
                ))?;
                let full = a.get("action").ok_or("the helper sent no action")?;
                println!("  with the automatic actions it sets off");
                self.site
                    .post(&path, token, &full.to_string())
                    .map(|_| ())
                    .map_err(|e| format!("with its automatic actions, {full}: {e}"))
            }
            r => r.map(|_| ()),
        }
    }

    /// The company's run from the engine's auto-router, checked against the simulator's
    /// best: the site records each train's route, which the simulator does not know.
    fn run(
        &mut self,
        d: &Json,
        live: &Live,
        m: Move,
        legal: &[Move],
    ) -> Result<(String, String), String> {
        let c = live.state.operator();
        let best = legal
            .iter()
            .find(|l| l.kind() == Kind::Run)
            .map_or(0, |l| l.hi() as i64);
        let a = self.helper.ask(&format!(
            "{{\"op\":\"routes\",\"corporation\":\"{}\",\"game\":{d}}}",
            CORP_NAMES[c]
        ))?;
        let action = a.get("action").ok_or("the helper sent no routes")?;
        // what the importer reads: the sum of the routes' revenues
        let total: i64 = action
            .get("routes")
            .map_or(&[][..], Json::arr)
            .iter()
            .map(|r| r.get("revenue").map_or(0, Json::int))
            .sum();
        if matches!(a.get("timed_out"), Some(Json::Bool(true))) {
            println!("  the auto-router ran out of time");
        }
        if total > best {
            return Err(format!(
                "{} after {} moves: the auto-router runs {} for {total}, more than the simulator's best, {best}",
                live.state.label(),
                live.moves.len(),
                CORP_NAMES[c]
            ));
        }
        if total < best {
            println!(
                "  shortfall: the auto-router runs {} for {total}, the simulator's best is {best}",
                CORP_NAMES[c]
            );
        }
        if (m.lo() as i64) < best {
            println!("  (the bot chose to run for {})", m.lo());
        }
        Ok((action.to_string(), format!("run {total}")))
    }

    /// The game is over: the site's record, read as a finished game, must replay to the
    /// same end, with every player worth what the site says.
    fn finish(&self, text: &str, live: &Live) -> Result<(), String> {
        let s = &live.state;
        let mut scores: Vec<(i32, &String)> =
            (0..s.n()).map(|p| (s.worth(p), &live.players[p])).collect();
        scores.sort_by_key(|a| std::cmp::Reverse(a.0));
        let list: Vec<String> = scores.iter().map(|(w, n)| format!("{n} {w}")).collect();
        println!(
            "game {} over after {} moves: {}",
            self.game,
            live.moves.len(),
            list.join(", ")
        );
        if let Some(path) = &self.save {
            std::fs::write(path, text).map_err(|e| format!("{path}: {e}"))?;
            println!("saved {path}");
        }
        let g = import::game(text, false)
            .map_err(|e| format!("the site's finished game does not import: {e}"))?;
        if Some(g.setup.as_str()) != self.setup.as_deref() || g.moves != live.moves {
            return Err("the site's finished game imports to a different game".into());
        }
        println!("the site's record imports to the same game and the same final worths");
        Ok(())
    }
}

/// The site's record of a game's actions, undos and all.
fn actions(d: &Json) -> &[Json] {
    d.get("actions").map_or(&[][..], Json::arr)
}

/// Whether anything was undone or redone after the first `from` actions.
fn undone_since(d: &Json, from: usize) -> bool {
    actions(d).iter().skip(from).any(|a| {
        matches!(
            a.get("type").and_then(Json::str),
            Some("undo") | Some("redo")
        )
    })
}

fn say_once(last: &mut String, msg: String) {
    if *last != msg {
        println!("{msg}");
        *last = msg;
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let command = args.next().unwrap_or_default();
    let mut game = None;
    let mut you = None;
    let mut password = None;
    let mut players = 3;
    let mut seed = None;
    let mut bots: Vec<String> = Vec::new();
    let mut spec = "base".to_string();
    let mut server = "http://localhost:9292".to_string();
    let mut container = "18xx-local-rack-1".to_string();
    let mut save = None;
    let mut pause = None;
    while let Some(a) = args.next() {
        let mut value = || {
            args.next()
                .unwrap_or_else(|| fail(&format!("{a} needs a value")))
        };
        match a.as_str() {
            "--you" => you = Some(value()),
            "--password" => password = Some(value()),
            "--players" => players = value().parse().unwrap_or_else(|_| fail("bad --players")),
            "--seed" => seed = Some(value().parse().unwrap_or_else(|_| fail("bad --seed"))),
            "--bots" => bots = value().split(',').map(String::from).collect(),
            "--bot" => spec = value(),
            "--server" => server = value(),
            "--container" => container = value(),
            "--save" => save = Some(value()),
            "--pause" => {
                pause = Some(
                    value()
                        .parse::<f64>()
                        .ok()
                        .filter(|x| x.is_finite() && *x >= 0.0)
                        .unwrap_or_else(|| fail("bad --pause")),
                )
            }
            _ if a.starts_with("--") => fail(&format!("unknown option {a}")),
            _ if command == "play" && game.is_none() => {
                game = Some(a.parse().unwrap_or_else(|_| fail("bad game id")))
            }
            _ => fail(&format!("unexpected {a}")),
        }
    }
    if !(3..=4).contains(&players) {
        fail("1894 takes 3 or 4 players");
    }
    let site = Site::parse(&server).unwrap_or_else(|e| fail(&e));
    let bot = Player::parse(&spec).unwrap_or_else(|e| fail(&e));
    let helper = Helper::start(&container).unwrap_or_else(|e| fail(&e));
    // a game of bots alone has no one to follow it
    let alone = command == "new" && you.is_none();
    let pause = pause.unwrap_or(if alone { 0.0 } else { 2.0 });
    let mut b = Bridge {
        site,
        helper,
        game: game.unwrap_or(0),
        bot,
        save,
        pause: Duration::from_secs_f64(pause),
        setup: None,
    };
    let result = match command.as_str() {
        "new" => {
            let me = match (&you, &password) {
                (Some(y), Some(p)) => Some((y.as_str(), p.as_str())),
                (Some(_), None) => fail("--you needs --password, which the account is given"),
                _ => None,
            };
            b.create(me, players, seed).and_then(|names| {
                println!(
                    "game {}: {server}/game/{}{}",
                    b.game,
                    b.game,
                    you.as_ref()
                        .map_or(String::new(), |y| format!(" (log in as {y})"))
                );
                b.play(&names)
            })
        }
        "play" if game.is_some() => b.play(&bots),
        _ => fail("usage: bridge new [--you NAME --password PW] [--players N] | bridge play GAME"),
    };
    if let Err(e) = result {
        fail(&e);
    }
}
