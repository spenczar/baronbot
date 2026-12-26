//! Each player's chance to win through a game, and the turns that cost the most of it.
//!     target/release/winprob traces/recorded.txt.gz 278947
//! The chances are a model's (`--model`, default c24), which predicts each player's share
//! of the final worth: those shares raised to a power (`--sharpness`) and summed to 1. The
//! default, 9.1, makes c24's shares the likeliest chances to win on 204 human games, and on
//! the 37 held out (games/human-test.txt) players it gives 4% win 4% of the time, 45% 44%,
//! 65% 79%: about right, a little timid near the top. At each turn a player
//! started outside the auction, the bot's search (`--bot`, default base, the model judging
//! every round) finds the turns it would weigh, and the player's own turn is set beside the
//! best of them: the chance the player's turn left them against the chance the best one
//! would have. `--top N` lists the N biggest gaps by the model alone, worst first.
//!
//! The `--check` (default 20) biggest gaps are then played out, `--rollouts` (default 16)
//! times each way from the player's turn and from the best one, by the strongest bot there
//! is (`--playout`, default base with c24 in the operating rounds), the same seeds both
//! ways, and listed again by how much more often the best turn won.
//!
//! A model's chances are rough. It learned from bots' games, so it judges a turn by what
//! bots would make of it afterwards, and the models misjudge stock rounds most
//! (docs/fair-tests.md, "A learned evaluation"). A big gap is a turn worth a look, not a
//! verdict.

use std::path::Path;

use bot::eval::{root, settled};
use bot::net;
use bot::player::{Brain, Player, choose, decider, decision_rng, playable};
use bot::rng::{Rng, mix};
use bot::search::{Bot, MAX_DEPTH, search, turn_key};
use bot::starts::read_trace;
use std::sync::atomic::{AtomicUsize, Ordering};

use sim::{MAX_PLAYERS, Move, Round, State};

fn fail(msg: &str) -> ! {
    eprintln!("{msg}");
    std::process::exit(2);
}

/// Each player's chance to win at `s`, by seat, judged from the search's root `at`. A
/// finished game has its winners, a tie shared.
fn chances(s: &State, at: &State, bot: &Bot, sharpness: f64) -> [f64; MAX_PLAYERS] {
    let s = if s.nsaved > 0 {
        settled(s).unwrap_or(*s)
    } else {
        *s
    };
    let n = s.n();
    let mut out = [0.0; MAX_PLAYERS];
    if s.over() {
        let best = (0..n).map(|p| s.worth(p)).max().unwrap_or(0);
        let top = (0..n).filter(|&p| s.worth(p) == best).count() as f64;
        for (p, x) in out.iter_mut().enumerate().take(n) {
            *x = if s.worth(p) == best { 1.0 / top } else { 0.0 };
        }
        return out;
    }
    let shares = net::get(bot.weights.model).shares(&s, &root(at, &bot.weights));
    let total: f64 = shares[..n].iter().map(|x| x.powf(sharpness)).sum();
    for (p, x) in out.iter_mut().enumerate().take(n) {
        *x = shares[p].powf(sharpness) / total;
    }
    out
}

/// The game from `s` to its end, every seat played by `player`.
fn playout(s: &State, player: &Player, seed: u64) -> State {
    let mut s = *s;
    let mut legal = Vec::new();
    for i in 0..5000 {
        legal.clear();
        s.legal(&mut legal);
        if legal.is_empty() || s.over() {
            break;
        }
        let mut rng = decision_rng(seed, i, player.salt);
        let m = choose(&s, &legal, player, &mut rng);
        s.apply(m);
    }
    s
}

/// 1 if `p` finished with the most worth, shared on a tie.
fn won(s: &State, p: usize) -> f64 {
    let best = (0..s.n()).map(|q| s.worth(q)).max().unwrap_or(0);
    let top = (0..s.n()).filter(|&q| s.worth(q) == best).count() as f64;
    if s.worth(p) == best { 1.0 / top } else { 0.0 }
}

fn end_of(s: &State, moves: &[Move]) -> State {
    let mut t = *s;
    for &m in moves {
        t.apply(m);
    }
    t
}

fn text(moves: &[Move]) -> String {
    moves
        .iter()
        .map(|m| m.to_string())
        .collect::<Vec<_>>()
        .join("; ")
}

struct Gap {
    position: usize,
    /// the ends of the player's turn and of the best one
    played_end: State,
    best_end: State,
    label: String,
    player: usize,
    played: String,
    played_chance: f64,
    best: String,
    best_chance: f64,
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (mut model, mut spec, mut top) = ("c24".to_string(), "base".to_string(), 0);
    let mut sharpness = 9.1;
    let (mut check, mut rollouts) = (20, 16);
    let mut playout_spec = "base,model=c24,model_rounds=2".to_string();
    let mut rest = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut value = || {
            it.next()
                .cloned()
                .unwrap_or_else(|| fail(&format!("{a} needs a value")))
        };
        match a.as_str() {
            "--model" => model = value(),
            "--sharpness" => {
                sharpness = value().parse().unwrap_or_else(|_| fail("bad --sharpness"))
            }
            "--bot" => spec = value(),
            "--top" => top = value().parse().unwrap_or_else(|_| fail("bad --top")),
            "--check" => check = value().parse().unwrap_or_else(|_| fail("bad --check")),
            "--rollouts" => rollouts = value().parse().unwrap_or_else(|_| fail("bad --rollouts")),
            "--playout" => playout_spec = value(),
            _ => rest.push(a.clone()),
        }
    }
    let [trace, game] = rest.as_slice() else {
        fail(
            "usage: winprob [--model NAME] [--sharpness K] [--bot SPEC] [--top N] [--check N] \
             [--rollouts N] [--playout SPEC] TRACE GAME",
        )
    };
    let player =
        Player::parse(&format!("{spec},model={model},model_rounds=3")).unwrap_or_else(|e| fail(&e));
    let Brain::Bot(bot) = player.brain else {
        fail("--bot must be a bot that searches")
    };
    let games = read_trace(Path::new(trace)).unwrap_or_else(|e| fail(&e));
    let g = games
        .iter()
        .find(|g| g.name == *game)
        .unwrap_or_else(|| fail(&format!("no game {game} in {trace}")));
    let names = &g.setup.players;
    let moves: Vec<Move> = g
        .moves
        .iter()
        .take_while(|m| m.as_str() != "end")
        .map(|m| Move::parse(m).unwrap_or_else(|| fail(&format!("bad move {m}"))))
        .collect();
    println!(
        "game {} ({}), chances to win by model {model}",
        g.name,
        names.join(", ")
    );
    let mut s = State::new(&g.setup);
    let mut gaps = Vec::new();
    let (mut last_round, mut last_turn) = (None, None);
    let (mut all, mut legal) = (Vec::new(), Vec::new());
    for i in 0..moves.len() {
        let round = (s.round, s.turn, s.round_num);
        if s.round != Round::Auction && last_round != Some(round) {
            let c = chances(&s, &s, &bot, sharpness);
            let cells: Vec<String> = (0..s.n())
                .map(|p| format!("{} {:>3.0}%", names[p], 100.0 * c[p]))
                .collect();
            println!("{:<10} {}", s.label(), cells.join("   "));
        }
        last_round = Some(round);
        let key = turn_key(&s);
        let starts = last_turn != Some(key);
        last_turn = Some(key);
        if starts && s.round != Round::Auction && !s.over() {
            all.clear();
            s.legal(&mut all);
            legal.clear();
            playable(&s, &all, false, &mut legal);
            if legal.len() > 1 || legal.iter().any(|m| m.ranged()) {
                let me = decider(&s);
                let mut theirs = Vec::new();
                let mut t = s;
                for &m in &moves[i..] {
                    t.apply(m);
                    theirs.push(m);
                    if t.over() || turn_key(&t) != key || theirs.len() == MAX_DEPTH {
                        break;
                    }
                }
                let played_chance = chances(&t, &s, &bot, sharpness)[me];
                let mut rng = Rng::new(mix(i as u64, 0x9e37_79b9));
                let lines = search(&s, &bot, &mut rng);
                let Some((best, best_end, best_chance)) = lines
                    .iter()
                    .map(|l| {
                        let e = end_of(&s, &l.moves[..l.len]);
                        (
                            text(&l.moves[..l.len]),
                            e,
                            chances(&e, &s, &bot, sharpness)[me],
                        )
                    })
                    .max_by(|a, b| a.2.total_cmp(&b.2))
                else {
                    s.apply(moves[i]);
                    continue;
                };
                gaps.push(Gap {
                    position: i,
                    played_end: t,
                    best_end,
                    label: s.label(),
                    player: me,
                    played: text(&theirs),
                    played_chance,
                    best,
                    best_chance,
                });
            }
        }
        s.apply(moves[i]);
    }
    let worth: Vec<String> = (0..s.n())
        .map(|p| format!("{} {}", names[p], s.worth(p)))
        .collect();
    println!("{:<10} {}", "end", worth.join("   "));
    gaps.sort_by(|a, b| {
        (b.best_chance - b.played_chance).total_cmp(&(a.best_chance - a.played_chance))
    });
    // the biggest gaps played out both ways, the same seeds each way
    let playout_player = Player::parse(&playout_spec).unwrap_or_else(|e| fail(&e));
    let check = check.min(gaps.len());
    let jobs = check * 2 * rollouts;
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let mut wins = vec![[0.0f64; 2]; check];
    let results: Vec<(usize, usize, f64)> = std::thread::scope(|sc| {
        let hands: Vec<_> = (0..threads)
            .map(|_| {
                sc.spawn(|| {
                    let mut mine = Vec::new();
                    loop {
                        let j = next.fetch_add(1, Ordering::Relaxed);
                        if j >= jobs {
                            break mine;
                        }
                        let (k, way, r) = (j / (2 * rollouts), (j / rollouts) % 2, j % rollouts);
                        let x = &gaps[k];
                        let from = if way == 0 { &x.played_end } else { &x.best_end };
                        let end = playout(from, &playout_player, mix(x.position as u64, r as u64));
                        mine.push((k, way, won(&end, x.player)));
                    }
                })
            })
            .collect();
        hands.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    for (k, way, w) in results {
        wins[k][way] += w / rollouts as f64;
    }
    if top > 0 {
        println!("\nThe {top} turns that cost their player the most chance to win, by the model:");
    }
    for x in gaps.iter().take(top) {
        println!(
            "\n{} at position {}, {}: {:.0}% -> {:.0}% (best {:.0}%)",
            names[x.player],
            x.position,
            x.label,
            100.0 * x.best_chance,
            100.0 * x.played_chance,
            100.0 * x.best_chance
        );
        println!("  played: {}", x.played);
        println!("  best:   {}", x.best);
    }
    let mut checked: Vec<usize> = (0..check).collect();
    checked.sort_by(|&a, &b| (wins[b][1] - wins[b][0]).total_cmp(&(wins[a][1] - wins[a][0])));
    println!(
        "\nThe model's {check} biggest, played out {rollouts} times each way by {}: how often the \
         player won after their turn and after the best one",
        playout_player.describe()
    );
    for &k in &checked {
        let x = &gaps[k];
        println!(
            "\n{} at position {}, {}: played won {:.0}%, best won {:.0}% (model {:.0}% -> {:.0}%)",
            names[x.player],
            x.position,
            x.label,
            100.0 * wins[k][0],
            100.0 * wins[k][1],
            100.0 * x.best_chance,
            100.0 * x.played_chance
        );
        println!("  played: {}", x.played);
        println!("  best:   {}", x.best);
    }
}
