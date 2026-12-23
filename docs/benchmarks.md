# Benchmarks

The benchmarks from `docs/01-simulator.md`, measured with

    cargo run --release --example bench

on an Apple M4 Pro, idle, with rustc 1.100.1. One core; nothing runs in parallel. The
first Rust column is from when the simulator first passed every trace; the last is now,
with faster routes and no copy of the engine's graph caches.

| Benchmark | Ruby | Target | Rust, first | Rust, now |
|---|---|---|---|---|
| Copy a position | 0.3 s | under 1 µs | 52 ns | 45 ns |
| Best run for one company, late game | 3 ms | under 50 µs | 26 µs | 16 µs |
| All legal moves, average | not measured | under 20 µs | 4.0 µs | 3.5 µs |
| Random game, start to finish | about 3 s with the oracle's checks | under 10 ms | 1.7 ms | 1.56 ms |

Dropping the cache copy, measured against the commit before it, three runs each: copies
went from 55 to 45 ns (`State` from 3,068 to 2,784 bytes) and random games from 1.60 to
1.56 ms. Legal moves went from 3.42 to 3.53 µs, because the token and route steps now walk
the graph where the old code reused a cached answer.

What each one measures:

- **Copy a position.** `State` is a flat `Copy` struct of 2,784 bytes, so a copy is one
  memcpy.
- **Best run.** `State::best_revenue` for the operating company at every `run` in the last
  third of the 120 random games in `traces/random.txt.gz`: 2,619 positions. The route finder
  has a long tail: the slowest of these takes about 0.3 ms.
- **All legal moves.** `State::legal` at all 85,008 positions of those random games.
- **Random game.** 200 games of random legal moves from the start, listing the legal moves
  and playing one at every step, as the `selfplay` example does. They average 957 moves.

No optimization was needed to meet the targets, so none was done.
