//! Names made while Pyrite runs: the ids and labels of the commands a module or an extension adds.
//!
//! The registry's texts are `&'static str`: a command's id is copied from hand to hand all over
//! the window (a click, a menu, a palette's row), and nearly all of them are written in the code.
//! A name that comes later is kept here once and for good, so it is the same kind of text. What is
//! kept is never given back; that is what lets it be copied. So there is a limit
//! (`MAX_BYTES`), and the same name asked for twice costs nothing: an extension turned on and
//! off all day long keeps what it kept the first time.

use std::collections::HashSet;
use std::sync::{LazyLock, Mutex, PoisonError};

/// Most bytes of names kept: thousands of extensions' worth, or a hostile one's until it is
/// refused.
const MAX_BYTES: usize = 4 * 1024 * 1024;

#[derive(Default)]
struct Kept {
    names: HashSet<&'static str>,
    bytes: usize,
}

static KEPT: LazyLock<Mutex<Kept>> = LazyLock::new(Mutex::default);

/// `name`, kept for as long as Pyrite runs. `None`: too many were.
pub fn keep(name: &str) -> Option<&'static str> {
    let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(known) = kept.names.get(name) {
        return Some(known);
    }
    let bytes = kept.bytes.checked_add(name.len()).filter(|b| *b <= MAX_BYTES)?;
    let name: &'static str = Box::leak(name.into());
    kept.bytes = bytes;
    kept.names.insert(name);
    Some(name)
}

/// A name kept, for a value that is copied and saved: a panel's view, by its command's id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize)]
pub struct Name(pub &'static str);

impl<'de> serde::Deserialize<'de> for Name {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let name = <std::borrow::Cow<'de, str>>::deserialize(from)?;
        // A name from a file: short, or it is none.
        let name = Some(name).filter(|n| n.len() <= 256).and_then(|n| keep(&n));
        name.map(Name).ok_or_else(|| serde::de::Error::custom("not a name"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_kept_once_and_too_many_are_refused() {
        let a = keep("ext.names.one").unwrap();
        assert!(std::ptr::eq(a, keep("ext.names.one").unwrap()));
        assert_eq!(keep(&"x".repeat(MAX_BYTES + 1)), None);
        assert_eq!(keep("ext.names.two"), Some("ext.names.two"), "a refusal costs the others nothing");
    }
}
