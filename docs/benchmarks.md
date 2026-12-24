# Benchmarks

The benchmarks from `docs/01-simulator.md`, measured with

    cargo run --release --example bench

on an Apple M4 Pro, idle, with rustc 1.100.1. One core; nothing runs in parallel. The
first Rust column is from when the simulator first passed every trace; the second, with
faster routes and no copy of the engine's graph caches; the last is now, after the work to
speed up the bot (below).

| Benchmark | Ruby | Target | Rust, first | Rust, no caches | Rust, now |
|---|---|---|---|---|---|
| Copy a position | 0.3 s | under 1 µs | 52 ns | 45 ns | 49 ns |
| Best run for one company, late game | 3 ms | under 50 µs | 26 µs | 16 µs | 5.6 µs |
| All legal moves, average | not measured | under 20 µs | 4.0 µs | 3.5 µs | 2.7 µs |
| Random game, start to finish | about 3 s with the oracle's checks | under 10 ms | 1.7 ms | 1.56 ms | 1.29 ms |

Dropping the cache copy, measured against the commit before it, three runs each: copies
went from 55 to 45 ns (`State` from 3,068 to 2,784 bytes) and random games from 1.60 to
1.56 ms. Legal moves went from 3.42 to 3.53 µs, because the token and route steps now walk
the graph where the old code reused a cached answer.

Speeding up the bot, measured against the commit before it, three runs each, taken in
turn: best runs went from 16.5 to 5.6 µs, legal moves from 3.65 to 2.67 µs and random games
from 1.61 to 1.29 ms; copies stayed at 49 ns. Routes gained from a table of every tile's
paths at every rotation, worked out once; from finding chains only from the nodes a route
reaches; from scoring each route from running totals as it grows; and from a quicker hash
for sets of hexsides. Legal moves and random games gained mostly from a cache, outside
`State`, of the last eight graphs found on each thread: playing one move walks the same
company's graph several times over. The cache compares the whole map, track and tokens,
before it answers, so it is never stale.

What each one measures:

- **Copy a position.** `State` is a flat `Copy` struct of 2,784 bytes, so a copy is one
  memcpy.
- **Best run.** `State::best_revenue` for the operating company at every `run` in the last
  third of the 120 random games in `traces/random.txt.gz`: 2,619 positions. The route finder
  has a long tail: the slowest of these takes about 0.24 ms.
- **All legal moves.** `State::legal` at all 85,008 positions of those random games.
- **Random game.** 200 games of random legal moves from the start, listing the legal moves
  and playing one at every step, as the `selfplay` example does. They average 913 moves.

No optimization was needed to meet these targets. What there is came from speeding up the
bot.

## D trains

A D train has no limit on stops, so the route finder used to grow every route through a
company's network, each one twice over (either side of the token could grow first), and
kept the best revenue for each set of hexsides in a hash map. A big late network has
hundreds of thousands of routes. `bench` measures it on every company with a token at every
`run` in the human and random games where some company owns a D:

- **Best run, a D owner's trains.** `State::revenue_with` for each company that owns a D,
  with all its trains: 5,849 runs, a D alone or with a D, 7 or 6.
- **Best run, a lone D, every company.** A single D for every company with a token: 12,371
  runs. Bots ask this for companies that would have to buy one.

| Benchmark | Before | Now |
|---|---|---|
| Best run, a D owner's trains, mean | 75.5 µs | 14.8 µs |
| Best run, a D owner's trains, 99th percentile | 580 µs | 65 µs |
| Best run, a D owner's trains, slowest | 83.7 ms | 5.8 ms |
| Best run, a lone D, every company, mean | 34.1 µs | 7.8 µs |
| Best run, a lone D, every company, 99th percentile | 435 µs | 39 µs |
| Best run, a lone D, every company, slowest | 2.24 ms | 0.30 ms |

Each pair was run in turn on a quiet machine, three times each, the "before" at commit
8bf8346; the table gives the middle run. The late-game best run of the table above went from
5.8 to 4.8 µs, and legal moves, random games and copies did not change.

How the router works now (`sim/src/router.rs`):

- **Arms.** A route runs through one of the company's tokens and leaves it in at most two
  directions. An arm is the stops on one side, so a route is a token and one arm, or a token
  and two arms with no stop or hexside in common. The router lists each token's arms once,
  in the order it grows them, so that every arm is followed by the arms that go on from it,
  and keeps with each arm where that run ends and the best any of them could add. Thousands
  of arms stand for hundreds of thousands of routes.
- **Pairing.** Two arms are paired only if they leave the token by different first steps. If
  an arm clashes with another, shares a hexside or a stop, every arm that goes on from it
  clashes too, and is skipped with it; so is every arm that would make the route too long
  for the train, and every arm whose best could not beat the best route found so far. A
  bonus stop's arm counts the most its bonus could add, so the bound never cuts a route that
  could win. Every route that could beat the best is still scored.
- **Same partial routes.** Track that loops through junction tiles can reach the same stops
  over the same hexsides in another order. Such an arm, with the same last stop, is the same
  as one listed already, and so is everything that goes on from it, so it is dropped. Arms
  are compared by a fingerprint (an exclusive-or of a fixed number for each hexside and
  stop), and a match is confirmed on the arms themselves. For Nord late in game 269209 this
  cut a third of the arms.
- **Several trains.** Each train lists its routes worth at least its best less a gap (150
  for each other train), then one route per train is chosen with no hexside in common, as
  before. In a run worth `best`, each train earns at least `best` less the most the others
  could, so if the run found rules out the routes left off, it is the answer; otherwise the
  lists are taken again down to what it does rule out. For the last train the first route
  in its list that clears the others' hexsides is its best, and for long lists a bit per
  route for each hexside finds it 64 routes at a time. Trains of one kind take their routes
  in order, since which of them runs which makes no difference.

Every answer was checked against the old router with the `revenues` example, which prints
`best_revenue` and `revenue_with` for every company with a token at every operating-round
position where some company owns a D: with every combination of the trains it owns, with a
lone D and a lone 7, and with `--pairs` also two Ds and a D with a 7. `--all` takes every
operating-round position, D or not. Run on the same traces with the old and the new router,
the outputs were the same byte for byte:

| Traces | Positions with a D | Companies owning a D | All operating positions |
|---|---|---|---|
| `human`, `random`, `recorded` and `sim/tests/games` | 6,874 | 24,941 | 62,726 |
| the 12 `big-*` traces | 53,453 | 112,996 | 3,477,030 |
| a newer `traces/human.txt.gz`, 187 games including the 52 above | 19,754 | 71,271 | 73,208 |

The test games in `sim/tests/games` never reach a D. The old router took 2.1 s over one
hypothetical run, two Ds for CFOR in game 269209, where every big route clashes with every
other; the new one takes 50 ms.

## Bot

The benchmarks from `docs/02-fair-test.md`, on the same machine, before and after the work
to speed up the bot, which changed no move: the fair tests and bot games below give the same
reports and traces byte for byte. Each pair was run in turn on a quiet machine, the "before"
at commit 5d22b53.

| Benchmark | Target | Before | Now |
|---|---|---|---|
| Evaluation of one position, after a one-move change, mean | under 50 µs | 36 µs | 17 µs |
| Bot decision at the start of an operating turn, slowest | under 100 ms | 813 ms | 269 ms |
| Bot game, three players, start to finish | under 2 s | 2.00 s | 0.75 s |
| Fair test, 2,202 games on 14 cores | under 5 minutes | 381 s | 147 s |

The first two come from

    cargo run --release -p bot --example botbench

on the 3,531 positions of `traces/human.txt.gz`, 424 of them at the start of an operating
turn. Its other rows, before and after: the router for every company's trains, mean 41 to
17 µs; an evaluation's median, 2.2 µs to 584 ns, and its 99th percentile, 496 to 184 µs; a
decision at the start of an operating turn, mean 15.8 to 6.6 ms and 99th percentile 203 to
73 ms; any decision, mean 2.8 to 1.3 ms. The bot game is the mean over 30 games of
`fairtest --a base --b base,price=0 --deals 10 --threads 1`, and the fair test is
`fairtest --a base --b base,price=0`.

Where the time went before, from a profile of fair-test games: 82% in evaluating positions.
Inside that, 46% went to revenue (25% to routing trains, 10% to setting up the router, 8% to
keys for the revenue cache), 17% to the evaluation's key for the map, which it hashed a byte
at a time, and 12% to playing the market forward, mostly to allocating and sorting a list of
companies at every position scored. Playing moves took 11%, most of it walking graphs, the
same company's graph several times for each move.

The changes, besides those to the simulator above: the key for the map is hashed a hex at a
time, and the last one is kept, because positions scored one after another mostly share a
map; the revenue cache uses its keys, already mixed, as their own hashes; the market is
played forward with `State::sold_out_prices`, which skips the sort; and an evaluation counts
each player's shares once rather than once for each part. The fair test went from 381 to
257 s with the simulator's changes alone, and to 147 s with these.

The slowest decision missed its target. D trains have no limit on stops, so in a big late
network the router found hundreds of thousands of routes for them, and the bot asks again
for each tile lay it weighs. The same decisions make the longest games, but they do not hold
up the end of a fair test: its 14 threads are busy about 98% of the run, before and after.

Routing D trains by pairing arms ("D trains" above) brought it under its target. From
`botbench`, three runs each on a quiet machine, the "before" at commit 8bf8346, the middle
run:

| Benchmark | Before | Now |
|---|---|---|
| Bot decision at the start of an operating turn, slowest | 256 ms | 88 ms |
| Bot decision at the start of an operating turn, 99th percentile | 85 ms | 28 ms |
| Bot decision at the start of an operating turn, mean | 6.9 ms | 3.9 ms |
| Bot decision, any position, slowest | 235 ms | 62 ms |
| Bot decision, any position, mean | 1.1 ms | 0.77 ms |
| Evaluation after one move, mean | 18.9 µs | 8.4 µs |
| Evaluation after one move, 99th percentile | 206 µs | 73 µs |
| Router, every company's trains, mean | 18.6 µs | 6.1 µs |
| Router, every company's trains, slowest | 87.5 ms | 6.0 ms |

The fair test `fairtest --a base --b base,price=0` gave the same report byte for byte with
both routers, in 69 s and 810 s of processor time rather than 74 s and 875 s; the machine
was busier for the second run. It gains less because D trains are rare: no company owns one
in nine of ten operating-round positions of the traces, and for trains a company has yet to
buy the bot estimates a D's run by a 7's (`train_life` in `bot/src/eval.rs`). That estimate
saves little now. In one run over the positions of the D-train benchmarks, a lone D took
8.6 µs on average to a lone 7's 6.7 µs, 47 to 19 µs at the 99th percentile. It is left as it is,
since routing the D changes play and would need a fair test. In a profile of the slowest
decision, routing now takes about as much time as walking graphs for legal moves.

## At the end of step 2

The bot benchmarks again at commit 4b2a7d2, after the auction policy, the cash rate and
the D routing, with the machine busy (load about 13, from a Docker build): treat them as
upper bounds. `botbench` over 11,814 positions of the human games, and `fairtest --a base
--b base` timed:

| Benchmark | Target | Now |
|---|---|---|
| Evaluation of one position, after a one-move change, mean | under 50 µs | 10.4 µs |
| Bot decision at the start of an operating turn, slowest | under 100 ms | 103 ms |
| Bot decision at the start of an operating turn, mean | | 3.7 ms |
| Bot game, three players, start to finish (processor time) | under 2 s | 0.43 s |
| Fair test, 2,202 games on 14 cores | under 5 minutes | 80 s |

The slowest decision is at its target under load; on a quiet machine the D routing work
measured 88 ms. The fair test's 147 s above was taken under other conditions: the same
commit measured 74 s later.
