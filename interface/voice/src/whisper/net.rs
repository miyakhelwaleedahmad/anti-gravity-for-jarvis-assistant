//! Whisper's two halves: one listens, one writes down. Plain sums in Rust, without a
//! package and without AVX, which the owner's PC does not have.

use std::ops::Range;

use super::file::Parts;

/// Each head looks at so many numbers of the width, in every Whisper.
const HEAD: usize = 64;
const BANDS: usize = 80;
/// So few rows are not worth a thread.
const FEW: usize = 8;

/// `y += x * w` for each row of `x` (`k` wide) and of `y` (`m` wide), four rows of `w` at a time.
fn rows(y: &mut [f32], x: &[f32], w: &[f32], k: usize, m: usize) {
    // There may be more of them than are looked at.
    let w = &w[..k * m];
    for (y, x) in y.chunks_exact_mut(m).zip(x.chunks_exact(k)) {
        let (x4, w4) = (x.chunks_exact(4), w.chunks_exact(4 * m));
        let rest = (x4.remainder(), w4.remainder());
        for (x, w) in x4.zip(w4) {
            let (w01, w23) = w.split_at(2 * m);
            let ((w0, w1), (w2, w3)) = (w01.split_at(m), w23.split_at(m));
            for ((((y, a), b), c), d) in y.iter_mut().zip(w0).zip(w1).zip(w2).zip(w3) {
                *y += x[0] * a + x[1] * b + x[2] * c + x[3] * d;
            }
        }
        for (x, w) in rest.0.iter().zip(rest.1.chunks_exact(m)) {
            for (y, w) in y.iter_mut().zip(w) {
                *y += x * w;
            }
        }
    }
}

/// Sixteen at once in separate sums, which the compiler makes into one step each.
fn dot(a: &[f32], b: &[f32]) -> f32 {
    let mut sums = [0.0_f32; 16];
    for (a, b) in a.chunks_exact(16).zip(b.chunks_exact(16)) {
        for ((sum, a), b) in sums.iter_mut().zip(a).zip(b) {
            *sum += a * b;
        }
    }
    sums.iter().sum()
}

/// The same numbers as shares of one.
fn shares(x: &mut [f32]) {
    let top = x.iter().copied().fold(f32::MIN, f32::max);
    x.iter_mut().for_each(|x| *x = (*x - top).exp());
    let sum: f32 = x.iter().sum();
    x.iter_mut().for_each(|x| *x /= sum);
}

/// The exact GELU, by the error function (Abramowitz and Stegun 7.1.26).
fn gelu(x: f32) -> f32 {
    let z = x.abs() * std::f32::consts::FRAC_1_SQRT_2;
    let t = 1.0 / (1.0 + 0.327_591_1 * z);
    let tail = ((((1.061_405_4 * t - 1.453_152) * t + 1.421_413_7) * t - 0.284_496_74) * t + 0.254_829_6) * t;
    0.5 * x * (1.0 + (1.0 - tail * (-z * z).exp()).copysign(x))
}

/// Gives each thread its part of the rows of `y`, with the number of its first one.
fn on_all<T: Send>(threads: usize, y: &mut [T], width: usize, work: impl Fn(&mut [T], usize) + Sync) {
    let count = y.len() / width;
    let part = count.div_ceil(threads).max(1);
    if count < FEW || threads == 1 {
        return work(y, 0);
    }
    std::thread::scope(|scope| {
        for (n, y) in y.chunks_mut(part * width).enumerate() {
            let work = &work;
            scope.spawn(move || work(y, n * part));
        }
    });
}

/// `x` times the weights, and the bias to it.
struct Dense {
    from: usize,
    to: usize,
    /// A row for each number that comes in.
    weight: Vec<f32>,
    bias: Vec<f32>,
}

impl Dense {
    fn take(parts: &mut Parts, name: &str) -> Result<Self, String> {
        let (shape, weight) = part(parts, &format!("{name}/weight"))?;
        let &[to, from] = &shape[..] else {
            return Err(format!("{name} has no usable shape"));
        };
        let (_, bias) = part(parts, &format!("{name}/bias"))?;
        if bias.len() != to {
            return Err(format!("{name} does not fit its bias"));
        }
        Ok(Self {
            from,
            to,
            weight: turned(&weight, from),
            bias,
        })
    }

    fn of(&self, x: &[f32], threads: usize) -> Vec<f32> {
        let mut y = vec![0.0; x.len() / self.from * self.to];
        on_all(threads, &mut y, self.to, |y, first| {
            y.chunks_exact_mut(self.to).for_each(|y| y.copy_from_slice(&self.bias));
            let x = &x[first * self.from..][..y.len() / self.to * self.from];
            rows(y, x, &self.weight, self.from, self.to);
        });
        y
    }
}

/// Columns as rows.
fn turned(table: &[f32], width: usize) -> Vec<f32> {
    let height = table.len() / width;
    let mut out = vec![0.0; table.len()];
    for (at, row) in table.chunks_exact(width).enumerate() {
        for (to, x) in row.iter().enumerate() {
            out[to * height + at] = *x;
        }
    }
    out
}

fn part(parts: &mut Parts, name: &str) -> Result<(Vec<usize>, Vec<f32>), String> {
    parts.remove(name).ok_or_else(|| format!("the model has no {name}"))
}

/// A part whose shape is known.
fn exact(parts: &mut Parts, name: &str, shape: &[usize]) -> Result<Vec<f32>, String> {
    let (is, numbers) = part(parts, name)?;
    if is == shape {
        Ok(numbers)
    } else {
        Err(format!("{name} is {is:?} and not {shape:?}"))
    }
}

struct Norm {
    gamma: Vec<f32>,
    beta: Vec<f32>,
}

impl Norm {
    fn take(parts: &mut Parts, name: &str, width: usize) -> Result<Self, String> {
        Ok(Self {
            gamma: exact(parts, &format!("{name}/gamma"), &[width])?,
            beta: exact(parts, &format!("{name}/beta"), &[width])?,
        })
    }

    fn of(&self, x: &[f32]) -> Vec<f32> {
        let mut y = x.to_vec();
        let width = self.gamma.len();
        for row in y.chunks_exact_mut(width) {
            let mean = row.iter().sum::<f32>() / width as f32;
            let spread = row.iter().map(|x| (x - mean) * (x - mean)).sum::<f32>() / width as f32;
            let scale = 1.0 / (spread + 1e-5).sqrt();
            for ((x, gamma), beta) in row.iter_mut().zip(&self.gamma).zip(&self.beta) {
                *x = (*x - mean) * scale * gamma + beta;
            }
        }
        y
    }
}

/// What is looked at: a key and a value for each place, by heads.
#[derive(Clone, Default)]
pub struct Seen {
    keys: Vec<Vec<f32>>,
    values: Vec<Vec<f32>>,
}

impl Seen {
    /// Puts more places to it, from rows of `width` with the keys and the values in them.
    fn add(&mut self, rows: &[f32], width: usize, keys: Range<usize>, values: Range<usize>) {
        let heads = keys.len() / HEAD;
        self.keys.resize(heads, Vec::new());
        self.values.resize(heads, Vec::new());
        for row in rows.chunks_exact(width) {
            for (to, from) in [(&mut self.keys, &keys), (&mut self.values, &values)] {
                for (head, part) in to.iter_mut().zip(row[from.clone()].chunks_exact(HEAD)) {
                    head.extend_from_slice(part);
                }
            }
        }
    }

    fn places(&self) -> usize {
        self.keys.first().map_or(0, |keys| keys.len() / HEAD)
    }

    /// What each question sees. `sees`: of how many places the first one sees the last; each
    /// one after it sees one more.
    fn answer(&self, questions: &[f32], of: usize, width: usize, sees: Option<usize>, threads: usize) -> Vec<f32> {
        let all = self.places();
        let mut out = vec![0.0; questions.len() / of * width];
        let scale = 1.0 / (HEAD as f32).sqrt();
        on_all(threads, &mut out, width, |out, first| {
            let mut scores = vec![0.0; all];
            for (i, out) in out.chunks_exact_mut(width).enumerate() {
                let question = &questions[(first + i) * of..][..width];
                let scores = &mut scores[..sees.map_or(all, |sees| (sees + first + i).min(all))];
                for (head, (out, question)) in out.chunks_exact_mut(HEAD).zip(question.chunks_exact(HEAD)).enumerate() {
                    for (score, key) in scores.iter_mut().zip(self.keys[head].chunks_exact(HEAD)) {
                        *score = dot(question, key) * scale;
                    }
                    shares(scores);
                    rows(out, scores, &self.values[head], scores.len(), HEAD);
                }
            }
        });
        out
    }
}

struct Thinks {
    norm: Norm,
    wide: Dense,
    narrow: Dense,
}

impl Thinks {
    fn take(parts: &mut Parts, name: &str, width: usize) -> Result<Self, String> {
        let thinks = Self {
            norm: Norm::take(parts, &format!("{name}/ffn/layer_norm"), width)?,
            wide: Dense::take(parts, &format!("{name}/ffn/linear_0"))?,
            narrow: Dense::take(parts, &format!("{name}/ffn/linear_1"))?,
        };
        let fits = thinks.wide.from == width && thinks.wide.to == thinks.narrow.from && thinks.narrow.to == width;
        fits.then_some(thinks).ok_or_else(|| format!("{name} does not fit"))
    }

    fn on(&self, x: &mut [f32], threads: usize) {
        let mut wide = self.wide.of(&self.norm.of(x), threads);
        wide.iter_mut().for_each(|x| *x = gelu(*x));
        add(x, &self.narrow.of(&wide, threads));
    }
}

/// A half looks at itself: question, key and value come from one step.
struct Looks {
    norm: Norm,
    all: Dense,
    out: Dense,
}

impl Looks {
    fn take(parts: &mut Parts, name: &str, width: usize) -> Result<Self, String> {
        let looks = Self {
            norm: Norm::take(parts, &format!("{name}/self_attention/layer_norm"), width)?,
            all: Dense::take(parts, &format!("{name}/self_attention/linear_0"))?,
            out: Dense::take(parts, &format!("{name}/self_attention/linear_1"))?,
        };
        let fits =
            (looks.all.from, looks.all.to) == (width, 3 * width) && (looks.out.from, looks.out.to) == (width, width);
        fits.then_some(looks).ok_or_else(|| format!("{name} does not fit"))
    }

    /// `before`: what was seen before these places; they see only what is not after them.
    fn on(&self, x: &mut [f32], before: Option<&mut Seen>, threads: usize) {
        let width = self.out.to;
        let all = self.all.of(&self.norm.of(x), threads);
        let (mut own, is_writing) = (Seen::default(), before.is_some());
        let seen = before.unwrap_or(&mut own);
        let first = seen.places() + 1;
        seen.add(&all, 3 * width, width..2 * width, 2 * width..3 * width);
        let saw = seen.answer(&all, 3 * width, width, is_writing.then_some(first), threads);
        add(x, &self.out.of(&saw, threads));
    }
}

fn add(x: &mut [f32], more: &[f32]) {
    x.iter_mut().zip(more).for_each(|(x, more)| *x += more);
}

struct Hears {
    looks: Looks,
    thinks: Thinks,
}

/// The writing half looks at what it wrote, and at what was heard.
struct Writes {
    looks: Looks,
    norm: Norm,
    question: Dense,
    heard: Dense,
    out: Dense,
    thinks: Thinks,
}

pub struct Net {
    width: usize,
    /// Both look at a place and its two neighbours.
    first: Dense,
    second: Dense,
    places: Vec<f32>,
    hears: Vec<Hears>,
    heard: Norm,
    words: Vec<f32>,
    writing_places: Vec<f32>,
    writes: Vec<Writes>,
    written: Norm,
    threads: usize,
}

/// A step over three places, as weights for the three beside each other.
fn three(parts: &mut Parts, name: &str) -> Result<Dense, String> {
    let (shape, weight) = part(parts, &format!("{name}/weight"))?;
    let &[to, from, 3] = &shape[..] else {
        return Err(format!("{name} has no usable shape"));
    };
    let (_, bias) = part(parts, &format!("{name}/bias"))?;
    if bias.len() != to {
        return Err(format!("{name} does not fit its bias"));
    }
    let mut turned = vec![0.0; weight.len()];
    for (at, x) in weight.iter().enumerate() {
        let (out, rest) = (at / (from * 3), at % (from * 3));
        turned[(rest % 3 * from + rest / 3) * to + out] = *x;
    }
    Ok(Dense {
        from: from * 3,
        to,
        weight: turned,
        bias,
    })
}

/// Each `step`th place with its two neighbours; beyond the ends there is nothing.
fn with_neighbours(x: &[f32], width: usize, step: usize) -> Vec<f32> {
    let places = x.len() / width;
    let mut out = vec![0.0; places.div_ceil(step) * 3 * width];
    for (at, out) in out.chunks_exact_mut(3 * width).enumerate() {
        for (beside, out) in out.chunks_exact_mut(width).enumerate() {
            if let Some(from) = (at * step + beside).checked_sub(1).filter(|from| *from < places) {
                out.copy_from_slice(&x[from * width..][..width]);
            }
        }
    }
    out
}

/// What was heard, for each layer that writes.
pub type Heard = Vec<Seen>;

impl Net {
    /// # Errors
    /// The parts do not make a Whisper.
    pub fn new(mut parts: Parts, threads: usize) -> Result<Self, String> {
        let p = &mut parts;
        let (shape, words) = part(p, "decoder/embeddings/weight")?;
        let &[_, width] = &shape[..] else {
            return Err("the words of the model have no usable shape".into());
        };
        if width == 0 || width % HEAD != 0 {
            return Err(format!("a model of the width {width} is not known"));
        }
        let (first, second) = (three(p, "encoder/conv1")?, three(p, "encoder/conv2")?);
        if (first.from, first.to) != (BANDS * 3, width) || (second.from, second.to) != (width * 3, width) {
            return Err("the first steps of the model do not fit".into());
        }
        let count = |p: &Parts, half: &str| {
            let has = |n: &usize| p.contains_key(&format!("{half}/layer_{n}/ffn/linear_0/weight"));
            (0..).take_while(has).count()
        };
        let hears: Vec<Hears> = (0..count(p, "encoder"))
            .map(|n| {
                let name = format!("encoder/layer_{n}");
                Ok(Hears {
                    looks: Looks::take(p, &name, width)?,
                    thinks: Thinks::take(p, &name, width)?,
                })
            })
            .collect::<Result<_, String>>()?;
        let writes: Vec<Writes> = (0..count(p, "decoder"))
            .map(|n| {
                let name = format!("decoder/layer_{n}");
                let one = Writes {
                    looks: Looks::take(p, &name, width)?,
                    norm: Norm::take(p, &format!("{name}/attention/layer_norm"), width)?,
                    question: Dense::take(p, &format!("{name}/attention/linear_0"))?,
                    heard: Dense::take(p, &format!("{name}/attention/linear_1"))?,
                    out: Dense::take(p, &format!("{name}/attention/linear_2"))?,
                    thinks: Thinks::take(p, &name, width)?,
                };
                let fits = [(&one.question, width), (&one.heard, 2 * width), (&one.out, width)];
                let fits = fits.iter().all(|(dense, to)| (dense.from, dense.to) == (width, *to));
                fits.then_some(one).ok_or_else(|| format!("{name} does not fit"))
            })
            .collect::<Result<_, String>>()?;
        if hears.is_empty() || writes.is_empty() {
            return Err("the model has no layers".into());
        }
        let places = |p: &mut Parts, half: &str| {
            let (shape, all) = part(p, &format!("{half}/position_encodings/encodings"))?;
            let fits = matches!(shape[..], [places, is] if places > 0 && is == width);
            fits.then_some(all)
                .ok_or_else(|| format!("the places of the {half} do not fit"))
        };
        Ok(Self {
            width,
            first,
            second,
            places: places(p, "encoder")?,
            hears,
            heard: Norm::take(p, "encoder/layer_norm", width)?,
            words,
            writing_places: places(p, "decoder")?,
            writes,
            written: Norm::take(p, "decoder/layer_norm", width)?,
            threads: threads.max(1),
        })
    }

    /// How many pieces of words it knows.
    pub fn words(&self) -> usize {
        self.words.len() / self.width
    }

    /// The longest sound, in bands of 10 ms.
    pub fn longest(&self) -> usize {
        self.places.len() / self.width * 2
    }

    /// The most pieces of words that one text can have.
    pub fn most(&self) -> usize {
        self.writing_places.len() / self.width
    }

    /// Listens to a sound: 80 bands for each 10 ms.
    pub fn hear(&self, bands: &[f32]) -> Heard {
        let step = |x: &[f32], width: usize, step: usize, dense: &Dense| {
            let mut y = dense.of(&with_neighbours(x, width, step), self.threads);
            y.iter_mut().for_each(|x| *x = gelu(*x));
            y
        };
        let mut x = step(&step(bands, BANDS, 1, &self.first), self.width, 2, &self.second);
        add(&mut x, &self.places);
        for layer in &self.hears {
            layer.looks.on(&mut x, None, self.threads);
            layer.thinks.on(&mut x, self.threads);
        }
        let x = self.heard.of(&x);
        let seen = |layer: &Writes| {
            let (width, mut seen) = (self.width, Seen::default());
            seen.add(&layer.heard.of(&x, self.threads), 2 * width, 0..width, width..2 * width);
            seen
        };
        self.writes.iter().map(seen).collect()
    }

    /// Nothing is written yet.
    pub fn begin<'a>(&'a self, heard: &'a Heard) -> Writing<'a> {
        Writing {
            net: self,
            heard,
            before: vec![Seen::default(); self.writes.len()],
            at: 0,
        }
    }
}

/// A text that is being written down.
pub struct Writing<'a> {
    net: &'a Net,
    heard: &'a Heard,
    before: Vec<Seen>,
    at: usize,
}

impl Writing<'_> {
    /// How many are used.
    pub fn places(&self) -> usize {
        self.at
    }

    /// Takes the next pieces. How well each known piece would fit after the `of`th of them.
    pub fn after(&mut self, pieces: &[usize], of: &[usize]) -> Vec<Vec<f32>> {
        let (net, width) = (self.net, self.net.width);
        let mut x = Vec::with_capacity(pieces.len() * width);
        for (i, piece) in pieces.iter().enumerate() {
            let place = &net.writing_places[(self.at + i) * width..][..width];
            x.extend(
                net.words[piece * width..][..width]
                    .iter()
                    .zip(place)
                    .map(|(a, b)| a + b),
            );
        }
        self.at += pieces.len();
        for ((layer, heard), before) in net.writes.iter().zip(self.heard).zip(&mut self.before) {
            layer.looks.on(&mut x, Some(before), net.threads);
            let question = layer.question.of(&layer.norm.of(&x), net.threads);
            let saw = heard.answer(&question, width, width, None, net.threads);
            add(&mut x, &layer.out.of(&saw, net.threads));
            layer.thinks.on(&mut x, net.threads);
        }
        let fit = |of: &usize| {
            let row = net.written.of(&x[of * width..][..width]);
            let mut fit = vec![0.0; net.words()];
            on_all(net.threads, &mut fit, 1, |fit, first| {
                let words = net.words[first * width..].chunks_exact(width);
                fit.iter_mut().zip(words).for_each(|(fit, word)| *fit = dot(&row, word));
            });
            fit
        };
        of.iter().map(fit).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Against the plain way, with more weights than are looked at.
    #[test]
    fn sums_of_rows() {
        let number = |i: usize| ((i * 7_919) % 101) as f32 - 50.0;
        for (k, m) in [(1, 3), (4, 5), (6, 2), (7, 64), (9, 1)] {
            let x: Vec<f32> = (0..3 * k).map(number).collect();
            let w: Vec<f32> = (0..(k + 5) * m).map(|i| number(i + 13)).collect();
            let mut y = vec![1.0; 3 * m];
            rows(&mut y, &x, &w, k, m);
            for (at, y) in y.iter().enumerate() {
                let (row, to) = (at / m, at % m);
                let right: f32 = (0..k).map(|i| x[row * k + i] * w[i * m + to]).sum();
                assert!((y - 1.0 - right).abs() < 0.5, "{k} {m}: {y} and {right}");
            }
        }
    }

    #[test]
    fn places_with_their_neighbours() {
        let x = [1.0, 2.0, 3.0, 4.0, 5.0];
        assert_eq!(with_neighbours(&x, 1, 2), [0.0, 1.0, 2.0, 2.0, 3.0, 4.0, 4.0, 5.0, 0.0]);
        assert_eq!(
            turned(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0], 3),
            [1.0, 4.0, 2.0, 5.0, 3.0, 6.0]
        );
    }
}
