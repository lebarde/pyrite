//! Dates and times for templates and daily notes: the local wall clock, and Moment-style
//! formats (`YYYY-MM-DD`, `dddd D MMMM`, `HH:mm`), the syntax Obsidian's users write.

pub use pyrite_value::date::{DateTime, civil_from_days, days_from_civil, format, parse_day};

/// The time now. On the web `std`'s clock panics: the browser's gives it.
pub fn system_now() -> std::time::SystemTime {
    #[cfg(target_arch = "wasm32")]
    return std::time::UNIX_EPOCH + std::time::Duration::from_secs_f64((js_sys::Date::now() / 1000.0).max(0.0));
    #[cfg(not(target_arch = "wasm32"))]
    std::time::SystemTime::now()
}

/// Seconds since 1970 (universal time).
pub fn seconds() -> u64 {
    system_now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Now, on the local wall clock (UTC where the zone is unknown, as on the web).
pub fn now() -> DateTime {
    let secs = i64::try_from(seconds()).unwrap_or(0);
    DateTime::from_unix(secs.saturating_add(local_offset()))
}

/// A Unix time (seconds) on the local wall clock.
pub fn local(secs: i64) -> DateTime {
    DateTime::from_unix(secs.saturating_add(local_offset()))
}

#[cfg(not(target_arch = "wasm32"))]
fn local_offset() -> i64 {
    use chrono::Offset;
    i64::from(chrono::Local::now().offset().fix().local_minus_utc())
}

#[cfg(target_arch = "wasm32")]
fn local_offset() -> i64 {
    0
}
