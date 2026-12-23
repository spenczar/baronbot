# 1894 lab

A lab for the board game 1894: replay finished games, play from any position, compare plans,
and train bots. The aim is a strong sparring partner. `README.md` covers the tools and the
road map.

**Current step:** a fair test: a harness that measures one bot against another, and a first
Rust bot for it to measure. Read `docs/02-fair-test.md` before writing any code. Work on that
step only. Step 1, the simulator (`docs/01-simulator.md`), is done; keep its tests passing.

## Commands

    ./setup.sh                  # fetch the engine at the pinned commit, run a short self-test
    ruby bin/check              # full Ruby self-test, about a minute
    cargo test --release        # the simulator against the traces
    bin/oracle show FILE GAME N # the engine's full view of one position
    bin/oracle check FILE       # replay traces written by the Rust code
    target/release/fairtest --a X --b Y   # one bot against copies of another (docs/02-fair-test.md)

## Layout

- `engine/`: the 18xx.games engine, fetched by `setup.sh` and ignored by git. **Never edit
  it.** It is the authority on the rules. Its own `CLAUDE.md` and `AGENTS.md` are for people
  working on the website and do not apply here.
- `lib/`, `bin/`: the Ruby tools. `lib/oracle.rb` defines the text both sides must produce.
- `sim/`: the Rust simulator, a crate in the workspace at the root.
- `bot/`: the Rust bot and the fair test (once they exist).
- `traces/`: reference games. Rebuild them only when `lib/oracle.rb` changes.
- `games/278947.json`: a real three-player game, a useful source of realistic positions.
- `games/human/`: finished games from the site, ignored by git; `games/human.txt` lists them.

## How to work

- The engine decides what the rules are. When unsure, read its source or ask `bin/oracle`.
  Do not rely on memory of 1894 or of other 18xx games.
- Find the first mismatch, understand it, fix the cause, and run everything again. Never
  special-case a game, skip a trace, loosen a comparison or edit expected output to make a
  test pass.
- When a rule surprises you, add a small test named after it, with a comment giving the
  engine file it comes from.
- If the engine looks wrong, write it up in `docs/engine-quirks.md` and match it anyway.
- `lib/bot.rb` is a retired prototype. Nothing needs to match it or stay compatible with it.
- A bot change counts as better only after it wins a fair test.
- Generate static data from the Ruby source. Do not type tiles, map or prices by hand.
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
