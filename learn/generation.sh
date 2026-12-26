#!/bin/sh
# Stage C (docs/03-learned-evaluation.md): one generation of the learned evaluation.
#     learn/generation.sh K
# Plays games with two seats of the newest model, c(K-1), and one of an older bot, writes
# their positions, trains cK on them and a share of the games before, and fair-tests cK
# against BASE, against the hand-made bot it bids like (AUCTION), and against c(K-1).
# Two seats of the newest model: a position is worth what its holder will make of it, and
# a model learns that from games it plays on itself. Learning from base's games taught c0
# to c3 that cash is as good as a share, since base always spends it; their own games,
# where it sat idle, were too few to unteach it. The third seat, BASE or one of the three
# models before c(K-1) in turn, is what shows a model its blunders: a blunder every seat
# makes costs no seat anything.
#
# Generation 0 plays BASE against itself, SELF files of GAMES games (default 6), and c0
# learns from those alone. Files already made are kept, so a stopped run carries on.
#
# Run from the repository's root, with c(K-1) in bot/models/. Settings from the
# environment: BIN, the directory with the binaries (default target/release); DATA, where
# the games and positions go (default data); GAMES (default 20000); DEALS, for the fair
# tests (default 734); BASE, the hand-made bot (default base; a copy of its weights file,
# named by path, keeps a run of generations on one base while base itself changes);
# AUCTION, the weights a model bot bids with in the auction and judges its horizon by
# (default BASE). The auction is worth as much as the evaluation: stage A's weights, which
# value privates' income more, won 36.8% with a model and 28.7% with the base of the time,
# until base's auction learned the same (bid_rate). Against a different AUCTION, the test
# against it, which bids alike, is the one that measures the model. OLD (default 0.25): the
# fraction kept of the games from before the last two generations; SELF_KEEP (default 0.1),
# of base's own games, once they are. FEATURES (default all; old for c0 to c3 and the
# models after them): the features models read (`stage_b.py --features`). MODEL_ROUNDS
# (default 3): the rounds the models judge, the rest left to their hand-made weights (2,
# the operating rounds only: base plays the stock rounds, where the models sold and sat on
# the cash, and the models only the operating rounds, where they play as well as base).
# SEATS (default 2): the newest model's seats in each game; with 1, the second is BASE's,
# so a model cannot learn only to beat the one before it (c4 to c8 beat theirs 35% to 39%
# of the time and lost ground against base). From generation 1 on, cK
# starts from c(K-1) and trains 3 epochs, not 12 from scratch: training on every game so far
# grew past memory (generation 3's took 156 minutes, its games 84), and the epochs after the
# first barely moved the validation loss. The old games, cut down, still keep the model from
# forgetting what they taught. KEEP (default best): the epoch kept, `stage_b.py --keep`.
# Since December 26, 2026 base looks ahead to the end of the round, which makes its games
# several times slower; BASE=base,ahead_rounds=0 plays as the generations before did.
set -eu
set -o pipefail
k=$1
BIN=${BIN:-target/release}
DATA=$(cd "${DATA:-data}" && pwd)
GAMES=${GAMES:-20000}
SELF=${SELF:-6}
DEALS=${DEALS:-734}
BASE=${BASE:-base}
AUCTION=${AUCTION:-$BASE}
OLD=${OLD:-0.25}
FEATURES=${FEATURES:-all}
MODEL_ROUNDS=${MODEL_ROUNDS:-3}
SEATS=${SEATS:-2}
SELF_KEEP=${SELF_KEEP:-0.1}
KEEP=${KEEP:-best}
bot() { echo "$AUCTION,model=c$1,model_rounds=$MODEL_ROUNDS"; }
new=$(bot $((k - 1)))
# new:second:X for each older X, so that seat i of game g, entry (i + g) mod the count,
# gives every game the newest model, the second seat's bot and an older one
if [ "$SEATS" -eq 2 ]; then second=$new; else second=$BASE; fi
seats="$new:$second:$BASE"
j=2
while [ "$j" -le 4 ] && [ "$j" -le "$k" ]; do
    seats="$seats:$new:$second:$(bot $((k - j)))"
    j=$((j + 1))
done
log=$DATA/gen-$k.log
{
    if [ "$k" -ge 1 ]; then
        echo "generation $k, $(date): seats $seats, $GAMES games"
        "$BIN/examples/botgames" --games "$GAMES" --from "traces/big-100$((k % 10))000.txt.gz" \
            --seats "$seats" --explore 0.05 --seed $((100 + k)) \
            --out "$DATA/gen-$k.txt.gz"
        "$BIN/positions" --out "$DATA/gen-$k" "$DATA/gen-$k.txt.gz:0.02"
    else
        echo "generation 0, $(date): $BASE against itself, $SELF files of $GAMES games"
        i=1
        while [ "$i" -le "$SELF" ]; do
            if [ ! -e "$DATA/self-$i.txt" ]; then
                "$BIN/examples/botgames" --games "$GAMES" \
                    --from "traces/big-100$(((i - 1) % 10))000.txt.gz" --seats "$BASE" \
                    --explore 0.05 --seed $((6 + i)) --out "$DATA/self-$i.txt.gz"
                # under another name until whole, since a file whose header exists is kept
                "$BIN/positions" --out "$DATA/part-$i" "$DATA/self-$i.txt.gz:0.02"
                mv "$DATA/part-$i.f32.zst" "$DATA/self-$i.f32.zst"
                mv "$DATA/part-$i.txt" "$DATA/self-$i.txt"
            fi
            i=$((i + 1))
        done
    fi
    data=""
    # each data file by its header, written last, whether its records are packed by
    # columns (.f32.zst) or plain (.f32, before December 26, 2026)
    for f in "$DATA"/self-*.txt "$DATA"/gen-*.txt; do
        if [ ! -e "$f" ]; then continue; fi
        # generation 0's games are the self-* files
        case $f in
        */self-*) g=0 ;;
        *) g=${f##*/gen-} && g=${g%.txt} ;;
        esac
        if [ "$g" -ge $((k - 1)) ]; then
            data="$data ${f%.txt}"
        elif [ "$g" -eq 0 ]; then
            data="$data ${f%.txt}:$SELF_KEEP"
        else
            data="$data ${f%.txt}:$OLD"
        fi
    done
    init=""
    if [ "$k" -ge 1 ]; then init="--init ../bot/models/c$((k - 1)).txt"; fi
    echo "training on $DATA/human$data $init"
    # shellcheck disable=SC2086
    (cd learn && uv run python stage_b.py "$DATA/human" $data --gate 32 --residual 64 \
        --decay 0.01 --features "$FEATURES" --keep "$KEEP" $init --out "../bot/models/c$k.txt") 2>&1 \
        | grep -v Warning
    echo "fair tests, $(date)"
    "$BIN/fairtest" --deals "$DEALS" --a "$(bot "$k")" --b "$BASE"
    if [ "$AUCTION" != "$BASE" ]; then
        "$BIN/fairtest" --deals "$DEALS" --a "$(bot "$k")" --b "$AUCTION"
    fi
    if [ "$k" -ge 1 ]; then
        "$BIN/fairtest" --deals "$DEALS" --a "$(bot "$k")" --b "$new"
    fi
    echo "done, $(date)"
} >"$log" 2>&1
