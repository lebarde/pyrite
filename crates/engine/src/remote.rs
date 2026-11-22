//! Pictures from the internet (`![](https://…)`, `embed.externalImage`): loading one tells its
//! server the reader's address and when the note is read, so they load only with consent, as
//! mail programs do (the owner's decision of 2026-11-22). The vault's setting
//! ([`RemotePictures`]): ask (a banner at the top of the note offers to show them, for this
//! note while the window is open, or always for the vault), always, or never. A picture is
//! fetched over `http` or `https` only, with a short timeout, a size limit and no cookies, and
//! kept in the user's cache folder so it isn't fetched again.

use std::path::{Path, PathBuf};

use pyrite_model::{Block, BlockKind, Document};

use crate::{FileAccess, Session, io};

crate::choice! {
    /// Whether pictures from the internet load (Settings › Files and links).
    pub enum RemotePictures default Ask {
        /// a banner at the top of the note asks first
        Ask = "ask",
        /// they load
        Always = "always",
        /// they never load; their address shows in their place
        Never = "never",
    }
}

/// The largest picture fetched, in bytes.
pub const MAX_BYTES: u64 = 20 * 1024 * 1024;
/// How long a fetch may take, in seconds.
pub const TIMEOUT_SECS: u64 = 20;
/// Most redirections followed.
#[cfg(not(target_arch = "wasm32"))]
const MAX_REDIRECTS: u32 = 5;
/// The cache folder's name, in the user's cache folder.
pub const CACHE: &str = "remote-pictures";
/// Most remote pictures counted in a note (the banner's number).
pub const MAX_COUNTED: usize = 999;

/// Whether an embed's target is a picture from the internet.
pub fn is_remote(target: &str) -> bool {
    let t = target.trim_start();
    let lower = |n: usize| t.get(..n).map(str::to_ascii_lowercase);
    lower(7).as_deref() == Some("http://") || lower(8).as_deref() == Some("https://")
}

/// The address of a remote embed, without the size after `|` (`![x|300](https://…)` keeps its
/// size in the alt text; `![[https://…|300]]` after the address).
pub fn address(target: &str) -> &str {
    target.split('|').next().unwrap_or(target).trim()
}

/// How many pictures from the internet a line embeds (none in a code block).
pub fn count_in_line(b: &Block) -> usize {
    if b.kind == BlockKind::CodeBlock || !b.text.contains("http") {
        return 0;
    }
    let found = crate::render::inline::parse(&b.text, b.content_start()..b.text.len());
    found.links.iter().filter(|l| l.kind == crate::render::inline::Kind::Embed && is_remote(&l.target)).count()
}

/// How many pictures from the internet the note embeds (at most [`MAX_COUNTED`]).
pub fn count(doc: &Document) -> usize {
    doc.blocks.iter().map(|b| count_in_line(b)).sum::<usize>().min(MAX_COUNTED)
}

impl Session {
    /// Whether the pictures from the internet of the note at `note` may load.
    pub fn remote_allowed(&self, note: Option<&Path>) -> bool {
        match self.options.remote_pictures {
            RemotePictures::Always => true,
            RemotePictures::Never => false,
            RemotePictures::Ask => note.is_some_and(|n| self.remote_shown.contains(n)),
        }
    }

    /// Whether the active note's pictures from the internet may load.
    pub fn remote_allowed_here(&self) -> bool {
        self.remote_allowed(self.tab.path.as_deref())
    }
}

/// The file a fetched address is kept in, in the cache folder `cache`.
fn cached_file(cache: &Path, url: &str) -> PathBuf {
    // FNV-1a: the same name from one version of Pyrite to the next (std's hasher may change).
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in url.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    cache.join(format!("{h:016x}"))
}

/// A picture from the internet: from the cache folder `cache`, else fetched (then kept there).
/// Slow: a window runs it on another thread.
pub fn fetch(url: &str, cache: Option<&Path>) -> Result<Vec<u8>, String> {
    let url = address(url);
    if !is_remote(url) {
        return Err(format!("{url} isn't an http or https address"));
    }
    let file = cache.map(|c| cached_file(c, url));
    if let Some(f) = &file
        && let Ok(bytes) = io::read_bytes(&FileAccess::Unrestricted, f, MAX_BYTES as usize)
    {
        return Ok(bytes);
    }
    let bytes = download(url)?;
    if let Some(f) = &file {
        // A cache that can't be written only means fetching again next time.
        let _ = f.parent().map(std::fs::create_dir_all);
        let _ = io::write_bytes(&FileAccess::Unrestricted, f, &bytes);
    }
    Ok(bytes)
}

#[cfg(not(target_arch = "wasm32"))]
fn download(url: &str) -> Result<Vec<u8>, String> {
    use std::time::Duration;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(TIMEOUT_SECS)))
        .max_redirects(MAX_REDIRECTS)
        .build()
        .into();
    let failed = |e: ureq::Error| format!("couldn't load {url}: {e}");
    let mut answer = agent.get(url).call().map_err(failed)?;
    answer.body_mut().with_config().limit(MAX_BYTES).read_to_vec().map_err(failed)
}

/// The web has its browser's rules: a page can't fetch another site's files.
#[cfg(target_arch = "wasm32")]
fn download(_url: &str) -> Result<Vec<u8>, String> {
    Err("pictures from the internet don't load on the web".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_pictures_are_told_from_the_vaults() {
        assert!(is_remote("https://example.org/a.png") && is_remote("HTTP://x/y.jpg"));
        assert!(!is_remote("a.png") && !is_remote("file:///a.png") && !is_remote("httpx://a"));
        assert_eq!(address("https://x/a.png|300"), "https://x/a.png");
        let doc = Document::from_text(
            "![](https://x/a.png) and ![](b.png) ![x](http://y/c.gif)\n[a link](https://x/a.png)\n```\n![](https://x/d.png)\n```\n",
        )
        .unwrap();
        assert_eq!(count(&doc), 2, "a link isn't an embed, nor code");
        assert!(fetch("ftp://x/a.png", None).is_err());
    }
}
