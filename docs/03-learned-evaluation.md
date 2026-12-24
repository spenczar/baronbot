# Step 3: a learned evaluation

## Goal

An evaluation learned from how games end, to replace the hand-made one: given any
position, each player's expected share of the final worth.

The hand-made evaluation has run out of road (`docs/fair-tests.md`). It was built and
tested for one moment, the end of the bot's own turn. Every part added since, train life,
price, growth and frontier, failed to beat the bot without it, and look-ahead lost at
every depth, because positions a few turns on are where the formula is weakest. A model
trained on outcomes judges any position, mid-round included, by what actually followed
positions like it. It is also the judge that look-ahead (step 4) needs.

Fair tests stay the final word. A learned evaluation counts as better only once it wins
one against `base`.

## Done when

1. **Step 2 is finished.** Its last two items: agreement and foresight on the human games
   for `base`, in `docs/fair-tests.md`, and the bot benchmarks in `docs/benchmarks.md`.
   Foresight is this step's yardstick.
2. A `positions` tool writes training data from games, repeatably from a seed: features of
   sampled positions and how each game ended.
3. **Stage A**, the current parts' weights fitted to outcomes, has its foresight reported
   and a fair test against `base`.
4. **Stage B**, a small network, beats `base` in a fair test by at least two standard
   errors, and foresees the human games better than `base` does.
5. Scoring one position with the network stays within the benchmark for an evaluation.
6. Training is repeatable: the same data and seed give the same model, byte for byte.

## The data

**Games.** Self-play by `base` from fresh setups and from human-game starts
(`botgames`), with some exploration so the data covers more than the bot's own habits: a
share of decisions, say 5%, made by a random legal move, with the game played on by the
bot. Twenty thousand games take under half an hour at today's fair-test speed.

**Positions.** Consecutive positions are near-copies, so sample: a few per turn, mid-turn
included, since the search scores mid-turn positions too. Each sample records its
features, the decider, and the game's result: each player's final worth.

**Human games** are held out. They measure the model; whether they also train it is an
open question (below), since 187 games are few outcomes.

Split by game, never by position, so no game is in both training and test.

## The target

Each player's share of the final worth, summing to 1 across players. It is smoother than
who won, and it fits three and four players alike. Foresight still reports how often the
player predicted first goes on to win.

The bot's score for a position is its own predicted share less the best rival's, the
learned form of `worth` plus `rivals`. A finished game scores actual worth, as now.

## The features

Everything is from the point of view of the decider, then the other players in seat order
after them.

- **Per player:** cash, worth, certificates, shares held in each company, presidencies,
  privates.
- **Per company:** price and where it sits on the market, treasury, trains by kind, tokens
  placed, floated and operated, shares in the IPO and the pool, and its best run now and
  with the next longer train (from the router, as the evaluation's parts already compute).
- **The game:** phase, trains left in the depot by kind, round and operating round, the
  operating rounds left as `horizon` guesses, three or four players.
- **The hand-made parts' values for each player:** worth, income, train life, price,
  growth, frontier. They give the model a running start.

No raw map. The runs carry what the track is worth. Adding the map is a later question,
if foresight says something is missing.

## The models

**Stage A: fit what we have.** A linear model over each player's part values, softmaxed
across players, fitted to the shares. It tests the whole pipeline, data to fair test, on
something small enough to inspect. Its weights may beat the hand-set ones.

**Stage B: a small network.** One network scores each player from that player's features,
the other players' features summed, and the game's features. A softmax across players
turns the scores into shares. Sharing the network across players handles three and four
players with one model, and keeps it small: two hidden layers of 64, a few tens of
thousands of weights.

**Stage C, if B wins:** play new self-play games with the learned bot, train again, and
fair-test each generation against the last.

## Easy to get wrong

- **The search scores positions the bot would never play into**, after every candidate
  move, bad ones included. A model that has only seen the bot's own games may misjudge a
  blunder. That is what the exploration in the data is for.
- **Outcomes are noisy.** One game's ending is a weak label for an early position. It
  takes many games; replaying some positions several times with different salts gives a
  steadier label where it matters.
- **Correlated positions.** Splitting by position would test the model on games it trained
  on, and its foresight would look far better than it is.
- **The decider matters.** The same position is better for whoever moves next in some
  rounds, so the features say who that is.
- **Self-play learns the bots' habits.** Bot games end at 450 two times in three, where
  people's end in Purple. Foresight on the human games is the check that the model has not
  learned only that.

## Shape of the code

Standard library only in the `bot` library, as before.

- `bot/src/features.rs`: a position and a decider to a feature vector per player.
- `bot/src/net.rs`: the model, read from a text file of weights, as plain functions.
- `bot/src/bin/positions.rs`: traces to training data.
- `bot/src/bin/train.rs`: fits a model and writes its weights, with progress and the
  held-out foresight.
- A weights file can name a model, for example `model bot/models/b1.txt`, and the
  evaluation uses it in place of the parts.

## Not in this step

- Look-ahead (step 4) and track plans (step 5).
- A move-choosing network that steers the search.
- Tuning the remaining settings with the league (`docs/league.md`).

## Open questions

1. Train in Rust with the standard library, which keeps one language and makes training
   repeatable, or in Python with a machine-learning library, which iterates faster but
   adds a toolchain? Either way the bot runs the model in Rust.
2. Should the human games also train the model, or only test it?
