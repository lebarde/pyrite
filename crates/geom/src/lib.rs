//! L0: units and measurements, and work shared out between the cores ([`parallel`]), crowds
//! of dots ([`quadtree`]). No workspace dependency.
//!
//! Every number that reaches the model from outside (a file, a command parameter, a control
//! request) goes through these helpers: parsed with an error, never assumed finite, clamped to a
//! sane range.

pub mod parallel;
pub mod quadtree;

/// Points per inch (the internal unit is the typographic point).
pub const PT_PER_INCH: f64 = 72.0;
/// The largest length the model accepts, in points (about 350 m): beyond is hostile input.
pub const MAX_LENGTH_PT: f64 = 1_000_000.0;

#[derive(Debug, thiserror::Error, Clone, PartialEq)]
/// A measurement that can't be used.
pub enum GeomError {
    #[error("not a measurement: `{0}` (examples: 12pt, 1in, 2.5cm, 10mm)")]
    /// The text isn't a number with a known unit.
    Parse(String),
    #[error("measurement out of range: {0} pt (allowed: 0 to {MAX_LENGTH_PT} pt)")]
    /// The length, in points, is negative or above [`MAX_LENGTH_PT`].
    Range(f64),
}

/// Parse `12pt`, `1in`, `2.5cm`, `10mm` or a bare number (points) into points.
pub fn parse_length(s: &str) -> Result<f64, GeomError> {
    let t = s.trim();
    let (num, factor) = if let Some(n) = t.strip_suffix("pt") {
        (n, 1.0)
    } else if let Some(n) = t.strip_suffix("in") {
        (n, PT_PER_INCH)
    } else if let Some(n) = t.strip_suffix("cm") {
        (n, PT_PER_INCH / 2.54)
    } else if let Some(n) = t.strip_suffix("mm") {
        (n, PT_PER_INCH / 25.4)
    } else {
        (t, 1.0)
    };
    let v: f64 = num.trim().parse().map_err(|_| GeomError::Parse(s.chars().take(40).collect()))?;
    let pt = v * factor;
    if !pt.is_finite() || !(0.0..=MAX_LENGTH_PT).contains(&pt) {
        return Err(GeomError::Range(pt));
    }
    Ok(pt)
}

/// `v` if it is finite, clamped to `min..=max`; `default` otherwise (NaN, ±inf).
pub fn clamp_finite(v: f64, min: f64, max: f64, default: f64) -> f64 {
    if v.is_finite() { v.clamp(min, max) } else { default }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn parses_units() {
        assert_eq!(parse_length("72"), Ok(72.0));
        assert_eq!(parse_length("1in"), Ok(72.0));
        assert!((parse_length("2.54cm").unwrap() - 72.0).abs() < 1e-9);
        assert!(parse_length("-1pt").is_err());
        assert!(parse_length("1e308in").is_err());
        assert!(parse_length("NaN").is_err());
        assert!(parse_length("douze").is_err());
    }

    #[test]
    fn clamps_non_finite_to_default() {
        assert_eq!(clamp_finite(f64::NAN, 0.0, 10.0, 5.0), 5.0);
        assert_eq!(clamp_finite(1e300, 0.0, 10.0, 5.0), 10.0);
    }

    proptest! {
        #[test]
        fn parse_never_panics(s in "\\PC{0,40}") {
            let _ = parse_length(&s);
        }
    }
}
