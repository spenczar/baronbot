//! Training data from people's choices (docs/03-learned-evaluation.md): at each decision a
//! person made in a stock or operating round, the turns the bot's search weighs there and
//! the turn the person played, each as the position it ends in, with features as the bot's
//! model sees them.
//!     target/release/choices --bot data/base.txt --out data/choices traces/human.txt.gz
//! `--top K` (default 12): the search's best lines kept; `--others R` (default 4): more
//! drawn from the rest, so the model also sees what is plainly worse; `--rate P` (default
//! 1): the share of decisions kept; `--test FILE` (default games/human-test.txt): games
//! marked as held out.
//!
//! An outcome says what a position came to under the players who played it on, so games
//! played on by bots teach what positions are worth to bots. A choice says what a good
//! player preferred, whoever played on. With 241 games there are few outcomes and many
//! choices.
//!
//! OUT.f32: one record per candidate, laid out as `positions` writes them (meta, game
//! features, four players' features from the end position's decider, final worth), with
//! three more meta columns: the decision's number, 1 for the turn the person played, and
//! the deciding person's slot among the four players. A candidate the same as the person's
//! turn, feature for feature, is that turn. OUT.root.f32: one row per decision, the game
//! features of the position decided in, which a model's gate reads (`Net::root_weights`).

use std::collections::HashSet;
use std::io::Write as _;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

use bot::eval::{horizon, settled};
use bot::features::{features, game_names, player_names};
use bot::player::{Brain, Player, decider, playable};
use bot::rng::{Rng, mix};
use bot::search::{Bot, MAX_DEPTH, search, turn_key};
use bot::starts::{TraceGame, read_trace};
use sim::{MAX_PLAYERS, Move, Round, State};

const META: [&str; 11] = [
    "game",
    "human",
    "held_out",
    "phase",
    "round",
    "round_start",
    "players",
    "decider",
    "choice",
    "chosen",
    "me",
];
const CHOICE: usize = 8;

struct Opts {
    bot: Bot,
    top: usize,
    others: usize,
    rate: f64,
}

fn fail(msg: &str) -> ! {
    eprintln!("{msg}");
    std::process::exit(2);
}

/// The position a line of moves from `s` ends in, as the bot judges it: with the tokens a
/// split took off put back (`eval::evaluate`).
fn end_of(s: &State, moves: &[Move]) -> State {
    let mut t = *s;
    for &m in moves {
        t.apply(m);
    }
    if t.nsaved > 0 {
        settled(&t).unwrap_or(t)
    } else {
        t
    }
}

/// One game's candidate records, numbered by decision from 0, and its root rows.
fn records(g: &TraceGame, index: usize, held_out: bool, o: &Opts) -> (Vec<f32>, Vec<f32>) {
    let moves: Vec<Move> = g
        .moves
        .iter()
        .take_while(|m| m.as_str() != "end")
        .map(|m| Move::parse(m).unwrap_or_else(|| fail(&format!("{}: bad move {m}", g.name))))
        .collect();
    let mut worth_end = State::new(&g.setup);
    for &m in &moves {
        worth_end.apply(m);
    }
    let n = worth_end.n();
    let worth: Vec<f32> = (0..n).map(|p| worth_end.worth(p) as f32).collect();
    let plen = player_names().len();
    let (mut recs, mut roots) = (Vec::new(), Vec::new());
    let mut decisions = 0;
    let mut s = State::new(&g.setup);
    let (mut all, mut legal) = (Vec::new(), Vec::new());
    for i in 0..moves.len() {
        let draw =
            (mix(mix(index as u64, i as u64), 0x5bd1_e995) >> 11) as f64 / (1u64 << 53) as f64;
        let keep = !s.over() && s.round != Round::Auction && draw < o.rate && {
            all.clear();
            s.legal(&mut all);
            legal.clear();
            playable(&s, &all, false, &mut legal);
            !(legal.len() <= 1 && legal.iter().all(|m| !m.ranged()))
        };
        if keep {
            let me = decider(&s);
            let key = turn_key(&s);
            let h = horizon(&s, &o.bot.weights);
            let mut rng = Rng::new(mix(mix(index as u64, i as u64), 0xc2b2_ae35));
            let lines = search(&s, &o.bot, &mut rng);
            // the person's turn, cut where the search cuts its lines
            let mut theirs = Vec::new();
            let mut t = s;
            for &m in &moves[i..] {
                t.apply(m);
                theirs.push(m);
                if t.over() || turn_key(&t) != key || theirs.len() == MAX_DEPTH {
                    break;
                }
            }
            let mut picked: Vec<usize> = (0..lines.len().min(o.top)).collect();
            let mut rest: Vec<usize> = (picked.len()..lines.len()).collect();
            for _ in 0..o.others.min(rest.len()) {
                let k = (rng.next_u64() % rest.len() as u64) as usize;
                picked.push(rest.swap_remove(k));
            }
            let mut ends: Vec<State> = picked
                .iter()
                .map(|&k| end_of(&s, &lines[k].moves[..lines[k].len]))
                .collect();
            ends.push(end_of(&s, &theirs));
            // a finished game is judged by its actual worth, not the model: nothing to learn
            if ends.iter().all(|e| !e.over()) {
                let mut feats: Vec<(usize, Vec<f32>)> = Vec::new();
                let mut chosen = None;
                for (k, e) in ends.iter().enumerate() {
                    let d = decider(e);
                    let (game, players) = features(e, d, h);
                    let mut v = game;
                    for p in 0..MAX_PLAYERS {
                        match players.get(p) {
                            Some(x) => v.extend(x),
                            None => v.extend(std::iter::repeat_n(0.0, plen)),
                        }
                    }
                    let same = feats.iter().position(|(_, f)| *f == v);
                    if k == ends.len() - 1 {
                        chosen = Some(same.unwrap_or(feats.len()));
                    }
                    if same.is_none() {
                        feats.push((d, v));
                    }
                }
                let chosen = chosen.unwrap();
                if feats.len() >= 2 {
                    let (game, _) = features(&s, me, h);
                    roots.extend(game);
                    for (k, (d, v)) in feats.iter().enumerate() {
                        recs.extend([
                            index as f32,
                            1.0,
                            held_out as u8 as f32,
                            s.phase as f32,
                            if s.round == Round::Stock { 1.0 } else { 2.0 },
                            0.0,
                            n as f32,
                            *d as f32,
                            decisions as f32,
                            (k == chosen) as u8 as f32,
                            ((me + n - d) % n) as f32,
                        ]);
                        recs.extend(v);
                        for p in 0..MAX_PLAYERS {
                            recs.push(if p < n { worth[(d + p) % n] } else { 0.0 });
                        }
                    }
                    decisions += 1;
                }
            }
        }
        s.apply(moves[i]);
    }
    (recs, roots)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (mut out, mut spec) = (None, "base".to_string());
    let mut test_file = "games/human-test.txt".to_string();
    let (mut top, mut others, mut rate) = (12, 4, 1.0);
    let mut traces = Vec::new();
    let mut it = args.iter();
    let value = |name: &str, it: &mut std::slice::Iter<String>| -> String {
        it.next()
            .cloned()
            .unwrap_or_else(|| fail(&format!("{name} needs a value")))
    };
    while let Some(a) = it.next() {
        match a.as_str() {
            "--out" => out = Some(value(a, &mut it)),
            "--bot" => spec = value(a, &mut it),
            "--test" => test_file = value(a, &mut it),
            "--top" => {
                top = value(a, &mut it)
                    .parse()
                    .unwrap_or_else(|_| fail("bad --top"))
            }
            "--others" => {
                others = value(a, &mut it)
                    .parse()
                    .unwrap_or_else(|_| fail("bad --others"))
            }
            "--rate" => {
                rate = value(a, &mut it)
                    .parse()
                    .unwrap_or_else(|_| fail("bad --rate"))
            }
            path => traces.push(path.to_string()),
        }
    }
    let Some(out) = out else {
        fail("usage: choices --out PREFIX [--bot SPEC] [--top K] [--others R] [--rate P] TRACE...")
    };
    let player = Player::parse(&spec).unwrap_or_else(|e| fail(&e));
    let Brain::Bot(bot) = player.brain else {
        fail("--bot must be a bot that searches")
    };
    let o = Opts {
        bot,
        top,
        others,
        rate,
    };
    let held: HashSet<String> = std::fs::read_to_string(&test_file)
        .unwrap_or_else(|e| fail(&format!("{test_file}: {e}")))
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect();
    let games: Vec<(String, TraceGame)> = traces
        .iter()
        .flat_map(|p| {
            read_trace(Path::new(p))
                .unwrap_or_else(|e| fail(&e))
                .into_iter()
                .map(move |g| (p.clone(), g))
        })
        .collect();
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let mut done: Vec<(usize, Vec<f32>, Vec<f32>)> = std::thread::scope(|sc| {
        let hands: Vec<_> = (0..threads)
            .map(|_| {
                sc.spawn(|| {
                    let mut mine = Vec::new();
                    loop {
                        let k = next.fetch_add(1, Ordering::Relaxed);
                        let Some((_, g)) = games.get(k) else { break };
                        let (r, roots) = records(g, k, held.contains(&g.name), &o);
                        mine.push((k, r, roots));
                    }
                    mine
                })
            })
            .collect();
        hands.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    done.sort_by_key(|x| x.0);
    let ngame = game_names().len();
    let width = META.len() + ngame + MAX_PLAYERS * player_names().len() + MAX_PLAYERS;
    let (mut bytes, mut root_bytes) = (Vec::new(), Vec::new());
    let (mut count, mut decisions) = (0, 0);
    for (_, recs, roots) in &done {
        assert_eq!(recs.len() % width, 0);
        assert_eq!(roots.len() % ngame, 0);
        for r in recs.chunks(width) {
            for (j, x) in r.iter().enumerate() {
                let x = if j == CHOICE {
                    x + decisions as f32
                } else {
                    *x
                };
                bytes.extend(x.to_le_bytes());
            }
        }
        count += recs.len() / width;
        decisions += roots.len() / ngame;
        for x in roots {
            root_bytes.extend(x.to_le_bytes());
        }
    }
    // decision numbers are kept as f32, exact only to 2^24
    assert!(decisions < 1 << 24);
    std::fs::write(format!("{out}.f32"), &bytes)
        .unwrap_or_else(|e| fail(&format!("{out}.f32: {e}")));
    std::fs::write(format!("{out}.root.f32"), &root_bytes)
        .unwrap_or_else(|e| fail(&format!("{out}.root.f32: {e}")));
    let mut head = String::new();
    head += &format!("records {count}\ndecisions {decisions}\nwidth {width}\n");
    head += &format!("players {MAX_PLAYERS}\nbot {spec}\n");
    head += &format!("meta {}\n", META.join(" "));
    head += &format!("game {}\n", game_names().join(" "));
    head += &format!("player {}\n", player_names().join(" "));
    head += "target final_worth\n";
    for (k, (path, g)) in games.iter().enumerate() {
        head += &format!(
            "g {k} {} 1 {} {path}\n",
            g.name,
            held.contains(&g.name) as u8
        );
    }
    let mut f = std::fs::File::create(format!("{out}.txt"))
        .unwrap_or_else(|e| fail(&format!("{out}.txt: {e}")));
    f.write_all(head.as_bytes()).unwrap();
    eprintln!(
        "{decisions} decisions, {count} candidates, from {} games",
        games.len()
    );
}
