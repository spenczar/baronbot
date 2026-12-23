#!/bin/sh
# Fetches the 18xx.games engine (MIT licensed code; see its LICENSE for game rights).
set -e
cd "$(dirname "$0")"
COMMIT=030f6adc35e6345840bc9af30e905ff031a29e60
command -v ruby >/dev/null || { echo "Ruby 3.1 or later is needed"; exit 1; }
if [ ! -d engine/lib ]; then
  git init -q engine
  git -C engine remote add origin https://github.com/tobymao/18xx.git
  git -C engine fetch -q --depth 1 origin "$COMMIT"
  git -C engine checkout -q FETCH_HEAD
fi
ruby bin/check --quick
