# Benchmarks

The benchmarks from `docs/01-simulator.md`, measured with

    cargo run --release --example bench

on an Apple M4 Pro, idle, with rustc 1.100.1, on 2026-12-23. One core; nothing runs in
parallel.

| Benchmark | Ruby | Target | Rust |
|---|---|---|---|
| Copy a position | 0.3 s | under 1 µs | 52 ns |
| Best run for one company, late game | 3 ms | under 50 µs | 26 µs |
| All legal moves, average | not measured | under 20 µs | 4.0 µs |
| Random game, start to finish | about 3 s with the oracle's checks | under 10 ms | 1.7 ms |

What each one measures:

- **Copy a position.** `State` is a flat `Copy` struct of 2,964 bytes, so a copy is one
  memcpy.
- **Best run.** `State::best_revenue` for the operating company at every `run` in the last
  third of the 120 reference random games: 2,619 positions. The route finder has a long tail:
  the slowest of these takes about 0.5 ms. Search that leans on it may want that tail cut.
- **All legal moves.** `State::legal` at all 85,008 positions of the reference random games.
- **Random game.** 200 games of random legal moves from the start, listing the legal moves
  and playing one at every step, as the `selfplay` example does. They average 957 moves.

No optimization was needed to meet the targets, so none was done.
