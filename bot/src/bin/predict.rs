//! How well the bot foretells people's turns, and how surely (docs/04-look-ahead.md,
//! "Forks"): at each turn a person began in a stock or operating round, the distinct choices
//! the bot's search finds there (`search::choices`), each scored for the person, and the one
//! they made. Prints how often they made the search's best choice, and the mean log chance
//! of their choice when choices go as exp(score / temp) (`search::odds`), for a range of
//! temperatures and by round, with the temperature that makes people's choices likeliest.
//!     target/release/predict --bot base [--rate P] traces/human.txt.gz
//! `--rate P` (default 1): the share of turns used, chosen by a hash of the game and position.
//! A person's turn the search did not find is a choice of its own, scored where it ends.

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

use bot::eval::{evaluate, root};
use bot::player::{Brain, Player, decider, playable};
use bot::rng::{Rng, mix};
use bot::search::{Bot, MAX_DEPTH, choices, gist, odds, search, turn_key};
use bot::starts::{TraceGame, read_trace};
use sim::{Move, Round, State};

/// One person's turn: the scores of the choices, best first, and which one they made.
struct Turn {
    operating: bool,
    values: Vec<f64>,
    chosen: usize,
    /// the person's turn was among the search's lines
    found: bool,
}

fn fail(msg: &str) -> ! {
    eprintln!("{msg}");
    std::process::exit(2);
}

fn turns(g: &TraceGame, index: usize, bot: &Bot, rate: f64) -> Vec<Turn> {
    let moves: Vec<Move> = g
        .moves
        .iter()
        .take_while(|m| m.as_str() != "end")
        .map(|m| Move::parse(m).unwrap_or_else(|| fail(&format!("{}: bad move {m}", g.name))))
        .collect();
    let mut out = Vec::new();
    let mut s = State::new(&g.setup);
    let (mut all, mut legal) = (Vec::new(), Vec::new());
    let mut last = None;
    for i in 0..moves.len() {
        let key = turn_key(&s);
        let start = last != Some(key);
        last = Some(key);
        let draw =
            (mix(mix(index as u64, i as u64), 0x27d4_eb2f) >> 11) as f64 / (1u64 << 53) as f64;
        let keep = start && !s.over() && s.round != Round::Auction && draw < rate && {
            all.clear();
            s.legal(&mut all);
            legal.clear();
            playable(&s, &all, false, &mut legal);
            !(legal.len() <= 1 && legal.iter().all(|m| !m.ranged()))
        };
        if keep {
            let me = decider(&s);
            let mut rng = Rng::new(mix(mix(index as u64, i as u64), 0x1656_67b1));
            let lines = search(&s, bot, &mut rng);
            let picks = choices(&lines);
            let mut values: Vec<f64> = picks.iter().map(|&k| lines[k].score.total()).collect();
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
            let mine = gist(&theirs);
            let found = picks.iter().position(|&k| gist(lines[k].moves()) == mine);
            let chosen = found.unwrap_or_else(|| {
                values.push(evaluate(&t, me, &bot.weights, &root(&s, &bot.weights)).total());
                values.len() - 1
            });
            if values.len() >= 2 {
                out.push(Turn {
                    operating: s.round == Round::Operating,
                    values,
                    chosen,
                    found: found.is_some(),
                });
            }
        }
        s.apply(moves[i]);
    }
    out
}

/// The mean log chance of the choices made, at temperature `temp`.
fn fit(turns: &[&Turn], temp: f64) -> f64 {
    let sum: f64 = turns
        .iter()
        .map(|t| odds(&t.values, temp)[t.chosen].max(1e-300).ln())
        .sum();
    sum / turns.len().max(1) as f64
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut spec = "base".to_string();
    let mut rate = 1.0;
    let mut paths = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut value = || {
            it.next()
                .cloned()
                .unwrap_or_else(|| fail(&format!("{a} needs a value")))
        };
        match a.as_str() {
            "--bot" => spec = value(),
            "--rate" => rate = value().parse().unwrap_or_else(|_| fail("bad --rate")),
            p => paths.push(p.to_string()),
        }
    }
    if paths.is_empty() {
        fail("usage: predict [--bot SPEC] [--rate P] TRACE...");
    }
    let player = Player::parse(&spec).unwrap_or_else(|e| fail(&e));
    let described = player.describe();
    let Brain::Bot(mut bot) = player.brain else {
        fail("predict needs a bot")
    };
    // the scores themselves, not a draw around them
    bot.noise = 0.0;
    let games: Vec<TraceGame> = paths
        .iter()
        .flat_map(|p| read_trace(Path::new(p)).unwrap_or_else(|e| fail(&e)))
        .collect();
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let found: Vec<Turn> = std::thread::scope(|sc| {
        let hands: Vec<_> = (0..threads)
            .map(|_| {
                sc.spawn(|| {
                    let mut mine = Vec::new();
                    loop {
                        let k = next.fetch_add(1, Ordering::Relaxed);
                        let Some(g) = games.get(k) else { break };
                        mine.push((k, turns(g, k, &bot, rate)));
                    }
                    mine
                })
            })
            .collect();
        let mut all: Vec<(usize, Vec<Turn>)> =
            hands.into_iter().flat_map(|h| h.join().unwrap()).collect();
        all.sort_by_key(|x| x.0);
        all.into_iter().flat_map(|x| x.1).collect()
    });
    println!(
        "{} games, {} turns, bot {}",
        games.len(),
        found.len(),
        described
    );
    for (name, operating) in [("stock", false), ("operating", true)] {
        let all: Vec<&Turn> = found.iter().filter(|t| t.operating == operating).collect();
        if all.is_empty() {
            continue;
        }
        let n = all.len() as f64;
        let choices: f64 = all.iter().map(|t| t.values.len() as f64).sum::<f64>() / n;
        let missed = all.iter().filter(|t| !t.found).count() as f64 / n;
        println!(
            "\n{name} rounds: {} turns, {choices:.1} choices each; the person's turn not \
             among the search's {:.1}%",
            all.len(),
            100.0 * missed
        );
        let seen: Vec<&Turn> = all.iter().copied().filter(|t| t.found).collect();
        report("every turn", &all);
        report("turns the search found, which forks use", &seen);
    }
}

/// How well the chances fit people's choices in `turns`, at a range of temperatures and at
/// the likeliest.
fn report(what: &str, turns: &[&Turn]) {
    let n = turns.len() as f64;
    let best = turns.iter().filter(|t| t.chosen == 0).count() as f64 / n;
    let uniform: f64 = turns
        .iter()
        .map(|t| -(t.values.len() as f64).ln())
        .sum::<f64>()
        / n;
    println!(
        "  {what}: {} turns, the best made {:.1}%; mean log chance with every choice alike \
         {uniform:.3}",
        turns.len(),
        100.0 * best
    );
    let grid = [
        1.0, 2.0, 3.0, 5.0, 7.0, 10.0, 15.0, 20.0, 30.0, 50.0, 70.0, 100.0, 150.0, 200.0,
    ];
    let row: Vec<String> = grid
        .iter()
        .map(|&t| format!("{t}: {:.3}", fit(turns, t)))
        .collect();
    println!("    {}", row.join("  "));
    // golden section on the log of the temperature
    let (mut a, mut b) = (0.1f64.ln(), 1000f64.ln());
    let g = (5f64.sqrt() - 1.0) / 2.0;
    for _ in 0..60 {
        let (x, y) = (b - g * (b - a), a + g * (b - a));
        if fit(turns, x.exp()) > fit(turns, y.exp()) {
            b = y;
        } else {
            a = x;
        }
    }
    let t = ((a + b) / 2.0).exp();
    let made: f64 = turns
        .iter()
        .map(|x| odds(&x.values, t)[x.chosen])
        .sum::<f64>()
        / n;
    let top: f64 = turns.iter().map(|x| odds(&x.values, t)[0]).sum::<f64>() / n;
    println!(
        "    likeliest temp {t:.2}: mean log chance {:.4}; the choice made had {:.1}% on \
         average, the best {:.1}%",
        fit(turns, t),
        100.0 * made,
        100.0 * top
    );
}
