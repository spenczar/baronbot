# 1894 lab

Play 1894 a turn at a time from any point in a finished game, compare plans, and train
bots by self-play. The Ruby tools below run on the open-source 18xx.games engine, the code
that runs the site. The bots run on a Rust simulator that was built to match that engine
move for move.

## Set up

Needs Ruby 3.1 or later, git and a Unix shell. No gems.

    ./setup.sh

This downloads the engine at a fixed commit and runs a short self-test.

## Take turns

    bin/play games/278947.json --marks                      # points you can start from
    bin/play games/278947.json --at SR10 --seat C           # play one seat, bots play the rest
    bin/play games/278947.json --at OR8.1/CFOR --seat all   # control everyone
    bin/play                                                # new game against two bots

`moves` lists what is legal, `lays B9` prices every tile that fits a hex, `undo` steps
back, `go SR10` lets the bots play forward, `save FILE` keeps the branch. Saved files are
in the site's hotseat format, so "Import hotseat game" on 18xx.games should open them on
the real map. Type `help` for the rest.

## Compare plans

    bin/whatif games/278947.json --at SR10/C --games 40 \
      --plan "as played: sell Est 2; sell LB 1; sell AG 2; sell Nord 1; sell CFOR 4; sell LF 3; buy Belge" \
      --plan "gray zone: sell Ouest 3; sell LF 3; sell Est 1; sell Nord 1; buy Belge"

Each plan is played, then bots finish the game many times with some randomness. A gap
smaller than about twice the +/- figures is noise.

## Train the bots

    bin/learn --rounds 20 --out weights/mine.json
    bin/learn --from games/278947.json --at SR7,OR8.1 --start weights/learned.json --out weights/late.json
    bin/play --weights weights/mine.json

`WORKERS=8` sets how many games run at once (default: all cores).

## Other games

    bin/import log.txt --players A,B,C --out games/mine.json

Paste the game log into a file and give the players in seating order. "Copy Game Data" on
the site's Tools tab gives JSON that works with no import.

## How it works

| File | Job |
|---|---|
| `lib/table.rb` | One game: load, branch, play an action, save |
| `lib/log_import.rb` | Rebuilds actions from a text log, comparing every line the engine prints with the log |
| `lib/router.rb` | Finds the best routes, on the real map or with one tile swapped |
| `lib/bot.rb` | Scores each choice with a formula that has 18 weights |
| `lib/runner.rb` | Plays games to the end, many at once |
| `lib/learner.rb` | Tunes the weights by self-play |
| `lib/commands.rb` | The text commands |

The learner makes random variations of the current best weights. Each variation plays
against copies of the current best on the same deals. It averages the top few and keeps
the result only if it wins again on fresh deals.

## Limits

- The bots are decent, not expert. They value shares by expected dividends and final price
  and do not plan several turns ahead. They rarely cooperate to hold a leader back, so new
  games between bots often end early at 450.
- They judge a tile by this turn's effect plus a guess at growth. They will not see a plan
  like caging AG in Gent.
- `whatif` tells you which plan does better against these bots. Strong humans may answer
  differently.
- They ignore the special powers of the LRC, Antwerpen and Liege privates.

## Where it goes next

1. **A fast simulator in Rust**, tested against the engine move by move. Spec:
   `docs/01-simulator.md`. About 70% of a bot game goes on routes and legal tiles, and copying
   a position takes 0.3 s, so nothing further is practical until this is done. Done: it
   matched the engine on every position of more than 12,000 games, and is now the authority
   on the rules. It leaves out the engine's stale caches (`docs/engine-quirks.md`).
2. **A fair test.** Frozen bots, the same deals from every seat, and enough games: about 2,200
   to spot a two-point gain in win rate. Spec: `docs/02-fair-test.md`.
3. **Look-ahead** for shares, trains and dividends, with the present bot suggesting tiles.
4. **Track plans** that span several turns.
5. **A learned model** of each player's chance of winning, trained on look-ahead games and
   hundreds of human games, and used to guide the search.

Finished games from the site become simulator traces with
`cargo run --release -p sim --example import` (`docs/human-games.md`).
