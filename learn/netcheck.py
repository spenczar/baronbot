"""Checks that the Rust bot runs a net as PyTorch does: reads a model file back into
PyTorch, scores every EVERY-th record of a data file, and compares with what
bot/examples/netcheck.rs prints for the same records.

    uv run python netcheck.py ../bot/models/g32.txt ../data/human 97 RUST_NETCHECK
"""

import subprocess
import sys

import numpy as np
import torch
from torch import nn

from data import load
from stage_b import OLD_FEATURES, inputs


def read_layers(lines, k):
    layers = []
    while k < len(lines) and lines[k].startswith("layer "):
        nin, nout = map(int, lines[k].split()[1:])
        w = np.array([l.split() for l in lines[k + 1:k + 1 + nout]], dtype=np.float32)
        b = np.array(lines[k + 1 + nout].split(), dtype=np.float32)
        lin = nn.Linear(nin, nout)
        lin.weight.data = torch.tensor(w)
        lin.bias.data = torch.tensor(b)
        layers += [lin, nn.ReLU()]
        k += nout + 2
    return nn.Sequential(*layers[:-1]), k


def read_model(path):
    """The model in a `net 2` file, as a function of a data set's records."""
    with open(path) as f:
        lines = [l for l in f.read().splitlines() if l and not l.startswith("#")]
    assert lines[0] == "net 2"
    n = int(lines[1].split()[1])
    features = OLD_FEATURES
    if lines[2].startswith("features "):
        features = tuple(int(v) for v in lines.pop(2).split()[1:])
    mean = np.array(lines[2].split()[1:], dtype=np.float32)
    std = np.array(lines[3].split()[1:], dtype=np.float32)
    cols = [int(v) for v in lines[4].split()[1:]]
    weights = torch.tensor(np.array(lines[5].split()[1:], dtype=np.float32))
    assert len(mean) == n
    seqs = {}
    k = 6
    while k < len(lines):
        name = lines[k]
        seqs[name], k = read_layers(lines, k + 1)

    def score(d):
        d = d.cut(*features)
        x = torch.tensor((inputs(d) - mean) / std, dtype=torch.float32)
        np_, ng = d.players.shape[-1], d.game.shape[-1]
        parts = torch.tensor(d.players[:, :, cols], dtype=torch.float32)
        w = weights.expand(len(x), -1)
        with torch.no_grad():
            if "gate" in seqs:
                w = w + seqs["gate"](x[:, 0, 2 * np_:2 * np_ + ng])
            s = (parts * w[:, None, :]).sum(-1)
            if "residual" in seqs:
                s = s + seqs["residual"](x).squeeze(-1)
        return s.numpy()

    return score


def main():
    model, data, every, rust = sys.argv[1:5]
    every = int(every)
    score = read_model(model)
    d = load(data)
    rows = np.arange(0, len(d.meta), every)
    sub = d.subset(rows)
    z = score(sub)
    out = subprocess.run([rust, model, data, str(every)], capture_output=True, text=True,
                         check=True).stdout.splitlines()
    assert len(out) == len(rows), (len(out), len(rows))
    worst = 0.0
    for r, line in zip(range(len(rows)), out):
        i, *vals = line.split()
        assert int(i) == rows[r]
        n = int(sub.col("players")[r])
        rz = np.array(vals, dtype=np.float64)
        assert len(rz) == n
        worst = max(worst, float(np.abs(rz - z[r, :n]).max()))
    spread = float(z[sub.mask()].std())
    print(f"{len(rows)} records: largest difference {worst:.2e}, scores spread {spread:.3f}")
    if worst > 1e-3:
        sys.exit("Rust and PyTorch disagree")


if __name__ == "__main__":
    main()
