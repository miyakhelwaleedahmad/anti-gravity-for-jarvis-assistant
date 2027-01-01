//! The files of the small Whisper as Python's `faster-whisper` keeps them on this PC:
//! the numbers in `model.bin` (CTranslate2's format), the pieces of words in
//! `vocabulary.txt` or `vocabulary.json`.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use jarvis_base::settings::Settings;

/// The name of a part, its shape and its numbers.
pub type Parts = HashMap<String, (Vec<usize>, Vec<f32>)>;

/// The largest Whisper there is has fewer.
const MOST_PARTS: u32 = 4_096;
const MOST_DIMS: u8 = 4;
/// The numbers of the largest part, in bytes. The small Whisper has 80 MB at most.
const MOST_BYTES: usize = 1 << 29;

/// Half a number: 16 bits.
fn half(bits: u16) -> f32 {
    let sign = u32::from(bits >> 15) << 31;
    let (power, rest) = (u32::from(bits >> 10) & 31, u32::from(bits) & 1023);
    match power {
        // So small that it has no leading one: 2^-24 each.
        0 => f32::from_bits(sign | (rest as f32 * (-24.0_f32).exp2()).to_bits()),
        31 => f32::from_bits(sign | 0x7f80_0000 | rest << 13),
        _ => f32::from_bits(sign | (power + 112) << 23 | rest << 13),
    }
}

struct Reader<R>(R);

impl<R: Read> Reader<R> {
    fn bytes<const N: usize>(&mut self) -> Result<[u8; N], String> {
        let mut bytes = [0; N];
        let read = self.0.read_exact(&mut bytes);
        read.map_err(|e| format!("the model is not whole: {e}"))?;
        Ok(bytes)
    }

    fn number(&mut self) -> Result<u32, String> {
        self.bytes().map(u32::from_le_bytes)
    }

    /// A text with its length before it and a zero after it.
    fn text(&mut self) -> Result<String, String> {
        let length = u16::from_le_bytes(self.bytes()?);
        let mut text = vec![0; usize::from(length)];
        let read = self.0.read_exact(&mut text);
        read.map_err(|e| format!("the model is not whole: {e}"))?;
        text.pop();
        String::from_utf8(text).map_err(|_| "a name in the model is no text".into())
    }

    /// By pieces, so a file that lies about its size takes no memory.
    fn numbers(&mut self, bytes: usize, is_half: bool) -> Result<Vec<f32>, String> {
        let (mut all, mut left) = (Vec::new(), bytes);
        let mut piece = vec![0; 1 << 18];
        while left > 0 {
            let now = left.min(piece.len());
            let read = self.0.read_exact(&mut piece[..now]);
            read.map_err(|e| format!("the model is not whole: {e}"))?;
            if is_half {
                all.extend(
                    piece[..now]
                        .chunks_exact(2)
                        .map(|two| half(u16::from_le_bytes([two[0], two[1]]))),
                );
            } else {
                all.extend(
                    piece[..now]
                        .chunks_exact(4)
                        .map(|four| f32::from_le_bytes([four[0], four[1], four[2], four[3]])),
                );
            }
            left -= now;
        }
        Ok(all)
    }
}

/// The parts of a model that are 32 or 16 bits wide. Small settings in it are left out.
///
/// # Errors
/// It is no such file, or it is not whole.
pub fn read_parts(from: impl Read) -> Result<Parts, String> {
    const WIDE: u8 = 0;
    const HALF: u8 = 4;
    let mut from = Reader(from);
    let version = from.number()?;
    if !(4..=6).contains(&version) {
        return Err(format!(
            "this is no file of a model, or a newer one (version {version})"
        ));
    }
    let kind = from.text()?;
    if kind != "WhisperSpec" {
        return Err(format!("this is another model: {kind}"));
    }
    from.number()?;
    let count = from.number()?;
    if count > MOST_PARTS {
        return Err(format!("{count} parts are too many for a model"));
    }
    let mut parts = Parts::new();
    for _ in 0..count {
        let name = from.text()?;
        let [dims] = from.bytes()?;
        if dims > MOST_DIMS {
            return Err(format!("{name} has no usable shape"));
        }
        let shape: Vec<usize> = (0..dims)
            .map(|_| from.number().map(|n| n as usize))
            .collect::<Result<_, _>>()?;
        let [kind] = from.bytes()?;
        let bytes = from.number()? as usize;
        if bytes > MOST_BYTES {
            return Err(format!("{name} is too large"));
        }
        if shape.is_empty() || ![WIDE, HALF].contains(&kind) {
            if !shape.is_empty() && name.ends_with("weight") {
                return Err("the model was made smaller in a way JARVIS cannot read".into());
            }
            let gone = std::io::copy(&mut (&mut from.0).take(bytes as u64), &mut std::io::sink());
            gone.map_err(|e| format!("the model is not whole: {e}"))?;
            continue;
        }
        let each = if kind == HALF { 2 } else { 4 };
        let whole = shape.iter().try_fold(each, |all: usize, one| all.checked_mul(*one));
        if whole != Some(bytes) {
            return Err(format!("{name} does not fit its place"));
        }
        let numbers = from.numbers(bytes, kind == HALF)?;
        parts.insert(name, (shape, numbers));
    }
    Ok(parts)
}

/// The bytes that a piece of a word stands for. They are written with letters that can
/// be seen, as GPT-2 began it: 0x20, the space, is "Ġ".
fn bytes_of(piece: &str) -> Vec<u8> {
    let is_itself = |c: u32| matches!(c, 33..=126 | 161..=172 | 174..=255);
    let hidden: Vec<u8> = (0..=255_u8).filter(|b| !is_itself(u32::from(*b))).collect();
    let byte = |c: char| match u32::from(c) {
        c if is_itself(c) => u8::try_from(c).ok(),
        c => hidden.get((c as usize).checked_sub(256)?).copied(),
    };
    piece.chars().filter_map(byte).collect()
}

/// The pieces of words, each as its bytes, and the places of Whisper's own signs ("<|en|>").
pub struct Words {
    pub pieces: Vec<Vec<u8>>,
    signs: HashMap<String, usize>,
}

impl Words {
    pub fn new(all: &[String]) -> Self {
        let signs = all.iter().enumerate().filter(|(_, piece)| piece.starts_with("<|"));
        Self {
            signs: signs.map(|(at, piece)| (piece.clone(), at)).collect(),
            pieces: all.iter().map(|piece| bytes_of(piece)).collect(),
        }
    }

    pub fn sign(&self, name: &str) -> Option<usize> {
        self.signs.get(name).copied()
    }

    /// A text in pieces that are known, the longest first.
    pub fn pieces_of(&self, text: &[u8]) -> Vec<usize> {
        let (mut all, mut left) = (Vec::new(), text);
        while !left.is_empty() {
            let fits = self.pieces.iter().enumerate();
            let fits = fits.filter(|(_, piece)| !piece.is_empty() && left.starts_with(piece));
            let Some((at, piece)) = fits.max_by_key(|(_, piece)| piece.len()) else {
                left = &left[1..];
                continue;
            };
            all.push(at);
            left = &left[piece.len()..];
        }
        all
    }

    fn read(folder: &Path) -> Result<Self, String> {
        if let Ok(text) = std::fs::read_to_string(folder.join("vocabulary.json")) {
            let all: Vec<String> = serde_json::from_str(&text).map_err(|e| format!("vocabulary.json: {e}"))?;
            return Ok(Self::new(&all));
        }
        let text = std::fs::read_to_string(folder.join("vocabulary.txt"));
        let text = text.map_err(|e| format!("the words of the model: {e}"))?;
        let all: Vec<String> = text.trim_end_matches('\n').split('\n').map(str::to_owned).collect();
        Ok(Self::new(&all))
    }
}

/// Where the model is: the folder of `JARVIS_STT_MODEL_DIR`, or where Python's programs
/// keep it (`huggingface_hub`).
///
/// # Errors
/// It is not on this PC.
pub fn folder(settings: &Settings) -> Result<PathBuf, String> {
    if let Some(own) = settings.text("JARVIS_STT_MODEL_DIR") {
        return Ok(PathBuf::from(own));
    }
    jarvis_base::hub::folder(settings, &[], "models--Systran--faster-whisper-tiny")
}

/// # Errors
/// The model is not there, or it cannot be read.
pub fn read(folder: &Path) -> Result<(Parts, Words), String> {
    let file = folder.join("model.bin");
    let open = std::fs::File::open(&file).map_err(|e| format!("{}: {e}", file.display()))?;
    let parts = read_parts(std::io::BufReader::with_capacity(1 << 20, open))?;
    Ok((parts, Words::read(folder)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_numbers() {
        for (bits, number) in [
            (0x3c00, 1.0),
            (0xc000, -2.0),
            (0x3555, 0.333_251_95),
            (0x7bff, 65_504.0),
            (0x0001, 5.960_464_5e-8),
            (0x8000, -0.0),
            (0x0400, 6.103_515_6e-5),
        ] {
            assert_eq!(half(bits).to_bits(), f32::to_bits(number), "{bits:x}");
        }
        assert!(half(0x7e00).is_nan());
        assert_eq!(half(0xfc00), f32::NEG_INFINITY);
    }

    #[test]
    fn pieces_of_words() {
        assert_eq!(bytes_of("Ġopen"), b" open");
        assert_eq!(bytes_of("Ċ"), b"\n");
        assert_eq!(bytes_of("Ã©"), "é".as_bytes());
        let words = Words::new(&["a".into(), "<|en|>".into()]);
        assert_eq!((words.sign("<|en|>"), words.sign("a")), (Some(1), None));
        let all = ["J", "ar", "Jar", "vis", "v", ","].map(str::to_owned);
        assert_eq!(Words::new(&all).pieces_of(b"Jarvis?, v"), [2, 3, 5, 4]);
    }

    /// A small file of this kind.
    fn file(kind: &str, parts: &[(&str, &[u32], u8, &[u8])]) -> Vec<u8> {
        let text = |text: &str| {
            [
                &u16::try_from(text.len() + 1).unwrap().to_le_bytes()[..],
                text.as_bytes(),
                &[0],
            ]
            .concat()
        };
        let mut all = [&6_u32.to_le_bytes()[..], &text(kind), &3_u32.to_le_bytes()].concat();
        all.extend(u32::try_from(parts.len()).unwrap().to_le_bytes());
        for (name, shape, kind, bytes) in parts {
            all.extend(text(name));
            all.push(u8::try_from(shape.len()).unwrap());
            shape.iter().for_each(|one| all.extend(one.to_le_bytes()));
            all.push(*kind);
            all.extend(u32::try_from(bytes.len()).unwrap().to_le_bytes());
            all.extend(*bytes);
        }
        all
    }

    #[test]
    fn a_file_is_read_and_a_broken_one_is_told() {
        let whole = file(
            "WhisperSpec",
            &[
                ("decoder/num_heads", &[], 2, &[6, 0]),
                ("a/weight", &[1, 2], 4, &[0, 0x3c, 0, 0xc0]),
                ("a/bias", &[1], 0, &1.5_f32.to_le_bytes()),
            ],
        );
        let parts = read_parts(&whole[..]).unwrap();
        assert_eq!(parts.len(), 2);
        assert_eq!(parts["a/weight"], (vec![1, 2], vec![1.0, -2.0]));
        assert_eq!(parts["a/bias"].1, [1.5]);
        for length in 0..whole.len() {
            assert!(read_parts(&whole[..length]).is_err(), "{length}");
        }
        for (wrong, why) in [
            (file("GPT2Spec", &[]), "another model"),
            (file("WhisperSpec", &[("a", &[3], 0, &[0; 8])]), "does not fit"),
            (file("WhisperSpec", &[("a/weight", &[8], 1, &[0; 8])]), "made smaller"),
            (vec![9, 0, 0, 0], "no file of a model"),
        ] {
            let told = read_parts(&wrong[..]).unwrap_err();
            assert!(told.contains(why), "{told}");
        }
    }
}
