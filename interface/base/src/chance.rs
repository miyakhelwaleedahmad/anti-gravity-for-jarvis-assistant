//! Numbers nobody can guess, for codes and names of requests.

use std::hash::{BuildHasher, RandomState};
use std::sync::atomic::{AtomicU64, Ordering};

/// 64 bits from the system's own source of chance: each `RandomState` holds a
/// secret key that the standard library asks the system for, and what comes out
/// (SipHash of a count) tells nothing about the key or the next number.
pub fn bits() -> u64 {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    RandomState::new().hash_one(COUNT.fetch_add(1, Ordering::Relaxed))
}

/// `length` letters of `alphabet`, which must have 2, 4, 8, … 256 of them:
/// only then is every letter equally likely.
pub fn letters(alphabet: &[u8], length: usize) -> String {
    debug_assert!(alphabet.len().is_power_of_two() && alphabet.len() <= 256);
    (0..length)
        .map(|_| char::from(alphabet[(bits() >> 40) as usize & (alphabet.len() - 1)]))
        .collect()
}

/// A number in the digits 0-9 and a-z, as `toString(36)` writes it.
pub fn in_36(mut number: u64) -> String {
    let mut digits = Vec::new();
    loop {
        digits.push(b"0123456789abcdefghijklmnopqrstuvwxyz"[(number % 36) as usize]);
        number /= 36;
        if number == 0 {
            break;
        }
    }
    digits.iter().rev().map(|d| char::from(*d)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn nothing_comes_twice_and_every_letter_comes() {
        let seen: HashSet<u64> = (0..10_000).map(|_| bits()).collect();
        assert_eq!(seen.len(), 10_000);
        let text = letters(b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789", 4_000);
        assert_eq!(text.chars().collect::<HashSet<_>>().len(), 32);
        // Each about 125 times.
        assert!(text.matches('A').count() > 60 && text.matches('A').count() < 220);
    }

    #[test]
    fn as_javascript_writes_it() {
        assert_eq!(
            (in_36(0), in_36(35), in_36(1_798_000_000_000)),
            ("0".into(), "z".into(), "mxzmrz0g".into())
        );
    }
}
