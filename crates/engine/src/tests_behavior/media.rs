//! Media in a tab (docs/behavior-parity.md, « Media »): a picture or a PDF opened from the
//! vault shows in a tab of its own; zoomed, turned; a PDF's pages turned and searched, its text
//! read; a sound or a video opens in a tab that says what it is.

use serde_json::json;

use super::temp_vault;

fn pdf_of(text: &str) -> Vec<u8> {
    let doc = pyrite_model::Document::from_text(text).unwrap();
    let opts = crate::pdf::Options::default();
    crate::pdf::export(&doc, &opts).unwrap().0
}

#[test]
fn a_pdf_opens_in_a_tab_and_is_paged_zoomed_and_searched() {
    let (dir, mut s) = temp_vault("media-pdf");
    // Three pages: page breaks from a long note.
    let long: String = (0..140).map(|i| format!("Line {i} of the paper.\n\n")).collect();
    let body = format!("# Paper\n\nThe entropy rises.\n\n{long}At the end, entropy again.");
    std::fs::write(dir.join("notes/paper.pdf"), pdf_of(&body)).unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    let r = s.run("file.open", &json!({"path": "notes/paper.pdf"})).unwrap();
    assert_eq!(r["kind"], "pdf");
    let pages = r["pages"].as_u64().unwrap();
    assert!(pages >= 2, "{r}");
    assert!(s.tabs().iter().any(|t| t.media == Some(crate::media::MediaKind::Pdf) && t.title == "paper"));
    assert!(s.run("media.previousPage", &json!({})).unwrap()["page"] == 1, "never before the first");
    assert_eq!(s.run("media.nextPage", &json!({})).unwrap()["page"], 2);
    assert_eq!(s.run("media.lastPage", &json!({})).unwrap()["page"], pages);
    assert_eq!(s.run("media.nextPage", &json!({})).unwrap()["page"], pages, "never past the last");
    assert!(s.run("media.goToPage", &json!({"page": 0})).is_err());
    assert_eq!(s.run("media.goToPage", &json!({"page": 1})).unwrap()["page"], 1);
    // Zoom: in from the fitted scale, set, back to fit.
    assert_eq!(s.run("media.zoomIn", &json!({})).unwrap()["zoom"]["value"], 1.25);
    assert_eq!(s.run("media.zoomOut", &json!({"from": 0.5})).unwrap()["zoom"]["value"], 0.4);
    assert_eq!(s.run("media.setZoom", &json!({"scale": 100})).unwrap()["zoom"]["value"], 8.0);
    assert_eq!(s.run("media.setZoom", &json!({})).unwrap()["zoom"]["mode"], "fit");
    assert_eq!(s.run("media.rotate", &json!({"counterclockwise": true})).unwrap()["rotation"], 270);
    // Searched: both places, the first page then the last.
    let f = s.run("media.find", &json!({"text": "ENTROPY"})).unwrap();
    assert_eq!(f["matches"], 2, "{f}");
    assert_eq!(f["page"], 1);
    let n = s.run("media.findNext", &json!({})).unwrap();
    assert_eq!(n["page"], pages);
    assert_eq!(s.run("media.findNext", &json!({})).unwrap()["current"], 1, "round again");
    assert_eq!(s.run("media.find", &json!({"text": ""})).unwrap()["matches"], 0);
    assert!(s.run("media.findNext", &json!({})).is_err());
    // A page's text to the clipboard.
    let c = s.run("media.copyText", &json!({"page": 1})).unwrap();
    assert!(c["text"].as_str().unwrap().starts_with("Paper"), "{c}");
    assert!(s.run("media.copyText", &json!({"page": 99})).is_err());
    // Its text for agents.
    let t = s.run("media.pdfText", &json!({"page": 1})).unwrap();
    assert!(t["text"][0]["text"].as_str().unwrap().contains("The entropy rises."), "{t}");
    // Back to a note: the tab shows it, no media left.
    std::fs::write(dir.join("notes/a.md"), "Hello").unwrap();
    s.run("file.open", &json!({"path": "notes/a.md"})).unwrap();
    assert!(s.tab.media.is_none());
    assert!(s.run("media.nextPage", &json!({})).is_err());
    // nav.back returns to the PDF.
    s.run("nav.back", &json!({})).unwrap();
    assert!(s.tab.media.is_some());
}

#[test]
fn a_picture_a_sound_and_a_broken_pdf_open_in_tabs() {
    let (dir, mut s) = temp_vault("media-kinds");
    let png = {
        let img = image::RgbaImage::from_pixel(4, 3, image::Rgba([200, 10, 10, 255]));
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    };
    std::fs::write(dir.join("notes/pic.png"), &png).unwrap();
    std::fs::write(dir.join("notes/song.mp3"), b"ID3").unwrap();
    std::fs::write(dir.join("notes/bad.pdf"), b"%PDF-1.7 nothing").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    let r = s.run("file.open", &json!({"path": "notes/pic.png"})).unwrap();
    assert_eq!(r["kind"], "image");
    assert!(s.run("media.nextPage", &json!({})).is_err(), "a picture has no pages");
    assert!(s.run("media.zoomOut", &json!({})).is_ok());
    let r = s.run("file.open", &json!({"path": "notes/song.mp3", "newTab": true})).unwrap();
    assert_eq!(r["kind"], "audio");
    assert_eq!(r["bytes"], 3);
    assert!(s.run("media.zoomIn", &json!({})).is_err(), "a sound has no zoom");
    let r = s.run("file.open", &json!({"path": "notes/bad.pdf", "newTab": true})).unwrap();
    assert!(r["error"].is_string(), "{r}");
    assert!(s.run("media.find", &json!({"text": "x"})).is_err());
    assert_eq!(s.tabs().len(), 3);
    // Opened again: the tab showing it comes forward.
    s.run("file.open", &json!({"path": "notes/pic.png"})).unwrap();
    assert_eq!(s.tabs().len(), 3);
    assert_eq!(s.tab.media.as_ref().unwrap().kind, crate::media::MediaKind::Image);
    // Renamed: the tab follows; deleted: it closes.
    s.run("file.rename", &json!({"from": "notes/pic.png", "to": "notes/photo.png"})).unwrap();
    assert!(s.tab.media.as_ref().unwrap().path.ends_with("photo.png"));
}

#[test]
fn a_locked_pdf_is_unlocked_and_its_outline_shown() {
    let (dir, mut s) = temp_vault("media-locked");
    std::fs::write(dir.join("notes/locked.pdf"), include_bytes!("../media/testdata/locked.pdf")).unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    let r = s.run("file.open", &json!({"path": "notes/locked.pdf"})).unwrap();
    assert_eq!(r["error"], crate::media::pdf::PROTECTED, "{r}");
    assert!(s.run("media.nextPage", &json!({})).is_err(), "nothing to page through yet");
    assert!(s.run("media.unlock", &json!({"password": "wrong"})).is_err());
    let u = s.run("media.unlock", &json!({"password": "sesame"})).unwrap();
    assert_eq!(u["pages"], 2);
    let info = s.run("media.info", &json!({})).unwrap();
    assert_eq!(info["locked"], true);
    assert!(info["error"].is_null());
    assert!(!format!("{:?}", s.tab.media).contains("sesame"), "the password never shows");
    assert!(s.run("media.unlock", &json!({"password": "sesame"})).is_err(), "open already");
    // Searching and the outline read it with the password.
    let o = s.run("media.showOutline", &json!({})).unwrap();
    assert_eq!(o["sidebar"], true);
    // In the right sidebar's Outline view, as a note's headings (owner's request, 2026-11-12).
    assert!(s.workspace.right_sidebar && s.workspace.right_view == crate::RightView::Outline);
    assert_eq!(o["outline"][0], json!({"title": "Intro", "page": 1, "depth": 0}));
    assert_eq!(o["outline"][1], json!({"title": "Été", "page": 2, "depth": 1}));
    assert!(o["outline"][2]["page"].is_null());
    assert_eq!(s.run("media.showOutline", &json!({})).unwrap()["sidebar"], false, "toggled");
    assert_eq!(s.run("media.showOutline", &json!({"show": true})).unwrap()["sidebar"], true);
    assert_eq!(s.run("media.find", &json!({"text": "x"})).unwrap()["matches"], 0);
    let t = s.run("media.pdfText", &json!({"path": "notes/locked.pdf"})).unwrap();
    assert_eq!(t["pages"], 2);
}

/// A note's pictures: the caret's copied; all shown full screen from the caret's, in the
/// note's order, without the ones the vault lacks.
#[test]
fn a_notes_pictures_are_copied_and_shown_full_screen() {
    let (dir, mut s) = temp_vault("media-pictures");
    std::fs::write(dir.join("notes/a.png"), b"png").unwrap();
    std::fs::write(dir.join("b.jpg"), b"jpg").unwrap();
    let note = "# Trip\n\n![[a.png]] and ![](b.jpg)\n\nNo picture here, ![[gone.png]], ![[Trip]]\n\n![[a.png|200]]\n";
    std::fs::write(dir.join("notes/trip.md"), note).unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "notes/trip.md"})).unwrap();
    let caret = |s: &mut crate::Session, line| s.tab.sel = crate::Selection::caret(crate::model::Pos::new(line, 0));
    caret(&mut s, 0);
    assert!(s.run("embed.copyImage", &json!({})).is_err(), "no picture on the title's line");
    assert_eq!(s.run("embed.copyImage", &json!({"line": 2, "nth": 1})).unwrap()["path"], "b.jpg");
    caret(&mut s, 2);
    assert_eq!(s.run("embed.copyImage", &json!({})).unwrap()["path"], "notes/a.png");
    assert!(s.run("embed.copyImage", &json!({"nth": 2})).is_err());
    caret(&mut s, 4);
    assert!(s.run("embed.copyImage", &json!({})).is_err(), "a picture the vault lacks");
    // Full screen: from the caret's picture; without one there, from the first.
    let r = s.run("embed.lightbox", &json!({"line": 2, "nth": 1})).unwrap();
    assert_eq!(r["pictures"], json!(["notes/a.png", "b.jpg", "notes/a.png"]));
    assert_eq!(r["index"], 1);
    caret(&mut s, 6);
    assert_eq!(s.run("embed.lightbox", &json!({})).unwrap()["index"], 2);
    caret(&mut s, 0);
    assert_eq!(s.run("embed.lightbox", &json!({})).unwrap()["index"], 0);
    s.run("file.new", &json!({})).unwrap();
    assert!(s.run("embed.lightbox", &json!({})).is_err(), "a note without pictures");
}

/// Obsidian 1.12: a picture made wider or narrower writes its width in the embed, as its
/// `|300`: a size it has is replaced; a Markdown image takes it after its alt text. One undo
/// step; a width out of bounds is brought within them.
#[test]
fn a_picture_is_resized_in_its_embed() {
    let (dir, mut s) = temp_vault("media-resize");
    std::fs::write(dir.join("a.png"), b"png").unwrap();
    let note = "![[a.png]] then ![alt](a.png)\n![[a.png|Caption|100x80]]\n`![[a.png]]` ![[a.png#x]]\n";
    std::fs::write(dir.join("p.md"), note).unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "p.md"})).unwrap();
    let line = |s: &crate::Session, n: usize| s.tab.doc.block(n).unwrap().text.clone();
    let r = s.run("embed.resizeImage", &json!({"line": 0, "width": 300})).unwrap();
    assert_eq!(r["embed"], json!("![[a.png|300]]"));
    s.run("embed.resizeImage", &json!({"line": 0, "nth": 1, "width": 250})).unwrap();
    assert_eq!(line(&s, 0), "![[a.png|300]] then ![alt|250](a.png)");
    s.run("embed.resizeImage", &json!({"line": 0, "nth": 1, "width": 9})).unwrap();
    assert_eq!(line(&s, 0), "![[a.png|300]] then ![alt|16](a.png)", "at least 16 pixels");
    s.run("embed.resizeImage", &json!({"line": 1, "width": 120})).unwrap();
    assert_eq!(line(&s, 1), "![[a.png|Caption|120]]");
    // In code there is no picture; a heading's part keeps its `#`.
    s.run("embed.resizeImage", &json!({"line": 2, "width": 50})).unwrap();
    assert_eq!(line(&s, 2), "`![[a.png]]` ![[a.png#x|50]]");
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(line(&s, 2), "`![[a.png]]` ![[a.png#x]]");
    assert!(s.run("embed.resizeImage", &json!({"line": 1, "nth": 1, "width": 50})).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A sound plays, pauses, goes on from where it paused, moves to a time, ends and plays again
/// from its start; the window's player is told each time (`take_sound_requests`) and says what
/// it hears (`hear`). One sound at a time: another one takes its place.
#[test]
fn a_sound_plays_pauses_and_ends() {
    use crate::sound::{Heard, Request};
    let (dir, mut s) = temp_vault("media-sound");
    std::fs::write(dir.join("notes/memo.mp3"), b"ID3").unwrap();
    std::fs::write(dir.join("notes/other.ogg"), b"OggS").unwrap();
    std::fs::write(dir.join("notes/text.md"), "# Text").unwrap();
    // Bare, nothing playing: the vault's sounds, to choose.
    let r = s.run("embed.audio", &json!({})).unwrap();
    assert_eq!(r["files"], json!(["notes/memo.mp3", "notes/other.ogg"]));
    assert!(s.run("embed.audio", &json!({"path": "notes/text.md"})).is_err(), "not a sound");
    assert!(s.run("embed.audio", &json!({"path": "notes/memo.mp3", "action": "dance"})).is_err());

    let r = s.run("embed.audio", &json!({"path": "notes/memo.mp3"})).unwrap();
    assert_eq!(r["playing"], true);
    let file = s.sound.file.clone().unwrap();
    assert_eq!(s.take_sound_requests(), [Request::Play { file: file.clone(), from: 0.0 }]);
    s.hear(Heard { at: 3.0, duration: Some(60.0), ..Heard::default() });
    // Toggled: paused; again: goes on.
    s.run("embed.audio", &json!({})).unwrap();
    assert!(!s.sound.playing);
    s.run("embed.audio", &json!({"action": "play"})).unwrap();
    assert_eq!(s.take_sound_requests(), [Request::Pause, Request::Resume]);
    let r = s.run("embed.audio", &json!({"action": "seek", "at": 500})).unwrap();
    assert_eq!(r["at"], 60.0, "never past its end");
    assert!(s.run("embed.audio", &json!({"action": "seek"})).is_err());
    // It ends; played again, from its start.
    s.hear(Heard { at: 60.0, ended: true, ..Heard::default() });
    assert!(!s.sound.playing);
    s.take_sound_requests();
    s.run("embed.audio", &json!({"action": "status"})).unwrap();
    assert!(s.take_sound_requests().is_empty(), "status changes nothing");
    s.run("embed.audio", &json!({})).unwrap();
    assert_eq!(s.take_sound_requests(), [Request::Play { file, from: 0.0 }]);
    // Another sound takes its place; the player's error stops it.
    let r = s.run("embed.audio", &json!({"path": "notes/other.ogg", "at": 2})).unwrap();
    assert_eq!((r["at"].as_f64(), r["duration"].is_null()), (Some(2.0), true));
    s.hear(Heard { error: Some("no sound output".into()), ..Heard::default() });
    assert_eq!((s.sound.playing, s.sound.error.as_deref()), (false, Some("no sound output")));
    s.run("embed.audio", &json!({"action": "stop"})).unwrap();
    assert!(s.sound.file.is_none());
    assert_eq!(s.take_sound_requests().last(), Some(&Request::Stop));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A video plays as a sound does, in its place: one at a time.
#[test]
fn a_video_takes_the_place_of_a_sound() {
    use crate::sound::Request;
    let (dir, mut s) = temp_vault("media-video");
    std::fs::write(dir.join("notes/trip.mp4"), b"....ftyp").unwrap();
    std::fs::write(dir.join("notes/memo.mp3"), b"ID3").unwrap();
    let r = s.run("embed.video", &json!({})).unwrap();
    assert_eq!(r["files"], json!(["notes/trip.mp4"]), "the vault's videos, to choose");
    assert!(s.run("embed.video", &json!({"path": "notes/memo.mp3"})).is_err(), "not a video");
    s.run("embed.audio", &json!({"path": "notes/memo.mp3"})).unwrap();
    let r = s.run("embed.video", &json!({"path": "notes/trip.mp4", "at": 3})).unwrap();
    assert_eq!((r["playing"].as_bool(), r["at"].as_f64()), (Some(true), Some(3.0)));
    let video = s.sound.file.clone().unwrap();
    assert!(video.ends_with("notes/trip.mp4"));
    assert_eq!(s.take_sound_requests().last(), Some(&Request::Play { file: video, from: 3.0 }));
    // Bare: the video playing, paused.
    s.run("embed.video", &json!({})).unwrap();
    assert!(!s.sound.playing);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The audio recorder: a recording goes to the attachments folder and, stopped, is embedded at
/// the caret of the open note, else opened in its tab; the recorder's error stops it.
#[test]
fn a_recording_is_embedded_in_the_note() {
    use crate::recorder::{Captured, Request};
    let (dir, mut s) = temp_vault("media-record");
    std::fs::write(dir.join("notes/A.md"), "Memo: ").unwrap();
    assert!(s.run("audio.toggleRecording", &json!({"action": "stop"})).is_err(), "nothing records");
    s.run("files.setAttachmentFolder", &json!({"folder": "audio"})).unwrap();
    s.run("file.open", &json!({"path": "notes/A.md"})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    let r = s.run("audio.toggleRecording", &json!({})).unwrap();
    assert_eq!(r["recording"], true);
    let file = s.recorder.file.clone().unwrap();
    // The vault's folder as the system names it (macOS's temporary folder is a link).
    assert!(file.starts_with(crate::fsys::canonicalize(&dir).unwrap().join("audio")), "{file:?}");
    let name = file.file_name().unwrap().to_string_lossy().into_owned();
    assert!(
        name.starts_with("Recording ") && name.ends_with(".wav") && name.len() == "Recording 20261122153100.wav".len()
    );
    assert_eq!(s.take_recorder_requests(), [Request::Start { file: file.clone() }]);
    // The window's recorder makes the file and counts.
    std::fs::write(&file, b"RIFF").unwrap();
    s.captured(Captured { seconds: 2.5, error: None });
    assert_eq!(s.run("audio.toggleRecording", &json!({"action": "status"})).unwrap()["seconds"], 2.5);
    let r = s.run("audio.toggleRecording", &json!({})).unwrap();
    assert_eq!(r["recording"], false);
    assert_eq!(r["embed"], json!(format!("![[{name}]]")));
    assert_eq!(s.tab.doc.plain_text(), format!("Memo: ![[{name}]]"));
    assert_eq!(s.take_recorder_requests(), [Request::Stop]);
    // No note open: the recording opens in its tab.
    s.run("file.closeTab", &json!({})).ok();
    s.run("graph.open", &json!({"global": true})).unwrap();
    s.run("audio.toggleRecording", &json!({})).unwrap();
    let second = s.recorder.file.clone().unwrap();
    std::fs::write(&second, b"RIFF").unwrap();
    s.run("audio.toggleRecording", &json!({})).unwrap();
    assert_eq!(s.tab.media.as_ref().map(|m| m.path.clone()), Some(second));
    // The recorder fails: it stops.
    s.run("audio.toggleRecording", &json!({})).unwrap();
    s.captured(Captured { error: Some("no microphone".into()), ..Captured::default() });
    assert_eq!((s.recorder.recording, s.recorder.error.as_deref()), (false, Some("no microphone")));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Pictures from the internet load only with consent: asked first by default, for a note while
/// the window is open, or always for the vault; never, when the setting says so.
#[test]
fn pictures_from_the_internet_wait_for_consent() {
    use crate::remote::RemotePictures;
    let (dir, mut s) = temp_vault("media-remote");
    std::fs::write(dir.join("notes/web.md"), "# Web\n\n![](https://example.org/a.png)\n").unwrap();
    std::fs::write(dir.join("notes/other.md"), "# Other\n").unwrap();
    assert_eq!(s.options.remote_pictures, RemotePictures::Ask);
    s.run("file.open", &json!({"path": "notes/web.md"})).unwrap();
    assert!(!s.remote_allowed_here());
    let r = s.run("embed.externalImage", &json!({})).unwrap();
    assert_eq!(r["pictures"], 1);
    assert!(s.remote_allowed_here(), "this note, while the window is open");
    s.run("file.open", &json!({"path": "notes/other.md"})).unwrap();
    assert!(!s.remote_allowed_here(), "not another note");
    s.run("embed.setRemotePictures", &json!({"value": "never"})).unwrap();
    assert!(s.run("embed.externalImage", &json!({})).is_err());
    s.run("embed.externalImage", &json!({"always": true})).unwrap();
    assert_eq!(s.options.remote_pictures, RemotePictures::Always);
    assert!(s.remote_allowed_here());
    // Kept with the vault.
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    assert_eq!(s.options.remote_pictures, RemotePictures::Always);
    let _ = std::fs::remove_dir_all(&dir);
}
