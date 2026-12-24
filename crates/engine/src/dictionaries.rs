//! Dictionaries to download, only when asked, each time (`spell.download`, whose `acceptNetwork` the
//! window sets after saying what it means). With the pictures from the internet ([`crate::remote`]),
//! it is all the engine goes on the network for.
//!
//! Hunspell, the format, is a library and runs no download service. The files come from
//! Titus Wormer's collection, UTF-8 throughout, read from GitHub at a fixed commit so that what
//! is downloaded is what was tried. Each has its own licence, saved beside it.

use std::path::Path;

use spellbook::Dictionary;

use crate::{CmdError, FileAccess, io};

/// The collection, at the commit tried.
const SOURCE: &str =
    "https://raw.githubusercontent.com/wooorm/dictionaries/8cfea406b505e4d7df52d5a19bce525df98c54ab/dictionaries";
/// What the host says of the visitors it logs.
pub const PRIVACY_STATEMENT: &str =
    "https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement";
/// Biggest file taken (the largest dictionaries of the collection are some tens of MB).
#[cfg(not(target_arch = "wasm32"))]
const MAX_BYTES: u64 = 128 * 1024 * 1024;

/// What can be downloaded: the collection's folder, the language's own name.
pub const CATALOG: &[(&str, &str)] = &[
    ("bg", "Български"),
    ("ca", "Català"),
    ("cs", "Čeština"),
    ("cy", "Cymraeg"),
    ("da", "Dansk"),
    ("de", "Deutsch"),
    ("el", "Ελληνικά"),
    ("en", "English (US)"),
    ("en-GB", "English (UK)"),
    ("es", "Español"),
    ("et", "Eesti"),
    ("eu", "Euskara"),
    ("fr", "Français"),
    ("ga", "Gaeilge"),
    ("gl", "Galego"),
    ("hr", "Hrvatski"),
    ("hu", "Magyar"),
    ("hy", "Հայերեն"),
    ("is", "Íslenska"),
    ("it", "Italiano"),
    ("ka", "ქართული"),
    ("ko", "한국어"),
    ("lb", "Lëtzebuergesch"),
    ("lt", "Lietuvių"),
    ("lv", "Latviešu"),
    ("mk", "Македонски"),
    ("nb", "Norsk bokmål"),
    ("nl", "Nederlands"),
    ("nn", "Norsk nynorsk"),
    ("pl", "Polski"),
    ("pt", "Português (Brasil)"),
    ("pt-PT", "Português (Portugal)"),
    ("ro", "Română"),
    ("ru", "Русский"),
    ("sk", "Slovenčina"),
    ("sl", "Slovenščina"),
    ("sr", "Српски"),
    ("sv", "Svenska"),
    ("tr", "Türkçe"),
    ("uk", "Українська"),
    ("vi", "Tiếng Việt"),
];

/// A file of the network, up to [`MAX_BYTES`].
#[cfg(not(target_arch = "wasm32"))]
fn fetch(url: &str) -> Result<String, CmdError> {
    let failed = |e: ureq::Error| CmdError::Failed(format!("couldn't download {url}: {e}"));
    let mut answer = ureq::get(url).call().map_err(failed)?;
    answer.body_mut().with_config().limit(MAX_BYTES).read_to_string().map_err(failed)
}

/// The web has its browser's rules: a page can't read these files.
#[cfg(target_arch = "wasm32")]
fn fetch(_url: &str) -> Result<String, CmdError> {
    Err(CmdError::Failed("dictionaries can't be downloaded on the web".into()))
}

/// Download dictionary `code` into `folder`, as `code.aff`, `code.dic` and `code.license`, once
/// it was read whole and parsed: a broken download leaves nothing behind. It takes a while:
/// a window runs it on another thread.
pub fn download(code: &str, folder: &Path) -> Result<(), CmdError> {
    if !CATALOG.iter().any(|(c, _)| *c == code) {
        return Err(CmdError::Params(format!("no dictionary {code} to download")));
    }
    let file = |name: &str| fetch(&format!("{SOURCE}/{code}/{name}"));
    let (aff, dic, license) = (file("index.aff")?, file("index.dic")?, file("license")?);
    Dictionary::new(&aff, &dic).map_err(|e| CmdError::Failed(format!("{code}: {e}")))?;
    let access = FileAccess::Unrestricted;
    io::write_text(&access, &folder.join(format!("{code}.license")), &license)?;
    io::write_text(&access, &folder.join(format!("{code}.dic")), &dic)?;
    // The `.aff` last: without it, a dictionary half written isn't one.
    io::write_text(&access, &folder.join(format!("{code}.aff")), &aff)?;
    Ok(())
}
