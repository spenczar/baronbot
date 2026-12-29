//! Why did the bot do that? Prints the complete turns its search scored at a trace position,
//! best first, with each score broken down by part.
//!     cargo run --release -p bot --bin why -- traces/human.txt.gz 273544 40 base
//! Options after the bot: --top N lines (default 12); --outlook shows, after each line, the
//! company-by-company outlook its last position was scored on; --plans shows each company's
//! track plans at the position (docs/05-track-plans.md) and stops there; --targets COMPANY
//! lists every stop the planner reached for it and what it made of each; --seed S searches
//! as a game with that seed would (the seed line of a trace from the site), so it replays
//! the bridge's choice.

use std::path::Path;

use bot::eval::{
    MODEL, PARTS, PLAN_TRAINS, SCORE_NAMES, TRAIN_RATE, horizon, outlook_lines, root, schedule,
};
use bot::plans::{describe, explain, find};
use bot::player::{Brain, Player, decider, decision_rng};
use bot::search::{look_ahead, search};
use bot::starts::read_trace;

fn fail(msg: &str) -> ! {
    eprintln!("why: {msg}");
    std::process::exit(2);
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 4 {
        fail(
            "usage: why TRACE GAME POSITION BOT [--top N] [--outlook] [--plans] [--targets COMPANY] [--seed S]",
        );
    }
    let (file, game, at) = (&args[0], &args[1], &args[2]);
    let at: usize = at.parse().unwrap_or_else(|_| fail("bad position"));
    let player = Player::parse(&args[3]).unwrap_or_else(|e| fail(&e));
    let mut top = 12;
    let mut show_outlook = false;
    let mut show_plans = false;
    let mut targets: Option<String> = None;
    let mut seed = 0;
    let mut rest = args[4..].iter();
    while let Some(a) = rest.next() {
        match a.as_str() {
            "--top" => {
                top = rest
                    .next()
                    .and_then(|x| x.parse().ok())
                    .unwrap_or_else(|| fail("--top needs a number"))
            }
            "--seed" => {
                seed = rest
                    .next()
                    .and_then(|x| x.parse().ok())
                    .unwrap_or_else(|| fail("--seed needs a number"))
            }
            "--outlook" => show_outlook = true,
            "--plans" => show_plans = true,
            "--targets" => {
                targets = Some(
                    rest.next()
                        .cloned()
                        .unwrap_or_else(|| fail("--targets needs a company")),
                )
            }
            _ => fail(&format!("unknown option {a}")),
        }
    }
    let Brain::Bot(bot) = &player.brain else {
        fail("give a bot, not a random player")
    };
    let games = read_trace(Path::new(file)).unwrap_or_else(|e| fail(&e));
    let g = games
        .iter()
        .find(|g| g.name == *game)
        .unwrap_or_else(|| fail(&format!("no game {game} in {file}")));
    let s = g.position(at).unwrap_or_else(|e| fail(&e));
    if s.over() {
        fail("the game is over at that position");
    }
    let (ent, kind) = s.turn_of();
    let me = decider(&s);
    println!(
        "{} {} position {at}: {:?} {kind}, decided by {}",
        g.name,
        s.label(),
        ent,
        g.setup.players[me]
    );
    if let Some(mv) = g.moves.get(at) {
        println!("played in the trace: {mv}");
    }
    if let Some(name) = &targets {
        let rounds = horizon(&s, &bot.weights);
        let c = sim::data::CORP_NAMES
            .iter()
            .position(|x| x == name)
            .unwrap_or_else(|| fail(&format!("no company {name}")));
        println!(
            "{name}'s targets, best stop first (* routed), {:.1} rounds left:",
            rounds
        );
        let sched = if bot.weights.settings[PLAN_TRAINS] != 0.0 {
            schedule(&s, c, rounds, bot.weights.settings[TRAIN_RATE])
        } else {
            Vec::new()
        };
        for seg in &sched {
            let names: Vec<&str> = seg.trains[..seg.n as usize]
                .iter()
                .map(|&t| sim::data::TRAIN_NAMES[t as usize])
                .collect();
            println!(
                "  trains {} from round {:.1} to {:.1}",
                names.join(","),
                seg.from,
                seg.until
            );
        }
        let opts = bot::plans::Opts {
            sched: &sched,
            upgrades: bot.weights.settings[bot::eval::PLAN_UPGRADES] != 0.0,
        };
        for x in explain(&s, c, 4, rounds, opts) {
            println!("  {x}");
        }
        return;
    }
    if show_plans {
        let rounds = horizon(&s, &bot.weights);
        for c in 0..sim::NCORPS {
            let plans = find(&s, c, 4, rounds);
            if plans.n == 0 {
                continue;
            }
            println!("{}:", sim::data::CORP_NAMES[c]);
            for x in describe(&s, c, &plans) {
                println!("  {x}");
            }
        }
        return;
    }
    // seed 0 unless given, as a deal would give its first game
    let mut rng = decision_rng(seed, at, player.salt);
    let lines = search(&s, bot, &mut rng);
    println!("{} complete turns scored; best first", lines.len());
    let lines = if bot.ahead > 0 || bot.ahead_rounds > 0 {
        let span = match (bot.ahead, bot.ahead_rounds) {
            (t, 0) => format!("for {t} turns"),
            (0, 1) => "to the end of the round".to_string(),
            (0, r) => format!("to the end of {r} rounds"),
            (t, r) => format!("for {t} turns or {r} rounds"),
        };
        let forks = if bot.forks > 1 {
            format!(" in up to {} futures", bot.forks)
        } else {
            String::new()
        };
        println!(
            "the best {} played out {span}{forks}, then scored there",
            bot.lines.clamp(1, lines.len()),
        );
        look_ahead(&s, lines, bot, &mut rng)
    } else {
        lines.into_iter().map(|l| (l, Vec::new())).collect()
    };
    let used: Vec<usize> = if bot.weights.model != 0 {
        vec![MODEL]
    } else {
        (0..PARTS.len())
            .filter(|&i| bot.weights.parts[i] != 0.0)
            .collect()
    };
    let head: Vec<String> = used
        .iter()
        .map(|&i| format!("{:>10}", SCORE_NAMES[i]))
        .collect();
    println!("{:>10} {}  moves", "value", head.join(" "));
    for (l, replies) in lines.iter().take(top) {
        let parts: Vec<String> = used
            .iter()
            .map(|&i| format!("{:>10.1}", l.score.0[i]))
            .collect();
        let moves: Vec<String> = l.moves().iter().map(|m| m.to_string()).collect();
        println!(
            "{:>10.1} {}  {}",
            l.value,
            parts.join(" "),
            moves.join("; ")
        );
        for f in replies {
            let r: Vec<String> = f.replies.iter().map(|m| m.to_string()).collect();
            if replies.len() == 1 {
                println!("{:>12}then: {}", "", r.join("; "));
            } else {
                println!(
                    "{:>12}{:>3.0}% {:.1} then: {}",
                    "",
                    100.0 * f.chance,
                    f.score.total(),
                    r.join("; ")
                );
            }
        }
        if show_outlook {
            let mut end = s;
            for &m in l.moves() {
                end.apply(m);
            }
            for x in outlook_lines(&end, &bot.weights, &root(&s, &bot.weights)) {
                println!("{:>12}{x}", "");
            }
        }
    }
}
