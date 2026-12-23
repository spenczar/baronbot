# Engine quirks

Places where the engine looks wrong. The simulator matches the engine anyway.

## Map changes that leave the graph stale

`Engine::Graph` caches what each company's track reaches, and laying a tile or placing a
token clears the cache. Three changes in `game/g_1894/game.rb` skip the clear:

- `place_home_token` puts down the home tokens of Ouest, Nord and CFOR with
  `city.place_token`.
- `place_home_token_brown_tile` does the same for a company whose reserved home city is
  already brown.
- `late_corporation_home_hex` adds the reservation for a late company's chosen home.

A company whose graph was cached before such a change keeps the old answers until the next
clear. In `random-52`, Nord's home token fills the city on G14, yet Belge can still lay track
at H15 through it, because Belge's graph was cached in the previous operating round. In
`random-1000894`, LF's home reservation and then its token fill a city on H9, and CFOR is
still offered a token there. The engine then refuses it: `City#place_token` checks the
city afresh and finds no slot. The same happens after a reservation moves on a split brown
city. The oracle and the simulator list a city from the cached list only if it passes that
fresh check (`Oracle#tokens`, `State::token_moves`); the old oracle listed them, and bots
found the move in their search, where the simulator panicked applying it.

`action_processed` also moves a reservation on a split brown city after a token, by which
time the next company may already have started its turn and asked the graph.

What counts is when each cache filled, and the questions that fill them come from all over:
`can_buy_ferry_marker?` in `SpecialBuy#actions`, `can_token?` in `Token#actions`,
`route_info` in `Route#actions` and `must_buy_train?`, and the oracle's own
`connected_hexes` and `tokenable_cities`. `route_info` stops walking once it finds a route,
and `can_token?` stops at its first tokenable city; neither fills the other caches when it
stops early. `Graph#clear` keeps a `route_info` that found `route_train_purchase`.
`sim/src/cache.rs` tracks all of this; `State::note_queries` asks the questions each position
asks. The tests `two_home_tokens_leave_the_graph_stale` and
`a_late_home_leaves_tokenable_cities_stale` pin the cases above.

## Paris offers brown tiles it then refuses

`G1894::Step::Track#legal_tile_rotation?` handles the green Paris tile on its own: a brown
tile may go down at the old rotation if PLM is in the first city, or turned half way round
if not, with no other test. But `Tracker#lay_tile` then runs `check_track_restrictions!`,
which needs every old city to keep all its exits on one new city. G1894 skips that check
for the tiles that split a city, not for the brown Paris tiles. In `random-1008808`, PLM sits
in the second city, both brown Paris tiles would drop the track on two edges at the forced
rotation, and the engine refuses them, although its tile picker offers them. The oracle and
the simulator list only lays that pass the check (`Oracle#track_allowed?`,
`State::track_kept`). The test `paris_refuses_brown_tiles_that_drop_track` pins it.

## Two brown homes, one token

If both home cities of Ouest, Nord or CFOR are brown before the company first operates,
`place_home_token_brown_tile` queues the same unused token for each. Once the first is placed,
the second entry refers to a token that is already down, and the game cannot go on. The oracle
reports no legal moves there (`Oracle#stuck?`), and so does the simulator.
