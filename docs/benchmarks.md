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

The slowest decision still misses its target. D trains have no limit on stops, so in a big
late network the router finds hundreds of thousands of routes for them, and the bot asks
again for each tile lay it weighs. The same decisions make the longest games, but they do
not hold up the end of a fair test: its 14 threads are busy about 98% of the run, before and
after.
