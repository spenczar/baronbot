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

## Two brown homes, one token (not copied)

If both home cities of Ouest, Nord or CFOR are brown before the company first operates,
`place_home_token_brown_tile` takes the company's next unused token for each, and that is
the same token both times, because the first has not gone down yet. Once it is placed, the
other home waits for a token that is already down, and the game cannot go on. In
`random-1002707`, Nord's token goes straight onto the city reserved for it on D9, and G14
waits.

Rules 7.3.1 put a marker in any empty station location on each home hexagon, so the
simulator gives each home its own token, and the company picks a city on each home that
waits for one. The change reached only the last position of games that stopped there: 62 of
the 10,000 random games, 9 of 1,000 bot games and one game in `traces/random.txt.gz`. The
test `two_brown_homes_get_a_token_each` pins it.

## Late homes on a home yet to operate (not copied)

When LF or LB is parred, its president chooses its home. Rules 11.3.3 allow only a hex that
"is not a home hexagon of another public company that has not yet operated".
`late_corporation_possible_home_hexes` checks only the tile's reservations, which miss a
home reserved in a city, so the site offers such hexes: Paris before PLM has run, or AG's
D15 before AG has. In one bot game against random players LB chose D15, Ouest tokened one
of its two cities, AG's home token took the other, and LB had nowhere to put its home token.

The simulator does not offer a home of a company that has not yet operated, Paris included.
Legal moves changed at 1,074 positions in 1,051 of the 10,000 random games, and 153 games
were cut where a random player had chosen such a home; in 1,000 bot games, 190 positions in
171 games, 48 cut; in the self-play games, 25 positions in 24 games, 5 cut; in
`traces/random.txt.gz`, 10 positions in 10 games, `random-63` cut. Of 197 human games, six
no longer import: in five LF chose Paris before PLM operated, and in one LB chose D15 before
AG did (`docs/human-games.md`). People do pick these homes on the site. The test
`a_late_home_is_never_a_home_of_one_yet_to_operate` pins it.
