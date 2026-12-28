//! Points in time as the files of JARVIS hold them: milliseconds since 1970,
//! and `2026-12-28T10:00:00.000Z`.

use jiff::Timestamp;
use jiff::tz::TimeZone;

pub fn now_ms() -> u64 {
    u64::try_from(Timestamp::now().as_millisecond()).unwrap_or(0)
}

fn at(ms: u64) -> Timestamp {
    i64::try_from(ms)
        .ok()
        .and_then(|ms| Timestamp::from_millisecond(ms).ok())
        .unwrap_or(Timestamp::MAX)
}

/// `new Date(ms).toISOString()`
pub fn iso(ms: u64) -> String {
    at(ms).strftime("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
}

/// The time on the owner's clock, `17:05:09`.
pub fn clock(ms: u64) -> String {
    at(ms)
        .to_zoned_datetime(TimeZone::system())
        .strftime("%H:%M:%S")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_is_written_as_javascript_writes_it() {
        assert_eq!(iso(1_798_000_000_000), "2026-12-23T04:26:40.000Z");
        assert_eq!(iso(1_798_000_000_007), "2026-12-23T04:26:40.007Z");
        assert_eq!(clock(1_798_000_000_000).len(), 8);
    }
}
