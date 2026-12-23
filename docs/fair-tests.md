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

## The bot's parts

Each part against the bot without it, 100 deals of fresh setups. Bots before noise was on
by default (`DEFAULT_NOISE`) played ten distinct games per 100 deals, so their error bars
were about three times too small; the first three results below are from then and only
show direction.

Before the price part, noise 0, against worth alone or worth plus income:

- income, after float progress and the 450 clock: 80.0% ± 2.2
- train life (renewal model): 70.4% ± 2.0
- price: 66.7% ± 2.6

With noise 0.002 and base = worth, income, train life and price, train life lost:

    fairtest --a base --b base,train_life=0
    A base beam=8 noise=0.002 salt=0   B base train_life=0 beam=8 noise=0.002 salt=0   commit 5820f87 (dirty)
    3 players, 100 deals, 300 games, seed 1, fresh setups
    win     20.0% ± 2.2   even 33.3%   by seat 23.0 22.0 15.0
    share   31.8% ± 0.2
    margin  -2031 ± 139
    ended   450: 274  bankrupt: 0  last set: 26   moves 1044   stalled deals 0

So `bot/weights/base.txt` is worth, income and price. Against it:

    fairtest --a base --b base,train_life=1
    A base beam=8 noise=0.002 salt=0   B base train_life=1 beam=8 noise=0.002 salt=0   commit 2bf6d31 (dirty)
    3 players, 100 deals, 300 games, seed 1, fresh setups
    win     47.9% ± 2.8   even 33.3%   by seat 51.0 55.2 37.5
    share   34.5% ± 0.2
    margin  -178 ± 132
    ended   450: 248  bankrupt: 0  last set: 40   moves 1077   stalled deals 4
    stalled games: 4 with no legal moves, 0 too long

    fairtest --a base --b base,income=0
    A base beam=8 noise=0.002 salt=0   B base income=0 beam=8 noise=0.002 salt=0   commit 2bf6d31 (dirty)
    3 players, 100 deals, 300 games, seed 1, fresh setups
    win     94.4% ± 1.5   even 33.3%   by seat 92.9 95.2 95.2
    share   46.2% ± 0.5
    margin  +4959 ± 290
    ended   450: 243  bankrupt: 2  last set: 7   moves 939   stalled deals 16
    stalled games: 3 with no legal moves, 13 too long

    fairtest --a base --b base,price=0
    A base beam=8 noise=0.002 salt=0   B base price=0 beam=8 noise=0.002 salt=0   commit 2bf6d31 (dirty)
    3 players, 100 deals, 300 games, seed 1, fresh setups
    win     56.7% ± 2.9   even 33.3%   by seat 56.3 58.6 55.2
    share   39.2% ± 0.6
    margin  +1152 ± 332
    ended   450: 158  bankrupt: 4  last set: 99   moves 1208   stalled deals 13
    stalled games: 3 with no legal moves, 11 too long

    fairtest --a base --b random
    A base beam=8 noise=0.002 salt=0   B random salt=0   commit 2bf6d31 (dirty)
    3 players, 100 deals, 300 games, seed 1, fresh setups
    win     100.0% ± 0.0   even 33.3%   by seat 100.0 100.0 100.0
    share   91.7% ± 0.8
    margin  +18715 ± 1291
    ended   450: 5  bankrupt: 125  last set: 95   moves 1267   stalled deals 25
    stalled games: 2 with no legal moves, 24 too long

Income and price both win, and train life with them is a wash, so it stays off. Most bot
games still end at 450, where human games end in Purple.

## After two brown homes got a token each

The games with no legal moves were the two-brown-homes case: a company with both homes
brown gave both the same token, so once it went down the other home waited for a token
already placed, and nothing could move (`docs/engine-quirks.md`). With a token for each home (7a4d736) they are gone. The same
three tests again; the first ran with the fix uncommitted on top of 2f4ac25.

    fairtest --a base --b base,income=0
    A base beam=8 noise=0.002 salt=0   B base income=0 beam=8 noise=0.002 salt=0   commit 2f4ac25 (dirty)
    3 players, 100 deals, 300 games, seed 1, fresh setups
    win     94.3% ± 1.5   even 33.3%   by seat 93.1 95.4 94.3
    share   46.1% ± 0.5
    margin  +4876 ± 287
    ended   450: 252  bankrupt: 2  last set: 7   moves 938   stalled deals 13
    stalled games: 0 with no legal moves, 13 too long

    fairtest --a base --b base,price=0
    A base beam=8 noise=0.002 salt=0   B base price=0 beam=8 noise=0.002 salt=0   commit 7a4d736
    3 players, 100 deals, 300 games, seed 1, fresh setups
    win     56.3% ± 2.8   even 33.3%   by seat 56.7 58.9 53.3
    share   39.1% ± 0.6
    margin  +1077 ± 329
    ended   450: 165  bankrupt: 4  last set: 101   moves 1213   stalled deals 10
    stalled games: 0 with no legal moves, 11 too long

    fairtest --a base --b base,train_life=1
    A base beam=8 noise=0.002 salt=0   B base train_life=1 beam=8 noise=0.002 salt=0   commit 7a4d736
    3 players, 100 deals, 300 games, seed 1, fresh setups
    win     48.0% ± 2.7   even 33.3%   by seat 52.0 54.0 38.0
    share   34.5% ± 0.2
    margin  -158 ± 129
    ended   450: 259  bankrupt: 0  last set: 41   moves 1077   stalled deals 0

The win rates moved by less than their errors. The stalls left are all games that ran too
long, 10 to 13 deals in 100 when one side plays without income or price, and none when both
sides play the base bot. That is still above the 1% the spec allows. They may be auction
passing.

## Settling the auction

Most of the long games against the bot without income never left the auction. The base bot
counted a bid on a major's shareholding as if the major were parred at 100, but once it won,
the president's certificate stayed with the private until the par was chosen, and the setup
shares counted nothing until then. Buying the cheapest private, which settles the waiting
bids, looked like losing about 270, so it passed. Its rivals without income had all their
money in bids and could only pass. Now a share not yet parred, and a certificate still to
come, count at 100 either way. Against the old behaviour (a switch since removed):

    fairtest --a base --b base,old_auction=1 --deals 200
    A base beam=8 noise=0.002 salt=0   B base old_auction=1 beam=8 noise=0.002 salt=0   commit 5d22b53 (dirty)
    3 players, 200 deals, 600 games, seed 1, fresh setups
    win     32.5% ± 1.0   even 33.3%   by seat 42.7 31.2 23.6
    share   33.3% ± 0.1
    margin  -1294 ± 76
    ended   450: 544  bankrupt: 0  last set: 53   moves 1055   stalled deals 1
    stalled games: 0 with no legal moves, 3 too long

No stronger, and kept as a fix: in the first 40 deals against the bot without income, the
games stuck in the auction went from 5 to 1. The one left is the bot without income holding
the only free cash and seeing no value in the cheapest private.
