# Fair test results

Each entry gives the command, the commit and the report. `docs/02-fair-test.md` explains the
numbers. A gap smaller than about two standard errors is noise.

## Checks of the test itself

A random player against itself: exactly even, because the three games of a deal are one game
played three times.

    fairtest --a random --b random
    A random salt=0   B random salt=0   commit 1c2710b (dirty)
    3 players, 734 deals, 2202 games, seed 1, fresh setups
    win     33.3% ± 0.0   even 33.3%   by seat 32.9 33.7 33.4

Two random players that differ only in their salt: equal strength, different games. Over 20
seeds of 200 deals (`bot/tests/fair.rs`), the win rates had a spread of 0.0269 against a
reported standard error of 0.0232, a ratio of 1.16.

Random games stall often: 248 of 734 deals here, nearly all at 3,000 moves. That is random
play, not a bug. The 1% limit is for bots.
