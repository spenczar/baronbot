# Step 4: look-ahead

## Goal

The bot searches its own turn and judges the rest of the game with a formula. Everything
the other players do before its next decision is the formula's guess. Look-ahead plays
those turns out instead: after each promising turn, the others answer, and the bot judges
the position they leave.

The stats tool shows what the formula misses (`target/release/stats`, on the 187 human
deals). Bot games end at 450 two times in three, where people's end in Purple three
times in four. Bots pay out 96% of the time, people 85%. People run 7 and D trains late
in the game; bots mostly never reach them. In the stock round a bot buys or sells without
seeing what the next players do with the price it leaves, and a train that rusts a
rival's counts the rusting but not the rival paying for a new one.

The test is the same as for every part: look-ahead counts only once it wins a fair test.

**Parked.** A first version, played out on the hand-made evaluation, lost at every depth
(`docs/fair-tests.md`, "Look-ahead"). That evaluation was built for the end of the bot's
own turn and misjudges positions a few turns on. This step waits for the learned
evaluation (`docs/03-learned-evaluation.md`); the code stays, off, as `ahead=0`.

## Done when

1. With look-ahead off (`ahead=0`), fair-test reports are byte-identical to today's.
2. A look-ahead bot wins a fair test against `base` by at least two standard errors, and
   its cost is recorded in `docs/benchmarks.md`. A fair test of 2,200 games should take at
   most about ten minutes; a form that wins but costs more goes to stage 2.
3. On the human deals, the stats tool's endings, payout rate and late trains are compared
   with `base` and with people, in `docs/fair-tests.md`.
4. Replies are repeatable: the same position and salt give the same choice, whatever the
   number of threads.

## The search

The turn search stays as it is. Then:

1. Take its best `lines` complete turns (default 4).
2. From the end of each, play on for `ahead` turns, or until the game ends. Every entity
   chooses as the **reply bot** would: the same weights at beam 1, with no look-ahead of
   its own, through `player::choose`, so the auction policy and the players' filters apply.
   The bot's own later turns within that span are played the same way.
3. Score the position reached for the bot, and choose the turn whose position scores best.
   Noise works as before, on these scores.

A turn is what `turn_key` says it is: the same player, round and, in an operating round,
company. Counting turns of any entity, not only other players', lets a stock turn see
the operating round that follows it: who runs, who pays, who must buy a train.

Each reply maximises its own decider's score. Assuming instead that everyone plays
against the bot makes it timid, and in 1894 players mostly chase their own worth. Replies
search at beam 1 because they are many. A whole turn at beam 1 costs a fraction of one at
beam 8; measure it.

Start with `ahead` of 2, 4 and 8 against `base`. If one wins, try `lines` of 2 and 8
against it.

## Stage 2, only if needed

If look-ahead wins but costs too much, or wins only at a depth that is too slow, spend it
where the answers matter most:

- only at stock turns and train purchases, or only when the best turns score within a few
  percent of each other
- several replies per line with different salts, averaged, when one reply is too noisy

Each form is its own fair test.

## Easy to get wrong

- **Time passes in a reply.** The search scores every line with the root's horizon, the
  operating rounds left as the root sees them, so lines within a turn compare fairly. A
  reply that plays through an operating round reaches a position with one round fewer
  ahead. Score it with the root's horizon less the operating rounds completed since the
  root, so that leaves at different depths compare fairly and time spent counts.
- A reply can reach a position with no legal moves (docs/engine-quirks.md). Stop there
  and score it.
- Lines the turn search cut at 12 moves did not finish their turn. Play their replies
  from where they stopped, as the turn's remaining moves, with the reply bot.
- The reply bot's random numbers come from the decision's, so the result does not depend
  on which thread ran it.
- In an operating round, the next turn may be another of the bot's own companies. The
  reply bot plays it for the same president, which is right: it is still the bot's money.
- The revenue cache is per thread and shared with the turn search, so replies grow it
  fast. Watch its size limit.

## Shape of the code

- `Bot` gains `ahead` and `lines`, set in a bot spec like `beam`
  (`base,ahead=4,lines=4`), and shown in the fair test's report.
- `search.rs`: `search` is unchanged. A new function re-scores its best lines with replies,
  and `choose` calls it when `ahead` is above 0.
- `why` shows each line's turn score and look-ahead score, and the replies that followed.

## Not in this step

- A learned evaluation (step 3).
- Track plans across several turns (step 5).
- Modelling how people reply, from the human games.
