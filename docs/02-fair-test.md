# Step 2: a fair test

## Goal

Two things, both on the Rust simulator:

- a way to tell whether one bot plays better than another, with an honest error bar
- a first Rust bot, so the test has something real to measure

Every later step (look-ahead, track plans, a learned model) claims to make the bot stronger,
and this test is how each claim gets checked.

The Ruby bot that came before (`lib/bot.rb`, now deleted; git history has it) is not a
reference, and nothing here has to agree with it. Borrow any idea from it that looks good.

The Ruby learner shows why the test matters. It accepts new weights when they beat the
champion over 36 games by 0.2 points of score share. Over 36 games the standard error of a
win rate is about 8 points, so most new champions win by luck.

Hundreds of finished human games can be fetched from the site. This step uses them for
testing and measurement, but not for training.

## Done when

1. Every human game that the simulator can replay is a trace, and `cargo test --release`
   passes on all of them.
2. `fairtest` passes its own checks:
   - A bot against itself scores exactly 1/3 with three players and 1/4 with four.
   - Two copies of a bot that differ only in their random salt are equally strong. Over 20
     seeds, their results scatter about as much as the reported standard error says.
   - The report is identical whatever the number of threads.
3. The bot plays only legal moves, and 1,000 of its games replay as traces.
4. A random player wins under 1% of 2,200 games against the finished bot.
5. Every part of the bot has won a fair test against the bot without it. That means the
   evaluation's parts after the first, plus the whole-turn search measured against a beam
   of 1. Results go in `docs/fair-tests.md`. A part that does not win is taken out.
6. The two diagnostics on human games, agreement and foresight, are reported in
   `docs/fair-tests.md`.
7. The benchmarks below are run and recorded in `docs/benchmarks.md`.

## Human games

The games are fetched by hand from the site, one JSON file per game, the same as
`games/278947.json`: `games/human/ID.json`. Only finished 1894 games are kept. The raw files
stay out of git, because they hold other players' user names and chat. Commit the list of
ids, `games/human.txt`, so the set can be fetched again. Use the games three ways.

**Traces.** Convert each game with the `import` example into `traces/human.txt.gz`,
committed, a few MB, and replay it in `cargo test` (`docs/human-games.md`). Recorded games
are the best test the simulator has, because people made every move and the site accepted
it. The importer refuses any human move the simulator does not list as legal, and checks
each player's final worth against the site's result.

A game that does not import is a fault to understand before anything else: in the
simulator, in the importer, or a place where the site's engine and the rules part ways
(`docs/engine-quirks.md`). List any game left out, and why, in `docs/human-games.md`.

Name players by seat (A, B, C, D) in the traces. The site's user names are not needed.

**Starting positions.** A fair test can start from positions in human games instead of a
fresh setup. Use the start of a stock or operating round, with the same seat rotation. This
tests play in the kinds of positions people reach, and lets a test focus on one stage of
the game, such as the end.

**Diagnostics.** These are reported, not targets:

- **Agreement:** how often the bot's move matches the human move, overall and for the
  eventual winner's moves. Positions where the bot disagrees with everyone are worth a look
  with `why`.
- **Foresight:** how often the player the evaluation ranks first goes on to win, by stage
  of the game. This measures the evaluation directly, without playing a game. It is also
  the number a learned evaluation (step 3) would try to beat.

## The fair test

**Bots.** A bot is defined by its code, a weights file, its beam width and its noise.
Nothing about it changes during a test. Every part of the evaluation has a weight, and a
weight of 0 turns the part off, so a bot without a part is just another weights file. The
report names each bot, plus the git commit (and whether the tree is dirty), so any line in
`docs/fair-tests.md` can be run again. A random player, which picks uniformly among the
legal moves, is also available.

**Deals.** A deal is a starting position plus a seed for the players' random numbers. A
fresh deal `d` uses setup `d mod 10`, cycling through all ten, so setup luck evens out.
Deals from human games cycle through the chosen positions in the same way.

**Seats.** To test bot A against bot B with n players, play every deal n times, with A in
each seat in turn and copies of B in the others. This cancels any advantage of seating. A
decision's random numbers come only from the deal, the position number and the player's
salt (0 unless set). So the n games of a deal start the same way and differ only where A
and B choose differently. A bot against itself therefore plays one game n times and scores
exactly 1/n. Giving one copy a different salt makes the games differ while the strength
stays equal, which is how the error bar gets checked.

**Fields.** Copies of one bot are the opponent a bot can best foresee: a look-ahead whose
replies are that bot's own choices sees their future exactly, which flatters anything that
assumes it and hides anything built for uncertain opponents. So B can be a field of bots
(`--b X:Y:Z`): the seats A leaves take the field in turn, starting from entry `d` for deal
`d`, so every game of a deal meets the same opponents in the same order and the seat
rotation still cancels out. A field of one is the plain test.

**Settings together.** Parts and settings work through each other: look-ahead lost on the
hand-made evaluation and won on a learned one, and the weights best before a model were not
best after it. To learn what several settings do, alone and together, play every
combination on the same deals with `--per-deal FILE`, and `learn/factorial.py` gives each
setting's effect and each interaction, deal by deal, so that what a deal does to every
combination alike leaves the error bars. Confirm the best combination as usual.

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

**Stalls.** A game stalls if it has no legal moves before its end or reaches 3,000 moves. The whole deal is then dropped, so every
seat stays balanced, and the count is reported. Stalls in more than 1% of deals mean a bug,
not bad luck.

**Repeatable.** The same arguments give the same report, byte for byte, with any number of
threads.

A run, and the layout of its report (the numbers here are made up):

    cargo run --release -p bot --bin fairtest -- --a base --b no-frontier --players 3 --deals 734

    A base beam=8 noise=0   B no-frontier beam=8 noise=0   commit f648559
    3 players, 734 deals, 2202 games, seed 1
    win     35.9% ± 1.0   even 33.3%   by seat 37.1 35.8 34.8
    share   34.6% ± 0.3
    margin  +212 ± 31
    ended   450: 1310  bankrupt: 70  last set: 822   moves 488   stalled deals 0

## The bot

**A whole turn ahead.** A turn is every decision the acting entity makes before another
entity acts, or the game ends:

- in an operating round, a company's lays, token, run, dividend and train purchases,
  including what its president pays in a forced purchase
- in a stock round, a player's sales and purchases
- in the auction, one bid or pass

The bot searches the rest of the current turn and plays the first move of the best
complete turn it finds. This lets it see moves that only pay together: two lays, a lay and
the token it opens, a sale that pays for a purchase, withholding to buy a train.

The search is a beam. At each depth, extend every kept line by each candidate move, score
the new positions, and keep the best `beam` lines. When a line's turn ends, score it as a
complete turn. Complete turns compete only with each other, and the best one wins. Cap
lines at 12 moves. A beam of 1 is plain one-move look-ahead.

The candidates are the legal moves. A move with an amount is tried at a few amounts: both
ends and a handful in between. Avoid rules for particular kinds of decision. The exception
is a move whose result only shows later, like a bid, where the other players decide the
outcome. Keep those exceptions few, and say why in a comment.

The bot keeps no plan between decisions. It searches again at every decision, so it stays
a plain function of the position. That repeats some work, but it is simple.

Scoring positions is what a deeper search needs too. The evaluation written here is that
function, and step 3's learned evaluation will replace it.

**Who decides.** In operating rounds the acting entity is a company. Judge from its
president's point of view.

**The evaluation** is a score in money. A finished game scores actual worth. It is built in
parts, in this order, each with a weight:

1. **Worth.** What `State::worth` counts: cash, shares at market price and privates. This is
   the floor. A bot with only this part rarely sees a reason to act.
2. **Income.** Shares and privates are worth their expected payouts for the rest of the
   game. This needs an estimate of how many operating rounds are left and each company's
   revenue, which is its best run with its current trains.
3. **Train life.** Trains rust as the depot empties, so revenue has a horizon. A company
   that will need a train it cannot afford is a debt of its president, who must pay for it.
   Follow the company to the end of the game: whenever it is left without a train it buys
   the one on sale then, which rusts in its turn. Its cash carries through, with the share
   of revenue it keeps. Stopping after one replacement made a train bought later look like
   it never rusts, so owning a train now always looked worse than waiting.
4. **Price.** Shares are worth the price their company is heading for. Play the market
   forward on a copy for the operating rounds left: a floated company that has a train, or
   the cash for one, pays and moves right, and one that has neither withholds and moves
   left. At each stock round's end, sold-out companies rise. A price reaching 450 stops it.
   Without this part, bots that valued income rushed a price to 450 and ended the game
   before anyone else's income counted.
5. **Growth.** Track and tokens that raise revenue once the company has longer trains,
   measured as its best run with a longer train than it owns.
6. **Frontier.** The value of places a company's loose track ends point at but do not reach
   yet: what is there (an offboard, a city, a town), less the cost of building there. Only
   the best few count. Without this part, track built toward a city two lays away scores
   nothing, and a whole turn of search cannot see a turn ahead. Start with the hexes next to
   loose ends (`State::frontier`). Look further only if a fair test says it helps.
7. **Rivals.** Subtract the best rival's score, so that holding back the leader counts.

Add another part only if the bot plays something plainly silly without it, and hold it to
the same test.

**Noise** multiplies each complete turn's score by 1 ± noise, drawn from the decision's
random numbers. The default is 0.002, enough to break near-ties. A bot without noise plays
the same game from the same start every time, and fresh starts come in only ten setups, so
the fair test reports how many deals differ and warns when some repeat.

**Ties** go to the line whose moves come first in legal-move order, so the bot is
repeatable.

## Easy to get wrong

- A turn ends when the acting entity changes. That includes decisions that interrupt a
  turn, such as the other companies choosing sides of a split city at the end of a turn.
- The beam scores unfinished lines too, after a sale but before the purchase it pays for,
  or after a lay but before its token. A first move that looks poor alone survives only if
  it makes the beam. That is why the beam is wider than 1, and why the frontier part
  matters.
- A company without trains has no run yet but will buy one. Income must estimate what it
  will earn then, or the bot never starts a company.
- A company's treasury does not count toward anyone's worth at the end. Money spent on track
  or tokens is money that cannot buy a train, and the train-life part must make that cost
  visible, or the bot will spend freely.
- Evaluate the state after `apply` instead of predicting a move's effects. One train
  purchase can change the phase and rust trains all over the table.
- A price reaching 450 ends the game in the middle of a round. A finished game scores
  actual worth, not the estimate.
- Scores are floats. Make sure none is ever NaN, and compare them with a total order.
- How many operating rounds are left comes from the position the search starts at, not
  from each position it scores. One turn's train purchases do not set the game's pace;
  everyone's do. Counted per position, each train bought shortened the game for all of the
  buyer's income, every bot waited for the others to buy, and games stayed in Yellow until
  a stock price reached 450. A position whose end is fixed, by Purple, counts that.
- The engine lets a company buy a train from any other company at any price, because the
  seller's agreement happens outside it. No player here buys from a company another
  player runs: with nobody to refuse, companies passed their trains around for 1 F, ran
  them for every company each round, and never bought from the depot. The simulator still
  offers the move, since the rules allow it with the seller's agreement; the players leave
  it out.
- Trades between companies that one player runs are allowed, but a company can buy trains
  only after it runs, so a seller left without a train misses its next run. Each position
  assumed the bare company would buy from the depot next, so the bots took each other's
  trains back and forth until neither ever ran: 70 such trades a game, against 5 in human
  games. People trade between their own companies in desperation, when the buyer has no
  train and its treasury cannot pay for one, or to open a slot, when the seller is at its
  train limit and wants a newer train. The players trade only then.
- A company may buy a private from a player in Green, Blue and Brown, again at a price both
  agree (rules 11.2). In 187 human games, 935 privates went to companies, every one to a
  company its seller runs, at about twice face. The players buy only those.
- Once the cheapest private has sold, nothing in the rules ends a round of passes in the
  auction: the privates pay out and the auction goes on (rules 5.1, and the engine's
  `WaterfallAuction#all_passed!`). A bot that values nothing it could buy passes forever.
  That is the bot's fault, not the rules', so whoever's privates pay least, of those who
  can afford the cheapest, buys it rather than pass (`bot/src/auction.rs`).
- Searched like other moves, a bid looks won the moment it is made, and a pass costs
  nothing while every round of passes pays the owners. The bots bid SQG to 445, against
  90 in human games, and one seat almost never won. The auction has its own policy
  (`bot/src/auction.rs`; docs/fair-tests.md, "The auction").

## Shape of the code

- A new crate, `bot/`, in the workspace, depending on `sim`. Standard library only, as in
  `sim`.
- Plain functions: `evaluate(&State, player, &Weights) -> f64` and
  `choose(&State, &Bot, &mut Rng) -> Move`. The players are an enum with two variants, bot
  and random. There is still no need for a trait.
- Weights are plain text, one `name value` per line, in `bot/weights/`.
- Routing the bot needs, such as a best run with a given set of trains and the frontier,
  goes in `sim`'s router, next to the best-run search that step 1 already tests.
- The search scores many positions that differ from their parent by one move, and most
  moves change only a few companies' revenue. Recompute only theirs. This is part of the
  design, not later speed work, because the search costs several times what one move of
  look-ahead does.
- A `why` tool prints the lines the search kept at a trace position, each with its score
  broken down by part. It answers "why did it do that?".
- `fairtest` lives in `bot/src/bin/`. Use `std::thread::scope` with a shared counter for
  the next game, and store results by game number so the report does not depend on
  scheduling.

## Order of work

Each stage ends with a test that passes and a commit. For bot stages, put the fair-test
result in the commit message.

1. **Human games.** Convert the fetched games to `traces/human.txt.gz` and replay them in
   `cargo test`. Any fault found here is a step 1 fault, fixed the step 1
   way.
2. **The fair test, with random players.** Build deals (fresh and from human games), seats,
   scoring, statistics and the report. Pass the checks in "Done when" item 2, using random
   players with different salts for the scatter check.
3. **The bot's frame.** Add candidates, amounts, the whole-turn beam, the worth-only
   evaluation and the `why` tool. Write 1,000 bot games as traces with `botgames`.
4. **The parts**, one at a time. Each gets its own fair test against the bot without it,
   recorded in `docs/fair-tests.md`, and its own commit. Once all the parts are in, test the
   beam against a beam of 1, and pick the width the fair test supports.
5. **Finish.** Run the diagnostics on human games, the random-player check and the
   benchmarks.

## Benchmarks

Targets are guesses to revise once there is something to measure. For comparison, a Ruby
bot game takes about 1.1 s.

| Benchmark | Target |
|---|---|
| Evaluation of one position, after a one-move change | under 50 µs |
| Bot decision at the start of an operating turn, slowest | under 100 ms |
| Bot game, three players, start to finish | under 2 s |
| Fair test, 2,200 games on 14 cores | under 5 minutes |

The beam width trades speed for strength. The fair test decides which width is worth it.

## Not in this step

- Searching past the end of the turn, which includes the other players' replies. That is
  where most stock-round tricks live, and it is step 4.
- Track plans over several turns (step 5).
- Learning from human games or self-play: tuning weights automatically, imitation, and
  neural networks. That is step 3.
- Tests that stop early once the answer is clear.
- Any work on the Ruby bot.
- Other 18xx titles.
