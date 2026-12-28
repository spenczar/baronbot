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

A first version, played out on the hand-made evaluation, lost at every depth
(`docs/fair-tests.md`, "Look-ahead"). That evaluation was built for the end of the bot's
own turn and misjudges positions a few turns on. On base with c52, which judges the
operating rounds with a model, look-ahead to the end of the round won 39.5% and 41.2%, and
37.9% with four players, and `base` has `ahead_rounds 1` (`docs/fair-tests.md`, "Look-ahead
to the end of the round"). It costs about twice base's time, over the ten minutes asked
below; stage 2 can spend it better. Then forks, beam-8 replies and the chance to win, each
weak alone, won together: 55.9% against copies of that base and 54.0% against a field of
its variants, and `base` has them (`docs/fair-tests.md`, "Forks, better replies and the
chance to win, together", and "The champion confirmed").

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

## Forks

A single future treats each reply as certain, and the bot then plays against that one line
of play. Where the next player might sell Nord or might hold it, the bot can bank on the
sale and be caught by the hold. Much of 1894 is weighing such forks: what a choice risks if
a rival goes one way, and what it gains if they go the other. So, with `forks` above 1:

1. At another player's turn in the play-out, outside the auction, search their turn as they
   would (`fork_beam`, default 8, from their seat) and group its complete turns into
   choices by their gist (`search::gist`): a turn's moves as a set, without the tiles laid,
   the steps passed, the run's amount or the price paid for a private or another company's
   train. Turns that differ only in these are one choice made in different ways.
2. A choice's chance goes as exp(score / temp), with a temperature for stock rounds and one
   for operating rounds, in the units of the bot's score there (the hand-made parts in
   stock rounds, the model in operating rounds). Follow the best choice and every other made
   at least `fork_min` of the time (default 0.15) as futures of their own, their chances
   scaled to sum to 1. A near-sure choice does not fork.
3. Futures are played a turn at a time, the likeliest first, until a line has `forks`
   futures; the rest play on as one future each. The bot's own turns never fork: it makes
   its best choice, as before.
4. A line scores its futures' scores weighted by their chances.

The temperatures come from people: `predict` searches each turn a person began in the 241
human games and finds the chances that make their choices likeliest. Among the turns the
search found (the forks can follow only those), people made its best choice 29% of the time
in stock rounds, among about 44 choices, and 69% in operating rounds, among about 4; the
likeliest temperatures were 44.5 and 7.3, so the defaults are 45 and 7. In operating rounds
44% of people's turns were none of the search's, mostly another token, another number of
trains or another private bought; over every turn the chances barely beat picking at random.

The replies at beam 1 are weaker than the bot is: at one position of game 7 a reply ran a
company for 60 where beam 8 found 240. A single future at `reply_beam=8` tells how much of
what forks bring is only better replies.

With `risk` above 0, a future scores the bot's chance to win there, not its margin: its
predicted share of the final worth raised to `risk` over everyone's, as `winprob` reckons it
(9.1 fits c24). Averaged over futures, the chance counts a future that loses the game at
its cost: ahead, the bot avoids a gamble; behind, it takes one. It also weighs each rival by
how likely they are to win, rather than the best rival and a quarter of the mean.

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
- Modelling how people reply, beyond the temperatures `predict` fits.
