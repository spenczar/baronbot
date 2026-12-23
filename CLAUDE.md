# 1894 lab

A lab for the board game 1894: replay finished games, play from any position, compare plans,
and train bots. The aim is a strong sparring partner. `README.md` covers the tools and the
road map.

**Current step:** a fair test: a harness that measures one bot against another, and a first
Rust bot for it to measure. Read `docs/02-fair-test.md` before writing any code. Work on that
step only. Step 1, the simulator (`docs/01-simulator.md`), is done; keep its tests passing.

## Commands

    cargo test --release        # the simulator against the traces
    cargo run --release -p sim --example show -- FILE GAME N     # one position: state and legal moves
    cargo run --release -p sim --example import -- --seats --out OUT GAME.json...   # site games as traces
    cargo run --release -p sim --example retrace -- IN OUT       # rewrite a trace after a rule change
    target/release/fairtest --a X --b Y   # one bot against copies of another (docs/02-fair-test.md)
    ./setup.sh                  # fetch the engine for the Ruby tools, run a short self-test

## Layout

- `sim/`: the Rust simulator, a crate in the workspace at the root. It is the authority on
  the rules (`docs/01-simulator.md`).
- `engine/`: the 18xx.games engine, fetched by `setup.sh` and ignored by git. The simulator
  was built against it and no longer needs it; it is there to read and for the Ruby tools.
  **Never edit it.** Its own `CLAUDE.md` and `AGENTS.md` are for people working on the
  website and do not apply here.
- `lib/`, `bin/`: the Ruby tools from before the simulator (`bin/play`, `bin/whatif`), which
  run on the engine.
- `bot/`: the Rust bot and the fair test (once they exist).
- `traces/`: regression games, a fingerprint of every position. Rewrite them with `retrace`
  only for a deliberate change to the rules.
- `games/278947.json`: a real three-player game, a useful source of realistic positions.
- `games/human/`: finished games from the site, ignored by git; `games/human.txt` lists them.

## How to work

- The simulator decides what the rules are. It matched the engine on every position of
  more than 12,000 games before the engine stopped being its reference. When unsure what a
  rule should be, read the engine's source or the rulebook. Do not rely on memory of 1894 or
  of other 18xx games.
- Copy the engine's rules, not its accidents. Where it answers from a stale cache or slips
  in its bookkeeping, do what the rules say, write it up in `docs/engine-quirks.md`, and
  keep it simple.
- A trace mismatch means the simulator changed. Find the first one, understand it, fix the
  cause, and run everything again. Never special-case a game, skip a trace or loosen a
  comparison. Rewrite traces only for a deliberate change to the rules, in a commit that
  says how many positions changed.
- When a rule surprises you, add a small test named after it, with a comment giving the
  engine file it comes from.
- `lib/bot.rb` is a retired prototype. Nothing needs to match it or stay compatible with it.
- A bot change counts as better only after it wins a fair test.
- Static data in `sim/src/data.rs` is generated from the engine's source by `bin/gen-data`.
  Do not type tiles, map or prices by hand.
- Correctness before speed. Optimize only when every trace passes, and back it with a
  benchmark.
- Commit at the end of each stage in the spec, with the match rate or fair-test result in
  the message.

## Style

- Rust: standard library only in the `sim` and `bot` libraries unless there is a strong
  reason. Tests, examples and benchmarks may use dev-dependencies (gzip, SHA-256).
  `cargo fmt` and `cargo clippy` clean. Plain functions over a flat `Copy` `State`. No
  traits until there are two implementations.
- Ruby: no gems, so `setup.sh` stays the only install step.
- Comments say why. Names use the game's words: par, float, treasury, market, token.
