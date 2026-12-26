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
- `--choices PREFIX`: people's choices (bot/src/bin/choices.rs). At each decision, the bot's
  score for each candidate turn's end, its predicted share less its rivals' as the bot plays
  (`eval::evaluate`), times a learned sharpness, gives a softmax over the candidates, and the
  loss is that of the person's turn, weighted by `--choice-weight` against the outcomes'.
  An outcome says what a position came to under the players who played it on, so bots'
  games teach what positions are worth to bots; a choice says what a good player preferred.
- `--aux W`: the residual also learns to foresee what came later (positions.rs), weighted
  by W against the outcomes: each player's share of each company at the next two stock
  rounds and at the end, as chances of 0% to 100% in tens, and each company's next run and
  the total of its runs to the end, as a mean and a spread. What foretells those is much of
  what foretells the final worth, and there are 126 of them to each position's one
  outcome. The heads are not written to the model file; the bot reads the residual alone.
"""

import argparse
import copy

import numpy as np
import torch
from torch import nn

from data import bucket, load, load_choices, split, foresight

PARTS = ["worth", "part_income", "part_train_life", "part_price", "part_growth", "part_frontier"]
# the game's and each player's features before December 24, 2026: a model file without a
# `features` line read these
OLD_FEATURES = (174, 28)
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


# what `--aux` foresees: three times each player's share of each company, in 11 steps of
# 10%; each company's next run, in hundreds, and the total of its runs, in thousands
OWN = ["own_next", "own_next2", "own_end"]
STEPS = 11
RUNS = [("run_next", 100.0), ("run_total", 1000.0)]


class Model(nn.Module):
    def __init__(self, n, ngate, gate, residual, plain, ncorps=0):
        super().__init__()
        start = torch.zeros(len(PARTS))
        if not plain:
            start[0] = start[1] = 1.0  # base: worth and income
        self.weights = nn.Parameter(start, requires_grad=not plain)
        self.gate = mlp(ngate, [gate], len(PARTS)) if gate else None
        self.residual = mlp(n, [residual, residual], 1) if residual else None
        self.own = self.runs = None
        if ncorps:
            self.own = nn.Linear(residual, len(OWN) * ncorps * STEPS)
            self.runs = nn.Linear(residual, len(RUNS) * ncorps * 2)
            nn.init.zeros_(self.own.weight)
            nn.init.zeros_(self.runs.weight)
            # where each share now tends to go, by horizon: at first, mostly nowhere, which
            # is a strong guess the hidden layer then corrects; and each run as a multiple of
            # the company's revenue now
            self.moves = nn.Parameter(4.0 * torch.eye(STEPS).repeat(len(OWN), 1, 1))
            self.per_revenue = nn.Parameter(torch.zeros(len(RUNS)))

    def forward(self, g, x, parts, mask, hidden=False):
        """`g`: the game features the gate reads; `x`: each player's inputs, for the residual.
        With `hidden`, also the residual's last hidden layer, which the aux heads read."""
        w = self.weights.expand(len(parts), -1)
        if self.gate is not None:
            w = w + self.gate(g)
        s = (parts * w[:, None, :]).sum(-1)
        h = None
        if self.residual is not None:
            h = self.residual[:-1](x)
            s = s + self.residual[-1](h).squeeze(-1)
        s = s.masked_fill(~mask, float("-inf"))
        return (s, h) if hidden else s

    def foresee(self, h, mask, now, revenue):
        """From the hidden layer, (N, 4, len(OWN), C, STEPS) logits of each player's shares,
        from the steps they hold `now` (N, 4, C); and (N, len(RUNS), C, 2) means and log
        variances of the runs, from the real players' hidden layers averaged and each
        company's `revenue` (N, C)."""
        n = len(h)
        own = self.own(h).reshape(n, 4, len(OWN), -1, STEPS)
        # moves[horizon, now] is the row of logits for a share held at step `now`
        own = own + self.moves[:, now].permute(1, 2, 0, 3, 4)
        m = mask[:, :, None].float()
        pooled = (h * m).sum(1) / m.sum(1).clamp(min=1)
        runs = self.runs(pooled).reshape(n, len(RUNS), -1, 2)
        mu = runs[..., 0] + self.per_revenue[None, :, None] * revenue[:, None, :]
        return own, torch.stack([mu, runs[..., 1]], -1)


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


def read_model(path, model, read, features):
    """Loads a model file into `model`, for a warm start; returns its mean and std, which
    the residual's weights were trained against."""
    lines = open(path).read().splitlines()
    assert lines[0] == "net 2"
    field = {ln.split()[0]: ln.split()[1:] for ln in lines if ln and ln[0].isalpha()}
    assert [int(v) for v in field.get("features", OLD_FEATURES)] == list(features), \
        "a model trained on other features"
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
    ap.add_argument("--features", choices=["all", "old"], default="all",
                    help="old: only the features before December 24, 2026, as c0 to c3 read")
    ap.add_argument("--choices", help="people's choices to learn from, from bin/choices")
    ap.add_argument("--choice-weight", type=float, default=1.0,
                    help="the choices' loss against the outcomes'; 0 reports on them only")
    ap.add_argument("--rivals-mean", type=float, default=0.25,
                    help="as the bot that will play the model sets it (bot/weights)")
    ap.add_argument("--target", choices=["share", "win"], default="share")
    ap.add_argument("--aux", type=float, default=0.0,
                    help="weight of foreseeing what came later (needs --residual and data "
                    "with the aux blocks); 0 leaves it out")
    ap.add_argument("--keep", choices=["best", "last"], default="best",
                    help="the epoch kept: the best on the choosing games, or the last, since "
                    "that loss moves in the fifth decimal while play changes")
    a = ap.parse_args()
    if a.epochs is None:
        a.epochs = 3 if a.init else 12
    torch.manual_seed(a.seed)
    torch.use_deterministic_algorithms(True)
    rng = np.random.default_rng(a.seed)

    d = load(*a.data)
    if a.features == "old":
        d = d.cut(*OLD_FEATURES)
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

    ncorps = 0
    if a.aux:
        assert a.residual and all(k in (d.aux or {}) for k in OWN + [r for r, _ in RUNS]), \
            "--aux needs --residual and data with the aux blocks"
        ncorps = d.aux["run_next"].shape[1]
    model = Model(n, len(read), 0 if a.plain else a.gate, a.residual, a.plain, ncorps)
    if a.init:
        mean, std = read_model(a.init, model, read, (ng, np_))
        assert len(mean) == n, "a model with other inputs"
    opt = torch.optim.AdamW([p for p in model.parameters() if p.requires_grad], lr=a.lr,
                            weight_decay=a.decay)
    gm, gs = mean[2 * np_:2 * np_ + ng][read], std[2 * np_:2 * np_ + ng][read]
    G = torch.tensor((d.game[:, read] - gm) / gs, dtype=torch.float32)
    P = torch.tensor(d.players[:, :, cols], dtype=torch.float32)
    T = torch.tensor(d.target(a.target), dtype=torch.float32)
    M = torch.tensor(mask)
    W = torch.tensor(np.where(d.col("human") == 1, a.human_weight, 1.0), dtype=torch.float32)
    if a.aux:
        # shares in steps of 10%, 255 where unknown; runs scaled, NaN where unknown
        own = np.stack([d.aux[k] for k in OWN], 2)  # (N, 4, 3, C)
        AO = torch.tensor(np.where(np.isnan(own), 255, np.clip(np.rint(own / 10), 0, 10))
                          .astype(np.uint8))
        AR = torch.tensor(np.stack([d.aux[k] / scale for k, scale in RUNS], 1))  # (N, 2, C)
        CORPS = [n.removesuffix(".shares") for n in d.player_names if n.endswith(".shares")]
        assert len(CORPS) == ncorps
        # the share now, in steps, and each company's revenue now (a feature in hundreds)
        NOW = torch.tensor(np.clip(np.rint(np.stack([d.player(f"{c}.shares") for c in CORPS],
                                                    -1) * 10), 0, STEPS - 1).astype(np.int64))
        REV = torch.tensor(np.stack([d.game[:, d.game_names.index(f"{c}.revenue")]
                                     for c in CORPS], -1), dtype=torch.float32)

    ch = None
    if a.choices:
        c, roots = load_choices(a.choices)
        c = c.cut(ng, np_)
        assert (c.game_names, c.player_names) == (d.game_names, d.player_names)
        dec = c.col("choice").astype(np.int64)
        assert (np.diff(dec) >= 0).all(), "a decision's candidates together"
        nd = len(roots)
        per = np.bincount(dec, minlength=nd)
        first = np.r_[0, np.cumsum(per)[:-1]]
        kmax = per.max()
        slot = np.arange(kmax)[None, :]
        cand = np.where(slot < per[:, None], first[:, None] + slot, -1)  # (decisions, kmax)
        chosen = np.zeros(nd, np.int64)
        picked = np.flatnonzero(c.col("chosen") == 1)
        chosen[dec[picked]] = picked - first[dec[picked]]
        assert np.bincount(dec[picked], minlength=nd).max() == 1
        held = c.col("held_out")[first] == 1
        # the epoch kept is chosen partly on people's games of their own
        cvalid = ~held & (bucket(c)[first] == 1)
        ch = dict(
            data=c, cand=torch.tensor(cand), chosen=torch.tensor(chosen),
            G=torch.tensor((roots[:, :ng][:, read] - gm) / gs, dtype=torch.float32),
            P=torch.tensor(c.players[:, :, cols], dtype=torch.float32),
            M=torch.tensor(c.mask()), me=torch.tensor(c.col("me").astype(np.int64)),
            stock=c.col("round")[first] == 1,
            # the person's turn is last when it was none of the search's lines, added after
            # them (or, now and then, the same as the last line kept)
            added=chosen == per - 1,
            train=np.flatnonzero(~held & ~cvalid), valid=np.flatnonzero(cvalid),
            test=np.flatnonzero(held))
        print(f"{nd} decisions of people: {len(ch['train'])} training, {len(ch['valid'])} "
              f"choosing the epoch, {len(ch['test'])} held out; up to {kmax} candidates each",
              flush=True)
    # how sharply the bot's scores pick a turn, learned: its scores are shares, whose
    # differences between turns are thousandths
    log_sharp = nn.Parameter(torch.tensor(float(np.log(100.0))))
    if ch is not None:
        opt.add_param_group({"params": [log_sharp], "weight_decay": 0.0})

    def choice_logits(dix):
        """Each candidate's logit at decisions `dix`, the bot's score times the sharpness;
        -inf past a decision's candidates."""
        cand = ch["cand"][dix]
        ok = cand >= 0
        rec = cand.clamp(min=0).reshape(-1)
        x = None
        if model.residual is not None:
            x = torch.tensor((inputs(ch["data"].subset(rec.numpy())) - mean) / std,
                             dtype=torch.float32)
        g = ch["G"][torch.as_tensor(dix)].repeat_interleave(cand.shape[1], 0)
        m = ch["M"][rec]
        share = torch.softmax(model(g, x, ch["P"][rec], m), 1)
        me = ch["me"][rec]
        own = share.gather(1, me[:, None]).squeeze(1)
        others = share.masked_fill(~m, -1.0).scatter(1, me[:, None], -1.0)
        best = others.max(1).values
        k = m.sum(1) - 1
        rest = (others.clamp(min=0).sum(1) - best) / (k - 1).clamp(min=1)
        mix = torch.where(k >= 2, a.rivals_mean, 0.0)
        score = own - ((1 - mix) * best + mix * rest)
        return (log_sharp.exp() * score).reshape(cand.shape).masked_fill(~ok, float("-inf"))

    def choice_loss(dix):
        return nn.functional.cross_entropy(choice_logits(dix), ch["chosen"][dix])

    def choice_report(dix):
        """Loss, and how often the person's turn scores best, overall, in stock rounds and
        in operating rounds; and how often it is the generating bot's best line."""
        loss, hit = 0.0, np.zeros(len(dix), bool)
        with torch.no_grad():
            for k in range(0, len(dix), 4096):
                part = dix[k:k + 4096]
                z = choice_logits(torch.tensor(part))
                loss += nn.functional.cross_entropy(z, ch["chosen"][part], reduction="sum").item()
                hit[k:k + 4096] = (z.argmax(1) == ch["chosen"][part]).numpy()
        st = ch["stock"][dix]
        bot = ch["chosen"][dix].numpy() == 0
        added = ch["added"][dix]
        return (loss / len(dix), hit.mean(), hit[st].mean(), hit[~st].mean(), bot.mean(),
                hit[~added].mean(), hit[added].mean(), added.mean())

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

    def aux_parts(idx):
        """The aux losses at rows `idx`: the shares' cross-entropy and the runs' Gaussian
        negative log likelihood, each a mean over what is known; and for the report, how
        often the likeliest end share is right, how often the share now is, how far the
        expected runs are off, and how often a run falls within one spread of its mean."""
        x = torch.tensor((inputs(d.subset(idx.numpy())) - mean) / std, dtype=torch.float32)
        _, h = model(G[idx], x, P[idx], M[idx], hidden=True)
        own, runs = model.foresee(h, M[idx], NOW[idx], REV[idx])
        t = AO[idx].long()
        known = (t != 255) & M[idx][:, :, None, None]
        ce = nn.functional.cross_entropy(own.permute(0, 4, 1, 2, 3), t.clamp(max=STEPS - 1),
                                         reduction="none")
        own_loss = (ce * known).sum() / known.sum().clamp(min=1)
        y = AR[idx]
        ok = ~torch.isnan(y)
        mu, logvar = runs[..., 0], runs[..., 1].clamp(-8, 8)
        nll = 0.5 * (logvar + (torch.nan_to_num(y) - mu) ** 2 / logvar.exp())
        run_loss = (nll * ok).sum() / ok.sum().clamp(min=1)
        with torch.no_grad():
            p = own.softmax(-1)
            end = known[:, :, 2]
            hit = ((p[:, :, 2].argmax(-1) == t[:, :, 2]) & end).sum() / end.sum().clamp(min=1)
            off = ((NOW[idx] == t[:, :, 2]) & end).sum() / end.sum().clamp(min=1)
            err = ((mu - torch.nan_to_num(y)).abs() * ok).sum((0, 2)) / ok.sum((0, 2)).clamp(min=1)
            inside = (((mu - torch.nan_to_num(y)).abs() < (0.5 * logvar).exp()) & ok).sum() \
                / ok.sum().clamp(min=1)
        return own_loss, run_loss, (hit.item(), off.item(), err[0].item() * RUNS[0][1],
                                    err[1].item() * RUNS[1][1], inside.item())

    def aux_report(r):
        idx = np.flatnonzero(r)
        idx = idx[~torch.isnan(AR[torch.tensor(idx)]).any((1, 2)).numpy()]
        if len(idx) == 0:
            return ""
        tot = np.zeros(7)
        with torch.no_grad():
            for k in range(0, len(idx), 16384):
                part = torch.tensor(idx[k:k + 16384])
                o, ru, extra = aux_parts(part)
                tot += np.array([o.item(), ru.item(), *extra]) * len(part)
        o, ru, hit, same, e1, e2, inside = tot / len(idx)
        return (f"; aux: shares {o:.3f}, runs {ru:.3f}, end share right {100 * hit:.1f}% "
                f"(as now {100 * same:.1f}%), next run off {e1:.0f}, runs to the end off "
                f"{e2:.0f}, within a spread {100 * inside:.0f}%")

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

    per_epoch = -(-len(rows) // a.batch)
    steps = a.epochs * per_epoch
    schedule = torch.optim.lr_scheduler.CosineAnnealingLR(opt, steps)
    cw = a.choice_weight if ch is not None else 0.0
    # enough decisions a step to see each once an epoch
    cbatch = -(-len(ch["train"]) // per_epoch) if ch is not None else 0

    def choosing():
        """What picks the epoch kept: the outcomes' validation loss, plus the choices'."""
        v = report(valid)[0]
        if cw:
            v += cw * choice_report(ch["valid"])[0]
        return v

    def choice_line():
        if ch is None:
            return ""
        loss, hit, st, op, bot, among, added, share = choice_report(ch["test"])
        return (f"; people's choices held out: loss {loss:.4f}, best {100 * hit:.1f}% "
                f"(stock {100 * st:.1f}%, operating {100 * op:.1f}%; among the search's lines "
                f"{100 * among:.1f}%, added to them {100 * added:.1f}%, {100 * share:.0f}% "
                f"added; generating bot {100 * bot:.1f}%), sharpness "
                f"{log_sharp.exp().item():.0f}")

    best = (float("inf"), 0, None)
    if a.init:
        model.eval()
        best = (choosing(), 0, copy.deepcopy(model.state_dict()))
        print(f"epoch 0, {a.init}: choosing {best[0]:.4f}{choice_line()}", flush=True)
    for epoch in range(a.epochs):
        model.train()
        order = rng.permutation(rows)
        corder = rng.permutation(ch["train"]) if ch is not None else None
        total = 0.0
        for step, k in enumerate(range(0, len(order), a.batch)):
            idx = torch.tensor(order[k:k + a.batch])
            loss = outcome = loss_of(idx, W[idx])
            if a.aux:
                own_loss, run_loss, _ = aux_parts(idx)
                loss = loss + a.aux * (own_loss + run_loss)
            if cw:
                part = corder[step * cbatch:(step + 1) * cbatch]
                if len(part):
                    loss = loss + cw * choice_loss(torch.tensor(part))
            opt.zero_grad()
            loss.backward()
            opt.step()
            schedule.step()
            total += outcome.item() * len(idx)
        model.eval()
        v = choosing()
        if v < best[0] or a.keep == "last":
            best = (v, epoch + 1, copy.deepcopy(model.state_dict()), log_sharp.item())
        msg = f"epoch {epoch + 1}: training loss {total / len(order):.4f}; choosing {v:.4f}"
        for label, r in [("human", test_h), ("self-play", test_s)]:
            held, f, _ = report(r)
            msg += f"; {label} loss {held:.4f}, foresight {100 * f:.1f}%"
            if a.aux:
                msg += aux_report(r)
        print(msg + choice_line(), flush=True)
    model.load_state_dict(best[2])
    if len(best) > 3:
        log_sharp.data.fill_(best[3])
    print(f"kept epoch {best[1]}{choice_line()}")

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
                    f"decay {a.decay}, target {a.target}, features {a.features}, choices "
                    f"{a.choices} weighted {cw}\n")
            f.write(f"inputs {n}\n")
            f.write(f"features {ng} {np_}\n")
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
