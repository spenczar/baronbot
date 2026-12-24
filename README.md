# 1894 lab

Play 1894 a turn at a time from any point in a finished game, compare plans, and build bots
that are worth playing against. Everything runs on a Rust simulator of the game, which was
built to match the 18xx.games engine (the code that runs the site) on every position of
more than 12,000 games, and now stands on its own.

## Set up

Needs a recent Rust toolchain and a Unix shell.

    cargo build --release
    cargo test --release

## Take turns

    target/release/play games/278947.json --marks                      # points you can start from
    target/release/play games/278947.json --at SR10 --seat C           # play one seat, bots play the rest
    target/release/play games/278947.json --at OR8.1/CFOR --seat all   # control everyone
    target/release/play                                                # new game against two bots

`moves` lists what is legal, and a move is typed the way it is listed (`lay 57 2 E10`,
`buy PLM ipo`); the start of one is enough when nothing else matches. `lays E16` shows what
each tile there would do for the company's run, `undo` steps back, `go SR10` lets the bots
play forward, and `save FILE` keeps the branch, which `play FILE` picks up again. Type
`help` for the rest. `--bot` picks the bot, as `fairtest` names them.

## Compare plans

    target/release/whatif games/278947.json --at SR10/C --games 40 \
      --plan "as played: sell Est 2; sell LB 1; sell AG 2; sell Nord 1; sell CFOR 4; sell LF 3; buy Belge" \
      --plan "gray zone: sell Ouest 3; sell LF 3; sell Est 1; sell Nord 1; buy Belge"

Each plan is played, then bots finish the game many times with some randomness. Every plan
meets the same deals. A gap smaller than about twice the ± figures is noise.

## Measure bots

    target/release/fairtest --a base --b base,price=0      # one bot against copies of another
    target/release/why traces/human.txt.gz 273544 40 base  # what the bot weighed at a position
    target/release/diagnose traces/human.txt.gz base       # foresight and agreement on human games
    target/release/stats traces/human.txt.gz bots.txt.gz   # how games go: pace, trains, pars...

`docs/02-fair-test.md` explains the test; results go in `docs/fair-tests.md`. For `stats`,
play the bot on the human games' deals first, so both columns start alike:

    cargo run --release -p bot --example botgames -- --from traces/human.txt.gz \
        --games 187 --seats base --out bots.txt.gz

## Other games

Finished games come from the site as JSON ("Copy Game Data" on a game's Tools tab). `play`
and `whatif` open them directly. To add them to the human-game traces, see
`docs/human-games.md`.

## How it works

| Where | Job |
|---|---|
| `sim/` | The simulator: positions, legal moves, routes. The authority on the rules |
| `sim/src/import.rs` | Reads the site's games, checking every move and the final result |
| `sim/examples/` | `import` and `retrace` for traces, `show` for one position, `bench` |
| `bot/src/search.rs`, `eval.rs` | The bot: a beam search over a whole turn, scored by a hand-built evaluation |
| `bot/src/fair.rs` | The fair test |
| `bot/src/bin/` | `play`, `whatif`, `fairtest`, `why`, `stats` |
| `traces/` | Regression games: a fingerprint of every position |

## Limits

- The bot is young. It looks one whole turn ahead and judges the rest with a formula, so it
  does not plan track over several turns or hold back a leader on purpose, and its games
  usually end at 450, where human games end in Purple.
- `whatif` tells you which plan does better against this bot. Strong humans may answer
  differently.
- The site's engine has a few quirks the simulator does not copy (`docs/engine-quirks.md`).

## Where it goes next

1. **A fast simulator in Rust**, tested against the engine move by move. Spec:
   `docs/01-simulator.md`. The Ruby prototype spent 70% of a game on routes and legal tiles
   and took 0.3 s to copy a position, so nothing further was practical. Done: it
   matched the engine on every position of more than 12,000 games, and is now the authority
   on the rules. It leaves out the engine's stale caches (`docs/engine-quirks.md`).
2. **A fair test.** Frozen bots, the same deals from every seat, and enough games: about 2,200
   to spot a two-point gain in win rate, and a first Rust bot to measure with it. Spec:
   `docs/02-fair-test.md`. Nearly done: the bot searches a whole turn and scores positions by
   worth, expected income and its rivals' scores (`docs/fair-tests.md`). Left: the
   diagnostics on human games and the bot benchmarks.
3. **A learned evaluation**: each player's expected share of the final worth from any
   position, learned from self-play outcomes and checked on the human games. Spec:
   `docs/03-learned-evaluation.md`. The hand-made evaluation stopped improving: no part added
   after rivals won a fair test, and look-ahead lost on it.
4. **Look-ahead** for shares, trains and dividends beyond the current turn, on the learned
   evaluation. Spec: `docs/04-look-ahead.md`; a first version lost and is parked.
5. **Track plans** that span several turns.

A league for tuning the bot's settings against a population rather than one opponent is
specified in `docs/league.md`.
