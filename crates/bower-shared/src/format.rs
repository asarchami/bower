//! Small text helpers that the row view and the preview providers share.
//!
//! The helpers hold no view state. `bower-ui` and `bower-preview` both read
//! them, so one size or time renders the same in a row and in the panel
//! (R-17, R-35).

use std::time::SystemTime;

/// A byte count with its unit (design section 5).
pub fn size_label(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// A short age, for the row time column (design section 5).
pub fn age_label(now: SystemTime, modified: Option<SystemTime>) -> String {
    let Some(modified) = modified else {
        return String::new();
    };
    let Ok(age) = now.duration_since(modified) else {
        return "now".to_string();
    };
    let seconds = age.as_secs();
    if seconds < 60 {
        format!("{seconds}s")
    } else if seconds < 3_600 {
        format!("{}m", seconds / 60)
    } else if seconds < 86_400 {
        format!("{}h", seconds / 3_600)
    } else {
        format!("{}d", seconds / 86_400)
    }
}

/// A full modification time in UTC, for the preview panel (R-17).
///
/// The form is `YYYY-MM-DD HH:MM`. A missing or pre-epoch time reads
/// `unknown`.
pub fn stamp_label(modified: Option<SystemTime>) -> String {
    let Some(modified) = modified else {
        return "unknown".to_string();
    };
    let Ok(since) = modified.duration_since(SystemTime::UNIX_EPOCH) else {
        return "unknown".to_string();
    };
    let seconds = since.as_secs();
    let days = (seconds / 86_400) as i64;
    let (year, month, day) = civil_from_days(days);
    let hour = (seconds % 86_400) / 3_600;
    let minute = (seconds % 3_600) / 60;
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}")
}

/// The civil date of a day count since 1970-01-01.
///
/// The algorithm follows Howard Hinnant, `civil_from_days`.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_size_carries_its_unit() {
        assert_eq!(size_label(0), "0 B");
        assert_eq!(size_label(512), "512 B");
        assert_eq!(size_label(1536), "1.5 KiB");
        assert_eq!(size_label(2 * 1024 * 1024), "2.0 MiB");
    }

    #[test]
    fn an_age_reads_in_its_largest_unit() {
        let now = SystemTime::now();
        let at = |seconds: u64| Some(now - Duration::from_secs(seconds));
        assert_eq!(age_label(now, at(5)), "5s");
        assert_eq!(age_label(now, at(90)), "1m");
        assert_eq!(age_label(now, at(7_300)), "2h");
        assert_eq!(age_label(now, at(3 * 86_400)), "3d");
        assert_eq!(age_label(now, None), "");
    }

    #[test]
    fn a_stamp_reads_as_a_utc_date() {
        let at = |seconds: u64| Some(SystemTime::UNIX_EPOCH + Duration::from_secs(seconds));
        assert_eq!(stamp_label(at(0)), "1970-01-01 00:00");
        assert_eq!(stamp_label(at(1_000_000_000)), "2001-09-09 01:46");
        // 2024-02-29 12:34:56 UTC, a leap day.
        assert_eq!(stamp_label(at(1_709_210_096)), "2024-02-29 12:34");
        assert_eq!(stamp_label(None), "unknown");
    }
}
