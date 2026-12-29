//! A moment in words for settings and cards (CP8.9, finding 27): "just now", "5 minutes ago",
//! "2 hours ago" today, "yesterday 14:05", then the date. The exact time (`2026-11-20 09:30`) is
//! for a tooltip. The clock is the machine's local time; the functions take the offset so tests
//! do not depend on the time zone of the machine they run on.

use chrono::{DateTime, Datelike, FixedOffset, Local, TimeZone as _, Utc};

/// The local offset at `then_ms` (milliseconds since the epoch).
pub fn local_offset(then_ms: i64) -> FixedOffset {
    Local
        .timestamp_millis_opt(then_ms)
        .single()
        .map(|t| *t.offset())
        .unwrap_or_else(|| FixedOffset::east_opt(0).expect("UTC"))
}

fn at(ms: i64, offset: FixedOffset) -> Option<DateTime<FixedOffset>> {
    Utc.timestamp_millis_opt(ms).single().map(|t| t.with_timezone(&offset))
}

const MONTHS: [&str; 12] =
    ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

fn plural(n: i64, unit: &str) -> String {
    format!("{} ago", athena_core::words::plural(n, unit, &format!("{unit}s")))
}

/// `then_ms` as seen at `now_ms`, in the time zone `offset`.
pub fn ago(now_ms: i64, then_ms: i64, offset: FixedOffset) -> String {
    ago_in(now_ms, then_ms, offset, offset)
}

/// [`ago`] with each moment in its own offset (a summer time change between them; CP8.9 review).
fn ago_in(now_ms: i64, then_ms: i64, now_offset: FixedOffset, then_offset: FixedOffset) -> String {
    let (Some(now), Some(then)) = (at(now_ms, now_offset), at(then_ms, then_offset)) else {
        return String::new();
    };
    let secs = (now_ms - then_ms) / 1000;
    if secs < -60 {
        // Well ahead of our clock (another machine's, a wrong one): the date, never "just now".
        let month = MONTHS[then.month0() as usize];
        return format!("{month} {}, {} {}", then.day(), then.year(), then.format("%H:%M"));
    }
    if secs < 60 {
        // A clock slightly ahead of ours reads as just now too.
        return "just now".into();
    }
    let days = now.date_naive().signed_duration_since(then.date_naive()).num_days();
    if days == 0 {
        let minutes = secs / 60;
        return if minutes < 60 { plural(minutes, "minute") } else { plural(minutes / 60, "hour") };
    }
    let clock = then.format("%H:%M");
    if days == 1 {
        return format!("yesterday {clock}");
    }
    let month = MONTHS[then.month0() as usize];
    if then.year() == now.year() {
        format!("{month} {}, {clock}", then.day())
    } else {
        format!("{month} {}, {}", then.day(), then.year())
    }
}

/// The exact time, `2026-11-20 09:30:15`, in the time zone `offset`.
pub fn exact(then_ms: i64, offset: FixedOffset) -> String {
    at(then_ms, offset).map(|t| t.format("%Y-%m-%d %H:%M:%S").to_string()).unwrap_or_default()
}

/// [`ago`] in the machine's time zone.
pub fn ago_local(now_ms: i64, then_ms: i64) -> String {
    ago_in(now_ms, then_ms, local_offset(now_ms), local_offset(then_ms))
}

/// [`exact`] in the machine's time zone.
pub fn exact_local(then_ms: i64) -> String {
    exact(then_ms, local_offset(then_ms))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utc(s: &str) -> i64 {
        DateTime::parse_from_rfc3339(s).unwrap().timestamp_millis()
    }

    #[test]
    fn it_reads_in_words() {
        let z = FixedOffset::east_opt(0).unwrap();
        let now = utc("2026-12-09T15:00:00Z");
        let words = |then: &str| ago(now, utc(then), z);
        assert_eq!(words("2026-12-09T14:59:30Z"), "just now");
        assert_eq!(words("2026-12-09T14:59:00Z"), "1 minute ago");
        assert_eq!(words("2026-12-09T14:15:00Z"), "45 minutes ago");
        assert_eq!(words("2026-12-09T13:00:00Z"), "2 hours ago");
        assert_eq!(words("2026-12-09T00:10:00Z"), "14 hours ago");
        assert_eq!(words("2026-12-08T14:05:00Z"), "yesterday 14:05");
        // Under 24 hours but on the other side of midnight: yesterday.
        assert_eq!(words("2026-12-08T23:30:00Z"), "yesterday 23:30");
        assert_eq!(words("2026-12-07T09:30:00Z"), "Dec 7, 09:30");
        assert_eq!(words("2025-11-20T09:30:00Z"), "Nov 20, 2025");
        assert_eq!(exact(utc("2026-11-20T09:30:15Z"), z), "2026-11-20 09:30:15");
    }

    #[test]
    fn it_follows_the_time_zone_for_what_is_today() {
        // 23:30 UTC is 01:30 the next day in UTC+2: the same local day as a "now" of 08:00 UTC.
        let plus2 = FixedOffset::east_opt(2 * 3600).unwrap();
        let now = utc("2026-12-09T08:00:00Z");
        assert_eq!(ago(now, utc("2026-12-08T23:30:00Z"), plus2), "8 hours ago");
        assert_eq!(ago(now, utc("2026-12-08T23:30:00Z"), FixedOffset::east_opt(0).unwrap()), "yesterday 23:30");
    }

    #[test]
    fn a_time_in_the_future_reads_as_just_now() {
        let z = FixedOffset::east_opt(0).unwrap();
        let now = utc("2026-12-09T15:00:00Z");
        assert_eq!(ago(now, utc("2026-12-09T15:00:05Z"), z), "just now");
        // Far ahead: the date, not "just now".
        assert_eq!(ago(now, utc("2026-12-10T09:30:00Z"), z), "Dec 10, 2026 09:30");
    }

    #[test]
    fn each_moment_reads_in_its_own_offset() {
        // A summer time change between the run and now: the run's day is its own local day.
        let (winter, summer) = (FixedOffset::east_opt(3600).unwrap(), FixedOffset::east_opt(7200).unwrap());
        let now = utc("2026-03-30T08:00:00Z"); // 10:00 local (summer)
        // 22:30 UTC on the 29th is 23:30 local in winter time: yesterday, at 23:30.
        assert_eq!(ago_in(now, utc("2026-03-29T22:30:00Z"), summer, winter), "yesterday 23:30");
    }
}
