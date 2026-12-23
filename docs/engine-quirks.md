# Engine quirks

Places where the engine looks wrong. Where the quirk is part of the rules as the site plays
them, the simulator matches it. Where it comes from the engine's caches or bookkeeping, the
simulator does what the rules say instead.

## Map changes that leave the graph stale (not copied)

`Engine::Graph` caches what each company's track reaches, and laying a tile or placing a
token clears the cache. Three changes in `game/g_1894/game.rb` skip the clear:

- `place_home_token` puts down the home tokens of Ouest, Nord and CFOR with
  `city.place_token`.
- `place_home_token_brown_tile` does the same for a company whose reserved home city is
  already brown.
- `late_corporation_home_hex` adds the reservation for a late company's chosen home.

`action_processed` also moves a reservation on a split brown city without a clear, and
`Graph#clear` keeps a `route_info` that once found `route_train_purchase`. A company whose
graph was cached before such a change keeps the old answers until the next clear: in
`random-52`, Nord's home token fills the city on G14, yet the engine still lets Belge lay
track at H15 through it.

The simulator answers every graph question from the map as it is. It used to copy the
staleness, which took a module of its own and a replay of every question the engine asks in
every position. Dropping it changed 31 of the 6.86 million positions in the 10,000 random
games, one position in `traces/random.txt.gz`, and nothing in the recorded or human games.
The tests `two_home_tokens_block_track_at_once` and
`a_late_home_closes_the_token_step_at_once` pin two of the cases.

The order of events within one action is still the engine's: after a token on a split
brown city, the next company's steps are checked before `action_processed` moves the
reservation.

## Paris offers brown tiles it then refuses

`G1894::Step::Track#legal_tile_rotation?` handles the green Paris tile on its own: a brown
tile may go down at the old rotation if PLM is in the first city, or turned half way round
if not, with no other test. But `Tracker#lay_tile` then runs `check_track_restrictions!`,
which needs every old city to keep all its exits on one new city. G1894 skips that check
for the tiles that split a city, not for the brown Paris tiles. In `random-1008808`, PLM sits
in the second city, both brown Paris tiles would drop the track on two edges at the forced
rotation, and the engine refuses them, although its tile picker offers them. The simulator
lists only lays that pass the check (`State::track_kept`). The test
`paris_refuses_brown_tiles_that_drop_track` pins it.

## Two brown homes, one token

If both home cities of Ouest, Nord or CFOR are brown before the company first operates,
`place_home_token_brown_tile` queues the same unused token for each. Once the first is placed,
the second entry refers to a token that is already down, and the game cannot go on. The
simulator still reports no legal moves there, as the engine does. It is a bookkeeping slip,
not a rule, so the next step is to give the second city the company's next token, as the
rules intend; until then, games that reach it stop.
