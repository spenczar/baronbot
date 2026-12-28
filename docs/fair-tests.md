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

## Trains between one's own companies

The long games against the bot without price never reached Purple. Companies that one
player ran sold each other their trains, so none was ever forced to buy from the depot. In
1,000 bot games there were 70 trades between companies a game, against 5 in the 54 human
games, and 14 depot buys against 21. Followed through one game, Belge and AG, with one
president, took all of each other's trains in their train steps from OR5.2 on, so each was
bare at its next run and neither ran again. Each position assumed the bare company would
buy from the depot next, so every trade looked good.

Now a player trades between its own companies only in desperation (the buyer has no train
and its treasury cannot pay for the cheapest) or to open a slot (the seller is at its train
limit). Against free trading (a switch since removed):

    fairtest --a base --b base,old_shuffle=1 --deals 200
    A base beam=8 noise=0.002 salt=0   B base old_shuffle=1 beam=8 noise=0.002 salt=0   commit 5474f21 (dirty)
    3 players, 200 deals, 600 games, seed 1, fresh setups
    win     38.7% ± 1.6   even 33.3%   by seat 44.0 44.5 27.5
    share   34.1% ± 0.1
    margin  -776 ± 80
    ended   450: 581  bankrupt: 0  last set: 19   moves 964   stalled deals 0

In 140 games of the base bot against itself, trades between companies went from 53 a game
to 2.8, and depot buys stayed at 18.

A company without a train used to count the cheapest depot train as free from its next
operating round, which is what made a trade look like a train counted twice. Now its
president pays what its treasury lacks (rules 7.3.7.3), against the share of revenue that
train brings, so a forced buy that pays off, like a late D, still scores well. Against the
free train, both with the filter above (a switch since removed):

    fairtest --a base --b base,old_trainless=1
    A base beam=8 noise=0.002 salt=0   B base old_trainless=1 beam=8 noise=0.002 salt=0   commit 5474f21 (dirty)
    3 players, 734 deals, 2202 games, seed 1, fresh setups
    win     34.3% ± 0.5   even 33.3%   by seat 37.7 38.7 26.4
    share   33.4% ± 0.0
    margin  -925 ± 23
    ended   450: 2184  bankrupt: 0  last set: 18   moves 879   stalled deals 0

A small gain, two standard errors, and the same direction as 200 deals (35.2% ± 0.9).
Without the filter it was even (33.2% ± 1.4). Nearly every game now ends at 450, where
human games end in Purple: the next thing to look at.

## Price, again

With trains no longer passed around, the price part loses. The base bot with it, against
copies without it:

    fairtest --a base --b base,price=0
    A base beam=8 noise=0.002 salt=0   B base price=0 beam=8 noise=0.002 salt=0   commit d1ebddb
    3 players, 734 deals, 2202 games, seed 1, fresh setups
    win     24.2% ± 0.9   even 33.3%   by seat 26.7 28.1 17.8
    share   32.1% ± 0.1
    margin  -1940 ± 51
    ended   450: 2134  bankrupt: 11  last set: 57   moves 895   stalled deals 0

So `bot/weights/base.txt` became worth and income. The same test at 100 deals ran with no
stalled deals, and against the bot without income 2 of 100 deals stalled, down from 13,
both in the auction.

## Rivals

On worth and income, the other parts against the base bot (A is the base, B adds the
part):

    fairtest --a base --b base,train_life=1 --deals 200
    A base beam=8 noise=0.002 salt=0   B base train_life=1 beam=8 noise=0.002 salt=0   commit 0ca5956
    3 players, 200 deals, 600 games, seed 1, fresh setups
    win     58.3% ± 1.9   even 33.3%   by seat 62.0 63.5 49.5
    share   35.7% ± 0.2
    margin  +556 ± 108
    ended   450: 410  bankrupt: 2  last set: 188   moves 966   stalled deals 0

    fairtest --a base --b base,rivals=1 --deals 200
    A base beam=8 noise=0.002 salt=0   B base rivals=1 beam=8 noise=0.002 salt=0   commit 0ca5956
    3 players, 200 deals, 600 games, seed 1, fresh setups
    win     9.0% ± 1.1   even 33.3%   by seat 1.0 20.0 6.0
    share   29.4% ± 0.2
    margin  -2137 ± 82
    ended   450: 398  bankrupt: 68  last set: 134   moves 882   stalled deals 0

    fairtest --a base --b base,price=1 --deals 200
    A base beam=8 noise=0.002 salt=0   B base price=1 beam=8 noise=0.002 salt=0   commit 0ca5956
    3 players, 200 deals, 600 games, seed 1, fresh setups
    win     51.0% ± 1.7   even 33.3%   by seat 48.0 55.5 49.5
    share   34.8% ± 0.1
    margin  +18 ± 86
    ended   450: 592  bankrupt: 0  last set: 8   moves 892   stalled deals 0

Train life and price still lose. Rivals wins by 22 standard errors, so base is now worth,
income and rivals. With rivals, holding back the leader counts: the bots rust each other's
trains and push each other into bankruptcy, as people do.

## The beam

The whole-turn beam at its width of 8 against narrower and wider beams, base being worth,
income and rivals:

    fairtest --a base --b base,beam=1 --deals 200
    A base beam=8 noise=0.002 salt=0   B base beam=1 noise=0.002 salt=0   commit e9154e3
    3 players, 200 deals, 600 games, seed 1, fresh setups
    win     80.8% ± 1.3   even 33.3%   by seat 49.0 99.5 94.0
    share   46.1% ± 0.4
    margin  +2641 ± 120
    ended   450: 409  bankrupt: 151  last set: 40   moves 828   stalled deals 0

    fairtest --a base --b base,beam=4 --deals 200
    A base beam=8 noise=0.002 salt=0   B base beam=4 noise=0.002 salt=0   commit e9154e3
    3 players, 200 deals, 600 games, seed 1, fresh setups
    win     35.0% ± 1.6   even 33.3%   by seat 1.0 73.5 30.5
    share   34.0% ± 0.3
    margin  -1048 ± 83
    ended   450: 273  bankrupt: 91  last set: 236   moves 934   stalled deals 0

    fairtest --a base --b base,beam=16 --deals 200
    A base beam=8 noise=0.002 salt=0   B base beam=16 noise=0.002 salt=0   commit e9154e3
    3 players, 200 deals, 600 games, seed 1, fresh setups
    win     33.0% ± 1.6   even 33.3%   by seat 3.0 67.0 29.0
    share   33.9% ± 0.3
    margin  -1113 ± 87
    ended   450: 290  bankrupt: 108  last set: 202   moves 934   stalled deals 0

Searching the whole turn wins by a wide margin over one move of look-ahead. Beams of 4, 8
and 16 are level, so the width stays at 8 for now; 4 would be as strong and cheaper.

## The auction

Searched like any other move, the auction went wrong (`bot/src/auction.rs` says how). On
the 187 human deals the bots bid SQG to 445, where people pay 90, and the buyer lost; in
three-player games seat B won 74% and seat A 6%, and in four-player games seat D won 1%.
The beams above show it too, by seat. Now a bot buys the cheapest private, or bids on
another, only while the price leaves it a margin below what the private is worth to it,
drawn afresh at each decision, and passes otherwise. Of those it takes the one that leaves
it the most, so it bids ahead on later privates. Privates count what they pay until a
company may buy them, then their sale to the owner's company at twice face, as people
sell them. A first version, which bought only the cheapest, against the searched auction
(a switch since removed):

    fairtest --a base --b base,old_auction=1
    A base beam=8 noise=0.002 salt=0   B base old_auction=1 beam=8 noise=0.002 salt=0   commit 55300b9 (dirty)
    3 players, 734 deals, 2202 games, seed 1, fresh setups
    win     41.0% ± 1.4   even 33.3%   by seat 40.3 42.3 40.3
    share   35.6% ± 0.2
    margin  -551 ± 64
    ended   450: 1121  bankrupt: 269  last set: 812   moves 851   stalled deals 0

Seat wins on the human deals evened out, to 35/32/33 with three players and 27/28/23/21
with four. Bidding ahead raised the prices, the Nord minor's to 349, against 169 in human
games. A private is a lot of cash later, its income and its sale bring the Nord minor
about 430, but cash in the auction floats companies in the first stock round, and those
pay all game. So what a private pays itself counts at `1 / (1 + cash_rate)` of cash now,
and the shares it brings, the Nord share and a major's certificate, count in full. Each
rate against none, then against each other (734 deals each, commit 55300b9 dirty):

| one bot | against copies of | win |
|---|---|---|
| cash_rate=0.5 | cash_rate=0 | 46.9% ± 1.1 |
| cash_rate=1 | cash_rate=0 | 41.6% ± 1.1 |
| cash_rate=2 | cash_rate=0 | 43.5% ± 1.0 |
| cash_rate=0.25 | cash_rate=0.5 | 38.9% ± 1.0 |
| cash_rate=0.5 | cash_rate=1 | 39.4% ± 1.1 |
| cash_rate=0 | cash_rate=2 | 31.2% ± 1.0 |
| cash_rate=0.25 | cash_rate=2 | 31.2% ± 1.0 |
| cash_rate=0.5 | cash_rate=2 | 33.4% ± 1.0 |
| cash_rate=1 | cash_rate=2 | 31.8% ± 1.0 |
| cash_rate=3 | cash_rate=2 | 31.9% ± 1.0 |

Every rate beats none, and a lower rate beats a field of higher ones up to 1, but none
beats a field of 2, so 2 is the default. Testing one bot against copies of another
rewards whatever exploits that one opponent, and only the last block shows a rate nobody
beats. On the human deals at 2, the Nord minor goes for 198 and the majors' shareholdings
for 189 to 196 (people: 169, and about 190), and players spend 275 in three-player games
(people: 293) and come to the first stock round with 281 (people: 268). The small privates
still go at face, where people pay about 1.2 times.

Two more rules came with it. Once LRC has sold, a round of passes makes nothing cheaper,
so with a cash rate of 1 or more, nobody wanting SQG at its face stalled the auction:
whoever's privates pay least, of those who can afford it, now buys the cheapest. And a
company buys a private only from its own president: the bots had bought other players'
privates 861 times in 187 games at about half face, where people never do.

## Growth and frontier

Growth counts what a company's run would gain with its shortest train swapped for the next
longer kind, from when that kind is on sale to the end. Frontier counts the best two stops
on hexes its loose track points into, for the operating rounds left, less the terrain cost
of the lay, and only where a tile left in the supply could join them now. Each against
base, both with cash_rate=2 (734 deals each, commit fd77b43 dirty):

| one bot | win |
|---|---|
| growth=1 | 31.7% ± 1.0 |
| growth=0.5 | 33.9% ± 0.9 |
| frontier=1, any tile | 30.8% ± 0.9 |
| frontier=0.3, any tile | 34.1% ± 1.0 |
| frontier=1 | 30.8% ± 1.0 |
| frontier=0.3 | 33.6% ± 0.9 |

Neither wins, so both stay off. On the human deals they hardly change how the bots play:
the same revenue by operating round, the same lays and tokens. The bots lay about as many
tiles per operating round as people do; where their revenue falls behind, from the
eighth round on, people are running 7 and D trains, which the bots, ending at 450 two
games in three, mostly never reach.

## Look-ahead

The best four complete turns, each played out `ahead` more turns by a reply bot (the same
weights at beam 1, choosing as a player does), then scored where they leave the bot
(`docs/04-look-ahead.md`). Against base (commit 9bd8102 dirty):

| one bot | deals | win | time |
|---|---|---|---|
| ahead=2 | 734 | 26.5% ± 0.9 | 296 s |
| ahead=4 | 734 | 21.6% ± 0.9 | 469 s |
| ahead=8 | 734 | 24.5% ± 0.9 | 755 s |
| ahead=2, replies at beam 4 | 200 | 27.7% ± 1.7 | |
| ahead=2, scored with the root's horizon | 200 | 27.0% ± 1.8 | |
| ahead=2, four replies averaged, reply noise 0.05 | 200 | 28.7% ± 1.8 | |
| ahead=2, halfway from the turn's score | 200 | 33.7% ± 1.8 | |

It loses at every depth, and a stronger reply bot, the root's horizon, or averaging do not
save it; moving only halfway from the turn's score toward the played-out one is level.
It changes a lot: with every seat looking ahead on the human deals, games end at 450 22%
of the time rather than 67%, players buy twice as many shares each stock round, and
bankruptcies end a quarter of games instead of 6%. It changed the choice in a third of
stock sales and most pars. Where it did, the choice hung on which share a reply happened
to sell, which flips on small differences between lines.

The evaluation was built and tested for one moment, the end of the bot's own turn, and is
unreliable a few turns on, so searching further mostly finds its mistakes. Look-ahead is
parked until the evaluation is learned from outcomes and can judge any position
(`docs/03-learned-evaluation.md`).

## Diagnostics on human games

`diagnose traces/human.txt.gz base`, on all 187 games, at commit 4b2a7d2.

**Foresight:** at the start of every stock and operating round, how often the player the
evaluation ranks first goes on to win. Ranking by worth alone is the floor; picking at
random would be right about 29% of the time.

| phase | rounds | worth alone | base |
|---|---|---|---|
| Yellow | 764 | 36.5% | 37.6% |
| Green | 353 | 45.3% | 36.8% |
| Blue | 269 | 46.8% | 48.7% |
| Brown | 533 | 51.6% | 52.0% |
| Red | 288 | 48.3% | 60.1% |
| Gray | 290 | 51.7% | 61.4% |
| Purple | 682 | 71.5% | 87.7% |
| all | 3,179 | 50.8% | 55.8% |

The evaluation beats worth alone from Red on, ties it through Brown, and does worse in
Green, when companies are buying their first long trains and income guesses are most
off. This is the number a learned evaluation has to beat (`docs/03-learned-evaluation.md`).

**Agreement:** how often the bot's move is the move the person made, over 115,974
decisions with a choice: 53.9%, and 55.4% over the eventual winners' 36,696. Passes, runs
and payouts, where nearly everyone does the same thing, carry most of that. By kind:

| decision | count | agreement |
|---|---|---|
| operating: run | 10,486 | 93.4% |
| operating: pay | 8,874 | 94.4% |
| operating: train from the depot | 3,561 | 81.9% |
| operating: token | 3,593 | 51.7% |
| stock: buy from the IPO | 9,168 | 43.1% |
| stock: buy from the market | 3,408 | 44.8% |
| auction: bid | 4,035 | 33.3% |
| operating: lay | 15,357 | 18.8% |
| operating: hold | 1,611 | 17.6% |
| stock: sell | 3,002 | 10.3% |
| stock: par | 1,183 | 5.5% |

Pars, sales and withholding are where the bot and people part ways most: people par
majors at 100 where the bot picks 95 (`stats`), sell when the bot holds, and withhold
when the bot pays. Lays agree less than a fifth of the time, though many lays differ only
in rotation or in which of two equal hexes.

## Price, once the first operating round withholds

Playing the base bot in the site's UI, a person saw it buy shares in the first stock round
that were sure to fall. Nothing floated then runs in the first operating round, since a
company runs before it buys trains (G1894's `operating_round`: Route and Dividend, then
BuyTrain), so every price drops a step. The price part's projection (`eval::future`) had a
company with the cash for a train pay and rise in its next round. Now one without a train
withholds and drops in its next round, and runs from the one after. The fix alone, against
copies without it: base 34.5% ± 0.9, stage A (below) 34.3% ± 1.0. With it the price part,
which lost by nine points before, wins by ten:

| A, against copies of B | win | even |
|---|---|---|
| base,price=0.25 against base | 43.8% ± 1.0 | 33.3% |
| base,price=0.5 against base | 44.1% ± 1.1 | 33.3% |
| the same, seed 2 | 44.8% ± 1.0 | 33.3% |
| the same, four players | 37.3% ± 1.0 | 25.0% |
| base,price=0.75 against base | 42.1% ± 1.0 | 33.3% |
| base,price=1 against base | 41.3% ± 1.1 | 33.3% |
| base,price=0.5 against base,price=0.25 | 33.8% ± 1.0 | 33.3% |

So `base` becomes worth, income and price 0.5. Its share of the final worth hardly moves,
33.4% to 33.9%: it wins more often, by less. Bots that all value price end nearly every
game at 450, 2,127 of 2,202 in the last test, where people's end in Purple.

## A learned evaluation

Stages A and B of `docs/03-learned-evaluation.md`, at commit a1de801 with the step's code
not yet committed and before the price fix above, so `base` here is worth and income. The
data: 20,000 games of `base` self-play with one decision in twenty made at random
(`botgames --explore 0.05`), their positions sampled by `positions`, and the 187 human
games.

**Stage A**, the parts' weights fitted to each player's share of the final worth
(`learn/stage_a.py`): worth 1, income 1.49, train life 0.73, price 0.25, growth −1.33,
frontier 1.40 (`bot/weights/learned-a.txt`).

| test | win | even |
|---|---|---|
| learned-a against base | 36.3% ± 1.0 | 33.3% |
| the same, seed 2 | 38.2% ± 1.1 | 33.3% |
| the same, four players | 26.6% ± 0.9 | 25.0% |
| fitted to who won instead of to shares | 30.5% ± 1.0 | 33.3% |

Its foresight was no better than base's, 60.4% against 63.5% on the 37 held-out human
games, and the fit to who won foresaw better and lost: foresight is a weak guide to play.
Its win is in the auction. The same weights run as a model win 36.8% ± 1.0 bidding with
stage A's weights and 28.7% ± 0.9 bidding with base's: the higher income weight values
privates half as much again, and that is worth eight points. So a model is named with
the hand-made weights it bids with, `learned-a,model=c0`.

**Stage B**, networks (`learn/stage_b.py`), each against base:

| model | deals | win |
|---|---|---|
| a network over each player's features, scoring own share | 20 | 8.3% ± 3.3 |
| the same, own share less the best rival's | 20 | 10.0% ± 3.5 |
| the parts weighted by a gate over the game's features | 20 | 3.3% ± 2.3 |
| stage A's form plus a residual network | 20 | 3.3% ± 2.3 |
| a gate over the phase, depot and round only | 734 | 30.3% ± 1.0 |
| the same, judged from the root | 734 | 32.7% ± 1.0 |

They foresaw as well as base or better, the last 66.6% against 63.5%, and played far
worse. The network alone chose blunders it had never seen, buying a share from the IPO and
selling it straight back. The gated model ran its trains for nothing: the gate had learned
that a game with little revenue is young, and in a young game it doubted everyone's lead,
so a bot that was behind made the game look young. Judging from the root (`eval::Root`),
as base's horizon already does, put the gate's weights out of the bot's reach and gained
2.4 points. What else a model can be fooled by, only games that punish it can teach, which
is stage C.

**Stage C, generation 0** (`learn/generation.sh`), on a frozen copy of base with price,
the auction's income, settling and `rivals_mean` but not plans (`data/base.txt`): 120,000
games of its self-play, and c0 trained on them with a gate and a residual network. It
foresees better than base, 58.0% against 54.5% on the held-out human games and 60.9%
against 56.9% on held-out self-play, and plays far worse, bidding like base:

| A, against copies of the frozen base | win | even |
|---|---|---|
| c0 | 2.2% ± 0.3 | 33.3% |
| c0 judging the stock rounds only (`model_rounds=1`) | 1.0% ± 0.2 | 33.3% |
| c0 judging the operating rounds only (`model_rounds=2`) | 33.0% ± 1.0 | 33.3% |
| c0 from the games of the base before price, bidding like base | 9.9% ± 0.7 | 33.3% |

Its blunders are in the stock rounds. In the first, with cash to spend, it rates passing
above every share, where base buys at once and so its games hardly show what an idle
first stock round costs. Generation 1 plays c0 against base so that they do.

**Generations 1 to 3**, each playing 20,000 games with seats c(K−1), base and c(K−2),
then training on every game so far:

| A, against copies of the frozen base | win | share | against the generation before | even |
|---|---|---|---|---|
| c1 | 9.1% ± 0.6 | 28.5% | 24.3% ± 0.9 | 33.3% |
| c2 | 10.3% ± 0.6 | 29.2% | 32.9% ± 1.0 | 33.3% |
| c3 | 13.9% ± 0.7 | 30.0% | 37.9% ± 1.1 | 33.3% |

Passing in the first stock round turned out not to be what loses: played out by base,
passing there is even with base's buy or slightly better. What loses is selling from the
second stock round on and sitting on the cash. By the fourth, c0's seat holds 509 in cash
and 8 shares where base's hold 53 and 16. Taking voluntary sells out of the model's
search lifts c3 from 15.0% to 22.7% over 300 games, and costs base nothing. The models
are right about base's games, where a share is worth about its price in cash because base
spends the cash at once (a share swapped for cash through an operating round costs 0.0016
of the final worth there; c0 predicts 0.0019). They are wrong about their own, where the
cash sits. A position cannot say who holds the cash, so only games the models play on
themselves can teach them: from generation 4 the newest model has two seats of three
(`learn/generation.sh`).

## Features and people's choices

Models trained from scratch on one mix of the games so far (generation 3's whole, three
quarters of generation 2's, half of generation 1's, 15% of base's self-play), 8 epochs,
each against base. "New features" adds 13 game features (tiles left by colour and kind,
shares for sale) and 6 player features (log cash, the gap to the richest rival, passed,
companies sold this round, what is left to buy, the cash past it) (`bot/src/features.rs`).
"Choices" adds people's choices (`bin/choices`, `stage_b.py --choices`): at 130,414
decisions in the 241 human games, the person's turn against up to 16 turns base's search
weighs, with this weight against the outcomes. "Picked" is how often the model scores the
person's turn best on the 37 held-out games; base's search picks it 38.6% of the time.

| model | picked | foresight, self-play | win | share | even |
|---|---|---|---|---|---|
| old features | 42.0% | 63.8% | 12.0% ± 0.7 | 29.7% | 33.3% |
| the same, seed 2 | 43.3% | 63.9% | 13.6% ± 0.7 | 29.5% | 33.3% |
| the same, seed 3 | 43.5% | 63.9% | 11.9% ± 0.7 | 29.3% | 33.3% |
| new features | 43.6% | 64.1% | 10.8% ± 0.6 | 30.0% | 33.3% |
| the same, seed 2 | 44.2% | 63.9% | 11.1% ± 0.7 | 29.3% | 33.3% |
| the same, seed 3 | 43.8% | 64.0% | 12.3% ± 0.7 | 29.3% | 33.3% |
| new features, residual 256 | 44.2% | 63.5% | 7.8% ± 0.6 | 27.8% | 33.3% |
| new features, choices 0.03 | 63.0% | 61.5% | 9.4% ± 0.6 | 29.7% | 33.3% |
| new features, choices 0.1 | 63.4% | 59.1% | 4.6% ± 0.4 | 28.1% | 33.3% |
| new features, choices 0.3 | 63.2% | 56.5% | 2.6% ± 0.3 | 26.4% | 33.3% |
| new features, choices 1 | 62.8% | 54.5% | 1.2% ± 0.2 | 25.1% | 33.3% |
| old features, choices 1 | 55.8% | 54.3% | 2.4% ± 0.3 | 24.9% | 33.3% |

The new features change nothing: 11.4% against 12.5% over three seeds, within what seeds
alone move. A residual four times as wide loses more. People's choices make a model agree
with people far more often, even where the person's turn is one of base's own lines (56%
to 70%), and play worse the more they weigh, down to 1.2%. They cost it foresight, and the
search prunes half-finished turns on the same scores. A person's turn is part of a plan the
bot will not carry on: the model learns what such turns look like, and the bot, searching
one turn, buys the look without the plan. The code stays for later use, off by default.

## Generations 4 to 8, and the operating rounds alone

Generations 4 to 8 went on from c3 with two seats of the newest model in each game, the
third base or one of the three models before, each model starting from the last and
training three epochs on the newest two generations' games whole and a share of the rest
(`learn/generation.sh`, the old features):

| model | against base | share | against the model before | even |
|---|---|---|---|---|
| c4 | 12.7% ± 0.7 | 30.1% | 39.2% ± 1.0 | 33.3% |
| c5 | 12.3% ± 0.7 | 29.4% | 35.1% ± 1.0 | 33.3% |
| c6 | 9.8% ± 0.6 | 28.3% | 35.6% ± 1.0 | 33.3% |
| c7 | 11.9% ± 0.7 | 28.5% | 39.4% ± 1.1 | 33.3% |
| c8 | 10.4% ± 0.7 | 28.0% | 38.9% ± 1.0 | 33.3% |

Each beat the one before and none gained on base: playing mostly against its predecessor,
a model learns to beat that one. The validation loss hardly moved in any of them.

Judging only the operating rounds, with base's weights in the stock rounds
(`model_rounds=2`), the models play base level or a little better:

| A, against copies of base | win | share | even |
|---|---|---|---|
| c3, operating rounds only | 35.4% ± 0.9 | 33.5% | 33.3% |
| c7, operating rounds only | 34.3% ± 1.0 | 33.3% | 33.3% |
| c8, operating rounds only | 34.8% ± 1.0 | 33.5% | 33.3% |

A second seed agrees, c3 35.7% ± 0.9 and c8 35.0% ± 0.9, but four players do not: c8
wins 23.0% ± 0.7 where even is 25.0%.

`srstats` (`bot/examples/srstats.rs`) shows why the whole models lose, over 100 deals each
against base, each cell the model's seat and base's:

| stock round 4 | cash | shares | sold in it | bought in it |
|---|---|---|---|---|
| base | 45 / 45 | 14.4 / 14.4 | 1.2 / 1.2 | 5.7 / 5.7 |
| c3 | 116 / 42 | 11.8 / 13.9 | 3.7 / 1.9 | 6.7 / 6.0 |
| c8 | 138 / 46 | 11.6 / 14.9 | 5.0 / 2.4 | 8.2 / 7.0 |
| c8, operating rounds only | 42 / 47 | 13.9 / 14.5 | 1.1 / 1.2 | 5.1 / 5.6 |

The models sell twice what base does, buy back only part, and so hold fewer shares and
more cash, round after round.

So generations 9 on leave the stock rounds to base and seat the newest model once, with
base in another seat (`MODEL_ROUNDS=2 SEATS=1`). Base playing every stock round, a
generation takes 25 minutes. Each model judges the operating rounds only:

| model | against base | share | against the model before | even |
|---|---|---|---|---|
| c9 | 33.4% ± 0.9 | 33.7% | 33.7% ± 1.0 | 33.3% |
| c10 | 32.2% ± 0.9 | 33.7% | 31.6% ± 0.9 | 33.3% |
| c11 | 34.8% ± 0.9 | 34.1% | 33.0% ± 0.9 | 33.3% |
| c12 | 36.5% ± 1.0 | 34.3% | 37.2% ± 0.9 | 33.3% |
| c14 | 34.4% ± 1.0 | 34.2% | 34.7% ± 0.9 | 33.3% |
| c16 | 36.5% ± 1.0 | 34.3% | 35.2% ± 0.9 | 33.3% |
| c18 | 37.4% ± 1.0 | 34.4% | 34.4% ± 0.8 | 33.3% |
| c20 | 36.7% ± 1.0 | 34.3% | 32.1% ± 0.9 | 33.3% |

From generation 13 a tenth of the older games is kept, not a quarter. c13, c15, c17 and
c19 are the models before them unchanged: no epoch beat the start on the validation games,
whose loss now moves in the fourth decimal. c12 with seed 2 wins 35.2% ± 0.9, and 25.7% ±
0.8 with four players (even 25.0%).

c18, judging the operating rounds, is the first model to win against the base of the day,
which is the frozen one with track plans (`bot/weights/base.txt`):

| A | B | win | even |
|---|---|---|---|
| frozen base, c18 in the operating rounds | frozen base, seed 2 | 37.3% ± 1.0 | 33.3% |
| the same | the same, four players | 27.7% ± 0.8 | 25.0% |
| frozen base, c18 in the operating rounds | base | 35.6% ± 1.0 | 33.3% |
| base, c18 in the operating rounds | base | 38.1% ± 1.0 | 33.3% |
| the same | the same, seed 2 | 35.8% ± 0.9 | 33.3% |
| the same | the same, four players | 25.6% ± 0.8 | 25.0% |

c24 does as well, generations 21 to 28 running on the same way (c22 37.6%, c24 39.4%, c25
37.9%, c26 37.3% against the frozen base): 38.8% with seed 2 and 26.3% with four players
against the frozen base, and against base 36.4%, 36.1% with seed 2 and 24.4% with four
players. A model trained from scratch on the operating-rounds-only games foresaw better
(58.9% on held-out human games) and won 34.4%; c20 with the learning rate tripled kept its
start.

With `model_rounds=2` the model still set the major's par in the auction, the one choice
there a search makes, and parred every major at 67, where people par 91% of them at 100
and base all. Leaving it to base:

| c24 in the operating rounds, against the frozen base | model's par | base's par | even |
|---|---|---|---|
| three players | 39.4% ± 1.0 | 37.3% ± 0.9 | 33.3% |
| the same, seed 2 | 38.8% ± 1.0 | 38.2% ± 0.9 | 33.3% |
| four players | 26.3% ± 0.8 | 29.2% ± 0.8 | 25.0% |

Better with four players, worse with three, and the share fell from 34.8% to 34.1% at both
seeds: not kept.

Generations 29 to 36 went on the same way with a twentieth of the older games kept: c29 to
c36 won 37.1% to 38.2% against the frozen base, and five of the eight kept their start.
Generation 37 stopped when `botgames` died on "pointer being freed was not allocated" in
code with no `unsafe`; the same games again ran through, matching the 95% written before
byte for byte, so the fault was the machine's.

## The hand-made weights, with c24 in the operating rounds

With c24 judging the operating rounds (`bot/weights/base.txt` from 1558a36), the hand-made
weights judge only the auction and the stock rounds, so the values they were tuned to may
no longer be best. Each a step down and a step up, against copies of that base:

| A, against copies of base with c24 | win | | A | win |
|---|---|---|---|---|
| income=0.5 | 38.8% ± 1.0 | | income=1.5 | 20.9% ± 0.9 |
| price=0.25 | 37.6% ± 0.9 | | price=1 | 29.8% ± 0.8 |
| rivals=0.5 | 37.0% ± 0.9 | | rivals=1.5 | 24.6% ± 0.8 |
| rivals_mean=0 | 29.3% ± 0.8 | | rivals_mean=0.5 | 35.6% ± 0.9 |
| bid_rate=1 | 32.4% ± 1.0 | | bid_rate=1.5 | 24.6% ± 0.9 |
| cash_rate=1 | 20.5% ± 0.9 | | cash_rate=3 | 44.2% ± 1.1 |
| pay_rate=0.6 | 31.6% ± 0.7 | | pay_rate=1 | 34.4% ± 0.7 |
| train_rate=1.5 | 27.8% ± 1.0 | | train_rate=4 | 44.7% ± 1.0 |
| plans=0 | 30.5% ± 0.8 | | plans=2 | 35.6% ± 0.7 |

Both large gains make the bot bid less in the auction: `cash_rate` counts what a private
pays itself at less, and a faster `train_rate` gives its income fewer operating rounds. The
faster pace also makes the stock rounds weigh a share's income less. Together and further:

| A, against copies of base with c24 | win | even |
|---|---|---|
| cash_rate=3,train_rate=4 | 48.5% ± 1.1 | 33.3% |
| the same with income=0.5,price=0.25,rivals=0.5,rivals_mean=0.5 | 42.3% ± 1.1 | 33.3% |
| cash_rate=4 | 47.0% ± 1.0 | 33.3% |
| train_rate=6 | 46.0% ± 1.1 | 33.3% |
| income=0.25, price=0, rivals=0.25 | 34.6%, 32.1%, 33.7% | 33.3% |
| rivals_mean=0.75 | 28.7% ± 0.9 | 33.3% |
| cash_rate=4,train_rate=6 | 49.6% ± 1.1 | 33.3% |
| cash_rate=6,train_rate=6 | 49.9% ± 1.1 | 33.3% |
| cash_rate=4,train_rate=10 | 48.3% ± 1.1 | 33.3% |

From `cash_rate=6,train_rate=6`, against copies of it, only `rivals=0.5` still won (37.3% ±
1.0); `income=0.5` lost 18.3%, `bid_rate=1` 24.9%, and price, rivals_mean, plans and
pay_rate were level.

The model was being shown the bot's own pace: a bot with `train_rate=6` gave c24 fewer
operating rounds left than any position it learned from had. From b52ae52 a model reads its
horizon at the default pace, as its training data does, and the default bot plays as
before, byte for byte. `cash_rate=6,train_rate=6` then won 51.7% ± 1.0 against base,
against 49.9% before, so its gain is in the hand-made parts. But base alone against copies
of it, 30.2% before, now won 35.4% ± 1.0: a field of low bidders hands one high bidder the
privates. So each candidate alone against a field of each other (with b52ae52):

| A \ copies of | base | train_rate=6 | cash_rate=3,train_rate=6 | cash_rate=6,train_rate=6 | the same, rivals=0.5 |
|---|---|---|---|---|---|
| base | | 27.8% | 34.0% | 35.4% | 31.6% |
| train_rate=6 | 45.4% | | 33.7% | 36.6% | |
| cash_rate=3,train_rate=6 | 49.8% | 41.6% | | 35.3% | |
| cash_rate=6,train_rate=6 | 51.7% | 45.0% | 39.1% | | 30.9% |
| the same, rivals=0.5 | 49.8% | | | 37.0% | |

Errors are about ± 1.0. Every field but the last is beaten by some bot.
The rest against that last field: `train_rate=6` won 28.9% ± 1.0 and
`cash_rate=3,train_rate=6` 30.5% ± 1.0. So no bot tried beats a field of
`cash_rate=6,train_rate=6,rivals=0.5`, and against base it won 49.8% ± 1.1, 53.4% ± 1.1
with seed 2, and 35.1% ± 0.9 with four players (even 25.0%). `base` takes those three
settings.

## Generations 37 to 48, on the refit base

From generation 37 the games are the refit base's (`data/base-r.txt`, with c24 in every
seat's operating rounds) and the models read their horizon at the training pace (b52ae52).
Each model is tested in base's operating rounds against base with c24:

| model | against base | against the model before | even |
|---|---|---|---|
| c37 | 33.3% ± 0.9 | (c36 unchanged) | 33.3% |
| c38 | 35.6% ± 1.0 | 35.1% ± 0.9 | 33.3% |
| c40 | 36.6% ± 1.0 | 32.7% ± 1.0 | 33.3% |
| c45 | 35.3% ± 1.0 | 33.4% ± 0.9 | 33.3% |

The others kept their start. The loss the epoch is chosen by moved only in the fifth
decimal, as before; the gain shows only in play. The three that changed, against base:

| A, against copies of base | seed 2 | four players (even 25.0%) |
|---|---|---|
| base, c38 | 38.0% ± 1.0 | 25.7% ± 0.7 |
| base, c40 | 36.7% ± 1.0 | 27.1% ± 0.8 |
| base, c45 | 38.9% ± 1.0 | 27.9% ± 0.8 |

So `base` takes c45. A new base let the generations move again for a while, which the
games of the old one no longer did.

The hand-made weights again, around base with c45, each a step down and a step up against
copies of it: income 0.75 22.2%, 1.25 34.8%; price 0.25 35.4%, 0.75 32.9%; plans 0.5
33.7%, 1.5 32.9%; rivals 0.25 32.4%, 0.75 34.7%; rivals_mean 0 32.4%, 0.5 31.1%; bid_rate
1 27.5%, 1.5 31.7%; cash_rate 4 32.8%, 9 33.0%; train_rate 4 31.2%, 9 33.5%; pay_rate 0.6
31.4%, 1 34.7% (each ± 0.7 to 1.0). Price 0.25, the only one two errors above even, was
level at seed 2 (33.7% ± 0.9) and with four players (26.4% ± 0.8, even 25.0%). The weights
have settled for c45.

## Generations 49 to 54, keeping the last epoch

The epoch a generation keeps was the one with the lowest loss on the choosing games, which
moves in the fifth decimal while play changes, and c46 to c48 kept their start. Generations
49 to 54 went on from c45 on base with c45, each keeping its last epoch (`KEEP=last`):

| model | choosing loss, start and kept | against base | against the model before | even |
|---|---|---|---|---|
| c49 | 1.1563, 1.1563 | 34.3% ± 0.9 | (the same) | 33.3% |
| c50 | 1.1562, 1.1562 | 33.4% ± 1.0 | 33.9% ± 0.9 | 33.3% |
| c51 | 1.1564, 1.1565 | 33.9% ± 0.9 | 33.2% ± 1.0 | 33.3% |
| c52 | 1.1563, 1.1563 | 36.8% ± 1.0 | 34.0% ± 0.9 | 33.3% |
| c53 | 1.1566, 1.1566 | 34.8% ± 1.0 | 32.3% ± 0.9 | 33.3% |
| c54 | 1.1569, 1.1569 | 34.1% ± 1.0 | 33.5% ± 0.9 | 33.3% |

None lost to c45, where the best epoch would have kept it, and the loss crept up 0.0006.
c52 with seed 2 won 35.1% ± 0.9 and with four players 25.5% ± 0.8 (even 25.0%), as good
as c24's tests when it joined base, so `base` takes c52.

## The auction's own income

Stage A's higher income weight won it eight points in the auction (below, "A learned
evaluation"), so the auction has its own weight now: `bid_rate` multiplies the income
part where privates are valued (`eval::private_values`) and nowhere else. Against the
base bot of the section above:

| A, against copies of base | win | even |
|---|---|---|
| base,bid_rate=1.25 | 37.7% ± 1.1 | 33.3% |
| the same, seed 2 | 37.5% ± 1.1 | 33.3% |
| the same, four players | 28.5% ± 1.0 | 25.0% |
| base,bid_rate=1.5 | 37.4% ± 1.1 | 33.3% |
| the same, seed 2 | 36.6% ± 1.1 | 33.3% |
| base,bid_rate=2 | 35.8% ± 1.0 | 33.3% |

So `base` bids at 1.25. On the 187 human deals (`stats`) it pays 223 for the Nord minor,
where people pay 169 and base paid 198, and about 224 for a major's shareholding, where
people and base paid about 190. The cheap privates still go at face, where people pay up
to 30% over it, and bidding takes 74 moves where people take 27.

## Tokens a split unseats

A brown tile that splits a green city takes the other companies' tokens off it until the
layer's turn is over (`State::nsaved`), and the first of those owners' decisions is where
the search ends the line and scores it. So the evaluation saw a company whose only token
was in the city as running nothing. That happens 657 times in the 187 human games, and in
451 of them a company runs more with its token back. `eval::settled` now puts the tokens
back on a copy before scoring, each in the half where its company runs best. A fix, kept
since it is level (the track plans spec, `docs/05-track-plans.md`, stage 1):

| A, against copies of base | win | even |
|---|---|---|
| base, settling | 33.2% ± 0.5 | 33.3% |
| the same, four players | 25.0% ± 0.3 | 25.0% |

Few games change: among these bots 2,175 of the 2,202 end at 450, mostly before brown.

## Rivals beyond the leader

The rivals part subtracted the best rival's score alone, so hurting a player who was not
leading counted for nothing. `rivals_mean` gives that share of the part to the mean of the
other rivals (`eval::rivals`), and the learned score's best rival likewise (the track plans
spec, stage 2):

| A, against copies of base | win | even |
|---|---|---|
| base,rivals_mean=0.125 | 36.7% ± 1.0 | 33.3% |
| base,rivals_mean=0.25 | 36.7% ± 1.0 | 33.3% |
| the same, seed 2 | 36.9% ± 0.9 | 33.3% |
| the same, four players | 28.7% ± 0.9 | 25.0% |
| base,rivals_mean=0.5 | 33.3% ± 1.0 | 33.3% |

So `base` has `rivals_mean 0.25`.

## Track plans

The plans part (the track plans spec, stages 3 and 4): at the root, each company's three
plans, lays that take its track to a stop it cannot reach now (`bot/src/plans.rs`), and at
each position each player's shares times the best plan's value per share, the gain of its
run from the round it could be finished, less the terrain still to pay.

| A, against copies of base | win | even |
|---|---|---|
| base,plans=0.25 | 34.0% ± 0.8 | 33.3% |
| base,plans=0.5 | 33.9% ± 0.9 | 33.3% |
| base,plans=1 | 35.5% ± 1.0 | 33.3% |
| the same, seed 2 | 35.3% ± 0.9 | 33.3% |
| the same, four players | 27.3% ± 0.9 | 25.0% |
| base,plans=1.5 | 31.2% ± 0.9 | 33.3% |
| base,plans=2 | 28.2% ± 0.9 | 33.3% |

So `base` has `plans 1`. The gain is modest. Among bots that value price, 2,186 of these
2,202 games end with a price at 450. On the human deals the bots' games last as many
operating rounds as people's, 12.1 to 12.0, but 100% end at 450 and 1% in Purple, where
people's end in Purple 92% of the time: the bots never rush the trains.

How well plans foresee people's track (`diagnose --plans` on the 187 human games): 36.0%
of people's lays on new track and 20.1% of their upgrades are on a hex of the company's
plans, where the plans name 21.6% of the hexes it could lay on; 17.3% of their tokens go in
a city on the way of some company's plans; and 23.7% of best plans were built in the rounds
they gave themselves, running 19% more than planned when they were, with the trains bought
since.

Blocks per game on the 187 human deals (`stats`), people against `base` before plans:
tokens that lower another company's run when they go down, 5.6 and 3.7; brown splits that
do, 2.8 and 5.8; tokens or lays that lower the run of another company's best plan, 14.9
and 12.4. People block with tokens half as often again as the bot, as the person who played
it found, while it splits cities twice as often. With plans the bot cuts other companies'
plans 19.8 times a game, but its tokens cut runs no more often, 3.4 times, and its splits
5.8.

What plans cost (`botbench`, with the machine busy playing games, so upper bounds), base
against base with plans: an evaluation after one move, mean 26.3 µs to 53.9 µs; a decision,
mean 2.3 to 7.2 ms; a decision at the start of an operating turn, mean 10.0 to 13.6 ms and
slowest 279 to 145 ms.

## Look-ahead to the end of the round

Look-ahead (docs/04-look-ahead.md), parked when the hand-made evaluation misjudged the
positions it reached, tried again on base with c52, which judges the operating rounds
with a model. Each of the best four turns is played on, everyone after it choosing as base
does at beam `reply_beam`, and judged where that stops: after `ahead` turns or at the end
of `ahead_rounds` rounds.

| A, against copies of base with c52 | win | even | games ending at 450, by bankruptcy, in the last set |
|---|---|---|---|
| ahead=1 | 36.0% ± 1.0 | 33.3% | 1,064, 3, 1,135 |
| ahead=2 | 36.6% ± 1.0 | 33.3% | 886, 31, 1,285 |
| ahead=4 | 26.5% | 33.3% | 31 bankruptcies |
| ahead=2, reply_beam=8 | 38.7% ± 1.0 | 33.3% | 1,044, 13, 1,145 |
| ahead_rounds=1 | 39.5% ± 1.0 | 33.3% | 761, 22, 1,419 |
| the same, seed 2 | 41.2% ± 1.0 | 33.3% | 791, 10, 1,401 |
| the same, four players | 37.9% ± 0.9 | 25.0% | 1,235, 36, 1,665 |
| ahead_rounds=1, reply_beam=8 | 53.4% ± 1.0 | 33.3% | 695, 45, 1,462 |
| ahead_rounds=2 | 27.7% ± 0.9 | 33.3% | 777, 10, 1,415 |
| ahead=2, forks=4 | 35.3% ± 1.0 | 33.3% | |
| ahead=2, forks=4, reply_beam=8 | 35.4% ± 1.0 | 33.3% | |
| ahead=2, risk=9.1 | 13.8% ± 0.7 | 33.3% | 480, 36, 1,686 |
| ahead=2, forks=4, risk=9.1 | 12.4% ± 0.7 | 33.3% | 435, 55, 1,712 |

Base against base ends about half its games at 450 and half in the last set. Played to
the end of the round, a turn shows what the round makes of it: the operating round a stock
turn's shares run in, the company a train purchase leaves short. That won by six to eight
points at both seeds and by thirteen with four players, the most any change has (two rounds,
like four turns, lost: the one future drifts from what happens, and the model judges
positions further from any it was sure of), and its
games end in the last set more often, as people's do (92% in Purple on the human deals). So
`base` has `ahead_rounds 1` (a weights file can now set the search as a spec does), and
`base,ahead_rounds=0` is the bot without it. It costs: a fair test took 44 to 47 minutes
beside another, against about 25 for base.

The replies at beam 1 play other companies' track poorly (at one position of game 7 a
reply ran a company for 60 where beam 8 found 240), and at beam 8 two turns of look-ahead
won two points more, and the round won fourteen more: 53.4%, the largest margin yet. It
costs again: that test took 2 hours 44 minutes beside another.

Forks lost to the one future, with and without the better replies. Against copies of base
the one future is nearly exact: the replies are base's own choices, so spreading the chance
over choices people make (`predict`'s temperatures) only adds futures that do not happen.
Forks are for opponents the bot cannot foresee, which a fair test against copies of itself
does not have.

Scoring a future by the chance to win lost badly, with more bankruptcies. The chance comes
from the model's shares, and at two turns most futures of a stock turn end in the stock
round, which the model misjudges (base judges those with the hand-made parts: models there
sold and sat on the cash). The idea is untested until a stock round's future has a chance
the model does not give it.

Beside these, two ideas from game 7 lost or tied. Track plans counted beside the model in
the operating rounds (`model_plans`): at 0.5, 1 and 2, with the best rival's plans deducted
in full, 20.9%, 13.4% and 9.3% (the bots cut plans 27 times a game, not 15, and ran for
less); with the plans moving each player's predicted share before the rivals rule, at
0.05, 0.1 and 0.2, 33.7%, 32.0% and 30.7%. A company counting its president's cash before
buying a train from a sister company (`own_trades`): 33.0% ± 0.5, and base against a field
of it 34.2% ± 0.5.

## Forks, better replies and the chance to win, together

Forks, beam-8 replies and the chance to win had each been tried alone, and two of them lost.
Parts of a bot lean on each other, so the three were tried in every combination on base,
against a field of five bots that look-ahead cannot foresee exactly: base with c52, with
c45 and with c24, base with c52 at noise 0.05, and the hand-made bot with plans 1 (`--b
X:Y:Z`, docs/02-fair-test.md, "Fields"). Every combination played the same 734 deals, so
`learn/factorial.py` measures each effect deal by deal (`data/bin8/factorial1.sh`).

| forks | replies' beam | score | win against the field |
|---|---|---|---|
| 1 | 1 | share less rivals | 47.5% ± 1.1 |
| 4 | 1 | share less rivals | 49.4% ± 1.0 |
| 1 | 8 | share less rivals | 52.0% ± 1.1 |
| 4 | 8 | share less rivals | 55.4% ± 1.1 |
| 1 | 1 | chance to win, 9.1 | 53.3% ± 1.1 |
| 4 | 1 | chance to win, 9.1 | 59.6% ± 1.0 |
| 1 | 8 | chance to win, 9.1 | 63.4% ± 1.0 |
| 4 | 8 | chance to win, 9.1 | 68.5% ± 1.0 |

On average over the other two, forks gained 4.2 points (± 0.7), the better replies 7.4 and
the chance to win 10.1. The chance to win gained 1.5 more with forks and 2.1 more with the
better replies; nothing else interacted. Each alone was worth far less: the chance to win
5.8 points, forks 1.9. Against copies of itself the one future is exact, so neither forks
nor a score that weighs futures had anything to do; against a field they do.

The chance to win lost at two turns of look-ahead (13.8%) because a stock turn's futures
ended inside the stock round. At the end of the round they end where an operating round
starts, which the model judges well. It also hands a stock turn's futures to the model in
place of the hand-made parts, so its sharpness was varied on the first combination: at 1,
the model's share alone, 47.9% (+0.4 ± 1.4, nothing); at 4, 55.3% (+7.8); at 9.1, 53.3%;
at 16, 52.1%. The gain is the score's shape, not the model, and it is best gentler than the
9.1 that fits who wins. With forks and beam-8 replies, 4 won 68.7% ± 1.0, the same as 9.1
(+0.3 ± 1.2 by deal).

Those bots end many more games by bankruptcy, 243 to 301 of 2,202 against 59 for base, and
in all but a handful it is a rival who goes bankrupt. Most of those games A wins.

It costs: a test of the best took six and a half hours beside another, against 45 minutes
for base. Five tests crashed with malloc aborts under the load, in different places in safe
code, one after five and a half hours, so tests now keep a journal (`fairtest --journal`)
and are taken up where they stopped.

## The champion confirmed

The best of those, base with forks 4, beam-8 replies and the chance to win at 4, against
copies of base, and against a field of its variants it cannot foresee exactly: base, base
at noise 0.05, base with the chance to win alone (one future, beam-1 replies), and the
refit weights with c45 and look-ahead to the end of the round (`data/v2/confirm`).

| against | win | even | games ending at 450, by bankruptcy, in the last set |
|---|---|---|---|
| copies of base | 55.9% ± 1.0 | 33.3% | 375, 255, 1,572 |
| the field of base's variants | 54.0% ± 1.0 | 33.3% | 325, 425, 1,452 |

So `base` has `forks 4`, `reply_beam 8` and `risk 4`. Seed 2 and four players are still
to come, behind the test of everything at once. Both tests took nine hours side by side,
and both ran on the program from before the track plans' cache was fixed (69d45e1; the
reports' first line names the commit checked out when they ended, not the program's).
