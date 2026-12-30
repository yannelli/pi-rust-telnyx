//! ISO 8601 timestamps as Telnyx and the state file use them, and clocks for people.

use chrono::{DateTime, Datelike, Days, Local, SecondsFormat, TimeDelta, Utc};

pub fn iso_now() -> String {
    iso(Utc::now())
}

/// `minutes` before `at`, or before now when `at` is not a timestamp.
pub fn iso_minutes_ago(at: &str, minutes: i64) -> String {
    let at = DateTime::parse_from_rfc3339(at).map_or_else(|_| Utc::now(), |at| at.to_utc());
    iso(at - TimeDelta::minutes(minutes))
}

fn iso(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// `today 14:02`, `yesterday 09:10`, or `Dec 26 14:02`, in local time.
pub fn when(iso: &str) -> String {
    match DateTime::parse_from_rfc3339(iso) {
        Ok(at) => relative_day(at.with_timezone(&Local), Local::now()),
        Err(_) => String::new(),
    }
}

fn relative_day(at: DateTime<Local>, now: DateTime<Local>) -> String {
    let time = at.format("%H:%M");
    let (day, today) = (at.date_naive(), now.date_naive());
    if day == today {
        format!("today {time}")
    } else if Some(day) == today.checked_sub_days(Days::new(1)) {
        format!("yesterday {time}")
    } else {
        format!("{} {} {time}", at.format("%b"), at.day())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn names_recent_days() {
        let now = Local.with_ymd_and_hms(2026, 12, 27, 10, 0, 0).unwrap();
        let on = |day, hour| Local.with_ymd_and_hms(2026, 12, day, hour, 2, 0).unwrap();
        assert_eq!(relative_day(on(27, 9), now), "today 09:02");
        assert_eq!(relative_day(on(26, 14), now), "yesterday 14:02");
        assert_eq!(relative_day(on(5, 14), now), "Dec 5 14:02");
    }

    #[test]
    fn subtracts_minutes_and_keeps_milliseconds() {
        assert_eq!(
            iso_minutes_ago("2026-12-27T10:00:00.250Z", 1),
            "2026-12-27T09:59:00.250Z"
        );
    }
}
