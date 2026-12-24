#!/bin/sh
# Stage C (docs/03-learned-evaluation.md): one generation of the learned evaluation.
#     learn/generation.sh K
# Plays games between the newest model, c(K-1), base and the model before it, writes their
# positions, trains cK on every game so far, and fair-tests cK against base, against the
# hand-made bot it bids like (AUCTION), and against c(K-1).
# Playing against other bots, not only itself, is what shows a model its blunders: a
# blunder every seat makes costs no seat anything.
#
# Generation 0 plays no games: c0 learns from base's self-play alone.
#
# Run from the repository's root, with c(K-1) in bot/models/. Settings from the
# environment: BIN, the directory with the binaries (default target/release); DATA, where
# the games and positions go (default data); GAMES (default 20000); DEALS, for the fair tests
# (default 734); AUCTION, the weights a model bot bids with in the auction and judges its
# horizon by (default base). The auction is worth as much as the evaluation: stage A's
# weights, which value privates' income more, won 36.8% with a model and 28.7% with the
# base of the time, until base's auction learned the same (bid_rate). Against a different
# AUCTION, the test against it, which bids alike, is the one that measures the model.
set -eu
set -o pipefail
k=$1
BIN=${BIN:-target/release}
DATA=$(cd "${DATA:-data}" && pwd)
GAMES=${GAMES:-20000}
DEALS=${DEALS:-734}
AUCTION=${AUCTION:-base}
bot() { echo "$AUCTION,model=c$1"; }
new=$(bot $((k - 1)))
if [ "$k" -ge 2 ]; then old=$(bot $((k - 2))); else old=base; fi
log=$DATA/gen-$k.log
{
    if [ "$k" -ge 1 ]; then
        echo "generation $k, $(date): seats $new : base : $old, $GAMES games"
        "$BIN/examples/botgames" --games "$GAMES" --from "traces/big-100$((k % 10))000.txt.gz" \
            --seats "$new:base:$old" --explore 0.05 --seed $((100 + k)) \
            --out "$DATA/gen-$k.txt.gz"
        "$BIN/positions" --out "$DATA/gen-$k" "$DATA/gen-$k.txt.gz:0.02"
    else
        echo "generation 0, $(date)"
    fi
    data=""
    for f in "$DATA"/self-*.f32 "$DATA"/gen-*.f32; do
        if [ -e "$f" ]; then data="$data ${f%.f32}"; fi
    done
    echo "training on $DATA/human$data"
    # shellcheck disable=SC2086
    (cd learn && uv run python stage_b.py "$DATA/human" $data --gate 32 --residual 64 \
        --decay 0.01 --out "../bot/models/c$k.txt") 2>&1 | grep -v Warning
    echo "fair tests, $(date)"
    "$BIN/fairtest" --deals "$DEALS" --a "$(bot "$k")" --b base
    if [ "$AUCTION" != base ]; then
        "$BIN/fairtest" --deals "$DEALS" --a "$(bot "$k")" --b "$AUCTION"
    fi
    if [ "$k" -ge 1 ]; then
        "$BIN/fairtest" --deals "$DEALS" --a "$(bot "$k")" --b "$new"
    fi
    echo "done, $(date)"
} >"$log" 2>&1
