# Step 5: track plans

## Goal

Each company gets plans: a network a few lays, upgrades and a token away that would pay
more, found from the tiles left, the colours the phase allows and the slots in the cities.
A position is worth more as companies get closer to their plans and less as their plans
are cut, so rivals' plans give a token or a lay its blocking value.

A person playing the bots in the site's UI found them bad at blocking with tokens, which
is very powerful in 1894, particularly with brown city upgrades, and their stock
evaluation otherwise pretty good. The bot cannot see a block. It searches the rest of its
own turn (`bot/src/search.rs`) and judges where the turn leaves it with `bot/src/eval.rs`,
whose income part routes each company's trains on the map as it stands (`Map::revenue`,
`sim/src/router.rs`). So:

- a lay that pays only after two or three more lays scores nothing until the last one;
- a token is worth only what it changes in today's runs;
- other players count only through the best rival's total (the rivals part), so hurting a
  player who is not leading counts for nothing.

People split a green city about seven times a game (`traces/human.txt.gz`). In game
249321, at OR2.2, AG and Belge share Belge's home E16, a green 619. AG lays X23 there and
keeps the half with two of the four exits. Belge, whose token is off the map until AG's
turn is over, is left with the other two.

Plans count only once they win a fair test against `base` (`docs/02-fair-test.md`). Each
piece below is tested on its own.

## What growth and frontier taught

Two parts already tried to see past the map as it stands (`docs/fair-tests.md`, "Growth
and frontier"). Growth (`longer_train`) counted what a company's run would gain with a
longer train than it owns. Frontier (`loose_ends`) counted the best two stops on hexes its
loose track points into, for the operating rounds left, less the terrain, where a tile in
the supply could join them (`State::frontier`, `State::could_lay`). At full weight they
won 31.7% and 30.8% against `base`, and at lower weights they were level. On the human
deals the bots laid much the same track and tokens with them as without. Why shapes this
design:

- **One lay away is what the search already sees.** A company lays two tiles a turn, so a
  stop on the next hex is mostly within the turn's reach. Plans look two turns out or
  more.
- **Stops are not runs.** Frontier counted a stop at face for every round left, whether or
  not the trains could use it: a company with one 2 train and two good stops gains nothing
  from a third, and no route passes a full city. Plans are valued only by the router.
- **Pointing is not building.** Every loose end aimed at a city scored, so a stub four
  lays from its city scored like the lay that reaches it. A plan's value grows with its
  progress and counts from the round it could be finished.
- **Trains it may never buy.** Growth credited track for a train the company did not own.
  Plans route the trains it has, or the one it must buy.
- **Only for oneself.** Neither part looked at another company's prospects.

Stage A (`learn/stage_a.py`) still fitted frontier a weight of 1.4 and growth −1.3: what
lies past the map as it stands predicts how games end, though neither hand-set part won.

## Done when

1. With the new part and settings off, as they are by default, fair-test reports are
   byte-identical to today's.
2. `why --plans` and `play`'s `plans` show each company's plans at a position, and
   `diagnose` reports how well they foresee people's track ("Checking plans", below).
3. `stats` counts blocks, tokens and lays that cut another company's run or plan, for
   people and for bots on the human deals, before and after.
4. A bot with plans beats `base` in a fair test by at least two standard errors, with
   three players. Four players are reported.
5. Its cost is in `docs/benchmarks.md` and within the targets: an evaluation after a
   one-move change under 50 µs on average, the slowest decision at the start of an
   operating turn under 100 ms.
6. A learned model trained with plan features is compared with one trained without, from
   the same data and seed: foresight on the held-out human games, and fair tests against
   `base` and against each other.

## The rules plans rest on

From the simulator, which matched the engine (files named are the engine's):

- **Lays.** A company lays up to two tiles a turn, at most one an upgrade, never twice on
  one hex (`TILE_LAYS` in `g_1894/game.rb`; `tile_lay_allowed`). It lays where its track
  reaches, with the new tile's exits meeting that track (`lay_moves`), and pays the
  terrain on the tile replaced (`upgrade_cost`). A hex a player's private blocks takes no
  tile (`blocked_hex`). Track comes before the token and the run, so a lay counts in the
  same round's run.
- **Tiles.** Yellow in Yellow, green from Green, brown from Brown (`PHASE_TILES`); the
  supply has no gray tiles. An upgrade gives the old tile back (`place_tile`), so the
  supply limits what is on the map at once, not ever. The only plain yellow city is the
  straight 57, ten copies, so a white city can be crossed only straight across until it
  turns green. Green cities are 14, 15 and 619, four of each, each a city of two slots,
  worth 30. Town hexes take a yellow tile with two towns, one copy of each layout, and
  never upgrade. Paris, Bruxelles and Lille have tiles of their own.
- **Brown cities split.** X16 to X24, two copies each, replace a green city with two
  cities of one slot, worth 40 each, which share its four exits two by two: for each green
  tile, three brown tiles, one for each way of pairing the exits
  (`BROWN_CITY_*_UPGRADE_TILES`). The exits stay as they were (`track_rotation_ok`). Any
  company whose track reaches the city may split it, with a token there or not. A green
  city may not be upgraded in Purple (`upgrades_to`), so what stands then stays.
- **Tokens after a split.** The city's tokens come off. The layer's goes back at once,
  into the half it chooses (the home-token step). The others go back only when the layer's
  turn is over, after its run and trains, in operating order, each into either half, "even
  the one already containing a token" (`g_1894/step/update_tokens.rb`), squeezed in past
  its one slot. Until then they are off the map.
- **Blocking.** A city blocks a company when every slot holds another company's token
  (`node_blocks`, `Router::blocked`). A route may end there but not pass through. An empty
  slot reserved for a company keeps others' tokens out but lets routes through. Offboards
  end routes, towns never block, and London blocks without a ferry marker and takes no
  token.
- **Slots through the colours.** A token closes a yellow city at once, until someone
  upgrades it to green and opens a second slot. It closes a green city only as the second
  token. A split closes the half a token goes into at once, for that half's two exits, and
  cuts every route that crossed between the pairs. A token closes the gray one-slot
  cities, G18 and H3, for good.
- **Tokens.** One a turn, in a city the company's track reaches (`tokenable_cities`),
  never two in one hex (`tokenable_with`), each at its price in `CORP_TOKENS`.

## Plans

### What a plan is

A plan belongs to a company: up to `plan_lays` lays (default 4, two rounds of track) and
at most one token. A lay is a hex, a tile and a rotation, with the tile it replaces. Each
is a legal lay for the company once the plan's earlier lays are down: its track reaches
the hex, a copy is left after the earlier lays took and returned theirs, the phase allows
its colour now, and the rotation passes the simulator's checks. A plan lays on a hex once.
Its token goes in a city its track reaches, in a slot the company could take.

A plan's run is the company's best run with the plan's lays down, from the router, with
the planning trains: its own, or the cheapest in the depot if it has none, as income uses,
and a 7 for a D, as train life does. Only floated companies with a token on the map have
plans.

### Finding plans

At the search's root, for each such company:

1. **Walk out.** From each hex side the company's track could go on from (`Graph::hexes`),
   a cheapest-first search over hex sides finds the fewest lays to reach each hex, and the
   tile and rotation each would use. Crossing a hex whose track already joins the two
   sides is free; a white hex costs a yellow lay with a tile that joins them; a hex with
   track costs an upgrade, if some tile could keep its paths and join them. A city that
   blocks the company is a wall, but a yellow one can be crossed by upgrading it to green.
2. **Targets.** Each stop the walk reaches that the company's routes cannot reach now is a
   target: a city, a town, an offboard, a bonus stop. Rank them by what the stop is worth
   once the plan's tiles are down, plus any bonus, less the terrain on the way.
3. **Route the best.** Place the lays of each of the best eight on a copy of the position
   and route it; likewise pairs among the best four whose lays agree, and each with the
   token on its way that adds most.
4. **Keep three.** The three with the most value, below, and different targets are the
   company's plans. Ties go by hex, tile and rotation, so plans are repeatable.

The walk only proposes; the router judges. Track that loops back, routes too long for the
trains, a city full of others' tokens: all of it shows in the routed run.

### Valuing a plan

At every position the search scores, each plan is looked at again:

- A lay whose hex now has track with every path the plan's tile would add is **done**,
  whoever laid it. One whose hex still holds the tile it would replace is **to do**, if a
  copy is left. Any other is **cut**, and the plan with it. The token is done, to do if
  its city still has a slot for the company, or cut.
- The plan's **run** is the company's best run with its lays to do placed on a copy of the
  position, with the position's trains and tokens. Its **gain** is that run less the run
  income counts, which already has the done lays.
- It is **finished** in the operating round when its last lay or token could go down, at
  two lays a round, one upgrade and one token. The current round counts if the company has
  not yet built in it, or has a lay left.
- It earns its gain from that round on, track coming before the run, to the end of the
  rounds income counts.
- Its **value** is the gain times those rounds times `pay_rate`, less the terrain and
  token it still costs, and never below 0. A tenth of that is its value per 10% share.

A company's plan value is the best of its plans'; they are alternatives, not a sum. The
`plans` part is each player's shares times the per-share plan values, as for income, with
a weight of 0 in `base`.

Progress counts by itself, a round at a time: lays that bring the finish a round closer
add a round of the gain. A plan of four lays still needs two rounds after its first, so
the first scores only once the second is down, which the beam has to see. The last lay
turns the gain into income, so nothing counts twice.

### Judged from the root

Plans are found at the root, as the horizon and a model's gate weights are (`eval::Root`),
and valued at each position. Found again at each position, a cut plan would give way to
the next, nearly as rosy on paper, so neither a block nor a loss would show, and the bot
could make any lay look good by finding it a new reason. It still keeps no plan between
decisions: each decision is a new root. Plans are cached by map, phase, company, trains
and ferry, so a stock round finds them once.

Three plans with different targets, valued as the best still open, keep a block honest. A
company whose best plan is cut falls back on its next, and the block counts the
difference, not the whole plan.

### Blocking

Every company's plans are valued at every position, the rivals' with the bot's own. After
a token, each plan is routed again with the token on the map: a plan or a run through a
city the token closes falls. After a lay, a plan whose hex now holds a tile without its
paths is cut, and so is one that needed the copy just taken. The loss comes off the totals
of that company's shareholders: through the rivals part it is the bot's gain, and through
the bot's own shares in that company, its loss.

A brown city needs no rule of its own once its tokens are back. Each pairing of the exits
is a lay the search already tries, and so is the half the layer's token goes into; what
the split does shows in the others' runs and plans on the split map.

**Saved tokens.** Between a split and the end of the layer's turn, the other companies'
tokens are off the map (`State::nsaved`). When the next decision is another player's, the
search ends the line there and scores it, and today's evaluation does not know the tokens
are waiting: in the game above, Belge's only token was on E16, so until AG's turn is over
Belge runs nothing. Before scoring such a position, `eval::settled` puts the tokens back
on a copy, in operating order, each in the half where its company runs best, the first of
equals, and the copy is scored. This fixed today's evaluation, tested first and on its own
(`docs/fair-tests.md`, "Tokens a split unseats").

**Rivals beyond the leader.** The rivals part subtracts the best rival's score, so a block
on anyone else counts for nothing. A setting `rivals_mean` blends in the others: the
deduction becomes `rivals × ((1 − m) × best + m × mean of the others)`, today's part at 0.
It is tested on its own, and plans with its best value.

**Threats.** A plan may never be finished if another company closes its way first. With
`threat` above 0, each threatened city on a plan's way takes that share off its value. A
city is threatened when it has one slot left for the company and another company reaches
it (`tokenable_cities`) with an unused token it can afford; or when it is green, brown
tiles are allowed, a copy is left of a split that would part the plan's two sides, and
another company's track reaches it. The company's own token there lifts the first threat,
which gives a defensive token its value. A rival's token there cuts the plan, which gives
the block the rest.

### Steering the search

Beams of 4, 8 and 16 were level (`docs/fair-tests.md`, "The beam"): the search is short of
a score that sees past the turn, not of lines. It already tries every legal lay and token,
so the part alone should make it build toward its plans and close others'. Steering comes
last, with two jobs:

- **Keep plan lines.** A plan's first lay may score worse than others until its second
  goes down. With `plan_slots` above 0, the beam keeps that many lines whose moves all
  follow one of the company's plans or cut a rival's, even where their scores would drop
  them.
- **Save time.** Lays are the costly candidates: each changes the map, and now routes
  plans as well as runs. With `lay_cap` above 0, the search scores every lay on a hex of
  any company's plan and every split, and at most `lay_cap` other lays, those nearest the
  company's tokens first.

### Features for the learned model

The model's features carry each company's run and token count but no map
(`bot/src/features.rs`); step 3 left the map out until foresight showed something missing.
Plans put a company's prospects in a few numbers:

- per company: the best plan's gain per round, in hundreds; the rounds to finish it; how
  many of its three plans are open; how many cities on its way are threatened;
- per player: the `plans` part, in `PLAYER_PARTS` with the other parts.

In play they come from the root's plans valued at the position, as the parts' horizon
comes from the root; in training data each position is its own root (`own_horizon`). They
change the model's inputs, and a model file states how many it takes, so models trained
before refuse to load, saying why. `positions` reads traces, so games already played can
be featured again without playing them again.

A learned evaluation counts a block on any rival already: the bot's score is its predicted
share less the best rival's, and shares are softmaxed, so whatever lowers any rival's
score raises the bot's share.

## Checking plans

Before any game is played, check that plans aim where people build. `diagnose` gains, on
the human games:

- **Cover.** Of people's lays, the share on a hex of one of the company's plans at that
  decision, by phase, beside how many hexes the plans name, so that naming every hex
  cannot look good. Of their tokens, the share in a city on the way of the company's plans
  or a rival's.
- **Reliability.** For each company's best plan at the start of an operating round, how
  often it was built in the rounds it gave itself, and the company's run then against the
  plan's.

`stats` counts, per game, the tokens that cut another company's run when they go down,
those that cut another company's best plan, and the splits that cut another company's run.
People against bots on the 187 human deals shows how much blocking the bots leave out, and
whether plans close the gap.

## Easy to get wrong

- **Saved tokens.** Score a position with tokens waiting as if they were back. Plan values
  need it too.
- **The supply runs in order.** Two lays of the last 57 cannot both happen, but a plan
  that upgrades a 57 gives one back. Count a plan's tiles lay by lay.
- **Whose walls, which turns.** A city with the company's token never blocks it, however
  full. The walk must not turn in a white or yellow city without an upgrade to green.
- **Mid-turn.** A company that has laid once this round has one lay left, and no upgrade
  if the first was one. One that has run this round builds again only next round.
- **The router's cost.** A planned map is a copy of the position with a few tiles placed.
  Cache its runs by the position's map key mixed with the lays to do. Fingerprinting each
  copy through `map_key` would push the position's own map out of `LAST_MAP` at every
  plan.
- **Caches change no answer.** Key plans by everything they depend on, or a fair test's
  report would depend on which thread played which game. Find plans only when the part,
  plan features or steering need them, so `base` stays as fast and byte-identical.
- **Plans are hopes.** They assume nobody builds or tokens in the way and the company
  builds nothing else. That is why they count through a weight and the threats, and why
  each company keeps three.
- **Stock play changes too.** The part raises the worth of shares in companies with good
  prospects. The person found the bots' stock play good: compare the stock numbers in
  `stats`, not just the win rate.

## Shape of the code

- **`sim/src/track.rs`**: for every tile and rotation, the pairs of hex sides its paths
  join, worked out once like `map::laid_table`; and `State::lay_joining(c, h, from, to)`,
  a tile and rotation company `c` could lay on hex `h` to join two sides, by the checks
  `lay_moves` makes (supply, phase, `upgrades_to`, `track_rotation_ok`, `track_kept`,
  `blocked_hex`), whoever's turn it is. The rules stay in the simulator and the judgment
  in the bot. A test checks it against `lay_moves` at positions of the human games.
- **`sim/src/graph.rs`**: `tokenable_cities` becomes public.
- **`bot/src/plans.rs`**: `Plan`, in fixed arrays and `Copy`; `find`, a company's three
  plans at a root, with its cache; `value`, a plan at a position. (`eval::settled`, a copy
  with the saved tokens back, is already in.)
- **`bot/src/eval.rs`**: `Root` gains every company's plans, which `root` finds when
  needed, and `Outlook` each company's plan value per share. `PARTS` gains `plans` before
  `rivals`, since a player's own score sums the parts up to `RIVALS`; weights files name
  their parts and a model weights its own feature columns, so both still read. `SETTINGS`
  gains `plan_lays`, `threat` and `rivals_mean`. `standings`, `part_values` and
  `outlook_lines` take the root rather than the horizon.
- **`bot/src/search.rs`**: `Bot` gains `plan_slots` and `lay_cap`, set in a bot spec like
  `beam`.
- **`bot/src/features.rs`**: the plan features, and `plans` in `PLAYER_PARTS`. Until then
  `all_parts`, which turns on every part but rivals for the features a model scores every
  position by, leaves `plans` off.
- **Tools**: `why --plans`, with plan values in `--outlook`; `play` gains
  `plans [COMPANY]`; `diagnose` cover and reliability; `stats` the blocks; `botbench` the
  cost of finding plans at a root and of an evaluation with them.
- **Tests**: in `bot/tests/eval.rs`, a plan two turns away is found; its value grows as
  its lays go down and turns into income at the last; a token on its way cuts it. (A test
  that settling puts every waiting token back is already in.) In `sim/tests/rules.rs`, the
  split's rules from game 249321: the others' tokens wait until the layer's turn is over,
  and may go into a half already holding one.
- The league's gene table gains `plans` once `evaluate` uses it (`docs/league.md`).

## Order of work

Each stage ends with a test that passes and a commit with its fair-test result. Each
winner also gets a four-player fair test, and its blocks and stock play from `stats` on
the human deals.

1. **Saved tokens.** Settling against `base`. It is a fix: keep it if level or better, as
   the auction's settling was. Done: level, and kept.
2. **Rivals beyond the leader.** `rivals_mean` of 0.25 and 0.5 against `base`. Done: 0.25
   won 36.7% ± 1.0, and `base` has it.
3. **The planner.** `lay_joining`, `plans.rs`, `why --plans`, cover and reliability, the
   blocks in `stats`, the cost in `botbench`. Fair-test reports stay byte-identical. Done,
   but for pairs of targets and tokens in plans, which the first planner leaves out.
4. **The plans part.** `plans` of 0.25, 0.5 and 1 against `base`, with the best
   `rivals_mean`; then `plan_lays` of 6 against 4. Done but for `plan_lays`: 1 won 35.5% ±
   1.0, and `base` has it (`docs/fair-tests.md`, "Track plans").
5. **Threats.** `threat` of 0.25 and 0.5 against the best of stage 4.
6. **Steering.** `plan_slots=2` against 0, and `lay_cap` for the time it saves at no loss.
7. **Features.** Stage C's data featured with and without plans, a model trained on each,
   and the comparison of "Done when" item 6.

## Not in this step

- Plans that use privates' abilities: LRC's extra lay, the teleports, the London token.
- Plans made together for companies one president runs, one building or blocking for the
  other. Their values add up through the shares, but nothing plans them as one.
- Rivals answering a block. That is look-ahead (step 4), parked.
- Threats to today's runs rather than plans: the router would have to say which stops a
  run uses.
- A network over the raw map, or one that proposes lays.
- Plans longer than about three operating rounds.

## Open questions

1. **Colours to come.** A plan uses the colours the phase allows now. Should one made in
   Blue use brown tiles when Brown is a train away? A split is worth planning before it
   can be laid.
2. **Planning trains.** The trains the company has, or the one it is about to buy?
   Planning with what it has shows that a company running two of its 2, 3, 3, 3 needs a
   network for four; planning with a longer train is what growth did.
3. **Cost.** Terrain and tokens come off a plan's value at face. Treasury money also buys
   trains: should a plan that leaves the company short of its next train count that, as
   train life does?
4. **How far and how many.** Four lays or six, three plans or more, eight routed or fewer?
   Each costs routes.
5. **Companies yet to run.** A company floated but not yet operated has no token on the
   map, so no plans, and income guesses its revenue. Should it plan from its home as if
   its token were down, so that stock rounds see which homes have prospects?
6. **Rivals' plans at full value.** A rival may not build what our planner would. Discount
   their plans, or leave it to the weight?

## Decided

- Plans are found at the root and valued at every position, as the horizon is.
- Plans are valued only by the router, with the company's trains, never by stop values.
- The bot keeps no plan between decisions; plans are cached by map, like runs.
- Brown cities get no rule of their own beyond settling the tokens they unseat: the search
  tries every split and every half, and the plans show what each does.
