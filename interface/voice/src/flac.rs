//! Sound made smaller without losing any of it (FLAC, RFC 9639): one channel, 16 bits. Google
//! takes speech in this form, and it is about half as large. Only what speech needs is here.

use crate::whisper::RATE;

/// Samples in a block. The last one of a sound may be shorter.
const BLOCK: usize = 4_096;
/// Nobody speaks longer in one phrase (`JARVIS_STT_PHRASE_TIME_LIMIT` is 20 s). More is left out.
const LONGEST: usize = 60 * RATE;
/// A sample is guessed from so many before it, and only the mistake is written.
const GUESSES: usize = 5;
/// A block is cut in up to 2^5 parts, each with a size of its own for the mistakes.
const PARTS: u32 = 6;
/// The largest size there is a number for.
const MOST: u32 = 14;

#[derive(Default)]
struct Bits {
    bytes: Vec<u8>,
    now: u64,
    have: u32,
}

impl Bits {
    /// The lowest `count` bits of it, at most 32.
    fn put(&mut self, what: u32, count: u32) {
        self.now = (self.now << count) | (u64::from(what) & ((1 << count) - 1));
        self.have += count;
        while self.have >= 8 {
            self.have -= 8;
            self.bytes.push((self.now >> self.have) as u8);
        }
    }

    fn zeros(&mut self, mut count: u32) {
        while count > 0 {
            let some = count.min(32);
            self.put(0, some);
            count -= some;
        }
    }

    fn fill(&mut self) {
        self.zeros((8 - self.have) % 8);
    }
}

fn sum_of(bytes: &[u8], rule: u16, wide: u32) -> u16 {
    let top = 1 << (wide - 1);
    bytes.iter().fold(0, |sum: u16, byte| {
        (0..8).fold(sum ^ (u16::from(*byte) << (wide - 8)), |sum, _| {
            let next = sum << 1;
            if sum & top == 0 { next } else { next ^ rule }
        })
    }) & (u16::MAX >> (16 - wide))
}

/// How the mistakes of one block are written.
struct Way {
    guess: usize,
    parts: u32,
    sizes: Vec<u32>,
    bits: usize,
}

/// Both signs in one row: 0, -1, 1, -2, 2 ...
fn folded(mistake: i32) -> u32 {
    ((mistake << 1) ^ (mistake >> 31)).cast_unsigned()
}

fn best_size(mistakes: &[i32]) -> (u32, usize) {
    let sum: u64 = mistakes.iter().map(|one| u64::from(folded(*one))).sum();
    let count = mistakes.len() as u64;
    let size = (0..MOST).find(|size| count << (size + 1) > sum).unwrap_or(MOST);
    let long: usize = mistakes.iter().map(|one| (folded(*one) >> size) as usize).sum();
    (size, long + mistakes.len() * (size as usize + 1))
}

/// The parts of a block. The first has less, for its first samples are written as they are.
fn cut(mistakes: &[i32], block: usize, parts: u32) -> impl Iterator<Item = &[i32]> {
    let long = block >> parts;
    let first = long - (block - mistakes.len());
    let (first, rest) = mistakes.split_at(first);
    std::iter::once(first).chain(rest.chunks(long))
}

fn best_way(guess: usize, mistakes: &[i32], block: usize) -> Option<Way> {
    let can = (0..PARTS).filter(|parts| block.is_multiple_of(1 << parts) && block >> parts > guess);
    can.map(|parts| {
        let all: Vec<(u32, usize)> = cut(mistakes, block, parts).map(best_size).collect();
        Way {
            guess,
            parts,
            bits: guess * 16 + 6 + all.iter().map(|(_, bits)| bits + 4).sum::<usize>(),
            sizes: all.into_iter().map(|(size, _)| size).collect(),
        }
    })
    .min_by_key(|way| way.bits)
}

fn write_block(out: &mut Bits, number: u32, block: &[i16]) {
    let begun = out.bytes.len();
    // The sign of a block; all blocks are as long as the first, but the last.
    out.put(0xFFF8, 16);
    let is_whole = block.len() == BLOCK;
    out.put(if is_whole { 0b1100 } else { 0b0111 }, 4);
    // 16 kHz, one channel, 16 bits.
    out.put(0b0101, 4);
    out.put(0b0000_1000, 8);
    // Its number is written as a letter is in UTF-8.
    let number = char::from_u32(number).unwrap_or_default();
    for byte in number.encode_utf8(&mut [0; 4]).bytes() {
        out.put(byte.into(), 8);
    }
    if !is_whole {
        out.put(block.len() as u32 - 1, 16);
    }
    out.put(sum_of(&out.bytes[begun..], 0x07, 8).into(), 8);

    // Each guess takes the mistakes of the one before it.
    let mut mistakes: Vec<Vec<i32>> = vec![block.iter().map(|one| i32::from(*one)).collect()];
    for guess in 1..GUESSES.min(block.len()) {
        let before = &mistakes[guess - 1];
        mistakes.push(before.windows(2).map(|two| two[1] - two[0]).collect());
    }
    let ways = mistakes.iter().enumerate();
    let way = ways
        .filter_map(|(guess, mistakes)| best_way(guess, mistakes, block.len()))
        .min_by_key(|way| way.bits);
    match way {
        Some(way) if way.bits < block.len() * 16 => {
            out.put(0b001_000 | way.guess as u32, 7);
            out.put(0, 1);
            for first in &block[..way.guess] {
                out.put(i32::from(*first).cast_unsigned(), 16);
            }
            out.put(0, 2);
            out.put(way.parts, 4);
            for (part, size) in cut(&mistakes[way.guess], block.len(), way.parts).zip(way.sizes) {
                out.put(size, 4);
                for one in part {
                    let one = folded(*one);
                    out.zeros(one >> size);
                    out.put(1, 1);
                    out.put(one, size);
                }
            }
        }
        // Nothing to guess: it is written as it is.
        _ => {
            out.put(0b000_0010, 8);
            for one in block {
                out.put(i32::from(*one).cast_unsigned(), 16);
            }
        }
    }
    out.fill();
    let sum = sum_of(&out.bytes[begun..], 0x8005, 16);
    out.put(sum.into(), 16);
}

/// The whole file, for a sound with [`RATE`].
pub fn flac(sound: &[i16]) -> Vec<u8> {
    let sound = &sound[..sound.len().min(LONGEST)];
    let mut out = Bits::default();
    out.bytes.extend(*b"fLaC");
    // The one block of facts, and it is the last: 34 bytes.
    out.put(0x8000_0022, 32);
    out.put(BLOCK as u32, 16);
    out.put(BLOCK as u32, 16);
    // How large the blocks are is not said.
    out.zeros(48);
    out.put(RATE as u32, 20);
    out.put(0, 3);
    out.put(15, 5);
    out.put(0, 4);
    out.put(sound.len() as u32, 32);
    // Nor is the sum of the whole sound. Each block has its own.
    out.zeros(128);
    for (number, block) in sound.chunks(BLOCK).enumerate() {
        write_block(&mut out, number as u32, block);
    }
    out.bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads it again, by the standard and not by the code above.
    struct Reads<'a>(&'a [u8], usize);

    impl Reads<'_> {
        fn take(&mut self, count: u32) -> u32 {
            (0..count).fold(0, |all, _| {
                let bit = self.0[self.1 / 8] >> (7 - self.1 % 8) & 1;
                self.1 += 1;
                all << 1 | u32::from(bit)
            })
        }

        fn signed(&mut self, count: u32) -> i64 {
            let all = i64::from(self.take(count));
            if all >> (count - 1) == 1 {
                all - (1 << count)
            } else {
                all
            }
        }

        fn block(&mut self, out: &mut Vec<i16>, number: u32) {
            let begun = self.1 / 8;
            assert_eq!(self.take(16), 0xFFF8);
            let long = self.take(4);
            assert_eq!((self.take(4), self.take(8)), (5, 8));
            let first = self.take(8);
            let is = if first < 0x80 {
                first
            } else {
                (first & 0x1F) << 6 | self.take(8) & 0x3F
            };
            assert_eq!(is, number);
            let long = match long {
                12 => 4_096,
                7 => self.take(16) as usize + 1,
                other => panic!("{other}"),
            };
            let sum = sum_of(&self.0[begun..self.1 / 8], 0x07, 8);
            assert_eq!(self.take(8), u32::from(sum));
            let kind = self.take(8) >> 1;
            let mut block: Vec<i64> = vec![];
            if kind == 1 {
                block.extend((0..long).map(|_| self.signed(16)));
            } else {
                let guess = kind as usize - 8;
                block.extend((0..guess).map(|_| self.signed(16)));
                assert_eq!(self.take(2), 0);
                let parts = self.take(4);
                for part in 0..1 << parts {
                    let size = self.take(4);
                    for _ in 0..(long >> parts) - if part == 0 { guess } else { 0 } {
                        let mut high = 0;
                        while self.take(1) == 0 {
                            high += 1;
                        }
                        let one = i64::from(high << size | self.take(size));
                        let mistake = if one % 2 == 0 { one / 2 } else { -(one / 2) - 1 };
                        let back = |by: usize| block[block.len() - by];
                        let guessed = match guess {
                            0 => 0,
                            1 => back(1),
                            2 => 2 * back(1) - back(2),
                            3 => 3 * back(1) - 3 * back(2) + back(3),
                            4 => 4 * back(1) - 6 * back(2) + 4 * back(3) - back(4),
                            other => panic!("{other}"),
                        };
                        block.push(guessed + mistake);
                    }
                }
            }
            self.1 = self.1.next_multiple_of(8);
            let sum = sum_of(&self.0[begun..self.1 / 8], 0x8005, 16);
            assert_eq!(self.take(16), u32::from(sum));
            out.extend(block.into_iter().map(|one| i16::try_from(one).unwrap()));
        }
    }

    fn read(file: &[u8]) -> Vec<i16> {
        assert_eq!(&file[..8], b"fLaC\x80\0\0\x22");
        let mut reads = Reads(file, 8 * 18);
        assert_eq!((reads.take(20), reads.take(3), reads.take(5)), (16_000, 0, 15));
        let long = (reads.take(4) as usize) << 32 | reads.take(32) as usize;
        reads.1 = 42 * 8;
        let mut out = vec![];
        let mut number = 0;
        while reads.1 < file.len() * 8 {
            reads.block(&mut out, number);
            number += 1;
        }
        assert_eq!(out.len(), long);
        out
    }

    fn noise(long: usize, loud: i32) -> Vec<i16> {
        let mut seed = 7_u32;
        let one = |_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (((seed >> 16) as i32 - 32_768) * loud / 32_768) as i16
        };
        (0..long).map(one).collect()
    }

    #[test]
    fn nothing_of_the_sound_is_lost() {
        let wave = |long: usize| -> Vec<i16> { (0..long).map(|i| ((i as f64 / 9.0).sin() * 9_000.0) as i16).collect() };
        let edges: Vec<i16> = (0..9_000)
            .map(|i| if i % 3 == 0 { i16::MIN } else { i16::MAX })
            .collect();
        for sound in [
            vec![],
            vec![-5],
            vec![1, 2, 3, 4, 5],
            vec![0; 5_000],
            vec![i16::MIN; 4_096],
            noise(4_095, 32_768),
            noise(4_097, 300),
            noise(20_000, 3),
            edges,
            wave(16_000),
            // More than 127 blocks: their numbers need two bytes.
            wave(600_000),
        ] {
            assert!(read(&flac(&sound)) == sound, "{} samples", sound.len());
        }
    }

    #[test]
    fn it_is_smaller_and_never_endless() {
        let quiet = noise(16_000, 200);
        assert!(flac(&quiet).len() < quiet.len() * 2 * 6 / 10);
        let loud = noise(16_000, 32_768);
        assert!(flac(&loud).len() < loud.len() * 2 + 200);
        assert_eq!(read(&flac(&vec![1; LONGEST + 5])).len(), LONGEST);
    }
}
