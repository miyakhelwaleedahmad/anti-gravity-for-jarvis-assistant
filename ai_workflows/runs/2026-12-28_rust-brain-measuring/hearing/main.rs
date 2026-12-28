//! Experiment: Whisper tiny.en in plain Rust, without a package and without AVX.
use std::{collections::HashMap, fs, time::Instant};

const W: usize = 384;
const HEADS: usize = 6;
const LAYERS: usize = 4;
const VOCAB: usize = 51864;
const SOT: usize = 50257;
const NO_TIME: usize = 50362;
const EOT: usize = 50256;

struct T {
    v: Vec<f32>,
    d: Vec<usize>,
}
struct Model {
    t: HashMap<String, T>,
    tokens: Vec<Vec<u8>>,
    threads: usize,
}

/// `y += x[n,k] * w[k,m]`, four rows of `w` at a time.
fn rows(y: &mut [f32], x: &[f32], w: &[f32], k: usize, m: usize) {
    for (y, x) in y.chunks_exact_mut(m).zip(x.chunks_exact(k)) {
        let mut p = 0;
        while p + 4 <= k {
            let (a, b, c, d) = (x[p], x[p + 1], x[p + 2], x[p + 3]);
            let w0 = &w[p * m..][..m];
            let w1 = &w[(p + 1) * m..][..m];
            let w2 = &w[(p + 2) * m..][..m];
            let w3 = &w[(p + 3) * m..][..m];
            for i in 0..m {
                y[i] += a * w0[i] + b * w1[i] + c * w2[i] + d * w3[i];
            }
            p += 4;
        }
        while p < k {
            let a = x[p];
            for (y, w) in y.iter_mut().zip(&w[p * m..][..m]) {
                *y += a * w;
            }
            p += 1;
        }
    }
}
/// The dot products of `x` with each row of `w[n,k]`.
fn dots(y: &mut [f32], x: &[f32], w: &[f32]) {
    let k = x.len();
    for (y, w) in y.iter_mut().zip(w.chunks_exact(k)) {
        let mut s = [0f32; 16];
        for (x, w) in x.chunks_exact(16).zip(w.chunks_exact(16)) {
            for i in 0..16 {
                s[i] += x[i] * w[i];
            }
        }
        *y = s.iter().sum();
    }
}
fn softmax(x: &mut [f32]) {
    let top = x.iter().cloned().fold(f32::MIN, f32::max);
    let mut sum = 0.0;
    for v in x.iter_mut() {
        *v = (*v - top).exp();
        sum += *v;
    }
    for v in x.iter_mut() {
        *v /= sum;
    }
}
/// The exact GELU, by the error function (Abramowitz and Stegun 7.1.26: off by less than 1.5e-7).
fn gelu(x: f32) -> f32 {
    let z = x.abs() * std::f32::consts::FRAC_1_SQRT_2;
    let t = 1.0 / (1.0 + 0.327_591_1 * z);
    let erf = 1.0
        - (((((1.061_405_4 * t - 1.453_152) * t) + 1.421_413_7) * t - 0.284_496_74) * t
            + 0.254_829_6)
            * t
            * (-z * z).exp();
    0.5 * x * (1.0 + if x < 0.0 { -erf } else { erf })
}

impl Model {
    fn load(dir: &str, threads: usize) -> std::io::Result<Self> {
        let raw = fs::read(format!("{dir}/tiny.weights"))?;
        let n = u32::from_le_bytes(raw[..4].try_into().unwrap()) as usize;
        let head = std::str::from_utf8(&raw[4..4 + n]).unwrap();
        let data = &raw[4 + n..];
        let mut t = HashMap::new();
        for entry in head
            .trim_start_matches("[[")
            .trim_end_matches("]]")
            .split("], [\"")
        {
            let (name, rest) = entry.trim_start_matches('"').split_once("\", [").unwrap();
            let (dims, off) = rest.split_once("], ").unwrap();
            let d: Vec<usize> = dims.split(", ").map(|x| x.parse().unwrap()).collect();
            let off: usize = off.parse().unwrap();
            let v = data[off * 4..][..d.iter().product::<usize>() * 4]
                .chunks_exact(4)
                .map(|b| f32::from_le_bytes(b.try_into().unwrap()))
                .collect();
            t.insert(name.to_string(), T { v, d });
        }
        let raw = fs::read(format!("{dir}/tiny.tokens"))?;
        let (mut tokens, mut i) = (Vec::with_capacity(VOCAB), 0);
        while i < raw.len() {
            let n = u16::from_le_bytes([raw[i], raw[i + 1]]) as usize;
            tokens.push(raw[i + 2..i + 2 + n].to_vec());
            i += 2 + n;
        }
        Ok(Self { t, tokens, threads })
    }
    /// A model of the same size with invented numbers: it hears nothing, but takes as long.
    fn invented(threads: usize) -> Self {
        let mut t = HashMap::new();
        let mut seed = 1u32;
        let mut add = |name: String, d: &[usize]| {
            let v = (0..d.iter().product::<usize>())
                .map(|_| {
                    seed ^= seed << 13;
                    seed ^= seed >> 17;
                    seed ^= seed << 5;
                    (seed as f32 / u32::MAX as f32 - 0.5) * 0.1
                })
                .collect();
            t.insert(name, T { v, d: d.to_vec() });
        };
        add("e.conv1.w".into(), &[W, 80, 3]);
        add("e.conv1.b".into(), &[W]);
        add("e.conv2.w".into(), &[W, W, 3]);
        add("e.conv2.b".into(), &[W]);
        add("e.positional_embedding".into(), &[1500, W]);
        add("d.positional_embedding".into(), &[448, W]);
        add("d.token_embedding.weight".into(), &[VOCAB, W]);
        for n in ["e.ln_post", "d.ln"] {
            add(format!("{n}.weight"), &[W]);
            add(format!("{n}.bias"), &[W]);
        }
        for l in 0..LAYERS {
            for p in ["e", "d"] {
                for n in ["attn_ln", "cross_attn_ln", "mlp_ln"] {
                    add(format!("{p}.blocks.{l}.{n}.weight"), &[W]);
                    add(format!("{p}.blocks.{l}.{n}.bias"), &[W]);
                }
                for n in ["q", "k", "v", "o", "xq", "xk", "xv", "xo"] {
                    add(format!("{p}.{l}.{n}.w"), &[W, W]);
                    add(format!("{p}.{l}.{n}.b"), &[W]);
                }
                add(format!("{p}.{l}.m1.w"), &[W, 4 * W]);
                add(format!("{p}.{l}.m1.b"), &[4 * W]);
                add(format!("{p}.{l}.m2.w"), &[4 * W, W]);
                add(format!("{p}.{l}.m2.b"), &[W]);
            }
        }
        Self {
            t,
            tokens: vec![],
            threads,
        }
    }
    fn w(&self, name: &str) -> &[f32] {
        &self.t.get(name).unwrap_or_else(|| panic!("no {name}")).v
    }
    fn has(&self, name: &str) -> bool {
        self.t.contains_key(name)
    }
    /// `x * name.w + name.b`, on all threads.
    fn linear(&self, x: &[f32], name: &str) -> Vec<f32> {
        let w = &self.t[&format!("{name}.w")];
        let (k, m) = (w.d[0], w.d[1]);
        let n = x.len() / k;
        let mut y = vec![0f32; n * m];
        let part = n.div_ceil(self.threads);
        if n < 8 {
            rows(&mut y, x, &w.v, k, m);
        } else {
            std::thread::scope(|s| {
                for (y, x) in y.chunks_mut(part * m).zip(x.chunks(part * k)) {
                    s.spawn(|| rows(y, x, &w.v, k, m));
                }
            });
        }
        let b = format!("{name}.b");
        if self.has(&b) {
            let b = self.w(&b);
            for y in y.chunks_exact_mut(m) {
                for (y, b) in y.iter_mut().zip(b) {
                    *y += b;
                }
            }
        }
        y
    }
    fn norm(&self, x: &[f32], name: &str) -> Vec<f32> {
        let (g, b) = (
            self.w(&format!("{name}.weight")),
            self.w(&format!("{name}.bias")),
        );
        let mut y = x.to_vec();
        for y in y.chunks_exact_mut(W) {
            let mean = y.iter().sum::<f32>() / W as f32;
            let var = y.iter().map(|v| (v - mean) * (v - mean)).sum::<f32>() / W as f32;
            let s = 1.0 / (var + 1e-5).sqrt();
            for i in 0..W {
                y[i] = (y[i] - mean) * s * g[i] + b[i];
            }
        }
        y
    }
    /// Attention of `q` over `k`, `v`; `past`: a query sees only what is not after it.
    fn attend(&self, q: &[f32], k: &[f32], v: &[f32], past: Option<usize>) -> Vec<f32> {
        let (nq, nk, h) = (q.len() / W, k.len() / W, W / HEADS);
        let mut out = vec![0f32; q.len()];
        // Each head's keys and values together in memory.
        let split = |x: &[f32]| -> Vec<Vec<f32>> {
            (0..HEADS)
                .map(|a| {
                    x.chunks_exact(W)
                        .flat_map(|r| r[a * h..][..h].iter().copied())
                        .collect()
                })
                .collect()
        };
        let (ks, vs) = (split(k), split(v));
        let part = nq.div_ceil(self.threads);
        let one = |out: &mut [f32], q: &[f32], first: usize| {
            let mut score = vec![0f32; nk];
            for (i, (out, q)) in out.chunks_exact_mut(W).zip(q.chunks_exact(W)).enumerate() {
                let sees = past.map_or(nk, |p| (p + first + i + 1).min(nk));
                for a in 0..HEADS {
                    let q = &q[a * h..][..h];
                    dots(&mut score[..sees], q, &ks[a]);
                    let s = 1.0 / (h as f32).sqrt();
                    for x in score[..sees].iter_mut() {
                        *x *= s;
                    }
                    softmax(&mut score[..sees]);
                    rows(&mut out[a * h..][..h], &score[..sees], &vs[a], sees, h);
                }
            }
        };
        if nq < 8 {
            one(&mut out, q, 0);
        } else {
            std::thread::scope(|s| {
                for (n, (out, q)) in out.chunks_mut(part * W).zip(q.chunks(part * W)).enumerate() {
                    let one = &one;
                    s.spawn(move || one(out, q, n * part));
                }
            });
        }
        out
    }
    fn mlp(&self, x: &mut [f32], b: &str) {
        let mut y = self.linear(
            &self.norm(
                x,
                &b.replace("d.", "d.blocks.")
                    .replace("e.", "e.blocks.")
                    .add_ln("mlp_ln"),
            ),
            &format!("{b}.m1"),
        );
        for v in y.iter_mut() {
            *v = gelu(*v);
        }
        for (x, y) in x.iter_mut().zip(self.linear(&y, &format!("{b}.m2"))) {
            *x += y;
        }
    }
    /// The sound (80 bands by frame) as the keys and values the text is read from.
    fn encode(&self, mel: &[f32]) -> Vec<(Vec<f32>, Vec<f32>)> {
        let conv = |x: &[f32], inp: usize, name: &str, step: usize| -> Vec<f32> {
            let (w, b) = (self.w(&format!("{name}.w")), self.w(&format!("{name}.b")));
            let n = x.len() / inp;
            // As a multiplication: each frame with its two neighbours, against the turned weights.
            let mut turned = vec![0f32; 3 * inp * W];
            for o in 0..W {
                for i in 0..inp {
                    for k in 0..3 {
                        turned[(k * inp + i) * W + o] = w[(o * inp + i) * 3 + k];
                    }
                }
            }
            let m = n.div_ceil(step);
            let mut wide = vec![0f32; m * 3 * inp];
            for f in 0..m {
                for k in 0..3 {
                    let at = (f * step + k) as isize - 1;
                    if at >= 0 && (at as usize) < n {
                        wide[(f * 3 + k) * inp..][..inp]
                            .copy_from_slice(&x[at as usize * inp..][..inp]);
                    }
                }
            }
            let mut y = vec![0f32; m * W];
            let part = m.div_ceil(self.threads);
            std::thread::scope(|s| {
                for (y, x) in y.chunks_mut(part * W).zip(wide.chunks(part * 3 * inp)) {
                    let turned = &turned;
                    s.spawn(move || rows(y, x, turned, 3 * inp, W));
                }
            });
            for y in y.chunks_exact_mut(W) {
                for i in 0..W {
                    y[i] = gelu(y[i] + b[i]);
                }
            }
            y
        };
        let mut x = conv(&conv(mel, 80, "e.conv1", 1), W, "e.conv2", 2);
        for (x, p) in x.iter_mut().zip(self.w("e.positional_embedding")) {
            *x += p;
        }
        for l in 0..LAYERS {
            let b = format!("e.{l}");
            let y = self.norm(&x, &format!("e.blocks.{l}.attn_ln"));
            let a = self.attend(
                &self.linear(&y, &format!("{b}.q")),
                &self.linear(&y, &format!("{b}.k")),
                &self.linear(&y, &format!("{b}.v")),
                None,
            );
            for (x, a) in x.iter_mut().zip(self.linear(&a, &format!("{b}.o"))) {
                *x += a;
            }
            self.mlp(&mut x, &b);
        }
        let x = self.norm(&x, "e.ln_post");
        (0..LAYERS)
            .map(|l| {
                (
                    self.linear(&x, &format!("d.{l}.xk")),
                    self.linear(&x, &format!("d.{l}.xv")),
                )
            })
            .collect()
    }
    fn write(&self, sound: &[(Vec<f32>, Vec<f32>)], most: usize) -> Vec<usize> {
        let mut past: Vec<(Vec<f32>, Vec<f32>)> = vec![Default::default(); LAYERS];
        let (mut out, mut now, mut at) = (Vec::new(), vec![SOT, NO_TIME], 0);
        let (words, places) = (
            self.w("d.token_embedding.weight"),
            self.w("d.positional_embedding"),
        );
        while out.len() < most {
            let mut x: Vec<f32> = now
                .iter()
                .enumerate()
                .flat_map(|(i, &t)| {
                    words[t * W..][..W]
                        .iter()
                        .zip(&places[(at + i) * W..][..W])
                        .map(|(a, b)| a + b)
                })
                .collect();
            for l in 0..LAYERS {
                let b = format!("d.{l}");
                let y = self.norm(&x, &format!("d.blocks.{l}.attn_ln"));
                past[l].0.extend(self.linear(&y, &format!("{b}.k")));
                past[l].1.extend(self.linear(&y, &format!("{b}.v")));
                let a = self.attend(
                    &self.linear(&y, &format!("{b}.q")),
                    &past[l].0,
                    &past[l].1,
                    Some(at),
                );
                for (x, a) in x.iter_mut().zip(self.linear(&a, &format!("{b}.o"))) {
                    *x += a;
                }
                let y = self.norm(&x, &format!("d.blocks.{l}.cross_attn_ln"));
                let a = self.attend(
                    &self.linear(&y, &format!("{b}.xq")),
                    &sound[l].0,
                    &sound[l].1,
                    None,
                );
                for (x, a) in x.iter_mut().zip(self.linear(&a, &format!("{b}.xo"))) {
                    *x += a;
                }
                self.mlp(&mut x, &b);
            }
            at += now.len();
            let x = self.norm(&x[x.len() - W..], "d.ln");
            let mut score = vec![0f32; VOCAB];
            let part = VOCAB.div_ceil(self.threads);
            std::thread::scope(|s| {
                for (y, w) in score.chunks_mut(part).zip(words.chunks(part * W)) {
                    let x = &x;
                    s.spawn(move || dots(y, x, w));
                }
            });
            for s in &mut score[SOT..] {
                *s = f32::MIN;
            }
            if out.is_empty() {
                score[220] = f32::MIN;
                score[EOT] = f32::MIN;
            }
            let best = (0..VOCAB)
                .max_by(|&a, &b| score[a].total_cmp(&score[b]))
                .unwrap();
            if best == EOT {
                break;
            }
            out.push(best);
            now = vec![best];
        }
        out
    }
}
trait AddLn {
    fn add_ln(&self, s: &str) -> String;
}
impl AddLn for String {
    fn add_ln(&self, s: &str) -> String {
        format!("{self}.{s}")
    }
}

fn wav(path: &str) -> Vec<f32> {
    let b = fs::read(path).unwrap();
    let rate = u32::from_le_bytes(b[24..28].try_into().unwrap()) as f32;
    let mut i = 12;
    while &b[i..i + 4] != b"data" {
        i += 8 + u32::from_le_bytes(b[i + 4..i + 8].try_into().unwrap()) as usize;
    }
    let s: Vec<f32> = b[i + 8..]
        .chunks_exact(2)
        .map(|x| i16::from_le_bytes([x[0], x[1]]) as f32 / 32768.0)
        .collect();
    if rate == 16000.0 {
        return s;
    }
    (0..(s.len() as f32 * 16000.0 / rate) as usize)
        .map(|i| {
            let p = i as f32 * rate / 16000.0;
            let j = p as usize;
            let n = *s.get(j + 1).unwrap_or(&s[j]);
            s[j] + (n - s[j]) * (p - j as f32)
        })
        .collect()
}
/// 80 bands for every 10 milliseconds, as Whisper was taught.
fn mel(sound: &[f32], pad: usize) -> Vec<f32> {
    let mut a = vec![0f32; 200];
    a.extend_from_slice(sound);
    a.resize(a.len() + pad + 200, 0.0);
    let n = a.len();
    for i in 0..200 {
        a[i] = a[400 - i];
        a[n - 1 - i] = a[n - 401 + i];
    }
    let hz = |m: f64| {
        if m >= 15.0 {
            1000.0 * ((6.4f64.ln() / 27.0) * (m - 15.0)).exp()
        } else {
            m * 200.0 / 3.0
        }
    };
    let top = 15.0 + (8.0f64).ln() / (6.4f64.ln() / 27.0);
    let edge: Vec<f64> = (0..82).map(|i| hz(top * i as f64 / 81.0)).collect();
    let tau = std::f64::consts::TAU;
    let turn: Vec<(f32, f32)> = (0..400)
        .map(|i| {
            let x = tau * i as f64 / 400.0;
            (x.cos() as f32, x.sin() as f32)
        })
        .collect();
    let bell: Vec<f32> = (0..400)
        .map(|i| (0.5 - 0.5 * (tau * i as f64 / 400.0).cos()) as f32)
        .collect();
    let frames = (sound.len() + pad) / 160;
    let mut out = vec![0f32; frames * 80];
    for (f, out) in out.chunks_exact_mut(80).enumerate() {
        let x: Vec<f32> = a[f * 160..][..400]
            .iter()
            .zip(&bell)
            .map(|(a, b)| a * b)
            .collect();
        let power: Vec<f64> = (0..201)
            .map(|k| {
                let (mut re, mut im, mut at) = (0f32, 0f32, 0);
                for &x in &x {
                    let (c, s) = turn[at];
                    re += x * c;
                    im += x * s;
                    at += k;
                    if at >= 400 {
                        at -= 400;
                    }
                }
                (re * re + im * im) as f64
            })
            .collect();
        for (b, out) in out.iter_mut().enumerate() {
            let (l, c, h) = (edge[b], edge[b + 1], edge[b + 2]);
            let s: f64 = power
                .iter()
                .enumerate()
                .map(|(k, p)| {
                    let hz = k as f64 * 40.0;
                    p * ((hz - l) / (c - l)).min((h - hz) / (h - c)).max(0.0) * 2.0 / (h - l)
                })
                .sum();
            *out = s.max(1e-10).log10() as f32;
        }
    }
    let top = out.iter().cloned().fold(f32::MIN, f32::max) - 8.0;
    for v in out.iter_mut() {
        *v = (v.max(top) + 4.0) / 4.0;
    }
    out
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let threads = std::env::var("THREADS")
        .ok()
        .and_then(|t| t.parse().ok())
        .unwrap_or_else(|| std::thread::available_parallelism().map_or(2, |n| n.get()));
    if args.is_empty() {
        println!("How fast this PC would hear with the small Whisper in Rust. Nothing is recorded, nothing is sent.\n");
        let sound: Vec<f32> = (0..48_000)
            .map(|i| (i as f32 * 0.05).sin() * 0.3 * (i as f32 * 0.0007).sin())
            .collect();
        for threads in [1, threads.div_ceil(2), threads] {
            let m = Model::invented(threads);
            let mut all: Vec<[u128; 3]> = (0..4)
                .map(|_| {
                    let t = Instant::now();
                    let x = mel(&sound, 48_000);
                    let a = t.elapsed().as_millis();
                    let e = m.encode(&x);
                    let b = t.elapsed().as_millis();
                    m.write(&e, 12);
                    [a, b - a, t.elapsed().as_millis() - b]
                })
                .skip(1)
                .collect();
            all.sort_by_key(|x| x.iter().sum::<u128>());
            let [a, b, c] = all[1];
            println!("{threads} thread(s): a sentence of 3 seconds in {} ms   (bands {a}, hearing {b}, writing 12 word parts {c})", a + b + c);
        }
        println!("\nPlease send me these lines. Press Enter to close.");
        let _ = std::io::stdin().read_line(&mut String::new());
        return;
    }
    let t = Instant::now();
    let m = Model::load(&args[0], threads).unwrap();
    println!(
        "model ready in {} ms, {threads} threads",
        t.elapsed().as_millis()
    );
    for f in &args[1..] {
        let s = wav(f);
        let t = Instant::now();
        let pad = std::env::var("PAD")
            .ok()
            .and_then(|p| p.parse::<usize>().ok())
            .unwrap_or(8000);
        let x = mel(&s, pad);
        let t1 = t.elapsed().as_millis();
        let e = m.encode(&x);
        let t2 = t.elapsed().as_millis();
        let ids = m.write(&e, 120);
        let bytes: Vec<u8> = ids.iter().flat_map(|&i| m.tokens[i].clone()).collect();
        println!("{} {:.1} s of sound: bands {t1} ms, hearing {} ms, writing {} ms ({} words parts), all {} ms | {}", f.rsplit(['/', '\\']).next().unwrap(), s.len() as f32 / 16000.0, t2 - t1, t.elapsed().as_millis() - t2, ids.len(), t.elapsed().as_millis(), String::from_utf8_lossy(&bytes));
    }
}
