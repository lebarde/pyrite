//! The models Pyrite offers to download: small enough for a laptop, in a hundred languages, under a licence
//! that lets anybody use them. Each is read at a fixed revision, so that what is downloaded is what was tried, and
//! its weights are checked.
//!
//! They were judged on the map's own notes (`docs/semantic-map.md`, *With a model*): that is what
//! the words beside each say.

/// A model offered.
#[derive(Debug)]
pub struct Offered {
    /// Its id: its name on Hugging Face.
    pub id: &'static str,
    /// Who made it, there.
    pub owner: &'static str,
    /// The revision tried.
    pub revision: &'static str,
    /// Its weights' SHA-256.
    pub sha256: &'static str,
    /// What is downloaded, in millions of bytes.
    pub megabytes: usize,
    /// Its licence.
    pub licence: &'static str,
    /// Its name for a person.
    pub name: &'static str,
    /// Why choose it: translated where it is shown.
    pub why: &'static str,
}

/// All of them, the one to begin with first: it finds a note asked for in other words the best, and is the least to
/// download (the owner's choice, 2026-12-25).
pub const ALL: &[Offered] = &[
    Offered {
        id: "granite-embedding-97m-multilingual-r2",
        owner: "ibm-granite",
        revision: "d0638e6c9b1f30388df3fd3187951b547c422883",
        sha256: "f3ea88b230492811046145513710e76b4cc8c2ad49e8708da0e7247e548903be",
        megabytes: 220,
        licence: "Apache-2.0",
        name: "Granite 97M",
        why: "the finest: tells close subjects apart, three times as slow",
    },
    Offered {
        id: "bekko-embedding-v1-a8m",
        owner: "hotchpotch",
        revision: "c721113d59a1d91b447450324f51c4b3332c924a",
        sha256: "5db74812b69eb6c17845f5ecaab533e6e0816877fcf9639a25dd187862d0e885",
        megabytes: 246,
        licence: "MIT",
        name: "Bekko 8M",
        why: "the lightest on the computer: a good map, three times as quick",
    },
    Offered {
        id: "blink-multilingual-64M",
        owner: "minishlab",
        revision: "6107aafa513a61d25f7604a2f392f1c0caeca0c9",
        sha256: "e5709f744dde2ccdff6799e608308765cb55f7ca9287f33f38bfe2d4a965b3d0",
        megabytes: 268,
        licence: "MIT",
        name: "Blink 64M",
        why: "the quickest: for a slow computer or a huge vault, less exact",
    },
];

/// The one of this id.
pub fn by_id(id: &str) -> Option<&'static Offered> {
    ALL.iter().find(|m| m.id == id)
}

impl Offered {
    /// Its page, for a person.
    pub fn page(&self) -> String {
        format!("https://huggingface.co/{}/{}", self.owner, self.id)
    }
}
