"""Reads the training data that bot/src/bin/positions.rs writes."""

from dataclasses import dataclass

import numpy as np

META = ["game", "human", "held_out", "phase", "round", "round_start", "players", "decider"]
# `choices` files have three more: the decision's number, 1 for the turn the person played,
# and the deciding person's slot


@dataclass
class Data:
    meta: np.ndarray  # (N, M), named by meta_names
    game: np.ndarray  # (N, G)
    players: np.ndarray  # (N, 4, P), the decider first
    worth: np.ndarray  # (N, 4), final worth, the same order
    game_names: list
    player_names: list
    local: np.ndarray  # (N,) each game's number within its own file
    meta_names: list
    # what came later, by name (positions.rs): own_next, own_next2 and own_end (N, 4, C),
    # each player's percent of each company, the decider first; run_next and run_total
    # (N, C). NaN in the rows of files written before them.
    aux: dict = None

    def col(self, name):
        return self.meta[:, self.meta_names.index(name)]

    def cut(self, ngame, nplayer):
        """The first `ngame` game features and `nplayer` player features: what a model
        trained before later features were added reads."""
        return Data(self.meta, self.game[:, :ngame], self.players[:, :, :nplayer], self.worth,
                    self.game_names[:ngame], self.player_names[:nplayer], self.local,
                    self.meta_names, self.aux)

    def player(self, name):
        return self.players[:, :, self.player_names.index(name)]

    def mask(self):
        """True for each of the four player slots the game has."""
        n = self.col("players")[:, None]
        return np.arange(4)[None, :] < n

    def winners(self):
        """1 for the player with the most final worth, shared out on a tie."""
        w = np.where(self.mask(), self.worth, -np.inf)
        won = (w == w.max(1, keepdims=True)) & self.mask()
        return won / won.sum(1, keepdims=True)

    def target(self, kind):
        return self.winners() if kind == "win" else self.shares()

    def shares(self):
        """Each player's share of the final worth."""
        w = np.clip(self.worth, 0, None) * self.mask()
        return w / np.maximum(w.sum(1, keepdims=True), 1e-9)

    def subset(self, rows):
        return Data(self.meta[rows], self.game[rows], self.players[rows], self.worth[rows],
                    self.game_names, self.player_names, self.local[rows], self.meta_names,
                    {k: v[rows] for k, v in (self.aux or {}).items()})


def keep(local, fraction):
    """True for about `fraction` of the games, by a hash of their numbers that is not
    `bucket`'s, so a file cut down keeps its held-out games in proportion."""
    h = (local.astype(np.uint64) * np.uint64(0xD1B54A32D192ED03)) >> np.uint64(40)
    return (h % np.uint64(1 << 20)).astype(np.float64) < fraction * (1 << 20)


def load(*prefixes):
    """Reads and joins data files, numbering games apart. The files are mapped, and each
    column copied once into arrays made to fit them all. `PREFIX:FRACTION` keeps that
    fraction of a file's games: older generations' games, cut down, leave room for the
    newest in memory."""
    raws = []
    for arg in prefixes:
        prefix, _, fraction = arg.partition(":")
        head = {}
        with open(prefix + ".txt") as f:
            for line in f:
                k, _, v = line.rstrip("\n").partition(" ")
                if k != "g":
                    head[k] = v
        width = int(head["width"])
        raw = np.memmap(prefix + ".f32", dtype="<f4", mode="r").reshape(-1, width)
        if fraction:
            raw = raw[np.flatnonzero(keep(raw[:, 0].astype(np.int64), float(fraction)))]
        aux = [(k, int(w)) for k, _, w in (x.partition(":") for x in head.get("aux", "").split())]
        raws.append((raw, (head["meta"].split(), head["game"].split(), head["player"].split()),
                     aux))
    meta_names, game_names, player_names = raws[0][1]
    # the blocks any file has; files from before them still load beside newer ones
    common = list(dict.fromkeys(a for r in raws for a in r[2]))
    nm, ng, np_ = len(meta_names), len(game_names), len(player_names)
    rows = sum(len(r[0]) for r in raws)
    d = Data(np.empty((rows, nm), np.float32), np.empty((rows, ng), np.float32),
             np.empty((rows, 4, np_), np.float32), np.empty((rows, 4), np.float32),
             game_names, player_names, np.empty(rows, np.int64), meta_names,
             {k: np.full((rows, w), np.nan, np.float32) for k, w in common})
    at, offset = 0, 0
    for raw, names, aux in raws:
        assert names == raws[0][1], "data files with different columns"
        end = at + len(raw)
        d.meta[at:end] = raw[:, :nm]
        d.local[at:end] = d.meta[at:end, 0]
        games = int(d.meta[at:end, 0].max()) + 1 if end > at else 0
        d.meta[at:end, 0] += offset
        offset += games
        d.game[at:end] = raw[:, nm:nm + ng]
        d.players[at:end] = raw[:, nm + ng:nm + ng + 4 * np_].reshape(-1, 4, np_)
        base = nm + ng + 4 * np_
        d.worth[at:end] = raw[:, base:base + 4]
        place = base + 4
        for k, w in aux:
            d.aux[k][at:end] = raw[:, place:place + w]
            place += w
        assert place == raw.shape[1], "columns past the final worth not named on the aux line"
        at = end
    for k in list(d.aux):
        if k.startswith("own_"):
            d.aux[k] = d.aux[k].reshape(rows, 4, -1)
    return d


def load_choices(prefix):
    """A `choices` file (bot/src/bin/choices.rs): its candidates, as data, and each
    decision's root game features, which the gate reads."""
    c = load(prefix)
    roots = np.fromfile(prefix + ".root.f32", dtype="<f4").reshape(-1, len(c.game_names))
    return c, roots


def bucket(d, every=10):
    """Each game's bucket, 0 to every - 1, by a hash of its number in its file. Not the number
    itself: bot games take their setups from a trace in turn, so every tenth game would be
    every tenth setup, a hundred setups over and over."""
    h = (d.local.astype(np.uint64) * np.uint64(0x9E3779B97F4A7C15)) >> np.uint64(40)
    return (h % np.uint64(every)).astype(np.int64)


def split(d, every=10, human_train=False):
    """Training rows, held-out human rows, held-out self-play rows. Self-play games are held
    out by game: a tenth of each file's (`bucket`), whatever order the files come in. Human games are all held out, unless `human_train`, when only
    those in games/human-test.txt are."""
    human = d.col("human") == 1
    held = d.col("held_out") == 1
    self_test = ~human & (bucket(d, every) == 0)
    test_human = human & (held | (not human_train))
    train = ~test_human & ~self_test
    return train, test_human, self_test


def foresight(scores, d, rows=None):
    """How often the top-scored player went on to win, at round starts, ties shared."""
    if rows is None:
        rows = np.ones(len(scores), bool)
    rows = rows & (d.col("round_start") == 1)
    mask = d.mask()[rows]
    s = np.where(mask, scores[rows], -np.inf)
    w = np.where(mask, d.worth[rows], -np.inf)
    top = s == s.max(1, keepdims=True)
    won = w == w.max(1, keepdims=True)
    credit = (top & won).sum(1) / top.sum(1)
    return credit.mean(), int(rows.sum())
