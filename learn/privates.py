"""What each private is worth in cash, fitted from how games ended for the players who
bought it (rows from `cargo run --release -p bot --example privates`).

For each source and player count: a player's final share of the worth (and, apart, whether
they won) against their seat, which privates they bought, and the total they paid in the
auction. A private's worth in cash is its coefficient over the cost of a unit paid; the
spread comes from resampling whole games.

    uv run python privates.py ../data/v2/privates/rows.tsv
"""

import sys

import numpy as np

FACE = dict(
    LRC=20, AR=25, GLG=50, SAC=50, SQG=70, LS=90, NMinorS=140,
    PLMMS=180, OMMS=180, NMS=180, CMS=180, EMS=180, BMS=200,
)


def load(path):
    with open(path) as f:
        head = f.readline().rstrip("\n").split("\t")
        rows = [line.rstrip("\n").split("\t") for line in f]
    privates = head[4:-3]
    source = np.array(["human" if r[0].startswith("human") else "bots" for r in rows])
    game = np.array([r[0] + ":" + r[1] for r in rows])
    n = np.array([int(r[2]) for r in rows])
    seat = np.array([int(r[3]) for r in rows])
    paid = np.array([[float(x) for x in r[4:-3]] for r in rows])
    share = np.array([float(r[-2]) for r in rows])
    win = np.array([float(r[-1]) for r in rows])
    return privates, source, game, n, seat, paid, share, win


def fit(seat, paid, y, n):
    """Coefficients of each private bought and of a unit paid, beside one per seat."""
    owned = (paid > 0).astype(float)
    seats = np.stack([(seat == k).astype(float) for k in range(n)], axis=1)
    x = np.concatenate([seats, owned, paid.sum(axis=1, keepdims=True)], axis=1)
    beta, *_ = np.linalg.lstsq(x, y, rcond=None)
    return beta[n:-1], beta[-1]


def main():
    privates, source, game, n, seat, paid, share, win = load(sys.argv[1])
    rng = np.random.default_rng(1)
    for src in ["bots", "human"]:
        for np_ in [3, 4]:
            pick = (source == src) & (n == np_)
            if not pick.any():
                continue
            games, inverse = np.unique(game[pick], return_inverse=True)
            rows = [np.flatnonzero(inverse == g) for g in range(len(games))]
            p, s, ys, yw = paid[pick], seat[pick], share[pick], win[pick]
            sold = (p > 0).sum(axis=0)
            print(f"\n{src}, {np_} players: {len(games)} games")
            print(f"{'private':8} {'face':>5} {'bought':>6} {'paid':>6}"
                  f" {'worth (share)':>16} {'worth (wins)':>16}")
            results = {}
            for name, y in [("share", ys), ("win", yw)]:
                a, b = fit(s, p, y, np_)
                boots = []
                for _ in range(100):
                    take = np.concatenate([rows[g] for g in rng.integers(0, len(games), len(games))])
                    ab, bb = fit(s[take], p[take], y[take], np_)
                    boots.append(ab / -bb)
                results[name] = (a / -b, np.std(boots, axis=0), b)
            for i, name in enumerate(privates):
                if sold[i] < 20:
                    continue
                mean_paid = p[p[:, i] > 0, i].mean()
                vs, es, _ = results["share"]
                vw, ew, _ = results["win"]
                print(f"{name:8} {FACE[name]:5} {sold[i]:6} {mean_paid:6.0f}"
                      f" {vs[i]:8.0f} ± {es[i]:4.0f}  {vw[i]:8.0f} ± {ew[i]:4.0f}")
            for name in ["share", "win"]:
                print(f"  a unit paid costs {-results[name][2]:.2e} of {name}")


if __name__ == "__main__":
    main()
