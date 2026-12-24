//! L2: a map of texts by what they say. Notes go in; places, named regions and their coasts come out. The
//! design, how good it is and what it costs: `docs/semantic-map.md`.
//!
//! # Where to start reading
//!
//! [`Atlas::of`] is the way in: it draws the map ([`atlas`]) or brings the one before up to date (`update`).
//! A drawing goes through the modules in this order: [`words`], [`weigh`], [`near`], [`regions`],
//! [`names`], [`place`], [`settle`], [`coast`].
//!
//! # What holds, and what guards it
//!
//! - **The same notes give the same map, to the bit, on every machine**
//!   (`the_same_notes_give_the_same_map_everywhere`): no chance, no order that depends on the
//!   threads, no logarithm of the system's.
//! - **An edit moves the note edited, and no other** (`an_edit_moves_no_other_note`).
//! - **It is good enough to be used**: the tests judge it on notes whose subjects are known
//!   (`neighbours_speak_of_the_same_thing`).
//! - **Any text, any number of notes** has a map (`any_notes_have_a_map`), and a file that was touched is
//!   none (`bytes_that_were_touched_are_no_map`).
//!
//! # Why a crate of its own
//!
//! It needs nothing of ours: no document, no vault, no file, no window. So it can be read, judged and
//! changed alone, and what it is given, words or a model's vectors ([`given`]), is somebody
//! else's business.

mod ask;
pub mod atlas;
pub mod coast;
pub mod given;
mod matrix;
pub mod names;
pub mod near;
pub mod place;
pub mod regions;
pub mod settle;
mod store;
mod tell;
#[cfg(test)]
mod tests;
mod update;
pub mod vectors;
pub mod weigh;
pub mod words;

pub use ask::Spot;
pub use atlas::{Atlas, Go, HUES, MAX_NOTES, Named, Note, Read, Reader, Region};
pub use given::Given;
pub use vectors::Vectors;
pub use weigh::Text;
