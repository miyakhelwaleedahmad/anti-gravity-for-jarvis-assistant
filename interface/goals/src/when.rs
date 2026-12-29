//! When a goal runs (`core/goalSchedule.ts`).

use jarvis_base::found;
use jarvis_core::words::delegation;
use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};

use crate::iso;

pub const DAY: i64 = 86_400_000;
const LEAST: i64 = 60_000;
const NAMES: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase", rename_all_fields = "camelCase")]
pub enum Schedule {
    Once {
        at: i64,
    },
    Interval {
        every_ms: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        start_at: Option<i64>,
    },
    Daily {
        /// "09:00"
        time: String,
        /// This PC's when there is none.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        timezone: Option<String>,
        /// 0 is Sunday.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        weekdays: Option<Vec<u8>>,
    },
}

impl From<delegation::Schedule> for Schedule {
    fn from(said: delegation::Schedule) -> Self {
        match said {
            delegation::Schedule::Once { at } => Self::Once { at },
            delegation::Schedule::Interval { every_ms } => Self::Interval {
                every_ms: i64::try_from(every_ms).unwrap_or(i64::MAX),
                start_at: None,
            },
            delegation::Schedule::Daily {
                time,
                timezone,
                weekdays,
            } => Self::Daily {
                time,
                timezone: Some(timezone),
                weekdays,
            },
        }
    }
}

/// The owner's own zone, "Asia/Karachi".
pub fn zone_here() -> String {
    TimeZone::system().iana_name().unwrap_or("UTC").to_owned()
}

fn zone(name: Option<&str>) -> Option<TimeZone> {
    match name.filter(|name| !name.is_empty()) {
        Some(name) => TimeZone::get(name).ok(),
        None => Some(TimeZone::system()),
    }
}

fn hour_and_minute(time: &str) -> Option<(i8, i8)> {
    let hit = found!(r"^(\d{1,2}):(\d{2})$", time.trim())?;
    let (hour, minute) = (hit.text(1).parse().ok()?, hit.text(2).parse().ok()?);
    (hour <= 23 && minute <= 59).then_some((hour, minute))
}

/// The moment a clock in `zone` shows this time. When the clocks jump over it,
/// it is the same moment after the jump.
pub fn moment(day: Date, hour: i8, minute: i8, zone: &TimeZone) -> Option<i64> {
    let written = day.at(hour, minute, 0, 0).to_zoned_datetime(TimeZone::UTC).ok()?;
    let written = written.timestamp().as_millisecond();
    let shift = |at: i64| {
        let at = Timestamp::from_millisecond(at).unwrap_or(Timestamp::UNIX_EPOCH);
        i64::from(zone.to_offset(at).seconds()) * 1_000
    };
    let first = written - shift(written);
    let second = written - shift(first);
    let shows = |at: i64| at + shift(at) == written;
    Some(if shows(second) {
        second
    } else if shows(first) {
        first
    } else {
        first.max(second)
    })
}

impl Schedule {
    /// Why it cannot be kept.
    pub fn problem(&self) -> Option<String> {
        match self {
            Self::Once { .. } => None,
            Self::Interval { every_ms, .. } => {
                (*every_ms < LEAST).then(|| "an interval must be at least one minute".into())
            }
            Self::Daily {
                time,
                timezone,
                weekdays,
            } => {
                if hour_and_minute(time).is_none() {
                    return Some(format!("\"{time}\" is not a time of day (HH:MM)"));
                }
                if zone(timezone.as_deref()).is_none() {
                    return Some(format!(
                        "\"{}\" is not a time zone",
                        timezone.as_deref().unwrap_or_default()
                    ));
                }
                let is_wrong = |days: &Vec<u8>| days.is_empty() || days.iter().any(|day| *day > 6);
                let wrong = weekdays.as_ref().is_some_and(is_wrong);
                wrong.then(|| "weekdays are numbers 0 (Sunday) to 6 (Saturday)".into())
            }
        }
    }

    /// The first time after `after`. `anchor`: when an interval begins to count.
    pub fn next(&self, after: i64, anchor: i64) -> Option<i64> {
        match self {
            Self::Once { at } => (*at > after).then_some(*at),
            Self::Interval { every_ms, start_at } => {
                let start = start_at.unwrap_or(anchor);
                if after < start {
                    return Some(start);
                }
                let every = (*every_ms).max(1);
                Some(start.saturating_add(((after - start) / every + 1).saturating_mul(every)))
            }
            Self::Daily {
                time,
                timezone,
                weekdays,
            } => {
                let (hour, minute) = hour_and_minute(time)?;
                let zone = zone(timezone.as_deref())?;
                let now = Timestamp::from_millisecond(after).ok()?;
                let mut day = zone.to_datetime(now).date();
                for _ in 0..=8 {
                    let which = day.weekday().to_sunday_zero_offset().unsigned_abs();
                    if weekdays.as_ref().is_none_or(|days| days.contains(&which))
                        && let Some(at) = moment(day, hour, minute, &zone).filter(|at| *at > after)
                    {
                        return Some(at);
                    }
                    day = day.tomorrow().ok()?;
                }
                None
            }
        }
    }

    /// All the times after `from`, up to `to`.
    pub fn between(&self, from: i64, to: i64, anchor: i64, most: usize) -> Vec<i64> {
        let mut times = Vec::new();
        let mut at = from;
        while times.len() < most
            && let Some(next) = self.next(at, anchor).filter(|next| *next <= to)
        {
            times.push(next);
            at = next;
        }
        times
    }

    /// From one time to the next, at least.
    pub fn period(&self) -> i64 {
        match self {
            Self::Interval { every_ms, .. } => *every_ms,
            _ => DAY,
        }
    }

    pub fn told(&self) -> String {
        match self {
            Self::Once { at } => format!("once at {}", iso(*at)),
            Self::Interval { every_ms, .. } => {
                let minutes = every_ms.saturating_add(30_000) / 60_000;
                match minutes {
                    _ if minutes % 1_440 == 0 => format!("every {} day(s)", minutes / 1_440),
                    _ if minutes % 60 == 0 => format!("every {} hour(s)", minutes / 60),
                    _ => format!("every {minutes} minute(s)"),
                }
            }
            Self::Daily {
                time,
                timezone,
                weekdays,
            } => {
                let days = weekdays.as_ref().map_or(" every day".to_owned(), |days| {
                    let names = days.iter().filter_map(|day| NAMES.get(usize::from(*day)).copied());
                    format!(" on {}", names.collect::<Vec<_>>().join(", "))
                });
                let zone = timezone
                    .clone()
                    .filter(|zone| !zone.is_empty())
                    .unwrap_or_else(zone_here);
                format!("at {time}{days} ({zone})")
            }
        }
    }
}
