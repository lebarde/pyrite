//! What a base's expressions compute with ([`pyrite_value`]), and the two values only the system
//! knows: now, and when a file changed.

pub use pyrite_value::*;

use crate::clock;

/// Now on the wall clock.
pub fn now_ms() -> i64 {
    let t = clock::now();
    from_civil(t.year, t.month, t.day, i64::from(t.hour), i64::from(t.minute), i64::from(t.second), 0)
}

/// A file's time (from the system) on the wall clock.
pub fn system_ms(t: std::time::SystemTime) -> i64 {
    unix_ms(t.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0)))
}

/// Seconds since 1970 (universal time) on the wall clock.
pub fn unix_ms(secs: i64) -> i64 {
    let t = clock::local(secs);
    from_civil(t.year, t.month, t.day, i64::from(t.hour), i64::from(t.minute), i64::from(t.second), 0)
}
