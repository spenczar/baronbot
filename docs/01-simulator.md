# Step 1: a fast 1894 simulator

## Goal

A Rust crate that plays 1894 by exactly the same rules as the 18xx.games engine, fast
enough for look-ahead and training. Nothing else: no bot, no learning, no interface.

Today a bot game takes about 1.4 s, over 70% of it spent finding routes and legal tiles,
and copying a position takes about 0.3 s. Look-ahead needs both to be far cheaper.

## Done when

1. `cargo test --release` replays `traces/recorded.txt.gz` (5 finished games, 3,670 positions)
   and `traces/random.txt.gz` (120 odd games, 85,008 positions). Every state and every
   list of legal moves matches.
2. 10,000 fresh random games match, made with
   `bin/oracle random --games 10000 --seed 1000000`. That takes about 9 core-hours, so
   run it on a big machine or overnight, in batches.
3. 1,000 games played by the Rust code with its own random moves pass `bin/oracle check`.
   This catches mistakes the first two cannot, because the engine did not pick the moves.
4. The benchmarks below are run and recorded in `docs/benchmarks.md`.

A mismatch is never accepted, explained away or skipped. If the engine itself looks wrong,
write it up in `docs/engine-quirks.md` and match the engine anyway.

## The reference

The engine in `engine/` (18xx.games at the commit pinned in `setup.sh`) is the authority.
`lib/oracle.rb` turns its positions into text. **Do not edit `engine/`.** Change
`lib/oracle.rb` only to fix a proven fault, then rebuild both trace files and say why in
the commit.

    bin/oracle show traces/random.txt.gz random-17 240    # the full text of one position
    bin/oracle check mygames.txt                          # replay traces the port wrote

The oracle has been tested three ways. All 3,665 moves in the five recorded games are on
its legal lists. Every listed move sampled was accepted by the engine. Unlisted moves the
engine did accept fell into the kinds listed under "Where the engine is looser".

### Trace files

Games are separated by a blank line. Four header lines, then one line per position:

    game random-17
    seed 17
    players A,B,C
    setup major=PLM teleport=SAC
    0 4a6f1c02b7d8e913 0d2f6a8890b1c4e7 12 bid LS 95
    1 ...
    702 9be1... e3b0c44298fc1c14 0 end

The fields are position number, state fingerprint, legal-move fingerprint, number of legal
moves, and the move then played. The last line's move is `end`. A game may also stop early
at `end`, because it reached 3,000 moves or a position the engine cannot leave.

A fingerprint is the first 16 hex digits of the SHA-256 of the UTF-8 text.

The seed only matters to the Ruby side. The port reads `setup` instead: `major` is the
French company sold with its major shareholding, `teleport` is SAC or GLG, whichever is in
the game.

### State text

One item per line, each ending in a newline, in this order:

| Line | Notes |
|---|---|
| `round SR9` | `AUCTION`, `SR<turn>` or `OR<turn>.<n>` |
| `phase Brown` | |
| `turn CFOR capital` | who acts, then the kind of decision; left out when the game is over |
| `order A,B,C` | current player order |
| `queue CFOR,Belge` | operating rounds: this company and those still to go |
| `passed A,B` | stock rounds: pass order so far |
| `player A cash= certs= worth= shares=Belge:3*,CFOR:6 privates=SQG` | by name; `*` marks the president; shares and privates by code |
| `bids LS A:95,B:100` | auction only; by private, then price |
| `corp PLM ...` | by code; `corp LF unopened` until it is parred |
| `depot 5+1:1 6:2 7:3 D:*` | trains left, in order of sale |
| `hex D3 X18/0 CFOR\|Ouest` | see below |
| `over A:10193 B:9983 C:3713` | only at the end; by score, then name |

Decision kinds: `auction open stock capital track token run dividend train discard private
home_token replace_token teleport_token`.

Company fields, in order: `owner cash price par ipo market treasury floated trains tokens
left ferry privates`. In `price=85@4,4#0` the parts are price, row and column on the market,
and place in the arrival order on that space, which breaks ties in operating order.
`treasury` counts redeemed shares, which are not part of `ipo`. `tokens` are `HEX.CITY`,
sorted as text. `left` lists the prices of unused tokens.

Hexes run by letter, then number. A hex appears once it has a laid tile, or when a printed
tile holds a token (`-` for the tile). Tiles are `NAME/ROTATION`. Each city's tokens are
sorted and joined with `+`, cities are separated by `|`, and an empty city is `.`.

### Move text

| Move | Meaning |
|---|---|
| `pass` | also "done" and "skip" |
| `bid LS 95`, `par PLM 100`, `home H9` | `home` picks a late company's home |
| `buy PLM ipo`, `buy PLM market`, `sell CFOR 4` | |
| `redeem 2`, `reissue` | |
| `lay X19 2 B9` | tile, rotation, hex |
| `token D3 1` | city index from 0; also used for home and replacement tokens |
| `run 290` | total revenue; the routes themselves are not recorded |
| `pay`, `hold` | |
| `train depot`, `train Nord 4 1`, `trade 5+1` | from the bank, from a company at a price, trade-in |
| `private SQG 80`, `ferry`, `discard 3`, `bankrupt` | |
| `LRC lay 7 2 I6`, `SAC lay ...`, `SAC token D17 0`, `LS token A12 0` | private abilities |

The legal-move text is every legal move sorted by byte order, one per line. Moves that take
an amount appear once as a range: `bid LS 95..240`, `private SQG 35..140`,
`train Nord 4 1..188`, `run 0..290`. The top of the `run` range is the best possible total,
so **every operating turn also tests the route finder**.

## Rules that are easy to get wrong

These were checked against the engine source. File names are under `engine/lib/engine/`.
The 1894 code is `game/g_1894/`, about 1,900 lines, and it leans on shared code in `step/`,
`round/`, `share_pool.rb`, `stock_market.rb`, `graph.rb` and `game/base.rb`.

**Shares and money**
- Shares in a company's own treasury, sold for the first time or redeemed, pay dividends to
  the company. Shares in the market pay nobody.
- A company floats at 60% and receives ten times par at once.
- Redeeming: market price, up to two shares in the first OR of a set and one after that. The
  two starting companies may not redeem. The price does not move.
- Reissuing is allowed only when more shares are redeemed than are still for sale. All
  redeemed shares go back at 100 each and par becomes 100.
- The market holds at most 50% of a company.

**Share price**
- Right at the end of a row moves up. Left at the start of a row moves down. Down stops where
  the row below has no such column.
- Selling moves the price down one row per share, after the sale is paid at the old price.
- At the end of a stock round, a company whose shares are all held by players or redeemed
  moves up one. It moves one more if its space is gray, and one more if the president's
  shares plus the redeemed shares make 80%.
- On a gray space, shares do not count toward the certificate limit, holdings may pass 60%,
  and the president may buy two shares in a turn.
- Reaching 450 ends the game immediately.

**Certificates**
- Limits: 18 for three players, 14 for four. Privates count. The president's share is one
  certificate.
- A player over the limit who can sell must sell, and may do nothing else until back under.

**Track and tokens**
- Two lays per turn, at most one of them an upgrade, never twice on the same hex.
- Brown city tiles split the city. The company laying the tile chooses its side at once. The
  others choose at the end of that turn, and may pick a side that is already full.
- 14, 15 and 619 each upgrade only to their own three brown tiles. These upgrades are barred
  in Purple.
- Track and tokens are skipped in the last set of operating rounds.
- Nord, Ouest and CFOR have two home cities each.

**Trains**
- Trade-in prices are in `game.rb`. One trade-in per turn.
- A company with a route must own a train. If it cannot pay, the president does, and must buy
  the cheapest depot train or any train from another company at up to face value.
- In a forced purchase the president may sell only as many shares as are needed.
- A 5+1 train visits up to five stops of any kind, plus one more if it is a town.

**Revenue**
- Luxembourg is worth the best other stop on the route. The Netherlands with another offboard
  adds 100. London needs a ferry marker, and the London token adds the best non-London stop.
- A route may visit Paris once. Routes may not share track, but may share cities.

**The end**
- The first D train makes the next full set the last. Bankruptcy ends the game at once.

## Where the engine is looser than the game

The engine relies on the website not to offer some moves, so it accepts them if asked. The
oracle treats them as illegal, and the port must too:

- buying a depot train when already at the train limit
- laying a tile of a color the phase does not allow yet
- using LRC to lay a tile that does not fit the hex under the normal rules

Two positions break the engine and are kept out of the traces:

- A company splits a city that holds its own token, then uses a teleport private before
  choosing a side. The teleport takes the waiting token and the game cannot continue. The
  oracle offers only the token choice at that point.
- Nord, Ouest or CFOR first operates after both of its home cities have turned brown. One
  token is queued for both cities. The trace stops there.

## Shape of the code

Suggestions, except the first two, which matter for what comes later.

- `State` is a flat `Copy` struct of fixed-size arrays: no `Vec`, `Box`, `String` or
  `HashMap`, so a copy is one `memcpy`. Aim for under 4 KB.
- `State` has no logging, no history and no randomness. Anything needed to replay a game
  lives outside it.
- Static data (map, tiles, market, trains) is generated from the Ruby source by a small
  script, never typed by hand.
- Precompute, for each tile and rotation, which sides and cities connect. Hexsides on a route
  become bits in a fixed-size mask, so testing two routes for shared track is one AND.
- The route finder must be exact. `lib/router.rb` is a working reference: turn on `exact:` to
  search everything.

```rust
// crate sim

pub struct Move(u64); // packed; Display and Move::parse use the text above

impl State {
    pub fn new(setup: &Setup) -> State;
    pub fn legal(&self, buf: &mut Vec<Move>); // appends to buf, allocates nothing once it has room
    pub fn apply(&mut self, m: Move);         // m must be legal
    pub fn over(&self) -> bool;
    pub fn worth(&self, player: usize) -> i32;
    pub fn text(&self) -> String;             // the state text, for tests
    pub fn best_run(&self, corp: usize) -> (i32, Routes);
}
```

`legal` returns ranged moves as one entry with a low and high. `apply` takes one with the
amount filled in.

## Order of work

Each stage ends with a test that passes and a commit.

1. **Harness.** Read traces, compare text, and on a mismatch print a diff of our state against
   `bin/oracle show`. Write this before any rules.
2. **Static data.** Generate it, and test it against counts taken from the Ruby side.
3. **State text** for the opening position of all 125 games.
4. **Auction and stock rounds**, until every trace passes its first operating round.
5. **Track and tokens.** The largest stage. Legal lays need the connection rules in `graph.rb`
   and the upgrade rules in `game/base.rb`, `step/tracker.rb` and `g_1894/step/track.rb`.
6. **Routes and dividends.**
7. **Trains, forced purchases and bankruptcy.**
8. **Privates.** Teleports and LRC are rare: the 120 random games hold only 106 such moves.
   If they pass too easily, make traces that use them more.
9. **The recorded games**, then the 10,000, then `bin/oracle check` on the port's own games.
10. **Speed.** Only now. Keep every test passing.

Report progress as the share of trace positions that match before the first mismatch in each
game. It gives a number that goes up.

## Benchmarks

Targets are guesses to revise once there is something to measure.

| Benchmark | Now (Ruby) | Target |
|---|---|---|
| Copy a position | 0.3 s | under 1 µs |
| Best run for one company, late game | 3 ms | under 50 µs |
| All legal moves, average | not measured | under 20 µs |
| Random game, start to finish | about 3 s with the oracle's checks | under 10 ms |

## Not in this step

The bots, look-ahead, training, a map display, other 18xx titles, and any Ruby speed work.
