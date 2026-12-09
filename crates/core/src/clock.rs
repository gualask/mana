//! The local time, for the times of events: what the system's time zone
//! says (`clock.c`, as Rust's standard library gives no local time), and
//! how the screens write an event's time; instants written as RFC 3339,
//! as the sources' `date` operation gives them.

use std::time::{SystemTime, UNIX_EPOCH};

unsafe extern "C" {
    fn mana_utc_offset(seconds: i64) -> i64;
}

/// `seconds` since 1970 in local time, as seconds since 1970 of the same
/// wall clock in UTC.
pub fn local(seconds: i64) -> i64 {
    // SAFETY: the function only reads its argument and the time zone.
    seconds + unsafe { mana_utc_offset(seconds) }
}

/// Now, in seconds since 1970.
pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// The instant `at`, in seconds since 1970, in local time: `20:30` on the
/// day of `now`, else with the day, `24/11 20:30`.
pub fn time(at: i64, now: i64) -> String {
    let at = local(at);
    let (day, today) = (at.div_euclid(86_400), local(now).div_euclid(86_400));
    let date = rfc3339(at);
    let time = &date[11..16];
    if day == today { time.to_string() } else { format!("{}/{} {time}", &date[8..10], &date[5..7]) }
}

/// `seconds` since 1970 as RFC 3339 in UTC: `2026-11-23T12:30:00Z`.
pub fn rfc3339(seconds: i64) -> String {
    let (days, time) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z", time / 3600, time / 60 % 60, time % 60)
}

/// The date of `days` since 1970-01-01 in the proleptic Gregorian
/// calendar (Howard Hinnant's algorithm).
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let days = days + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days - era * 146_097;
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    (year_of_era + era * 400 + i64::from(month <= 2), month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_event_today_reads_as_its_time_and_another_day_with_the_day() {
        // 2026-11-24T12:00:00Z.
        let at = 1_795_521_600;
        let offset = local(at) - at;
        let today = time(at, at + 60);
        assert_eq!(today.len(), 5, "{today}");
        assert_eq!(rfc3339(at), "2026-11-24T12:00:00Z");
        assert_eq!(today, rfc3339(at + offset)[11..16]);
        let tomorrow = time(at + 2 * 86_400, at);
        assert!(tomorrow.contains('/') && tomorrow.ends_with(&today), "{tomorrow}");
    }
}
