"""Stage B (docs/03-learned-evaluation.md): a small network. Each player's score is their
hand-made part values weighted, plus a correction; a softmax across players gives the
predicted shares of the final worth. Trained on the CPU with fixed seeds, so a run repeats.

    uv run python stage_b.py ../data/human ../data/self-1 --residual 64 --out ../bot/models/c0.txt

The parts keep the score sensitive to each move, which a network trained on outcomes
alone is not: one that scored players from their features alone (`--gate 0 --residual 64
--plain`) lost nine games in ten to `base`, preferring blunders it had never seen. So:

- `--gate H`: the parts' weights come from a network over the game's features, so they can
  change with the phase, the depot and the round. 0 keeps one weight per part, stage A.
  `--gate-on coarse` gives it only the phase, the depot and the round, too little to tell
  one game from another, so it cannot learn games by heart.
- `--residual H`: a network over each player's features, their seat, the others' summed and
  the game's, adds to the score. Its last layer starts at zero. 0 leaves it out.
"""

import argparse
import copy

import numpy as np
import torch
from torch import nn

from data import bucket, load, split, foresight

PARTS = ["worth", "part_income", "part_train_life", "part_price", "part_growth", "part_frontier"]
COARSE = ("phase_", "depot_", "auction", "stock", "operating", "or_of_set", "ors_left",
          "four_players", "final_set")


def inputs(d):
    """Per player: own features, the others' summed, the game's, and a seat one-hot."""
    m = d.mask()[:, :, None]
    p = d.players * m
    others = p.sum(1, keepdims=True) - p
    g = np.repeat(d.game[:, None, :], 4, 1)
    seat = np.broadcast_to(np.eye(4, dtype=np.float32)[None], (len(p), 4, 4))
    return np.concatenate([p, others, g, seat], -1).astype(np.float32)


def mlp(n, hidden, out):
    layers = []
    for h in hidden:
        layers += [nn.Linear(n, h), nn.ReLU()]
        n = h
    last = nn.Linear(n, out)
    nn.init.zeros_(last.weight)
    nn.init.zeros_(last.bias)
    return nn.Sequential(*layers, last)


class Model(nn.Module):
    def __init__(self, n, ngate, gate, residual, plain):
        super().__init__()
        start = torch.zeros(len(PARTS))
        if not plain:
            start[0] = start[1] = 1.0  # base: worth and income
        self.weights = nn.Parameter(start, requires_grad=not plain)
        self.gate = mlp(ngate, [gate], len(PARTS)) if gate else None
        self.residual = mlp(n, [residual, residual], 1) if residual else None

    def forward(self, g, x, parts, mask):
        """`g`: the game features the gate reads; `x`: each player's inputs, for the residual."""
        w = self.weights.expand(len(parts), -1)
        if self.gate is not None:
            w = w + self.gate(g)
        s = (parts * w[:, None, :]).sum(-1)
        if self.residual is not None:
            s = s + self.residual(x).squeeze(-1)
        return s.masked_fill(~mask, float("-inf"))


def write_layers(f, seq, first=None):
    """`first`: widen the first layer to (width, columns it reads), zeros elsewhere."""
    for i, layer in enumerate(seq):
        if isinstance(layer, nn.Linear):
            w = layer.weight.detach().numpy()
            if i == 0 and first is not None:
                width, cols = first
                full = np.zeros((w.shape[0], width), dtype=w.dtype)
                full[:, cols] = w
                w = full
            b = layer.bias.detach().numpy()
            f.write(f"layer {w.shape[1]} {w.shape[0]}\n")
            for row in w:
                f.write(" ".join(f"{v:.9g}" for v in row) + "\n")
            f.write(" ".join(f"{v:.9g}" for v in b) + "\n")


def read_layers(lines, k, seq, first=None):
    """The inverse of `write_layers`, from line `k`; returns the line after."""
    for i, layer in enumerate(seq):
        if not isinstance(layer, nn.Linear):
            continue
        nin, nout = map(int, lines[k].split()[1:])
        w = np.array([r.split() for r in lines[k + 1:k + 1 + nout]], dtype=np.float32)
        b = np.array(lines[k + 1 + nout].split(), dtype=np.float32)
        if i == 0 and first is not None:
            w = w[:, first]
        assert w.shape == tuple(layer.weight.shape), "a model of another shape"
        layer.weight.data = torch.tensor(w)
        layer.bias.data = torch.tensor(b)
        k += nout + 2
    return k


def read_model(path, model, read):
    """Loads a model file into `model`, for a warm start; returns its mean and std, which
    the residual's weights were trained against."""
    lines = open(path).read().splitlines()
    assert lines[0] == "net 2"
    field = {ln.split()[0]: ln.split()[1:] for ln in lines if ln and ln[0].isalpha()}
    mean = np.array(field["mean"], dtype=np.float32)
    std = np.array(field["std"], dtype=np.float32)
    model.weights.data = torch.tensor(np.array(field["weights"], dtype=np.float32))
    for name, first in [("gate", read), ("residual", None)]:
        seq = getattr(model, name)
        assert (seq is None) == (name not in field), f"{name} in one model, not the other"
        if seq is not None:
            read_layers(lines, lines.index(name) + 1, seq, first)
    return mean, std


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("data", nargs="+")
    ap.add_argument("--out")
    ap.add_argument("--gate", type=int, default=32)
    ap.add_argument("--gate-on", choices=["all", "coarse"], default="all")
    ap.add_argument("--residual", type=int, default=0)
    ap.add_argument("--plain", action="store_true", help="no parts: the residual alone")
    ap.add_argument("--epochs", type=int, help="default 12, or 3 from --init")
    ap.add_argument("--init", help="start from this model file, keeping its normalisation: "
                    "a generation goes on from the last, rather than relearning everything")
    ap.add_argument("--batch", type=int, default=2048)
    ap.add_argument("--lr", type=float, default=1e-3)
    ap.add_argument("--decay", type=float, default=0.0, help="AdamW weight decay")
    ap.add_argument("--human-weight", type=float, default=0.0,
                    help="train on the human games not in games/human-test.txt, weighted by "
                         "this; 0 holds every human game out, for testing")
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--target", choices=["share", "win"], default="share")
    a = ap.parse_args()
    if a.epochs is None:
        a.epochs = 3 if a.init else 12
    torch.manual_seed(a.seed)
    torch.use_deterministic_algorithms(True)
    rng = np.random.default_rng(a.seed)

    d = load(*a.data)
    train, test_h, test_s = split(d, human_train=a.human_weight > 0)
    # the epoch kept is chosen on self-play games of their own, so the test games judge it
    # fairly
    valid = train & (d.col("human") == 0) & (bucket(d) == 1)
    train &= ~valid
    np_, ng = d.players.shape[-1], d.game.shape[-1]
    n = 2 * np_ + ng + 4
    read = [i for i, n in enumerate(d.game_names) if a.gate_on == "all" or n.startswith(COARSE)]
    cols = [d.player_names.index(p) for p in PARTS]
    mask = d.mask()
    # normalise by the training rows' real players, a chunk at a time
    total, squares, count = np.zeros(n), np.zeros(n), 0
    rows = np.flatnonzero(train)
    for k in range(0, len(rows), 100000):
        r = rows[k:k + 100000]
        real = inputs(d.subset(r))[mask[r]].astype(np.float64)
        total += real.sum(0)
        squares += (real ** 2).sum(0)
        count += len(real)
    mean = (total / count).astype(np.float32)
    std = np.sqrt(np.maximum(squares / count - (total / count) ** 2, 0)).astype(np.float32)
    std[std < 1e-6] = 1.0
    print(f"{len(d.meta)} positions, {n} inputs per player: {train.sum()} training, "
          f"{valid.sum()} choosing the epoch, {test_h.sum()} held-out human, "
          f"{test_s.sum()} held-out self-play", flush=True)

    model = Model(n, len(read), 0 if a.plain else a.gate, a.residual, a.plain)
    if a.init:
        mean, std = read_model(a.init, model, read)
        assert len(mean) == n, "a model with other inputs"
    opt = torch.optim.AdamW([p for p in model.parameters() if p.requires_grad], lr=a.lr,
                            weight_decay=a.decay)
    gm, gs = mean[2 * np_:2 * np_ + ng][read], std[2 * np_:2 * np_ + ng][read]
    G = torch.tensor((d.game[:, read] - gm) / gs, dtype=torch.float32)
    P = torch.tensor(d.players[:, :, cols], dtype=torch.float32)
    T = torch.tensor(d.target(a.target), dtype=torch.float32)
    M = torch.tensor(mask)
    W = torch.tensor(np.where(d.col("human") == 1, a.human_weight, 1.0), dtype=torch.float32)

    def run(idx):
        x = None
        if model.residual is not None:
            x = torch.tensor((inputs(d.subset(idx.numpy())) - mean) / std, dtype=torch.float32)
        return model(G[idx], x, P[idx], M[idx])

    def loss_of(idx, w=None):
        s = run(idx)
        logp = torch.log_softmax(s, 1).masked_fill(~M[idx], 0.0)
        per = -(T[idx] * logp).sum(1)
        if w is None:
            return per.mean()
        return (per * w).sum() / w.sum()

    def scores(idx):
        with torch.no_grad():
            return np.concatenate([run(torch.tensor(idx[k:k + 65536])).numpy()
                                   for k in range(0, len(idx), 65536)])

    def report(r):
        idx = np.flatnonzero(r)
        with torch.no_grad():
            held = sum(loss_of(torch.tensor(idx[k:k + 65536])).item() * len(idx[k:k + 65536])
                       for k in range(0, len(idx), 65536)) / len(idx)
        all_scores = np.full((len(d.meta), 4), -np.inf, dtype=np.float32)
        all_scores[idx] = scores(idx)
        f, k = foresight(all_scores, d, r)
        return held, f, k

    steps = a.epochs * -(-len(rows) // a.batch)
    schedule = torch.optim.lr_scheduler.CosineAnnealingLR(opt, steps)
    best = (float("inf"), 0, None)
    if a.init:
        model.eval()
        best = (report(valid)[0], 0, copy.deepcopy(model.state_dict()))
        print(f"epoch 0, {a.init}: choosing {best[0]:.4f}", flush=True)
    for epoch in range(a.epochs):
        model.train()
        order = rng.permutation(rows)
        total = 0.0
        for k in range(0, len(order), a.batch):
            idx = torch.tensor(order[k:k + a.batch])
            loss = loss_of(idx, W[idx])
            opt.zero_grad()
            loss.backward()
            opt.step()
            schedule.step()
            total += loss.item() * len(idx)
        model.eval()
        v, _, _ = report(valid)
        if v < best[0]:
            best = (v, epoch + 1, copy.deepcopy(model.state_dict()))
        msg = f"epoch {epoch + 1}: training loss {total / len(order):.4f}; choosing {v:.4f}"
        for label, r in [("human", test_h), ("self-play", test_s)]:
            held, f, _ = report(r)
            msg += f"; {label} loss {held:.4f}, foresight {100 * f:.1f}%"
        print(msg, flush=True)
    model.load_state_dict(best[2])
    print(f"kept epoch {best[1]}")

    def plain(names):
        return sum(d.player(c) for c in names)

    for label, r in [("held-out human", test_h), ("held-out self-play", test_s)]:
        held, f, k = report(r)
        print(f"foresight, {label}: worth alone {100 * foresight(plain(['worth']), d, r)[0]:.1f}%, "
              f"base {100 * foresight(plain(['worth', 'part_income']), d, r)[0]:.1f}%, "
              f"stage B {100 * f:.1f}% ({k} round starts); loss {held:.4f}")
    print("weights at the mean game: " + " ".join(
        f"{n.removeprefix('part_')} {v:.3f}" for n, v in zip(PARTS, model.weights.detach().numpy()
            + (model.gate(torch.zeros(1, len(read)))[0].detach().numpy() if model.gate else 0))))

    if a.out:
        with open(a.out, "w") as f:
            f.write("net 2\n")
            f.write(f"# Stage B (learn/stage_b.py): data {' '.join(a.data)}, seed {a.seed}, "
                    f"gate {a.gate} on {a.gate_on}, residual {a.residual}, plain {a.plain}, "
                    f"epoch {best[1]} of {a.epochs}, init {a.init}, human weight {a.human_weight}, "
                    f"decay {a.decay}, target {a.target}\n")
            f.write(f"inputs {n}\n")
            f.write("mean " + " ".join(f"{v:.9g}" for v in mean) + "\n")
            f.write("std " + " ".join(f"{v:.9g}" for v in std) + "\n")
            f.write("parts " + " ".join(str(c) for c in cols) + "\n")
            f.write("weights " + " ".join(f"{v:.9g}" for v in model.weights.detach().numpy())
                    + "\n")
            if model.gate is not None:
                f.write("gate\n")
                write_layers(f, model.gate, (ng, read))
            if model.residual is not None:
                f.write("residual\n")
                write_layers(f, model.residual)
        print(f"wrote {a.out}")


if __name__ == "__main__":
    main()
