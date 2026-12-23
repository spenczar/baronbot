//! Take turns in 1894 against the bot, in a new game or from any point in a finished one.
//!     target/release/play                                        new three-player game
//!     target/release/play games/278947.json --marks              points you can start from
//!     target/release/play games/278947.json --at SR10 --seat C
//!     target/release/play traces/human.txt.gz --game 273544 --at OR4.1/CFOR --seat all
//! A file with no --at goes on from its last move, so a saved branch picks up where it was
//! left. Options: --seat NAMES (comma separated, or `all`; default the first player), --bot SPEC
//! (default `base`, as fairtest takes it), --seed N, --players NAMES for a new game. Type
//! `help` once it starts.

use std::io::{BufRead, IsTerminal, Write as _};
use std::process::{Command, Stdio};

use bot::player::{Player, choose, decider, decision_rng};
use bot::rng::Rng;
use bot::starts::TraceGame;
use bot::table::{actor, find_mark, load, marks, resolve};
use sim::data::{COMPANY_NAMES, CORP_NAMES};
use sim::{CFOR, EST, Ent, GLG, Move, NORD, OUEST, PLM, Round, SAC, Setup, State};

const HELP: &str = "\
  Type a move as `moves` lists it. The start of one is enough when nothing else matches,
  and `run` takes the best run.
    stock      buy PLM ipo   buy PLM market   sell CFOR 2   par Nord 100   home H9   pass
    operating  lay 57 2 E10   token D3 0   run   pay   hold   train depot   train Nord 4 80
               trade 5+1   private SQG 80   redeem 1   reissue   ferry   discard 3
    auction    bid LS 100   pass
  Looking      show   map   moves   lays HEX   routes [COMPANY]
  Moving on    bot (the bot makes this move)   go LABEL (bots play to SR10, OR9.1 or end)
               undo [N]   save FILE   help   quit";

fn fail(msg: &str) -> ! {
    eprintln!("play: {msg}");
    std::process::exit(2);
}

/// The game so far, from its first move, and what it takes to go on.
struct Session {
    g: TraceGame,
    s: State,
    /// the number of moves before each of the person's commands, for undo
    undo: Vec<usize>,
    humans: Vec<bool>,
    bot: Player,
    seed: u64,
}

impl Session {
    fn names(&self) -> &[String] {
        &self.g.setup.players
    }

    fn legal(&self) -> Vec<Move> {
        let mut buf = Vec::new();
        self.s.legal(&mut buf);
        buf
    }

    fn play(&mut self, m: Move) {
        self.s.apply(m);
        self.g.moves.push(m.to_string());
    }

    /// The bot makes the current decision, whoever it belongs to. False if there is none.
    fn bot_move(&mut self, say: bool) -> bool {
        let legal = self.legal();
        if self.s.over() || legal.is_empty() {
            return false;
        }
        let mut rng = decision_rng(self.seed, self.g.moves.len(), self.bot.salt);
        let m = choose(&self.s, &legal, &self.bot, &mut rng);
        if say {
            println!("  {}: {m}", self.who());
        }
        self.play(m);
        true
    }

    fn back_to(&mut self, n: usize) {
        self.g.moves.truncate(n);
        self.s = self.g.position(n).expect("moves that were played");
    }

    /// Who decides now: a player, or a company or private with its president.
    fn who(&self) -> String {
        let name = actor(&self.s, self.names());
        match self.s.turn_of().0 {
            Ent::Player(_) => name,
            _ => format!("{name} ({})", self.names()[decider(&self.s)]),
        }
    }

    fn turn(&self) {
        if self.s.over() {
            let mut scores: Vec<(i32, &String)> = (0..self.s.n())
                .map(|p| (self.s.worth(p), &self.names()[p]))
                .collect();
            scores.sort_by_key(|a| std::cmp::Reverse(a.0));
            let list: Vec<String> = scores.iter().map(|(w, n)| format!("{n} {w}")).collect();
            println!("Game over: {}", list.join(", "));
        } else if self.legal().is_empty() {
            println!("No legal moves: the game cannot go on (docs/engine-quirks.md).");
        } else {
            println!("> {}: {}", self.who(), self.s.turn_of().1);
        }
    }

    fn show(&self, map: bool) {
        println!();
        for line in self.s.text(&self.g.setup).lines() {
            if line.starts_with("hex ") == map {
                println!("  {line}");
            }
        }
        if !map {
            self.turn();
        }
    }

    fn waiting_on_bot(&self) -> bool {
        !self.s.over() && !self.legal().is_empty() && !self.humans[decider(&self.s)]
    }

    /// The operating company's best run after each legal lay on a hex.
    fn lays(&self, hex: &str) -> Result<(), String> {
        if self.s.round != Round::Operating {
            return Err("nobody is laying track now".into());
        }
        let c = self.s.operator();
        let mut rows: Vec<(u32, String)> = self
            .legal()
            .into_iter()
            .filter(|m| {
                let t = m.to_string();
                t.contains("lay ")
                    && t.rsplit(' ')
                        .next()
                        .is_some_and(|h| h.eq_ignore_ascii_case(hex))
            })
            .map(|m| {
                let mut t = self.s;
                t.apply(m);
                (t.best_revenue(c), m.to_string())
            })
            .collect();
        if rows.is_empty() {
            return Err(format!("no legal lay on {hex}"));
        }
        rows.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        println!("  {} runs {} now", CORP_NAMES[c], self.s.best_revenue(c));
        for (r, m) in rows {
            println!("  {m:<24} then runs {r}");
        }
        Ok(())
    }

    fn routes(&self, which: Option<&str>) -> Result<(), String> {
        let mut any = false;
        for c in 0..CORP_NAMES.len() {
            let k = &self.s.corps[c];
            let named = which.is_some_and(|w| w.eq_ignore_ascii_case(CORP_NAMES[c]));
            if named || (which.is_none() && k.floated && k.ntrains > 0) {
                println!("  {:<6} {}", CORP_NAMES[c], self.s.best_revenue(c));
                any = true;
            }
        }
        if any {
            Ok(())
        } else {
            Err("no company runs".into())
        }
    }

    /// The game from its start as a trace, without fingerprints: `play FILE` goes on from
    /// it, and the retrace example turns it into a full trace.
    fn save(&self, path: &str) -> Result<(), String> {
        let setup = &self.g.setup;
        let mut text = format!(
            "game {}\nseed -\nplayers {}\nsetup major={} teleport={}\n",
            self.g.name,
            setup.players.join(","),
            CORP_NAMES[setup.major as usize],
            COMPANY_NAMES[setup.teleport as usize]
        );
        let mut s = State::new(setup);
        let mut buf = Vec::new();
        for (i, mv) in self.g.moves.iter().chain([&"end".to_string()]).enumerate() {
            buf.clear();
            s.legal(&mut buf);
            text.push_str(&format!("{i} - - {} {mv}\n", buf.len()));
            if mv != "end" {
                s.apply(Move::parse(mv).expect("a played move"));
            }
        }
        text.push('\n');
        let err = |e: std::io::Error| format!("{path}: {e}");
        if path.ends_with(".gz") {
            let out = std::fs::File::create(path).map_err(err)?;
            let mut gz = Command::new("gzip")
                .arg("-c")
                .stdin(Stdio::piped())
                .stdout(out)
                .spawn()
                .map_err(err)?;
            gz.stdin
                .take()
                .unwrap()
                .write_all(text.as_bytes())
                .map_err(err)?;
            gz.wait().map_err(err)?;
            Ok(())
        } else {
            std::fs::write(path, text).map_err(err)
        }
    }
}

fn new_game(players: &[String], seed: u64) -> TraceGame {
    let setups: Vec<(u8, u8)> = [PLM, OUEST, NORD, EST, CFOR]
        .into_iter()
        .flat_map(|m| [(m, SAC), (m, GLG)])
        .collect();
    let (major, teleport) = setups[Rng::new(seed).below(setups.len())];
    TraceGame {
        name: format!("play-{seed}"),
        setup: Setup {
            players: players.to_vec(),
            major,
            teleport,
        },
        moves: Vec::new(),
    }
}

fn main() {
    let mut file = None;
    let (mut game, mut at, mut seats, mut list) = (None, None, None, false);
    let mut spec = "base".to_string();
    let mut players: Vec<String> = ["You", "Bot1", "Bot2"].map(String::from).to_vec();
    let mut seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |d| d.as_nanos() as u64 % 100_000);
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let mut value = || {
            args.next()
                .unwrap_or_else(|| fail(&format!("{a} needs a value")))
        };
        match a.as_str() {
            "--game" => game = Some(value()),
            "--at" => at = Some(value()),
            "--seat" => seats = Some(value()),
            "--bot" => spec = value(),
            "--seed" => seed = value().parse().unwrap_or_else(|_| fail("bad seed")),
            "--players" => players = value().split(',').map(String::from).collect(),
            "--marks" => list = true,
            _ if a.starts_with("--") => fail(&format!("unknown option {a}")),
            _ => file = Some(a),
        }
    }
    let mut g = match &file {
        Some(f) => load(f, game.as_deref()).unwrap_or_else(|e| fail(&e)),
        None => new_game(&players, seed),
    };
    if list || at.is_some() {
        let points = marks(&g).unwrap_or_else(|e| fail(&e));
        if list {
            let rounds: Vec<&str> = points
                .iter()
                .map(|(m, _)| m.as_str())
                .filter(|m| !m.contains('/'))
                .collect();
            println!("{}", rounds.join(" "));
            println!(
                "(add /NAME for a player's or company's first turn in a round: SR10/A, OR8.1/CFOR)"
            );
            return;
        }
        let at = at.unwrap();
        let n = find_mark(&points, &at)
            .unwrap_or_else(|| fail(&format!("no point called {at}; try --marks")));
        g.moves.truncate(n);
    }
    let names = g.setup.players.clone();
    let humans: Vec<bool> = match seats.as_deref() {
        Some("all") => vec![true; names.len()],
        Some(list) => {
            let want: Vec<&str> = list.split(',').collect();
            for w in &want {
                if !names.iter().any(|n| n.eq_ignore_ascii_case(w)) {
                    fail(&format!("no seat {w}; seats: {}", names.join(", ")));
                }
            }
            names
                .iter()
                .map(|n| want.iter().any(|w| n.eq_ignore_ascii_case(w)))
                .collect()
        }
        None => (0..names.len()).map(|p| p == 0).collect(),
    };
    let bot = Player::parse(&spec).unwrap_or_else(|e| fail(&e));
    let s = g.position(g.moves.len()).unwrap_or_else(|e| fail(&e));
    let mut sess = Session {
        g,
        s,
        undo: Vec::new(),
        humans,
        bot,
        seed,
    };
    println!(
        "{} with {}, seed {seed}; you play {}. Type help for commands.",
        sess.g.name,
        sess.bot.describe(),
        names
            .iter()
            .zip(&sess.humans)
            .filter(|x| *x.1)
            .map(|x| x.0.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    );
    sess.show(false);

    let interactive = std::io::stdin().is_terminal();
    let mut lines = std::io::stdin().lock().lines();
    loop {
        if sess.waiting_on_bot() {
            sess.bot_move(true);
            if !sess.waiting_on_bot() {
                sess.turn();
            }
            continue;
        }
        if interactive {
            let who = if sess.s.over() {
                "over".to_string()
            } else {
                actor(&sess.s, sess.names())
            };
            print!("{} {who}> ", sess.s.label());
            std::io::stdout().flush().ok();
        }
        let Some(Ok(line)) = lines.next() else { break };
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if !interactive {
            println!("\n$ {line}");
        }
        let (word, arg) = line.split_once(' ').unwrap_or((line, ""));
        let arg = arg.trim();
        let result = match word.to_lowercase().as_str() {
            "quit" | "exit" => break,
            "help" => {
                println!("{HELP}");
                Ok(())
            }
            "show" => {
                sess.show(false);
                Ok(())
            }
            "map" => {
                sess.show(true);
                Ok(())
            }
            "moves" => {
                let mut list: Vec<String> = sess.legal().iter().map(|m| m.to_string()).collect();
                list.sort();
                for m in list {
                    println!("  {m}");
                }
                Ok(())
            }
            "lays" => sess.lays(arg),
            "routes" => sess.routes((!arg.is_empty()).then_some(arg)),
            "save" => {
                let path = if arg.is_empty() {
                    "games/branch.txt"
                } else {
                    arg
                };
                sess.save(path).map(|()| println!("  saved {path}"))
            }
            "undo" => {
                let n: usize = arg.parse().unwrap_or(1).max(1);
                let keep = sess.undo.len().saturating_sub(n);
                match sess.undo.get(keep).copied() {
                    Some(back) => {
                        sess.undo.truncate(keep);
                        sess.back_to(back);
                        sess.turn();
                        Ok(())
                    }
                    None => Err("nothing to undo".into()),
                }
            }
            "bot" => {
                sess.undo.push(sess.g.moves.len());
                if sess.bot_move(true) {
                    sess.turn();
                    Ok(())
                } else {
                    sess.undo.pop();
                    Err("there is no move to make".into())
                }
            }
            "go" => {
                let goal = if arg.is_empty() { "end" } else { arg };
                let start = sess.g.moves.len();
                sess.undo.push(start);
                while !sess.s.label().eq_ignore_ascii_case(goal) || sess.g.moves.len() == start {
                    if sess.g.moves.len() - start >= 5000 || !sess.bot_move(false) {
                        break;
                    }
                }
                println!("  {} moves", sess.g.moves.len() - start);
                sess.show(false);
                Ok(())
            }
            _ => match resolve(&sess.s, line) {
                Ok(m) => {
                    sess.undo.push(sess.g.moves.len());
                    sess.play(m);
                    if !sess.waiting_on_bot() {
                        sess.turn();
                    }
                    Ok(())
                }
                Err(e) => Err(e),
            },
        };
        if let Err(e) = result {
            println!("  {e}");
        }
    }
}
