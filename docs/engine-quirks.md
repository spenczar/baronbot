# Engine quirks

Places where the engine looks wrong. The simulator matches the engine anyway.

## Home tokens that leave the graph stale

`Engine::Graph` caches what each company's track reaches, and laying a tile or placing a
token clears the cache. `G1894::Game#place_home_token` (`game/g_1894/game.rb`) puts down the
home tokens of Ouest, Nord and CFOR with `city.place_token` and no clear. It does the same for
a company whose reserved home city is already brown (`place_home_token_brown_tile`). A
company whose graph was cached before that keeps the old answers until the next clear. In
`random-52`, Nord's home token fills the city on G14, yet Belge can still lay track at H15
through it, because Belge's graph was cached in the previous operating round.

What counts is when each cache filled, and the questions that fill them come from all over:
`can_buy_ferry_marker?` in `SpecialBuy#actions`, `can_token?` in `Token#actions`,
`route_info` in `Route#actions` and `must_buy_train?`, and the oracle's own
`connected_hexes` and `tokenable_cities`. `route_info` stops walking once it finds a route,
and `can_token?` stops at its first tokenable city; neither fills the other caches when it
stops early. `Graph#clear` keeps a `route_info` that found `route_train_purchase`.
`sim/src/cache.rs` tracks all of this; `State::note_queries` asks the questions each position
asks. The test `two_home_tokens_leave_the_graph_stale` pins the case above.

## Two brown homes, one token

If both home cities of Ouest, Nord or CFOR are brown before the company first operates,
`place_home_token_brown_tile` queues the same unused token for each. Once the first is placed,
the second entry refers to a token that is already down, and the game cannot go on. The oracle
reports no legal moves there (`Oracle#stuck?`), and so does the simulator.
