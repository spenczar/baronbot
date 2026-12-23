//! Timings for docs/02-fair-test.md, "Benchmarks", on positions from finished human games:
//! the router, the evaluation of a position one move from its parent, and whole decisions.
//!     cargo run --release -p bot --example botbench -- [--trace FILE] [--every N] [--bot SPEC]

use std::path::Path;
use std::time::{Duration, Instant};

use bot::eval::{evaluate, horizon};
use bot::player::{Brain, Player, decider, decision_rng};
use bot::search;
use bot::starts::read_trace;
use sim::{NCORPS, Round, State};

struct Timing {
    name: &'static str,
    times: Vec<Duration>,
}

impl Timing {
    fn new(name: &'static str) -> Timing {
        Timing {
            name,
            times: Vec::new(),
        }
    }

    fn report(&mut self) {
        if self.times.is_empty() {
            println!("{:<34} none", self.name);
            return;
        }
        self.times.sort();
        let n = self.times.len();
        let total: Duration = self.times.iter().sum();
        let at = |q: f64| self.times[((n - 1) as f64 * q) as usize];
        println!(
            "{:<34} n {:>6}  mean {:>10.1?}  median {:>10.1?}  p99 {:>10.1?}  max {:>10.1?}",
            self.name,
            n,
            total / n as u32,
            at(0.5),
            at(0.99),
            at(1.0)
        );
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut trace = format!("{}/../traces/human.txt.gz", env!("CARGO_MANIFEST_DIR"));
    let mut every = 10;
    let mut spec = "base".to_string();
    let mut i = 0;
    while i < args.len() {
        let v = args.get(i + 1).cloned().unwrap_or_default();
        match args[i].as_str() {
            "--trace" => trace = v,
            "--every" => every = v.parse().expect("--every N"),
            "--bot" => spec = v,
            a => panic!("unknown option {a}"),
        }
        i += 2;
    }
    let player = Player::parse(&spec).unwrap();
    let Brain::Bot(bot) = &player.brain else {
        panic!("--bot must be a bot")
    };
    let games = read_trace(Path::new(&trace)).unwrap();
    // every Nth position, and every Nth start of a company's operating turn
    let mut positions: Vec<State> = Vec::new();
    let mut starts: Vec<State> = Vec::new();
    for g in &games {
        let mut s = g.position(0).unwrap();
        let mut last = None;
        let mut nstarts = 0;
        for (n, mv) in g.moves.iter().enumerate() {
            if !s.over() {
                if n % every == 0 {
                    positions.push(s);
                }
                let here =
                    (s.round == Round::Operating).then(|| (s.turn, s.round_num, s.operator()));
                if here.is_some() && here != last {
                    if nstarts % every == 0 {
                        starts.push(s);
                    }
                    nstarts += 1;
                }
                last = here;
            }
            s.apply(sim::Move::parse(mv).unwrap());
        }
    }
    println!(
        "{} positions from {trace}, bot {}",
        positions.len(),
        player.describe()
    );

    let mut router = Timing::new("router, every company's trains");
    for s in &positions {
        for c in 0..NCORPS {
            let k = &s.corps[c];
            if k.ntrains == 0 {
                continue;
            }
            let t = Instant::now();
            std::hint::black_box(s.revenue_with(c, &k.trains[..k.ntrains as usize]));
            router.times.push(t.elapsed());
        }
    }
    router.report();

    let mut eval = Timing::new("evaluation after one move");
    let mut legal = Vec::new();
    for s in &positions {
        legal.clear();
        s.legal(&mut legal);
        let me = decider(s);
        let h = horizon(s, &bot.weights);
        for &m in legal.iter().take(8) {
            let m = if m.ranged() { m.amount(m.lo()) } else { m };
            let mut child = *s;
            child.apply(m);
            let t = Instant::now();
            std::hint::black_box(evaluate(&child, me, &bot.weights, h));
            eval.times.push(t.elapsed());
        }
    }
    eval.report();

    let mut any = Timing::new("decision, any position");
    let mut or_start = Timing::new("decision, start of operating turn");
    for (list, timing) in [(&positions, &mut any), (&starts, &mut or_start)] {
        for (n, s) in list.iter().enumerate() {
            legal.clear();
            s.legal(&mut legal);
            let mut rng = decision_rng(0, n, 0);
            let t = Instant::now();
            std::hint::black_box(search::choose(s, &legal, bot, &mut rng));
            timing.times.push(t.elapsed());
        }
        timing.report();
    }
}
