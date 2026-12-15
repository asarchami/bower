//! Time conversion for the helper wire.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bower_shared::{BowerError, Result};

/// The system time from one wire pair of seconds and nanoseconds.
///
/// The pair holds the seconds first and the nanoseconds second. An
/// out-of-range value gives `ErrorKind::Parse`.
pub fn wire_to_time((seconds, nanos): (i64, u32)) -> Result<SystemTime> {
    let base = if seconds >= 0 {
        UNIX_EPOCH.checked_add(Duration::from_secs(seconds as u64))
    } else {
        UNIX_EPOCH.checked_sub(Duration::from_secs(seconds.unsigned_abs()))
    };
    base.and_then(|time| time.checked_add(Duration::from_nanos(u64::from(nanos))))
        .ok_or_else(|| BowerError::parse("the time value is out of range"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use bower_shared::ErrorKind;

    #[test]
    fn a_wire_pair_gives_its_system_time() {
        let after = wire_to_time((5, 7)).expect("the time");
        assert_eq!(
            after,
            UNIX_EPOCH + Duration::from_secs(5) + Duration::from_nanos(7)
        );
        let before = wire_to_time((-2, 500_000_000)).expect("the early time");
        assert_eq!(
            before,
            UNIX_EPOCH - Duration::from_secs(2) + Duration::from_nanos(500_000_000)
        );
    }

    #[test]
    fn an_out_of_range_time_gives_a_parse_error() {
        let error = wire_to_time((i64::MAX, u32::MAX)).expect_err("the range check");
        assert_eq!(error.kind, ErrorKind::Parse);
        assert_eq!(error.message, "the time value is out of range");
    }
}
