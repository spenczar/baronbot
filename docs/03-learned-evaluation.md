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
6. Training is repeatable: the same data and seed give the same model on the same machine,
   and Rust and Python score the same positions alike.

## The data

**Games.** Self-play by `base` from fresh setups and from human-game starts
(`botgames`), with some exploration so the data covers more than the bot's own habits: a
share of decisions, say 5%, made by a random legal move, with the game played on by the
bot. Twenty thousand games take under half an hour at today's fair-test speed.

**Positions.** Consecutive positions are near-copies, so sample: a few per turn, mid-turn
included, since the search scores mid-turn positions too. Each sample records its
features, the decider, and the game's result: each player's final worth.

**Human games** are held out, all of them, to test foresight on. A model trained on them,
weighted up since self-play outnumbers them a hundred to one, learned those 150 games by
heart and foresaw the others worse. `--human-weight` still trains on all but the 37 in
`games/human-test.txt`.

Split by game, never by position, so no game is in both training and test. Self-play
games go to training, to choosing the epoch, or to test by a hash of their number in
their file: bot games take setups from a trace in turn, so every tenth game by number was
every tenth setup, and that test set had no four-player games.

## The target

Each player's share of the final worth, summing to 1 across players. It is smoother than
who won, and it fits three and four players alike. Foresight still reports how often the
player predicted first goes on to win.

The bot's score for a position is its own predicted share less the best rival's, the
learned form of `worth` plus `rivals`. A finished game scores actual worth, as now.

**Judged from the root.** A search judges every position as from where it started, as the
hand-made evaluation already does with its horizon (`eval::horizon`): the operating rounds
left, and the weights the model's gate gives the parts, both come from the root. Judged at
each position, a model can be fooled by the bot's own moves. A bot that was behind ran its
trains for nothing, because a game with little revenue looks young, and in a young game
the model doubted everyone's lead, its rival's too.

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

On its own it lost nine games in ten to `base`, choosing blunders it had never seen. So a
player's score is their hand-made parts weighted, plus the network's correction: the
parts keep the score's sense of what each move does. A gate, a smaller network over the
game's features, sets the weights, so they can change with the stage of the game.

**Stage C:** play new games with the learned bot, train again, and fair-test each
generation against `base` and the last. The newest model plays against `base` and the
model before it, not only against itself: a blunder every seat makes costs no seat
anything, so games among copies cannot show it. `learn/generation.sh` runs one
generation.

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

Training is in Python with PyTorch, which iterates fast and can use the machine's GPU. The
bot runs the model in Rust, standard library only in the `bot` library as before, so
Python is needed only to train.

- `bot/src/features.rs`: a position and a decider to a feature vector per player. Python
  never computes features; it reads what Rust wrote, so training and play see the same
  numbers.
- `bot/src/bin/positions.rs`: traces to training data, as little-endian `f32` arrays
  with a short text header naming the features. Since December 26, 2026 the arrays are
  stored a column at a time and compressed with the `zstd` command (`bot/src/columns.rs`,
  `brew install zstd`), about ten times smaller than records one after another, which
  `learn/data.py` still reads; `learn/pack.py` converts the plain files.
- `learn/`: a small Python project managed with `uv`, its versions pinned in a lock file.
  `stage_a.py` and `stage_b.py` fit the two stages and write their weights as text, with
  progress and the held-out foresight; `generation.sh` runs one generation of stage C; and
  `netcheck.py` compares Rust's scores with PyTorch's. Fixed seeds and PyTorch's
  deterministic mode make a run repeatable on the same machine.
- `bot/src/net.rs`: the model, read from that text file, as plain functions.
- A weights file can name a model, `model c0` for `bot/models/c0.txt`, and the evaluation
  uses it in place of the parts. The file's other weights still value the privates in the
  auction (`auction.rs`).
- A test checks that Rust and Python score a handful of positions the same, to within
  rounding.

## Not in this step

- Look-ahead (step 4) and track plans (step 5).
- A move-choosing network that steers the search.
- Tuning the remaining settings with the league (`docs/league.md`).

## Decided

- Training in Python with PyTorch; the bot runs the model in Rust.
- The human games test the model and do not train it.
- Stage C matters more than a stage B that beats `base` on `base`'s own games: the model's
  blunders are best taught by games that punish them.
