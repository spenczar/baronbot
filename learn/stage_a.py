"""Stage A (docs/03-learned-evaluation.md): the hand-made parts' weights, fitted to how
games end. Each player scores a weighted sum of their part values; a softmax across
players gives the predicted shares of the final worth.

    uv run python stage_a.py ../data/human ../data/self-1 --out ../bot/weights/learned-a.txt
"""

import argparse

import numpy as np
import torch

from data import load, split, foresight

PARTS = ["worth", "part_income", "part_train_life", "part_price", "part_growth", "part_frontier"]
NAMES = ["worth", "income", "train_life", "price", "growth", "frontier"]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("data", nargs="+")
    ap.add_argument("--out")
    ap.add_argument("--human-weight", type=float, default=0.0,
                    help="train on the human games not in games/human-test.txt, weighted by "
                         "this; 0 holds every human game out, for testing")
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--target", choices=["share", "win"], default="share")
    a = ap.parse_args()
    torch.manual_seed(a.seed)
    torch.use_deterministic_algorithms(True)

    d = load(*a.data)
    train, test_h, test_s = split(d, human_train=a.human_weight > 0)
    x = np.stack([d.player(p) for p in PARTS], -1)  # (N, 4, 6)
    t = d.target(a.target)
    mask = d.mask()
    weight = np.where(d.col("human") == 1, a.human_weight, 1.0)
    print(f"{len(d.meta)} positions: {train.sum()} training, {test_h.sum()} held-out human, "
          f"{test_s.sum()} held-out self-play")

    X = torch.tensor(x[train], dtype=torch.float64)
    T = torch.tensor(t[train], dtype=torch.float64)
    M = torch.tensor(mask[train])
    W = torch.tensor(weight[train], dtype=torch.float64)
    w = torch.zeros(len(PARTS), dtype=torch.float64, requires_grad=True)
    opt = torch.optim.LBFGS([w], max_iter=200, line_search_fn="strong_wolfe")

    def loss_of(X, T, M, W):
        s = (X * w).sum(-1).masked_fill(~M, float("-inf"))
        logp = torch.log_softmax(s, 1).masked_fill(~M, 0.0)
        return ((-(T * logp).sum(1)) * W).sum() / W.sum()

    def closure():
        opt.zero_grad()
        loss = loss_of(X, T, M, W)
        loss.backward()
        return loss

    opt.step(closure)
    learned = w.detach().numpy()
    print("weights, in score per thousand francs:")
    for n, v in zip(NAMES, learned):
        print(f"  {n:<11} {v:8.4f}")

    def scores(weights):
        return (x * weights).sum(-1)

    hand = np.array([1.0, 1.0, 0, 0, 0, 0])  # base: worth and income
    worth_only = np.array([1.0, 0, 0, 0, 0, 0])
    for label, rows in [("held-out human", test_h), ("held-out self-play", test_s)]:
        print(f"foresight, {label}:")
        for n, ws in [("worth alone", worth_only), ("base", hand), ("stage A", learned)]:
            f, k = foresight(scores(ws), d, rows)
            print(f"  {n:<12} {100 * f:5.1f}% of {k} round starts")
        with torch.no_grad():
            r = rows
            L = loss_of(torch.tensor(x[r]), torch.tensor(t[r]), torch.tensor(mask[r]),
                        torch.ones(int(r.sum()), dtype=torch.float64))
        print(f"  loss {L.item():.4f}")

    if a.out:
        scale = learned[0]
        with open(a.out, "w") as f:
            f.write("# Stage A: the parts' weights fitted to how games end (learn/stage_a.py),\n")
            f.write(f"# scaled so worth is 1. Data: {' '.join(a.data)}\n")
            for n, v in zip(NAMES, learned):
                f.write(f"{n} {v / scale:.4f}\n")
            f.write("rivals 1\n")
        print(f"wrote {a.out}")


if __name__ == "__main__":
    main()
