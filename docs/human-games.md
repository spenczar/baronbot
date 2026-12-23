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

- 269640: ended at SR5
- 271002: ended at OR4.2
- 271217: abandoned after the first bid (left out: see below)
- 272403: ended at SR3
- 272702: ended at OR5.2
- 273957: abandoned after the first bid (left out: see below)
- 275041: ended at SR5

## Games left out

- 271217 and 273957 end before the setup shows: they replay under several setups, and the
  importer cannot tell which one the seed drew. They are one position each and of no use.
- 271320 (move 213) and 273444 (move 395): LF chose Paris for its home before PLM had
  operated. The site allows it, but rules 11.3.3 do not, and neither does the simulator
  (`docs/engine-quirks.md`).
