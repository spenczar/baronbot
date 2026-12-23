//! Compares plans from one point in a game. Each plan is played, then bots finish the game
//! many times, and each plan's average results are printed side by side.
//!     target/release/whatif games/278947.json --at SR10/C --games 40 \
//!       --plan "as played: sell Est 2; sell LB 1; sell AG 2; sell Nord 1; sell CFOR 4; sell LF 3; buy Belge" \
//!       --plan "gray zone: sell Ouest 3; sell LF 3; sell Est 1; sell Nord 1; buy Belge"
//! A plan is `name: move; move; ...`, typed as in `play`. It belongs to whoever decides at
//! the point; when someone else must act before it is done, a bot acts for them and the
//! plan carries on. An empty plan (`bot:`) leaves everything to the bots, and is what runs
//! when no plan is given. Options: --game NAME (in a trace), --games N (default 20), --bot
//! SPEC (default base), --noise X (default 0.05, so the games differ), --seed N.
//! Every plan meets the same deals, so the gaps between plans are less noisy than each
//! plan's own error bars.

use std::sync::atomic::{AtomicUsize, Ordering};

use bot::fair::{self, Game};
use bot::player::{Brain, Player, choose, decider, decision_rng};
use bot::rng::mix;
use bot::table::{find_mark, load, marks, resolve};
use sim::{Move, State};

fn fail(msg: &str) -> ! {
    eprintln!("whatif: {msg}");
    std::process::exit(2);
}

struct Plan {
    name: String,
    moves: Vec<String>,
}

/// Plays a plan from `start`, then lets the bots finish. Err if a move of the plan is not
/// legal when its turn comes.
fn run(start: &State, plan: &Plan, actor: usize, bot: &Player, deal: u64) -> Result<Game, String> {
    let mut s = *start;
    let mut todo = plan.moves.iter();
    let mut next = todo.next();
    let mut k = 0;
    let mut buf: Vec<Move> = Vec::new();
    while let Some(typed) = next {
        if s.over() {
            break;
        }
        buf.clear();
        s.legal(&mut buf);
        if buf.is_empty() {
            break;
        }
        let m = if decider(&s) == actor {
            next = todo.next();
            resolve(&s, typed).map_err(|e| format!("{typed}: {e}"))?
        } else {
            choose(&s, &buf, bot, &mut decision_rng(deal, k, bot.salt))
        };
        s.apply(m);
        k += 1;
    }
    let seats = vec![bot; s.n()];
    Ok(fair::play(&s, &seats, mix(deal, k as u64), 5000))
}

fn main() {
    let mut file = None;
    let (mut game, mut at) = (None, None);
    let mut plans: Vec<Plan> = Vec::new();
    let (mut games, mut spec, mut noise, mut seed) = (20usize, "base".to_string(), 0.05, 1u64);
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let mut value = || {
            args.next()
                .unwrap_or_else(|| fail(&format!("{a} needs a value")))
        };
        match a.as_str() {
            "--game" => game = Some(value()),
            "--at" => at = Some(value()),
            "--plan" => {
                let text = value();
                let (name, moves) = text.split_once(':').unwrap_or((&text, ""));
                plans.push(Plan {
                    name: name.trim().to_string(),
                    moves: moves
                        .split(';')
                        .map(str::trim)
                        .filter(|m| !m.is_empty())
                        .map(String::from)
                        .collect(),
                });
            }
            "--games" => games = value().parse().unwrap_or_else(|_| fail("bad --games")),
            "--bot" => spec = value(),
            "--noise" => noise = value().parse().unwrap_or_else(|_| fail("bad --noise")),
            "--seed" => seed = value().parse().unwrap_or_else(|_| fail("bad --seed")),
            _ if a.starts_with("--") => fail(&format!("unknown option {a}")),
            _ => file = Some(a),
        }
    }
    let file = file.unwrap_or_else(|| fail("give a game file"));
    let g = load(&file, game.as_deref()).unwrap_or_else(|e| fail(&e));
    let at = at.unwrap_or_else(|| fail("say where with --at; play FILE --marks lists the points"));
    let points = marks(&g).unwrap_or_else(|e| fail(&e));
    let n = find_mark(&points, &at).unwrap_or_else(|| fail(&format!("no point {at}")));
    let start = g.position(n).unwrap_or_else(|e| fail(&e));
    if plans.is_empty() {
        plans.push(Plan {
            name: "bot".into(),
            moves: Vec::new(),
        });
    }
    let mut bot = Player::parse(&spec).unwrap_or_else(|e| fail(&e));
    if let Brain::Bot(b) = &mut bot.brain {
        b.noise = noise;
    }
    let names = &g.setup.players;
    let actor = decider(&start);

    let jobs: Vec<(usize, usize)> = (0..plans.len())
        .flat_map(|p| (0..games).map(move |k| (p, k)))
        .collect();
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let mut results: Vec<Option<Result<Game, String>>> = vec![None; jobs.len()];
    let done: Vec<(usize, Result<Game, String>)> = std::thread::scope(|sc| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                sc.spawn(|| {
                    let mut mine = Vec::new();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(&(p, k)) = jobs.get(i) else {
                            return mine;
                        };
                        let deal = mix(seed, k as u64);
                        mine.push((i, run(&start, &plans[p], actor, &bot, deal)));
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

    println!(
        "{} at {at}, {games} games per plan, {}",
        names[actor],
        bot.describe()
    );
    let head: String = names.iter().map(|n| format!("{n:>14}")).collect();
    println!("{:<18}{head}   {} margin", "plan", names[actor]);
    for (p, plan) in plans.iter().enumerate() {
        let set: Vec<&Result<Game, String>> = results[p * games..(p + 1) * games]
            .iter()
            .map(|r| r.as_ref().unwrap())
            .collect();
        let ok: Vec<&Game> = set
            .iter()
            .filter_map(|r| r.as_ref().ok())
            .filter(|g| !g.end.stalled())
            .collect();
        let refused = set.iter().filter_map(|r| r.as_ref().err()).next();
        let stalled = set
            .iter()
            .filter(|r| r.as_ref().is_ok_and(|g| g.end.stalled()))
            .count();
        let short: String = plan.name.chars().take(17).collect();
        if ok.is_empty() {
            let why = refused.map_or("every game stalled".to_string(), |e| e.clone());
            println!("{short:<18}could not be played: {why}");
            continue;
        }
        let m = ok.len() as f64;
        let mut cols = String::new();
        for i in 0..names.len() {
            let avg = ok.iter().map(|g| g.worth[i] as f64).sum::<f64>() / m;
            let wins = ok
                .iter()
                .filter(|g| g.worth[i] == *g.worth[..names.len()].iter().max().unwrap())
                .count() as f64
                / m;
            cols.push_str(&format!("{avg:>8.0} {:>4.0}%", wins * 100.0));
        }
        let margins: Vec<f64> = ok
            .iter()
            .map(|g| {
                let best_other = (0..names.len())
                    .filter(|&i| i != actor)
                    .map(|i| g.worth[i])
                    .max()
                    .unwrap_or(0);
                (g.worth[actor] - best_other) as f64
            })
            .collect();
        let mean = margins.iter().sum::<f64>() / m;
        let var = margins.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (m - 1.0).max(1.0);
        let err = (var / m).sqrt();
        let mut notes = Vec::new();
        let distinct: std::collections::HashSet<u64> = ok.iter().map(|g| g.fingerprint).collect();
        if distinct.len() < ok.len() {
            notes.push(format!("{} distinct games", distinct.len()));
        }
        let failed = set.len() - ok.len() - stalled;
        if failed > 0 {
            notes.push(format!("{failed} refused: {}", refused.unwrap()));
        }
        if stalled > 0 {
            notes.push(format!("{stalled} stalled"));
        }
        let notes = if notes.is_empty() {
            String::new()
        } else {
            format!("   ({})", notes.join("; "))
        };
        println!("{short:<18}{cols}   {mean:+7.0} ± {err:<5.0}{notes}");
    }
    println!("(average worth and share of wins for each player)");
}
