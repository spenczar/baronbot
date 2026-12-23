# Step 2: a fair test

## Goal

Two things, both on the Rust simulator:

- a way to tell whether one bot plays better than another, with an honest error bar
- a first Rust bot, so the test has something real to measure

Every later step (look-ahead, track plans, a learned model) claims to make the bot stronger,
and this test is how each claim gets checked.

The Ruby bot in `lib/bot.rb` is retired. It is not a reference, and nothing here has to
agree with it. Borrow any idea from it that looks good. It stays only because `bin/play` and
`bin/whatif` use it.

The Ruby learner shows why the test matters. It accepts new weights when they beat the
champion over 36 games by 0.2 points of score share. Over 36 games the standard error of a
win rate is about 8 points, so most new champions win by luck.

## Done when

1. `fairtest` passes its own checks:
   - A bot against itself scores exactly 1/3 with three players and 1/4 with four.
   - Two copies of a bot that differ only in their random salt are equally strong. Over 20
     seeds, their results scatter about as much as the reported standard error says.
   - The report is identical whatever the number of threads.
2. The bot plays only legal moves, and 1,000 of its games pass `bin/oracle check`. Bot games
   reach positions that random play never does, so this tests the simulator further too.
3. A random player wins under 1% of 2,200 games against the finished bot.
4. Every part of the bot's evaluation after the first has won a fair test against the bot
   without it, recorded in `docs/fair-tests.md`. A part that does not win is taken out.
5. The benchmarks below are run and recorded in `docs/benchmarks.md`.

## The fair test

**Bots.** A bot is defined by its code, a weights file and its noise. Nothing about it
changes during a test. Every part of the evaluation has a weight, and a weight of 0 turns
the part off, so a bot without a part is just another weights file. The report names each
bot, plus the git commit (and whether the tree is dirty), so any line in
`docs/fair-tests.md` can be run again. A random player, which picks uniformly among the
legal moves, is also available.

**Deals.** A deal is a setup (major and teleport) plus a seed for the players' random
numbers. Deal `d` uses setup `d mod 10`, cycling through all ten, so setup luck evens out.

**Seats.** To test bot A against bot B with n players, play every deal n times, with A in
each seat in turn and copies of B in the others. This cancels any advantage of seating. A
decision's random numbers come only from the deal, the position number and the player's
salt (0 unless set). So the n games of a deal start the same way and differ only where A
and B choose differently. A bot against itself therefore plays one game n times and scores
exactly 1/n. Giving one copy a different salt makes the games differ while the strength
stays equal, which is how the error bar gets checked.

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

    cargo run --release -p bot --bin fairtest -- --a base --b no-growth --players 3 --deals 734

    A base noise=0   B no-growth noise=0   commit f648559
    3 players, 734 deals, 2202 games, seed 1
    win     35.9% ± 1.0   even 33.3%   by seat 37.1 35.8 34.8
    share   34.6% ± 0.3
    margin  +212 ± 31
    ended   450: 1310  bankrupt: 70  last set: 822   moves 488   stalled deals 0

## The bot

**One move ahead.** For each candidate move, the bot applies it to a copy of the state,
scores the result from the deciding player's point of view, and plays the best. The
candidates are the legal moves. A move with an amount is tried at a few amounts: both ends
and a handful in between. Avoid rules for particular kinds of decision. The exception is a
move whose result only shows later, like a bid, where the other players decide the outcome.
Keep those exceptions few, and say why in a comment.

The reason for this shape: the later steps search ahead, and a search needs a function that
scores a position. The evaluation written here is that function, and step 5's learned model
will replace it. Formulas tied to kinds of decision, as in the Ruby bot, do not fit into a
search.

**Who decides.** In operating rounds the acting entity is a company. Judge from its
president's point of view, including in forced train purchases and bankruptcy.

**The evaluation** is a score in money. A finished game scores actual worth. It is built in
parts, in this order, each with a weight:

1. **Worth.** What `State::worth` counts: cash, shares at market price and privates. This is
   the floor. A bot with only this part rarely sees a reason to act.
2. **Income.** Shares and privates are worth their expected payouts for the rest of the
   game. This needs an estimate of how many operating rounds are left and each company's
   revenue, which is its best run with its current trains.
3. **Train life.** Trains rust as the depot empties, so revenue has a horizon. A company
   that will need a train it cannot afford is a debt of its president, who must pay for it.
4. **Growth.** Track and tokens that raise revenue once the company has longer trains,
   measured as its best run with a longer train than it owns.
5. **Rivals.** Subtract the best rival's score, so that holding back the leader counts.

Add another part only if the bot plays something plainly silly without it, and hold it to
the same test.

**Noise** (optional) multiplies each candidate's score by 1 ± noise, drawn from the
decision's random numbers.

**Ties** go to the first candidate in legal-move order, so the bot is repeatable.

## Easy to get wrong

- The evaluation runs mid-turn: after a lay but before the token and the run, or halfway
  through a stock round. Read revenue from the map as it is, not from the last run.
- A company without trains has no run yet but will buy one. Income must estimate what it
  will earn then, or the bot never starts a company.
- Evaluate the state after `apply` instead of predicting a move's effects. One train
  purchase can change the phase and rust trains all over the table.
- A price reaching 450 ends the game in the middle of a round. A finished game scores
  actual worth, not the estimate.
- Scores are floats. Make sure none is ever NaN, and compare them with a total order.

## Shape of the code

- A new crate, `bot/`, in the workspace, depending on `sim`. Standard library only, as in
  `sim`.
- Plain functions: `evaluate(&State, player, &Weights) -> f64` and
  `choose(&State, &Bot, &mut Rng) -> Move`. The players are an enum with two variants, bot
  and random. There is still no need for a trait.
- Weights are plain text, one `name value` per line, in `bot/weights/`.
- Routing the bot needs, such as a best run with a given set of trains, goes in `sim`'s
  router, next to the best-run search that step 1 already tests.
- A `why` tool prints every candidate and its score at a trace position. It answers "why
  did it do that?".
- `fairtest` lives in `bot/src/bin/`. Use `std::thread::scope` with a shared counter for
  the next game, and store results by game number so the report does not depend on
  scheduling.

## Order of work

Each stage ends with a test that passes and a commit. For bot stages, put the fair-test
result in the commit message.

1. **The fair test, with random players.** Build deals, seats, scoring, statistics and the
   report. Pass the checks in "Done when" item 1, using random players with different salts
   for the scatter check.
2. **The bot's frame.** Add candidates, amounts, one move of look-ahead, the worth-only
   evaluation and the `why` tool. Run 1,000 games through `bin/oracle check`.
3. **The parts**, one at a time. Each gets its own fair test against the bot without it,
   recorded in `docs/fair-tests.md`, and its own commit.
4. **Finish.** Run the random-player check and the benchmarks.

## Benchmarks

Targets are guesses to revise once there is something to measure. For comparison, a Ruby
bot game takes about 1.1 s.

| Benchmark | Target |
|---|---|
| Bot game, three players, start to finish | under 200 ms |
| Bot decision, slowest | under 20 ms |
| Fair test, 2,200 games on 14 cores | under 1 minute |

One move of look-ahead over every tile lay, with a best run per company each time, may miss
these targets. Most moves change only a few companies' revenue, so recompute only theirs.
That speed work comes after the bot works.

## Not in this step

- Searching more than one move ahead.
- Tuning weights automatically, and neural networks.
- Tests that stop early once the answer is clear.
- Any work on the Ruby bot.
- Other 18xx titles.
