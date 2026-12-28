"""Reads fair tests run as a factorial experiment and estimates what each setting does, alone
and together (docs/fair-tests.md). Each test is one combination of settings, played on the
same deals against the same opponents, with `fairtest --per-deal FILE`.

    uv run python factorial.py DIR

DIR holds one file per combination, named by its settings joined with `+`, each written as
NAME=VALUE (for example `forks=4+reply_beam=1+risk=0.per-deal`); every setting takes two
values across the files. An effect is the mean win of the combinations at a setting's
second value less that at its first, and an interaction of two the effect of one at the
second value of the other less at the first, halved, as usual. Each is worked out deal by
deal, so what a deal does to every combination alike drops out of its error bar.

The files may be a fraction of every combination, as long as each setting is at each value
in half of them and independent of every other. Then only the effects and the interactions
of two are given, and the interactions that the fraction cannot tell apart are given
together: their sum is what is measured.
"""

import itertools
import sys
from pathlib import Path

import numpy as np


def read(path):
    """Win and share by deal, NaN for a stalled deal."""
    rows = [line.split() for line in path.read_text().splitlines()]
    out = np.full((len(rows), 2), np.nan)
    for k, r in enumerate(rows):
        if r[1] != "-":
            out[k] = float(r[1]), float(r[2])
    return out


def main():
    files = sorted(Path(sys.argv[1]).glob("*.per-deal"))
    combos = [dict(kv.split("=") for kv in f.name.removesuffix(".per-deal").split("+"))
              for f in files]
    names = list(combos[0])
    levels = {n: sorted({c[n] for c in combos}, key=float) for n in names}
    assert all(len(v) == 2 for v in levels.values()), f"two values each: {levels}"
    data = [read(f) for f in files]
    deals = min(len(d) for d in data)
    data = np.stack([d[:deals] for d in data])  # (combos, deals, 2)
    keep = ~np.isnan(data).any((0, 2))
    data = data[:, keep]
    deals = data.shape[1]
    sign = np.array([[1.0 if c[n] == levels[n][1] else -1.0 for n in names] for c in combos])
    full = len(files) == 2 ** len(names)
    if not full:
        assert len({f.name for f in files}) == len(files)
        assert np.allclose(sign.T @ sign, len(files) * np.eye(len(names))), \
            "a fraction needs each setting balanced and independent of the others"
    print(f"{len(files)} combinations, {deals} deals in all of them; even "
          f"{100 / round(1 / data[..., 1].mean()):.1f}%\n")
    order = np.argsort(-data[..., 0].mean(1))
    for i in order:
        w = data[i, :, 0]
        label = ", ".join(f"{n}={combos[i][n]}" for n in names)
        print(f"  {100 * w.mean():5.1f}% ± {100 * w.std(ddof=1) / np.sqrt(deals):.1f}  {label}")
    print("\nwin, by deal: effect of the second value against the first")
    seen = {}
    for k in range(1, (len(names) if full else 2) + 1):
        for group in itertools.combinations(range(len(names)), k):
            s = np.prod(sign[:, list(group)], axis=1)  # (combos,)
            what = " x ".join(f"{names[g]} {levels[names[g]][0]}->{levels[names[g]][1]}"
                              for g in group)
            if not full and k == 2:
                key = tuple(s)
                if key in seen:
                    seen[key].append(what)
                    continue
                seen[key] = [what]
            per = (s[:, None] * data[..., 0]).sum(0) / (len(files) / 2)
            m, se = per.mean(), per.std(ddof=1) / np.sqrt(deals)
            if full or k == 1:
                print(f"  {100 * m:+5.1f} ± {100 * se:.1f}  {what}")
            else:
                seen[key].insert(0, f"{100 * m:+5.1f} ± {100 * se:.1f}")
    for chain in seen.values():
        print(f"  {chain[0]}  {chain[1]}" + "".join(f"\n{'':16}= {x}" for x in chain[2:]))


if __name__ == "__main__":
    main()
