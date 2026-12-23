# Step 2: a fair test

## Goal

A way to tell whether one bot plays better than another, with an honest error bar, run on
the Rust simulator. Every later step (look-ahead, track plans, a learned model) claims to
make the bot stronger, and this test is how each claim gets checked.

The test needs a bot in Rust. This step ports the present Ruby bot, `lib/bot.rb`, choice for
choice, so the first thing measured is the bot we already have. It does not try to improve
the bot.

Ruby could run one test of 2,200 games in about five minutes on this machine. The port is
still needed because the later steps put the bot inside a search: look-ahead plays it
forward thousands of times per decision, and a learner runs many fair tests.

Today's learner shows why this step matters. It accepts new weights when they beat the
champion over 36 games by 0.2 points of score share (`lib/learner.rb`). Over 36 games the
standard error of a win rate is about 8 points, so most new champions win by luck.

## Done when

1. `cargo test --release` checks the Rust bot against the Ruby bot, using the bot traces
   described below:
   - every decision in 100 three-player and 50 four-player games played by Ruby bots
   - the Ruby bot's choice at every position of `traces/recorded.txt.gz` and
     `traces/random.txt.gz`

   Every choice matches. The simulator replays the bot games too, so its tests gain 150
   games of realistic play.
2. 1,000 games played by the Rust bots pass `bin/oracle check`, and at every position the
   Ruby bot picks the move the Rust bot played. Like step 1's own-games check, this catches
   what the first item cannot, because the Rust side chose the moves.
3. `fairtest` works:
   - A bot against itself scores exactly 1/3 with three players and 1/4 with four.
   - The report is identical whatever the number of threads.
   - A player making random moves wins under 1% of 2,200 games against learned bots.
4. Learned weights against default weights, tested both ways at 2,200 games each, are
   recorded in `docs/fair-tests.md`.
5. The benchmarks below are run and recorded in `docs/benchmarks.md`.

As in step 1, a mismatch is never accepted, explained away or skipped.

## The reference

`lib/bot.rb`, with `lib/router.rb`, decides what the bot does, just as the engine decides
the rules. Unlike the engine it is our code, so it may change to make it testable: the
changes listed below and nothing else. A change that alters some choices, such as a
tie-break or where the random numbers come from, is fine. A change to the bot's judgment,
meaning its formulas or weights, is not. List every Ruby change in its commit.

The Rust bot sees the game only through `State` and `legal()`. Where the Ruby bot asks the
engine for a list (buyable trains, par prices, the tiles that fit a hex), the Rust bot reads
the same list from the legal moves, which step 1 proved equal to the engine's.

Constants in `lib/bot.rb` (`WEIGHTS`, `NEW_COMPANY_REVENUE`, `PERMANENT`) are generated from
the Ruby source like the rest of the static data. `Bot::WEIGHTS` becomes
`weights/default.json`, so every bot is a weights file.

### What changes in the Ruby bot

- **Shared random numbers.** Replace `Random` with SplitMix64 in both languages: add
  `lib/rng.rb`, and in Rust move the generator out of `sim/tests/common`. A float is the top
  53 bits times 2⁻⁵³. Each decision gets a fresh generator, seeded from the game's seed and
  the position number by one formula on both sides. That way a choice can be tested at any
  position without replaying the bot's earlier choices. Replace `sample` with an explicit
  draw (a partial Fisher–Yates), because Ruby's algorithm is not worth copying.
- **No engine orders.** Where the bot walks a list in an order the simulator does not keep,
  such as `graph.connected_hexes` or `upgradeable_tiles`, sort the list by name as text
  first. The order matters even when nothing ties, because `lay_options` draws one random
  number per hex in list order.
- **Explicit ties.** When a `sort_by`, `max_by` or `min_by` can tie between choices that make
  different moves, give it a last key that cannot tie. Ruby's `sort_by` is not stable.
- **Exact routes.** The reference searches routes exactly (`exact: true`), like the Rust
  router. Across 14 three-player bot games (58,240 searches) the cut-off never fired, so this
  costs nothing in practice.
- **Only legal moves.** A Ruby bot move that is not on `Oracle#legal` is a bug in the bot.
  Fix it in Ruby. The fallback never fired in those 14 games, but the random traces reach
  stranger positions, so count the failures before fixing them. One case is known already:
  `lay_options` trusts `legal_rotations`, which includes the Paris rotations the engine then
  refuses (`docs/engine-quirks.md`).
- **No extra engine queries.** The engine's graph cache changes what the engine does later
  (`docs/engine-quirks.md`). A bot that asks the graph something the oracle did not ask can
  change the game, and then the bot games will not replay in the simulator. Let the Ruby bot
  query the engine only as `Oracle#legal` does: take candidate lays and tokens from
  `Oracle#legal`. `Router` walks the map itself and is safe.

Afterwards, `ruby bin/check` must still pass, and `bin/play`, `bin/whatif` and `bin/learn`
must still work.

### Bot traces

`bin/oracle` makes two new kinds of trace, gzipped in `traces/` and committed like the
others:

- **Bot games.** Ordinary traces (format in `docs/01-simulator.md`) of games the Ruby bots
  played. After `setup` comes one header line per seat:

      bot A weights=learned lays=14 noise=0.05

  Readers treat every leading line that does not start with a digit as a header.
- **Choices.** For each position of an existing trace: the source trace's header, one `bot`
  line, then `i move`, the move the Ruby bot would choose at position `i`.

Most games use the learned weights with noise 0.05, so the jitter gets tested. Some use
default weights with noise 0, and some seat different bots side by side, so choosing the
bot by seat gets tested too.

Rebuild the bot traces only when `lib/bot.rb`, `lib/router.rb`, `lib/rng.rb`,
`lib/oracle.rb` or a weights file changes, and say why in the commit.

## The fair test

**Bots.** A bot is defined by a weights file, `lays` and `noise`. Nothing about it changes
during a test. The report names each bot by those three, plus the git commit (and whether
the tree is dirty), so any line in `docs/fair-tests.md` can be run again.

**Deals.** A deal is a setup (major and teleport) plus a seed for the bots' random numbers.
Deal `d` uses setup `d mod 10`, cycling through all ten, so setup luck evens out.

**Seats.** To test bot A against bot B with n players, play every deal n times, with A in
each seat in turn and copies of B in the others. This cancels any advantage of seating. A
decision's random numbers depend only on the deal and the position, so the n games of a
deal start the same way and differ only where A and B choose differently. A bot against
itself therefore plays one game n times and scores exactly 1/n.

**Scoring.** The winner is the player with the highest worth when the game ends
(`State::worth`). Players who tie split the win. For each game, record A's win (0, 1 or a
share of a tie), A's share of the total worth, and A's margin over the best other player.

**Statistics.** First average A's results over the n games of each deal. Then take the mean
and standard error over deals: the sample standard deviation divided by √deals. The games
of one deal are not independent, and counting them as separate samples would understate the
error. Report:

- win rate against the even share (1/3 or 1/4), score share and margin, each ± SE
- A's win rate in each seat
- how the games ended: 450, bankruptcy, or the last set
- average length in moves
- stalled deals

At a win rate of 1/3, one game's win has a standard deviation of 0.47, so 2,200 games give a
standard error of about one point, and a two-point gain is two standard errors. That is the
default size: 734 deals with three players, 550 with four.

**Stalls.** A game stalls if it has no legal moves before its end (the position
`Oracle#stuck?` describes) or reaches 3,000 moves. The whole deal is then dropped, so every
seat stays balanced, and the count is reported. Stalls in more than 1% of deals mean a bug,
not bad luck.

**Repeatable.** The same arguments give the same report, byte for byte, with any number of
threads.

A run, and the layout of its report (the numbers here are made up):

    cargo run --release -p bot --bin fairtest -- --a learned --b default --players 3 --deals 734

    A learned lays=14 noise=0   B default lays=14 noise=0   commit f648559
    3 players, 734 deals, 2202 games, seed 1
    win     35.9% ± 1.0   even 33.3%   by seat 37.1 35.8 34.8
    share   34.6% ± 0.3
    margin  +212 ± 31
    ended   450: 1310  bankrupt: 70  last set: 822   moves 488   stalled deals 0

## Easy to get wrong

**Ruby arithmetic**
- Ruby's `sum` adds floats with compensation (Kahan–Babuska), not left to right. Do the
  same in Rust, or change the Ruby to `inject(:+)`.
- Ruby's `max_by` returns the first of equal maxima. Rust's `max_by_key` returns the last.
  Both `min_by`s return the first.
- Integer `/` in Ruby rounds down. In Rust it rounds toward zero. They differ for negative
  numbers. In Ruby, Integer combined with Float gives a Float.
- Draw random numbers in exactly Ruby's order, including draws whose result goes unused,
  as in `@rng.rand < @w[:loot] && ...`.
- Hashes and `group_by` keep insertion order.

**Routes**
- The bot prices a lay on a map with one tile swapped (`over:`). With a Copy `State` that
  map is a copy with one hex changed. Change only what `Router` changes; do not run the
  engine's lay logic (reservations, graph clearing). On a split city, tokens go to the side
  `city_of` names, or else by their old index. A city's slots are the larger of the tile's
  slots and the tokens placed (`Router#tokens_on`).
- `lay_options` counts the hexes on the top three routes, so routes of equal revenue must
  come in the same order on both sides. Break those ties explicitly in Ruby, for example by
  stop names.
- `potential(..., ferry: true)` asks what a company would earn if it had the ferry marker.

**What the bot reads**
- `@g.graph.connected_hexes` is the engine's cached graph, stale where
  `docs/engine-quirks.md` says. The Rust bot must read the cache (`connected`), not a fresh
  graph.
- Only the move text is compared, so ties between choices that make the same move do not
  matter.

## Shape of the code

- A new crate, `bot/`, in the workspace, depending on `sim`. Standard library only, as in
  `sim`.
- The bot is a plain function: `choose(&State, &Bot, &mut Rng) -> Move`, where `Bot` holds
  weights, `lays` and `noise`. The fair test also needs a random player, which can be an
  enum variant; there is still no need for a trait.
- The routing features the bot needs (`routes` with `keep`, `potential`, `frontier`,
  `token_nodes`, a swapped tile) belong in `sim`'s router, next to the best-run search that
  step 1 already tests.
- `fairtest` lives in `bot/src/bin/`. Use `std::thread::scope` with a shared counter for
  the next game, and store results by game number so the report does not depend on
  scheduling.

## Order of work

Each stage ends with a test that passes and a commit.

1. **A testable Ruby bot.** Make the changes listed above. Test: the same Ruby game played
   twice gives identical traces, and every bot move is on `Oracle#legal`, both in bot games
   and at every position of the random traces.
2. **Bot traces and the harness.** Add `bin/oracle bots` and `bin/oracle choices`, plus the
   Rust test that reads their output. Also add an explain tool, `bin/oracle why FILE GAME N`,
   which prints every option the Ruby bot scored at a position and its score. Give it a Rust
   twin so a mismatch can be diffed line by line. Write all of this before the bot.
3. **Router features**, tested against `lib/router.rb` on their own. At sampled positions,
   compare each company's `potential` for a few stop counts, its `frontier` and its top three
   routes, on the real map and with a tile swapped. A router bug costs much less to find
   here than through a bot choice.
4. **The bot**: auction and stock rounds, then track, tokens, trains, dividends, privates
   and capital. Report progress as the share of decisions that match before the first
   mismatch in each game.
5. **Rust bot games through the engine**: 1,000 games, `bin/oracle check`, with the Ruby
   bot checking each move.
6. **The fair test**: deals, seats, scoring, statistics, the report, and the checks under
   "Done when".
7. **Measure.** Test learned against default both ways, with three players, and record the
   results in `docs/fair-tests.md`. Record the benchmarks.

## Benchmarks

Targets are guesses to revise once there is something to measure.

| Benchmark | Now (Ruby) | Target |
|---|---|---|
| Bot game, three players, start to finish | about 1.1 s (481 moves, about 4,200 route searches) | under 100 ms |
| Bot decision, slowest | not measured | under 5 ms |
| Fair test, 2,200 games on 14 cores | about 5 minutes, were it written | under 1 minute |

## Not in this step

- Improving the bot: no new features and no retuning. Its known gaps stay; for instance, it
  still ignores the LRC, Antwerpen and Liège powers.
- Porting the learner, the obvious next use of the fair test.
- Look-ahead.
- Tests that stop early once the answer is clear.
- Other 18xx titles.
- Speed work on the Ruby side.
