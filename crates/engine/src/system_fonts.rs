//! The fonts installed on the system, by family: what the settings offer beside the bundled
//! ones. A family is what its files call themselves (name 1), with up to four faces (regular,
//! bold, italic, bold italic); a heavier or lighter cut names a family of its own (`Foo Light`).
//!
//! Only the name and the style of each file are read, not the file (a CJK collection is tens
//! of megabytes, and a system has hundreds of fonts): the list is made once per process, the
//! first time it is asked for. A file that can't be read as a font is left out.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use ttf_parser::Language;
use ttf_parser::name::{Table, name_id};

use crate::appearance::font_name;
use crate::io::{self, SystemFont};

/// The families compiled into the app: nothing needs to be found for them.
pub const BUNDLED: [&str; 3] = ["Liberation Sans", "Libertinus Serif", "Liberation Mono"];

/// Most faces read in one collection file.
const MAX_FACES: usize = 64;
/// Largest name table read (a font with every language's names is some kilobytes).
const MAX_NAME_TABLE: usize = 1024 * 1024;
/// Most families listed.
const MAX_FAMILIES: usize = 4096;
/// Where the style bits are in the `head` table.
const MAC_STYLE: u64 = 44;
const MAC_STYLE_BOLD: u16 = 1;
const MAC_STYLE_ITALIC: u16 = 2;
/// The size of an sfnt header, and of a table record after it.
const SFNT_HEADER: u64 = 12;
const TABLE_RECORD: usize = 16;

/// The styles of a family, in the order [`Family`] holds them.
pub const STYLES: usize = 4;

/// Which of a family's [`STYLES`] a text asks for.
pub fn style_slot(bold: bool, italic: bool) -> usize {
    usize::from(bold) + 2 * usize::from(italic)
}

/// One face: a file, and the face's index in it (a collection holds several).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Face {
    /// Its file.
    pub path: PathBuf,
    /// Its place in it.
    pub index: u32,
}

/// A family, with its faces by [`style_slot`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Family {
    /// Its name.
    pub name: String,
    faces: [Option<Face>; STYLES],
}

impl Family {
    /// The face of style `slot`, when the family has it.
    pub fn face(&self, slot: usize) -> Option<&Face> {
        self.faces.get(slot)?.as_ref()
    }

    /// The face closest to style `slot`: itself, else the same weight, else any.
    pub fn closest(&self, slot: usize) -> Option<usize> {
        const ORDER: [[usize; STYLES]; STYLES] = [[0, 2, 1, 3], [1, 0, 3, 2], [2, 0, 3, 1], [3, 1, 2, 0]];
        ORDER.get(slot)?.iter().copied().find(|s| self.face(*s).is_some())
    }

    /// A face's bytes.
    pub fn load(&self, slot: usize) -> Option<SystemFont> {
        let face = self.face(slot)?;
        let bytes = io::read_font(&face.path)?;
        Some(SystemFont { name: self.name.clone(), bytes, index: face.index })
    }
}

fn be16(data: &[u8], at: usize) -> Option<u16> {
    let b = data.get(at..at.checked_add(2)?)?;
    Some(u16::from_be_bytes([*b.first()?, *b.get(1)?]))
}

fn be32(data: &[u8], at: usize) -> Option<u32> {
    let b = data.get(at..at.checked_add(4)?)?;
    Some(u32::from_be_bytes([*b.first()?, *b.get(1)?, *b.get(2)?, *b.get(3)?]))
}

fn read_at(file: &mut File, at: u64, len: usize) -> Option<Vec<u8>> {
    file.seek(SeekFrom::Start(at)).ok()?;
    let mut out = vec![0; len];
    file.read_exact(&mut out).ok()?;
    Some(out)
}

/// A table's place in the face whose records are `records`.
fn table(records: &[u8], tag: &[u8; 4]) -> Option<(u64, usize)> {
    let record = records.as_chunks::<TABLE_RECORD>().0.iter().find(|r| r.starts_with(tag))?;
    Some((u64::from(be32(record, 8)?), usize::try_from(be32(record, 12)?).ok()?))
}

/// The family a name table gives: in English when it has it, else in the first language it
/// can be read in.
fn family_name(data: &[u8]) -> Option<String> {
    let table = Table::parse(data)?;
    let mut names = table.names.into_iter().filter(|n| n.name_id == name_id::FAMILY && n.is_unicode());
    let first = names.clone().find_map(|n| n.to_string());
    names.find(|n| n.language() == Language::English_UnitedStates).and_then(|n| n.to_string()).or(first)
}

/// The family, whether it is bold, and whether italic, of the face at `start` in `file`.
fn read_face(file: &mut File, start: u64) -> Option<(String, bool, bool)> {
    let header = read_at(file, start, SFNT_HEADER as usize)?;
    let tables = usize::from(be16(&header, 4)?);
    let records = read_at(file, start.checked_add(SFNT_HEADER)?, tables.saturating_mul(TABLE_RECORD))?;
    let (name_at, name_len) = table(&records, b"name")?;
    let (head_at, _) = table(&records, b"head")?;
    let family = family_name(&read_at(file, name_at, name_len.min(MAX_NAME_TABLE))?)?;
    let style = be16(&read_at(file, head_at.checked_add(MAC_STYLE)?, 2)?, 0)?;
    Some((family, style & MAC_STYLE_BOLD != 0, style & MAC_STYLE_ITALIC != 0))
}

/// The faces of a font file: `(family, bold, italic, its face)`.
fn read_file(path: &Path) -> Vec<(String, bool, bool, Face)> {
    let Ok(mut file) = File::open(path) else { return Vec::new() };
    let Some(head) = read_at(&mut file, 0, SFNT_HEADER as usize) else { return Vec::new() };
    let starts: Vec<u64> = if head.get(..4) == Some(b"ttcf") {
        let n = be32(&head, 8).and_then(|n| usize::try_from(n).ok()).unwrap_or(0).min(MAX_FACES);
        let offsets = read_at(&mut file, SFNT_HEADER, n.saturating_mul(4)).unwrap_or_default();
        offsets.as_chunks::<4>().0.iter().map(|o| u64::from(u32::from_be_bytes(*o))).collect()
    } else {
        vec![0]
    };
    let mut out = Vec::new();
    for (index, start) in starts.into_iter().enumerate() {
        if let (Some((family, bold, italic)), Ok(index)) = (read_face(&mut file, start), u32::try_from(index)) {
            out.push((family, bold, italic, Face { path: path.to_path_buf(), index }));
        }
    }
    out
}

/// The families of these files, by name; the first file of a style wins. Names a font setting
/// can't hold ([`font_name`]) are left out, as hidden ones are (`.SF NS`).
fn gather(paths: impl IntoIterator<Item = PathBuf>) -> Vec<Family> {
    let mut out: Vec<Family> = Vec::new();
    for path in paths {
        for (name, bold, italic, face) in read_file(&path) {
            let Some(name) = font_name(&name).filter(|n| !BUNDLED.contains(&n.as_str())) else { continue };
            let at = match out.binary_search_by(|f| f.name.cmp(&name)) {
                Ok(at) => at,
                Err(_) if out.len() >= MAX_FAMILIES => continue,
                Err(at) => {
                    out.insert(at, Family { name, ..Family::default() });
                    at
                }
            };
            if let Some(slot) = out.get_mut(at).and_then(|f| f.faces.get_mut(style_slot(bold, italic))) {
                slot.get_or_insert(face);
            }
        }
    }
    out
}

/// The system's families, by name (none on the web).
pub fn families() -> &'static [Family] {
    static FAMILIES: OnceLock<Vec<Family>> = OnceLock::new();
    FAMILIES.get_or_init(|| {
        if cfg!(target_arch = "wasm32") {
            return Vec::new();
        }
        gather(io::font_files().into_iter().map(|(_, path)| path))
    })
}

/// The system's family `name`.
pub fn family(name: &str) -> Option<&'static Family> {
    let all = families();
    all.binary_search_by(|f| f.name.as_str().cmp(name)).ok().and_then(|at| all.get(at))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pyrite-fonts-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// A font of the repository.
    fn font(name: &str) -> Vec<u8> {
        std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/fonts").join(name)).unwrap()
    }

    /// A file gives its family and style without being read whole; a family gathers its
    /// faces, and asks for the closest one of a style it lacks.
    #[test]
    fn families_are_read_from_their_files() {
        let d = dir("read");
        let (regular, bold) = (d.join("r.ttf"), d.join("b.ttf"));
        std::fs::write(&regular, font("LiberationSans-Regular.ttf")).unwrap();
        std::fs::write(&bold, font("LiberationSans-Bold.ttf")).unwrap();
        let (family, is_bold, is_italic, face) = read_file(&bold).remove(0);
        assert_eq!((family.as_str(), is_bold, is_italic, face.index), ("Liberation Sans", true, false, 0));
        // (Bundled families aren't offered twice.)
        assert!(gather([regular.clone()]).is_empty());
        let mut f = Family { name: "X".into(), ..Family::default() };
        f.faces[0] = Some(Face { path: regular, index: 0 });
        f.faces[1] = Some(Face { path: bold, index: 0 });
        assert_eq!(f.closest(style_slot(false, false)), Some(0));
        assert_eq!(f.closest(style_slot(true, false)), Some(1));
        assert_eq!(f.closest(style_slot(false, true)), Some(0), "italic: the regular face");
        assert_eq!(f.closest(style_slot(true, true)), Some(1), "bold italic: the bold face");
        assert!(f.load(1).is_some_and(|l| l.bytes.len() > 1000));
        assert_eq!(Family::default().closest(0), None);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Anything that isn't a font is left out, whatever it claims.
    #[test]
    fn hostile_font_files_are_left_out() {
        let d = dir("hostile");
        let good = font("LiberationSans-Regular.ttf");
        let mut ttc = b"ttcf\0\x01\0\0\xff\xff\xff\xff".to_vec();
        ttc.extend_from_slice(&[0xff; 64]);
        let mut tables = good.get(..4).unwrap().to_vec();
        tables.extend_from_slice(&[0xff; 8]);
        let cases: [&[u8]; 6] = [b"", b"not a font", &good[..11], &good[..200], &ttc, &tables];
        for (i, bytes) in cases.iter().enumerate() {
            let p = d.join(format!("{i}.ttf"));
            std::fs::write(&p, bytes).unwrap();
            assert!(read_file(&p).is_empty(), "case {i}");
        }
        assert!(read_file(&d.join("missing.ttf")).is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }
}
