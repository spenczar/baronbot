# A league for tuning the bot

## Goal

A tool, `league`, that tunes the bot's weights and settings against a population of bots
instead of one opponent, and hands back a champion for an ordinary fair test.

The fair test plays one bot against copies of another, which rewards whatever exploits that
one opponent. The cash rate showed it (`docs/fair-tests.md`, "The auction"): against a
field of `cash_rate=0`, 0.5 won 46.9% ± 1.1 and 2 won only 43.5% ± 1.0, yet nothing beats
a field of 2, and 0.5 against it is level (33.4%). That answer took testing rates against
several fields by hand. The league does the same search for every gene at once. It looks
for a bot that no other bot beats when it is the field, and that beats a field of `base`.

The project's rule stands: a champion becomes `base` only after it wins a normal fair test
against `base`.

## Done when

1. `fairtest` reports are byte-identical after the changes to `bot/src/fair.rs` below, and
   `bot/tests/fair.rs` passes.
2. With the auction's margins made settings, a fair test at their defaults is
   byte-identical too.
3. The search, with no games, finds the low point of a bowl in 11 genes: within 0.01 range
   units on 10 seeds without noise, and from a start 0.4 away and 6 points worse, with 4
   points of noise per candidate, within 0.25 on average after 40 generations.
4. On a tiny league of beam-1 bots, the log and state are the same with any number of
   threads, and a run stopped after generation 2 and resumed ends the same as 4 generations
   straight.
5. **Recovery.** Islands started around `base,income=0.25,rivals=0.25` run 20 generations.
   The champion beats that start by at least 10 points in a 734-deal fair test, and its
   income and rivals weights have at least doubled. This shows the search climbs.
6. **A full run**, 60 generations with three players. Its champion
   - beats a field of `base`: `fairtest --a CHAMPION --b base` is above even by two
     standard errors
   - is beaten by no single bot: every hall member and every bot of the held-out panel, as
     A against copies of the champion, scores no more than two standard errors above even
     (200 deals each; rerun any above even at 734)
   - heads the final hall table, where later entries generally lead earlier ones: progress,
     not a cycle.
7. Results go in `docs/fair-tests.md`, speeds in `docs/benchmarks.md`.

The held-out panel is bots the league never meets: `base,cash_rate=0.5`,
`base,margin_lo=0,margin_hi=0.1` (an overbidder), `base,rivals=0.5`, `base,income=1.5`,
`base,train_rate=4` and `base,beam=4`.

## The genome

A league bot is `base` with its genes changed. The genes are the part weights and settings
of `bot/src/eval.rs` (`PARTS`, `SETTINGS`), plus the auction's margin:

| Gene | What it is | Base | Range |
|---|---|---|---|
| `income`, `train_life`, `price`, `growth`, `frontier` | parts | 1, 0, 0, 0, 0 | 0 to 2 |
| `rivals` | part | 1 | 0 to 1.5 |
| `pay_rate` | share of operating rounds a company pays | 0.8 | 0.4 to 1 |
| `train_rate` | trains bought per operating round: the game's pace | 2.5 | 1 to 5 |
| `cash_rate` | what auction cash would earn in first-round shares | 2 | 0 to 4 |
| `margin_lo`, `margin_hi` | share of a private's worth a bidder keeps back | 0.05, 0.35 | 0 to 0.6 |

Train life and price lost their fair tests as whole parts, but a smaller weight might win.
Growth and frontier join once `evaluate` uses them; until then leave them out with
`--genes`, since a gene that changes nothing wanders and dilutes the search.

`MARGIN` in `bot/src/auction.rs` becomes the settings `margin_lo` and `margin_hi`, with
today's values as defaults. The draw stays `lo + (hi - lo) × u`, which lies between them
whichever is larger, so the two need no order.

Not genes: `worth` stays 1, because it sets the unit, money, and the auction compares values
with prices in F. Beam stays 8: it is a cost, not a judgment, and beams of 4, 8 and 16 are
level, so a gene for it would only buy strength with time. Noise stays 0.002 and salt 0.
`PAR_GUESS` and `NEW_COMPANY_REVENUE` stay fixed for now (open questions).

The search works in range units: each gene scaled so its range is 0 to 1.

## The search

**CMA-ES, on islands.** Each island runs its own CMA-ES, an evolution strategy: each
generation draws candidates from a normal distribution around a mean, and the better half,
by rank, moves the mean and reshapes the distribution. It is the genetic idea in the form
that suits a short list of numbers. It needs only the candidates' order, which is what
tables of three or four give, never a number per bot. It learns which genes move together:
`cash_rate` and the margins both set what a bot bids, `income` and `pay_rate` both scale
payouts. And its few settings have standard defaults (Hansen's tutorial).

A plain genetic algorithm mostly averages real genes when it crosses them, keeps its
luckiest winners, and has more knobs. SPSA, as in fishtest, follows one point with gains
that need tuning; it is the fallback if CMA-ES stalls, and fits the same tables, with θ+
and θ− as the two candidates at a table. Genetic programming, evolving the evaluation's form
rather than its numbers, is a far larger search and not this step.

**Islands.** Three main islands and an exploiter. Island 1 and the exploiter start at
`base`; islands 2 and 3 at random points within 0.25 range units of it, so their lineages
start apart. All start with a step of 0.15. Main islands never share a table. They meet through the hall of fame,
which the best of them joins at each re-competition, and in the re-competitions: lineages
that grow apart and then compete again.

**A generation.** Each island draws 24 candidates and 44 slots, each slot an elder from the
hall and a starting position. For each slot the candidates are paired at random, and each
pair sits with the slot's elder. Every table is played from every rotation, so each bot sits
in each seat once, with the cyclic order drawn afresh per table. Each table has its own deal
seed, which its rotations share, as in the fair test. A candidate plays 132 games, beside a
random sibling at each of 44 tables. All of an island's candidates meet the same elders at
the same starts, so their results compare fairly. That is 528 tables and 1,584 games an
island; all islands' games go to the threads as one batch, so no core waits.

**How many games.** 132 games give a candidate an error of about 4 points, more than most
candidates differ by late in a run. That is fine: the mean moves by the ranks of the better
12, which averages their noise, and over generations it draws on far more games than any
candidate plays. A rough model of this search (a bowl in 11 genes, this much noise, a start
6 points below the best) favored more candidates with fewer games at equal cost: 24 of 132
games ended about 1 point from the best after 40 generations, 12 of 264 about 1.7. The log
reports each island's **signal**, the rank correlation of its candidates' results on odd
and even slots. Near 0, the island has narrowed to what its games can tell apart.

**Updating.** CMA-ES's default rates for 11 genes and 24 candidates (μ = 12, weights by
rank). A candidate drawn outside a range plays at the nearest end, ranks with a penalty of
its squared distance outside (range units, counted as win share), and updates the
distribution with the value drawn, which keeps the mean inside. Ties go to worth share, then
to the candidate's number.

## Scoring

**Fitness is win share**, as in the fair test: highest worth wins, ties split. A
candidate's results are averaged over a table's rotations first, then over its tables. A
table with a stalled game counts as a loss for every candidate at it: dropping it, as the
fair test does, would hide a gene that stalls games. Worth share and margin are logged, not
ranked. Finishing order is not used: second place is not what anyone plays for, and with
the rivals part a bot may rightly give up second to hold back the leader.

**No rating model.** Plackett–Luce and Bradley–Terry exist to compare players who met
different opponents. Every comparison here is between bots that played the same lineups at
the same starts: an island's candidates within a generation, the contestants of a
re-competition. Raw win share compares them fairly, with the fair test's error bar. If a
later design draws unbalanced tables, fit Plackett–Luce then.

**Re-competition.** Every 5 generations and after the last, the three main islands' means,
the exploiter's mean and `base` play the same 300 lineups, each a start (drawn as for slots)
and two hall members (three with four players), from every rotation. Report each one's win
share ± SE, and take differences lineup by lineup, which shrinks their error bars. Then:

- **Hall.** The best main island's mean joins, unless every gene is within 0.05 of a
  member's.
- **Migration.** If the worst main island trails the best by more than two standard
  errors, it takes the best's mean, keeps its own step, and resets its covariance and
  paths. At most one migration each time; islands within the noise keep their lineage.
- **Exploiter.** Its mean plays 200 lineups of the main means. Above even by two standard
  errors, it joins the hall as an exploiter and its island restarts at `base`.
- **Champion.** The best main island's mean is written to `champion.txt`.

**Hall of fame.** It starts with bots the fair tests have measured: `base`,
`base,cash_rate=0`, `base,train_life=1`, `base,price=1`. Members never leave, so the islands
keep meeting old styles and cannot forget how to beat them. Elders are drawn uniformly. If
an island keeps losing to one old member, try AlphaStar's prioritized fictitious self-play,
which draws more often the members an island loses to.

**The exploiter** is an island whose candidates each sit alone against two of the main
islands' current means (three with four players): the same 22 lineups for all, from every
rotation, 1,584 games. Its only aim is to beat the leaders, as `cash_rate=0.5` beat a field
of 0. Once it does, the hall makes every island answer it, which is how AlphaStar's league
kept out of rock-paper-scissors cycles. It is never the champion. If it never succeeds, that
is evidence the islands are hard to exploit.

**The champion is a mean, never a candidate.** The best of 24 noisy candidates won partly by
luck, as most of the Ruby learner's champions did. A mean pools the ranks of every
generation, and its re-competition score comes from fresh deals.

## Human games

Self-play will not learn the human train rush unless the rush pays against bots. The human
games (`traces/human.txt.gz`) anchor the league without becoming training data, which is
step 3:

- **Starts.** One slot in four starts at a human position: the start of a stock round, SR2
  to SR5, in a game with the run's player count. The rest are fresh setups, cycling through
  the ten. `--human 0` turns this off.
- **Diagnostics.** Each re-competition logs the agreement and foresight of every main mean
  and `base` on the human games (`docs/02-fair-test.md`, "Diagnostics"), and how its games
  ended: 450, bankruptcy or the last set. A champion that gains wins while losing foresight,
  or ends ever more games at 450 where people reach Purple, is learning bot tricks. Step 2
  has yet to build the two diagnostics; the league calls them as library functions.

## Three and four players

A run uses one player count, `--players 3` (the default) or `4`. With four, a table seats
two candidates and two elders and is played from 4 rotations: 2,112 games an island, 176 a
candidate. Human starts come from games with that count (88 with three players, 99 with
four). A three-player champion also gets a four-player fair test against `base`, reported
but not required.

## Repeatable and resumable

A run is a function of its options, its seed (`--seed`, default 1) and the code. Every
random draw comes from `mix` of the seed with what it is for, such as (generation, island)
for candidates, (generation, island, slot) for a slot, and (generation, island, slot, pair)
for a deal; nothing draws from a shared stream. Games are numbered and stored by number, as
in `fair.rs`, so threads change nothing.

After each generation the tool writes `state.txt` (to a temporary file, then renamed): the
options, genes and ranges, the commit, the generation reached, each island's mean, step,
covariance and paths, the hall, the weights used as `base`, the champion and the log's
length. Floats use Rust's default format, which reads back exactly. Running the same
command again resumes: the log is cut back to the last finished generation, and the
unfinished one replays from its start, so the run goes on exactly as if it never stopped. A
resume with other options or at another commit is refused without `--force`, because the
bots would not be the same bots.

## Output

A run lives in `runs/league/NAME/`, ignored by git: `log.txt`, `state.txt`, `champion.txt`
and `hall/NN.txt`, all weights files except the first two. Genes in them are rounded to two
decimals, finer than the search can tell apart, and hall members play with the rounded
genes. The champion file's comments name the run, commit, island and generation.

    cargo run --release -p bot --bin league -- --name dec24 --generations 60
    target/release/fairtest --a runs/league/dec24/champion.txt --b base

A champion that wins is copied into `bot/weights/` in a commit that quotes the fair test.
The log, with made-up numbers:

    league dec24   3 players   seed 1   commit 1a2b3c4
    3 islands and an exploiter, 24 candidates, 44 slots, re-competition every 5 generations

    generation 15   6336 games   stalled tables 1   5m12s
      island 1   step 0.09  signal 0.41  income 1.18 train_life 0.31 price 0.05 rivals 0.88
                 pay_rate 0.77 train_rate 2.9 cash_rate 1.6 margin 0.08-0.29
      island 2   step 0.11  signal 0.35  ...

    re-competition after generation 15   4500 games, 300 lineups from a hall of 6
                 win            share   450/bankrupt/last set   agreement  foresight
      island 1   36.9% ± 1.5    34.0%   61/9/30%                29.8%      61.2%
      island 2   35.1% ± 1.5    33.6%   66/8/26%                29.1%      60.4%
      island 3   31.0% ± 1.4    33.1%   72/7/21%                28.0%      59.9%
      exploiter  33.8% ± 1.5    33.2%
      base       30.2% ± 1.4    32.8%   80/6/14%                27.5%      58.9%
      hall: island 1 joins as 06
      migration: island 3 takes island 1's mean (5.9 points behind ± 2.1)
      exploiter against the islands 35.0% ± 1.9: not yet
      champion: island 1 after generation 15

At the end the log adds the hall table: every member and the champion play the same 200
lineups drawn from the hall, listed in the order they joined.

## Cost

`docs/benchmarks.md` records 147 s for a 2,202-game fair test on 14 cores (8bf8346), and
recent fair tests take 75 to 150 s: 15 to 29 three-player games a second. Bots with train
life, growth or frontier on evaluate more per position, so plan on the slow end.

| Work | Games | Time |
|---|---|---|
| A generation: 4 islands of 1,584 | 6,336 | 3½ to 7 minutes |
| A re-competition: 5 × 900, the exploiter's 600, diagnostics | 5,100 | 4 to 7 minutes |
| 60 generations, 12 re-competitions and the hall table | about 455,000 | 4½ to 8½ hours |
| The recovery run, 20 generations | about 150,000 | 1½ to 3 hours |
| The acceptance fair tests | about 15,000 | 10 to 20 minutes |

A full run is an overnight job; `--candidates 12 --slots 22` costs a quarter, for trying
things. Four-player games are untimed: time them first. A generation has a third more games
and each is longer, so plan on 1.5 to 2 times the cost, or 40 generations.

## Shape of the code

- **`bot/src/fair.rs`** already has what the league needs: `play` takes any seating, and
  `deal_seed`, `decision_rng`, the scoring and the stall rule carry over. The thread pool
  sits inside `run` and knows only A against copies of B. Split it out as a function that
  plays a list of numbered seatings (a start, a deal seed, which player sits where) and
  returns the games in order. `run` builds A's rotations and calls it with the same deal
  seeds, so its report does not change. Add a helper for a lineup's rotations, and make
  `result` and `Stat` public. `fairtest` does not change: adoption is the same test as ever.
- **`bot/src/eval.rs`** gains `margin_lo` and `margin_hi` in `SETTINGS`, which `auction.rs`
  reads instead of `MARGIN`, and a function that writes `Weights` as a weights file.
- **`bot/src/cmaes.rs`**: CMA-ES as plain functions over a struct (mean, step, covariance,
  paths), a symmetric eigendecomposition by Jacobi rotations, and the state as text.
- **`bot/src/league.rs`**: the gene table, a `Player` from genes, drawing slots, lineups and
  seatings, scoring, the hall, re-competitions and the state file. In the library, so tests
  reach it. A test checks the gene table against `PARTS` and `SETTINGS`.
- **`bot/src/bin/league.rs`**: options, the run directory, the log, the loop.

No traits: a genome is a list of numbers and a bot is a `Player`. Standard library only.

## Easy to get wrong

- An island with no elder at its tables tunes itself to beat its siblings, the fair test's
  flaw again.
- Rotations keep a lineup's cyclic order. Draw it afresh per table, or a bot always sits
  after the same one.
- Fair-test the rounded champion file, which is the bot that gets adopted.
- `base` changes when a champion is adopted. A run keeps the `base` it started with.

## Order of work

Each stage ends with a test that passes and a commit.

1. **Groundwork.** Split out the fair test's pool, make the margins settings, add the
   weights writer; check fair-test reports are byte-identical. Time four-player games.
2. **CMA-ES**, with the bowl tests.
3. **One island**: slots, tables, scoring, the log, state and resuming, with the checks of
   "Done when" item 4.
4. **The league**: islands, hall, re-competitions, migration, exploiter, human starts and
   diagnostics.
5. **Recovery**, run and recorded.
6. **A full run** and the acceptance fair tests. Adopt the champion only if it beats `base`.

## Not in this step

- Evolving the evaluation's form: new parts or formulas. The genome is numbers.
- Training on human games, such as agreement or foresight in the fitness (step 3).
- Learned evaluations and neural networks.
- Evolving beam width or noise.
- Stopping a generation early once its ranking is clear.
- Runs spread over several machines.

## Open questions

1. **Player counts.** One weights file for three and four players, or one each? This
   design tunes at three and only reports four. Two files would need `Player::parse` to
   pick by player count.
2. **Human games in the fitness.** Agreement or foresight would pull the bots toward human
   play, the train rush included, but that is training on human games, which the road map
   leaves to step 3.
3. **Beam.** Run the league at beam 4 and adopt at 8? The fair tests put 4 level with 8,
   and it would likely cut a run by a third to a half, at the cost of tuning a slightly
   different bot.
4. **Budget.** Is an overnight run of 60 generations the right size, and is the exploiter
   worth a quarter of it?
5. **Ranges.** May `rivals` exceed 1, caring more about the leader's score than one's own?
   Is 4 high enough for `cash_rate`?
6. **Fixed guesses.** Should `PAR_GUESS` and `NEW_COMPANY_REVENUE` become genes?
   `PAR_GUESS` sets what the Nord share and a major's certificate add to a private's worth
   in the auction, and at a cash rate of 2 the Nord minor still goes for 198 where people
   pay 169.
