# Human games

Finished 1894 games from the site, fetched by hand. The raw JSON lives in `games/human/`
(ignored by git, because it holds other players' user names and chat); `games/human.txt`
lists the ids. Rebuild the trace after adding games:

    cargo run --release -p sim --example import -- --seats --out traces/human.txt.gz games/human/*.json
    ls games/human | sed 's/\.json$//' | sort > games/human.txt
    cargo test --release -p sim --test traces human

`--seats` names the players A, B, C, D in seat order. The importer replays each game in the
simulator: every move must be legal and each player's final worth must match the site's
result. The site's file does not say which major and teleport private the seed drew, so it
tries each setup and keeps the one that replays.

Until December 2026 the trace was built by the engine, through the old oracle. The importer
gave the same trace, byte for byte, for every game that shows its setup.

## Games ended by agreement

Players can end a game early with the site's `end_game` action. It is not a move, so the
trace stops just before it with `end`. The importer still checks the final worths there.
Of the 187 games in the trace before December 24, 2026, 22 ended this way:

- in the auction: 265684
- in a stock round: 263576 (SR1), 259726 (SR2), 255129, 258843, 272403 (SR3), 256466,
  256882, 257782, 265720, 269640, 275041 (SR5), 252331, 261099 (SR6)
- in an operating round: 258619 (OR4.1), 256536, 271002 (OR4.2), 251478 (OR4.3), 258468,
  258721, 268141, 272702 (OR5.2)

## Games left out

Thirteen of the 254 games do not import, leaving 241 in the trace:

- 244663, 246902, 247403, 267107, 267522, 271217 and 273957 end before the setup shows: they replay under several
  setups, and the importer cannot tell which one the seed drew. They are a position or two
  each and of no use.
- 264681 (move 248), 267495 (move 360), 268738 (move 283), 271320 (move 213) and 273444
  (move 395): LF chose Paris for its home before PLM had operated. 261691 (move 331): LB
  chose D15, AG's home, before AG had operated. The site allows both, but rules 11.3.3 do
  not, and neither does the simulator (`docs/engine-quirks.md`).

No game failed for any other reason, including the oldest, from game 237195 on. The
fifty-seven games added on December 24, 2026, mostly older than 249321, are not counted in
the list of endings by agreement above.
