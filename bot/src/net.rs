//! A learned evaluation's model (docs/03-learned-evaluation.md), read from the text file
//! `learn/stage_b.py` writes and run here in plain f32 arithmetic, so play needs no Python.
//!
//! A player's score is their hand-made part values weighted, plus a correction; a softmax
//! across the players turns the scores into predicted shares of the final worth. The
//! weights can come from a gate, a network over the game's features, so they change with
//! the phase and the round. The correction is a residual network over the player's own
//! features, the other players' features summed, the game's features, and their seat
//! counted from the decider.

use std::path::Path;
use std::sync::{Mutex, OnceLock};

use sim::{MAX_PLAYERS, State};

use crate::eval::{NPARTS, Root};
use crate::features::{NGAME, NGAME_2026_12_23, NPLAYER, NPLAYER_2026_12_23, features};
use crate::player::decider;

/// One player's inputs: own features, the others' summed, the game's, the seat, with every
/// feature there is. A model may read fewer: the first of each (`Net::ngame`).
pub const NINPUTS: usize = 2 * NPLAYER + NGAME + MAX_PLAYERS;

/// A layer as the file has it: by output.
struct Layer {
    nin: usize,
    nout: usize,
    /// `nout` rows of `nin`
    w: Vec<f32>,
    b: Vec<f32>,
}

/// A layer stored by input: `w[i * nout..(i + 1) * nout]` is input i's weight to each
/// output. Adding one input's part then runs over the outputs side by side, which the
/// processor does several at a time, and an input that is 0, as most features are, costs
/// nothing.
struct Dense {
    nout: usize,
    w: Vec<f32>,
    b: Vec<f32>,
}

impl Dense {
    /// Columns `cols` of `l`, each input's weights multiplied by `scale` of it, with biases
    /// `b`.
    fn from(
        l: &Layer,
        cols: std::ops::Range<usize>,
        scale: impl Fn(usize) -> f32,
        b: Vec<f32>,
    ) -> Dense {
        let mut w = Vec::with_capacity(cols.len() * l.nout);
        for i in cols {
            w.extend((0..l.nout).map(|o| l.w[o * l.nin + i] * scale(i)));
        }
        Dense { nout: l.nout, w, b }
    }

    /// Adds what inputs `x` give to `out`.
    fn add(&self, x: &[f32], out: &mut [f32]) {
        for (i, &v) in x.iter().enumerate() {
            if v != 0.0 {
                let col = &self.w[i * self.nout..(i + 1) * self.nout];
                for (o, w) in out.iter_mut().zip(col) {
                    *o += w * v;
                }
            }
        }
    }
}

/// Layers after the first, a ReLU before each.
fn rest(layers: &[Dense], a: &mut Vec<f32>, y: &mut Vec<f32>) {
    for l in layers {
        for v in a.iter_mut() {
            *v = v.max(0.0);
        }
        y.clear();
        y.extend_from_slice(&l.b);
        l.add(a, y);
        std::mem::swap(a, y);
    }
}

/// A first layer reads inputs normalised as `(x - mean) / std`. Folding that into its
/// weights and biases lets it read the features as they are, zeros and all.
fn folded_bias(l: &Layer, cols: std::ops::Range<usize>, mean: &[f32], std: &[f32]) -> Vec<f32> {
    let mut b = l.b.clone();
    for (o, x) in b.iter_mut().enumerate() {
        for (j, i) in cols.clone().enumerate() {
            *x -= l.w[o * l.nin + j] * mean[i] / std[i];
        }
    }
    b
}

/// The residual network, its first layer split by what it reads. A player's inputs are
/// their own features p, the others' summed (total - p), the game's g and their seat, so
/// the first layer gives A p + B (total - p) + C g + D seat + b, which is (A - B) p + D seat
/// plus a part, B total + C g + b, the same for every player and worked out once.
struct Residual {
    /// A - B
    own: Dense,
    /// B, without biases
    others: Dense,
    /// C, with the biases
    game: Dense,
    /// D
    seat: Dense,
    rest: Vec<Dense>,
}

pub struct Net {
    /// the game's features and each player's that the model reads, from the front of each
    ngame: usize,
    nplayer: usize,
    /// the player features the weights apply to
    parts: Vec<usize>,
    weights: Vec<f32>,
    /// adds to `weights`, from the game's features: the first layer, folded, then the rest
    gate: Option<(Dense, Vec<Dense>)>,
    /// adds to the score
    residual: Option<Residual>,
}

fn numbers<T: std::str::FromStr>(
    line: Option<&str>,
    tag: &str,
    n: usize,
) -> Result<Vec<T>, String> {
    let line =
        line.ok_or_else(|| format!("missing {}", if tag.is_empty() { "row" } else { tag }))?;
    let rest = if tag.is_empty() {
        line
    } else {
        line.strip_prefix(tag)
            .ok_or_else(|| format!("expected {tag}: {}", &line[..line.len().min(40)]))?
    };
    let v: Vec<T> = rest
        .split_whitespace()
        .map(|x| x.parse().map_err(|_| format!("bad number {x}")))
        .collect::<Result<_, _>>()?;
    if n != 0 && v.len() != n {
        return Err(format!("expected {n} numbers, found {}", v.len()));
    }
    Ok(v)
}

/// Layers up to the next section or the end, checked to take `nin` numbers and give `nout`.
fn layers<'a>(
    lines: &mut std::iter::Peekable<impl Iterator<Item = &'a str>>,
    nin: usize,
    nout: usize,
) -> Result<Vec<Layer>, String> {
    let mut out = Vec::new();
    let mut width = nin;
    while let Some(head) = lines.next_if(|l| l.starts_with("layer ")) {
        let dims: Vec<usize> = numbers(Some(head), "layer ", 2)?;
        let (nin, nout) = (dims[0], dims[1]);
        if nin != width {
            return Err(format!("a layer takes {nin} numbers after {width}"));
        }
        let mut w = Vec::with_capacity(nin * nout);
        for _ in 0..nout {
            w.extend(numbers::<f32>(lines.next(), "", nin)?);
        }
        let b = numbers(lines.next(), "", nout)?;
        out.push(Layer { nin, nout, w, b });
        width = nout;
    }
    if out.is_empty() || width != nout {
        return Err(format!("expected layers from {nin} numbers to {nout}"));
    }
    Ok(out)
}

fn unscaled(l: &Layer) -> Dense {
    Dense::from(l, 0..l.nin, |_| 1.0, l.b.clone())
}

impl Net {
    /// The `net 2` format: the inputs' count, then `features GAME PLAYER`, how many of the
    /// game's features and each player's it reads (without it, those before December 24,
    /// 2026), their means and standard deviations, the part columns and their weights, then
    /// optional sections `gate` and `residual`, each of layers written as `layer IN OUT`, OUT
    /// rows of weights and a line of biases. `#` lines are comments.
    pub fn parse(text: &str) -> Result<Net, String> {
        let mut lines = text
            .lines()
            .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
            .peekable();
        if lines.next() != Some("net 2") {
            return Err("not a `net 2` file".into());
        }
        let n: usize = numbers(lines.next(), "inputs ", 1)?[0];
        let (ngame, nplayer) = match lines.next_if(|l| l.starts_with("features ")) {
            Some(l) => {
                let v: Vec<usize> = numbers(Some(l), "features ", 2)?;
                (v[0], v[1])
            }
            None => (NGAME_2026_12_23, NPLAYER_2026_12_23),
        };
        if ngame > NGAME || nplayer > NPLAYER {
            return Err(format!(
                "the model reads {ngame} game and {nplayer} player features, but there are only \
                 {NGAME} and {NPLAYER}: it was trained on features this build lacks"
            ));
        }
        let (npl, game, ninputs) = (nplayer, 2 * nplayer, 2 * nplayer + ngame + MAX_PLAYERS);
        if n != ninputs {
            return Err(format!(
                "the model takes {n} inputs, but {ngame} game and {nplayer} player features \
                 make {ninputs}"
            ));
        }
        let mean = numbers(lines.next(), "mean ", n)?;
        let std = numbers(lines.next(), "std ", n)?;
        let parts: Vec<usize> = numbers(lines.next(), "parts ", 0)?;
        if parts.iter().any(|&c| c >= npl) || parts.len() > NPARTS {
            return Err("a part column past the player's features, or too many".into());
        }
        let weights = numbers(lines.next(), "weights ", parts.len())?;
        let mut net = Net {
            ngame,
            nplayer,
            parts,
            weights,
            gate: None,
            residual: None,
        };
        let inv = |i: usize| 1.0 / std[i];
        while let Some(section) = lines.next() {
            match section {
                "gate" => {
                    let l = layers(&mut lines, ngame, net.parts.len())?;
                    let cols = game..game + ngame;
                    let b = folded_bias(&l[0], cols.clone(), &mean, &std);
                    let first = Dense::from(&l[0], 0..ngame, |j| inv(game + j), b);
                    net.gate = Some((first, l[1..].iter().map(unscaled).collect()));
                }
                "residual" => {
                    let l = layers(&mut lines, ninputs, 1)?;
                    let f = &l[0];
                    let mut own = Dense::from(f, 0..npl, inv, Vec::new());
                    let others = Dense::from(f, npl..game, inv, vec![0.0; f.nout]);
                    for (a, b) in own.w.iter_mut().zip(&others.w) {
                        *a -= b;
                    }
                    let b = folded_bias(f, 0..ninputs, &mean, &std);
                    net.residual = Some(Residual {
                        own,
                        others,
                        game: Dense::from(f, game..game + ngame, inv, b),
                        seat: Dense::from(f, game + ngame..ninputs, inv, Vec::new()),
                        rest: l[1..].iter().map(unscaled).collect(),
                    });
                }
                _ => return Err(format!("unknown section {section}")),
            }
        }
        Ok(net)
    }

    /// The parts' weights for a game's features: the fixed ones plus the gate's.
    fn weights_for(&self, game: &[f32]) -> [f32; NPARTS] {
        let mut w = [0.0; NPARTS];
        w[..self.parts.len()].copy_from_slice(&self.weights);
        if let Some((first, more)) = &self.gate {
            let (mut a, mut y) = (first.b.clone(), Vec::new());
            first.add(&game[..self.ngame], &mut a);
            rest(more, &mut a, &mut y);
            for (w, g) in w.iter_mut().zip(&a) {
                *w += g;
            }
        }
        w
    }

    /// The parts' weights a search uses throughout, from its root position (`eval::Root`).
    pub fn root_weights(&self, s: &State, horizon: f64) -> [f32; NPARTS] {
        let (game, _) = features(s, decider(s), horizon);
        self.weights_for(&game)
    }

    /// Each player's score from features as `features` makes them: the decider first, then
    /// seat order. Players past the game's count get nothing.
    pub fn scores(&self, game: &[f32], players: &[Vec<f32>]) -> [f64; MAX_PLAYERS] {
        self.scores_with(&self.weights_for(game), game, players)
    }

    /// The same with the parts' weights given.
    fn scores_with(&self, w: &[f32], game: &[f32], players: &[Vec<f32>]) -> [f64; MAX_PLAYERS] {
        let mut out = [0.0; MAX_PLAYERS];
        for (k, p) in players.iter().enumerate() {
            let s: f32 = self.parts.iter().zip(w).map(|(&c, w)| w * p[c]).sum();
            out[k] = s as f64;
        }
        let Some(r) = &self.residual else {
            return out;
        };
        let np = self.nplayer;
        let mut total = [0.0f32; NPLAYER];
        for p in players {
            for (t, x) in total.iter_mut().zip(p) {
                *t += x;
            }
        }
        let mut shared = r.game.b.clone();
        r.game.add(&game[..self.ngame], &mut shared);
        r.others.add(&total[..np], &mut shared);
        let (mut a, mut y) = (Vec::new(), Vec::new());
        let mut seat = [0.0f32; MAX_PLAYERS];
        for (k, p) in players.iter().enumerate() {
            a.clear();
            a.extend_from_slice(&shared);
            r.own.add(&p[..np], &mut a);
            seat.fill(0.0);
            seat[k] = 1.0;
            r.seat.add(&seat, &mut a);
            rest(&r.rest, &mut a, &mut y);
            out[k] += a[0] as f64;
        }
        out
    }

    /// Each player's predicted share of the final worth, by seat, judged as from the
    /// search's root. A finished game has its actual shares.
    pub fn shares(&self, s: &State, root: &Root) -> [f64; MAX_PLAYERS] {
        let n = s.n();
        let mut out = [0.0; MAX_PLAYERS];
        if s.over() {
            let total: f64 = (0..n).map(|p| s.worth(p).max(0) as f64).sum();
            for (p, x) in out.iter_mut().enumerate().take(n) {
                *x = if total > 0.0 {
                    s.worth(p).max(0) as f64 / total
                } else {
                    1.0 / n as f64
                };
            }
            return out;
        }
        let me = decider(s);
        let (game, players) = features(s, me, root.model_horizon);
        let z = self.scores_with(&root.weights, &game, &players);
        let top = z[..n].iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let e: Vec<f64> = z[..n].iter().map(|v| (v - top).exp()).collect();
        let sum: f64 = e.iter().sum();
        for (k, v) in e.iter().enumerate() {
            out[(me + k) % n] = v / sum;
        }
        out
    }
}

/// Nets loaded so far. `Weights` is `Copy`, so it names a net by its place here.
const MAX_NETS: usize = 8;
static NETS: [OnceLock<(String, Net)>; MAX_NETS] = [const { OnceLock::new() }; MAX_NETS];
static LOADING: Mutex<()> = Mutex::new(());

/// Loads the net in `path` once, and returns its number for `Weights::model` (from 1).
pub fn load(path: &Path) -> Result<u8, String> {
    let key = path.display().to_string();
    let _held = LOADING.lock().unwrap_or_else(|e| e.into_inner());
    for (i, slot) in NETS.iter().enumerate() {
        match slot.get() {
            Some((k, _)) if *k == key => return Ok(i as u8 + 1),
            Some(_) => continue,
            None => {
                let text = std::fs::read_to_string(path).map_err(|e| format!("{key}: {e}"))?;
                let net = Net::parse(&text).map_err(|e| format!("{key}: {e}"))?;
                let _ = slot.set((key, net));
                return Ok(i as u8 + 1);
            }
        }
    }
    Err(format!("{key}: more than {MAX_NETS} nets"))
}

/// The net numbered `id` by `load`.
pub fn get(id: u8) -> &'static Net {
    &NETS[id as usize - 1]
        .get()
        .expect("a net is loaded before it is named")
        .1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header() -> String {
        let mut text = format!("net 2\ninputs {NINPUTS}\nfeatures {NGAME} {NPLAYER}\n");
        text += &format!("mean {}\n", vec!["0"; NINPUTS].join(" "));
        text += &format!("std {}\n", vec!["1"; NINPUTS].join(" "));
        text
    }

    /// Weights on cash and worth, the first two player features, and a one-layer residual
    /// that adds half of a player's own first feature (cash) and 0.5.
    #[test]
    fn a_model_reads_and_scores() {
        let mut text = header() + "parts 0 1\nweights 1 2\nresidual\n";
        text += &format!("layer {NINPUTS} 1\n");
        let mut row = vec!["0"; NINPUTS];
        row[0] = "0.5";
        text += &format!("{}\n0.5\n", row.join(" "));
        let net = Net::parse(&text).unwrap();
        let game = vec![0.0; NGAME];
        let players = vec![vec![1.0; NPLAYER], vec![0.25; NPLAYER], vec![0.0; NPLAYER]];
        let z = net.scores(&game, &players);
        // 1 + 2 + 0.5 + 0.5, then 0.25 + 0.5 + 0.125 + 0.5, then 0.5
        assert_eq!(z[..3], [4.0, 1.375, 0.5]);
    }

    /// A gate that adds the game's first feature to the first weight.
    #[test]
    fn a_gate_moves_the_weights() {
        let mut text = header() + "parts 0\nweights 1\ngate\n";
        text += &format!("layer {NGAME} 1\n");
        let mut row = vec!["0"; NGAME];
        row[0] = "1";
        text += &format!("{}\n0\n", row.join(" "));
        let net = Net::parse(&text).unwrap();
        let mut game = vec![0.0; NGAME];
        game[0] = 2.0;
        let players = vec![vec![1.0; NPLAYER], vec![0.5; NPLAYER], vec![0.0; NPLAYER]];
        assert_eq!(net.scores(&game, &players)[..3], [3.0, 1.5, 0.0]);
    }

    /// A file without a `features` line was trained before the features of December 24,
    /// 2026: it reads the ones it knew, at the front, and nothing added after them.
    #[test]
    fn an_old_model_reads_only_the_features_it_knew() {
        let (ng, np) = (NGAME_2026_12_23, NPLAYER_2026_12_23);
        let n = 2 * np + ng + MAX_PLAYERS;
        let mut text = format!("net 2\ninputs {n}\n");
        text += &format!("mean {}\n", vec!["0"; n].join(" "));
        text += &format!("std {}\n", vec!["1"; n].join(" "));
        text += "parts 0\nweights 1\nresidual\n";
        text += &format!("layer {n} 1\n");
        // own last old feature, the others' last old feature, the game's last old feature
        let mut row = vec!["0"; n];
        row[np - 1] = "1";
        row[2 * np - 1] = "10";
        row[2 * np + ng - 1] = "100";
        text += &format!("{}\n0\n", row.join(" "));
        let net = Net::parse(&text).unwrap();
        let mut game = vec![1000.0; NGAME];
        game[ng - 1] = 1.0;
        let player = |x: f32| {
            let mut v = vec![1000.0; NPLAYER];
            v[0] = x;
            v[np - 1] = x;
            v
        };
        let players = vec![player(1.0), player(2.0)];
        // cash, plus its own last feature, ten times the other's, and a hundred times the game's
        assert_eq!(
            net.scores(&game, &players)[..2],
            [1.0 + 1.0 + 20.0 + 100.0, 2.0 + 2.0 + 10.0 + 100.0]
        );
    }
}
