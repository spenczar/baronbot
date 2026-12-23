# Human games

Finished 1894 games from the site, fetched by hand. The raw JSON lives in `games/human/`
(ignored by git, because it holds other players' user names and chat); `games/human.txt`
lists the ids. Rebuild the trace after adding games:

    bin/oracle recorded --seats games/human/*.json --out traces/human.txt.gz
    ls games/human | sed 's/\.json$//' | sort > games/human.txt
    cargo test --release -p sim --test traces human

`--seats` names the players A, B, C, D in seat order.

## Games ended by agreement

Players can end a game early with the site's `end_game` action. It is not a move, so the
trace stops just before it with `end`. The converter still plays it in the engine to check
the final result.

- 269640: ended at SR5
- 271002: ended at OR4.2
- 271217: abandoned after the first bid; one position, of no use as a start
- 272403: ended at SR3
- 272702: ended at OR5.2
- 273957: abandoned after the first bid; one position, of no use as a start
- 275041: ended at SR5

## Games the pinned engine cannot replay

None so far.
