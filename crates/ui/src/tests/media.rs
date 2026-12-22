//! Pictures, sounds, films, PDFs, and the recorder.

use super::*;

/// A note's pictures: full screen one at a time, the arrows going from one to the next;
/// copied from the menu of a right click on one.
#[test]
fn a_notes_pictures_show_full_screen_and_are_copied() {
    let dir = temp_root().join(format!("pyrite-ui-lightbox-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (name, shade) in [("a.png", 40u8), ("b.png", 200)] {
        image::RgbaImage::from_pixel(8, 6, image::Rgba([shade, shade, shade, 255])).save(dir.join(name)).unwrap();
    }
    std::fs::write(dir.join("Trip.md"), "# Trip\n\n![[a.png]]\n\n![[b.png]]\n").unwrap();
    let mut s = Session::new(sample_document());
    s.access = pyrite_engine::FileAccess::Unrestricted;
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "Trip.md"})).unwrap();
    let mut h = harness(s);
    h.run();
    h.state_mut().run("embed.lightbox", json!({"line": 2}));
    h.run();
    let caption = |h: &Harness<'static, App>| h.state().lightbox.as_ref().map(lightbox::Lightbox::caption);
    assert_eq!(caption(&h).as_deref(), Some("a.png  1 / 2"));
    h.key_press(Key::ArrowRight);
    h.run();
    assert_eq!(caption(&h).as_deref(), Some("b.png  2 / 2"));
    h.key_press(Key::ArrowRight);
    h.run();
    assert_eq!(caption(&h).as_deref(), Some("b.png  2 / 2"), "the last stays");
    h.get_by_label("‹").click();
    h.run();
    assert_eq!(caption(&h).as_deref(), Some("a.png  1 / 2"));
    h.key_press(Key::Escape);
    h.run();
    assert!(h.state().lightbox.is_none());

    // The menu at the caret, on a picture's line: copy it.
    h.state_mut().session.tab.sel = pyrite_engine::Selection::caret(pyrite_engine::model::Pos::new(4, 0));
    h.state_mut().run("editor.contextMenu", json!({}));
    h.run();
    h.run();
    h.get_by_label("Copy picture").click();
    h.step();
    let copied = h
        .output()
        .platform_output
        .commands
        .iter()
        .any(|c| matches!(c, egui::OutputCommand::CopyImage(i) if i.size == [8, 6] && i.pixels[0].r() == 200));
    assert!(copied, "{:?}", h.output().platform_output.commands.len());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A PDF in its tab: its pages drawn, Page Down and the arrows turn them (`media.*`'s keys),
/// a search highlights; a picture fits, zooms from the scale shown; a sound shows its card;
/// a PDF embedded in a note shows its page. Nodes of the theme's vocabulary only.
#[test]
fn media_tabs_draw_and_take_their_keys() {
    let (dir, mut s) = vault("media-keys");
    let long: String = (0..140).map(|i| format!("Line {i} of the paper.\n\n")).collect();
    let doc = pyrite_engine::model::Document::from_text(&format!("# Paper\n\nentropy\n\n{long}")).unwrap();
    let (pdf, _) = pyrite_engine::pdf::export(&doc, &pyrite_engine::pdf::Options::default()).unwrap();
    std::fs::write(dir.join("paper.pdf"), pdf).unwrap();
    let img = image::RgbaImage::from_pixel(400, 300, image::Rgba([10, 120, 200, 255]));
    img.save(dir.join("pic.png")).unwrap();
    std::fs::write(dir.join("song.mp3"), b"ID3").unwrap();
    std::fs::write(dir.join("Note.md"), "See:\n\n![[paper.pdf#page=2&height=200]]\n\n![[song.mp3]]\n").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "paper.pdf"})).unwrap();
    let mut h = harness(s);
    h.run();
    h.run();
    assert!(!h.state().media_view.shown_scale.is_nan() && h.state().media_view.shown_scale > 0.0);
    h.key_press(Key::PageDown);
    h.run();
    assert_eq!(h.state().session.tab.media.as_ref().unwrap().page, 1);
    h.key_press(Key::ArrowLeft);
    h.run();
    assert_eq!(h.state().session.tab.media.as_ref().unwrap().page, 0);
    h.key_press(Key::End);
    h.run();
    h.run();
    let m = h.state().session.tab.media.as_ref().unwrap();
    assert_eq!(m.page + 1, m.pages, "End: the last page, and the scroll doesn't take it back");
    h.state_mut().run("media.find", json!({"text": "entropy"}));
    h.run();
    assert_eq!(h.state().session.tab.media.as_ref().unwrap().matches.len(), 1);
    h.state_mut().run("media.rotate", json!({}));
    h.run();
    // A picture: as big as fits, never bigger than its size; a zoom step from there.
    h.state_mut().run("file.open", json!({"path": "pic.png"}));
    h.run();
    let fit = h.state().media_view.shown_scale;
    assert!(fit > 0.0 && fit <= 1.0, "{fit}");
    h.key_press(Key::Equals);
    h.run();
    let z = h.state().session.tab.media.as_ref().unwrap().zoom;
    assert_eq!(z, pyrite_engine::media::Zoom::Scale(f64::from(fit) * 1.25));
    h.state_mut().run("file.open", json!({"path": "song.mp3"}));
    h.run();
    h.state_mut().run("file.open", json!({"path": "Note.md"}));
    h.run();
    h.run();
    assert!(h.state().look.unknown.is_empty(), "{:?}", h.state().look.unknown);
    let _ = std::fs::remove_dir_all(&dir);
}

/// #31: text chosen on a PDF's page by dragging over it (as in Obsidian's PDF view), shown as
/// a selection; Mod+C copies it; a click lets it go.
#[test]
fn a_pdfs_text_is_chosen_by_dragging_and_copied() {
    let (dir, mut s) = vault("media-choose");
    std::fs::write(dir.join("Choose.md"), "The quick brown fox.\n\nIt jumps.").unwrap();
    s.run("file.open", &json!({"path": "Choose.md"})).unwrap();
    s.run("file.exportPdf", &json!({"title": false})).unwrap();
    s.run("file.open", &json!({"path": "Choose.pdf"})).unwrap();
    let mut h = harness(s);
    for _ in 0..3 {
        h.run();
    }
    let (_, page) = *h.state().media_view.shown_pages().first().expect("the page shows");
    // From the page's top left corner (the first letter is the nearest) to its middle, under
    // the text (the last letter is).
    let from = page.min + egui::vec2(2.0, 2.0);
    let to = page.center();
    h.event(egui::Event::PointerMoved(from));
    h.event(egui::Event::PointerButton {
        pos: from,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    });
    h.run();
    for k in 1..=4 {
        h.event(egui::Event::PointerMoved(from + (to - from) * (k as f32 / 4.0)));
        h.run();
    }
    h.event(egui::Event::PointerButton {
        pos: to,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    h.run();
    assert_eq!(h.state().media_view.chosen_text().as_deref(), Some("The quick brown fox.\nIt jumps."));
    h.event(egui::Event::Copy);
    h.step();
    let copied = h
        .output()
        .platform_output
        .commands
        .iter()
        .any(|c| matches!(c, egui::OutputCommand::CopyText(t) if t.starts_with("The quick")));
    assert!(copied, "{:?}", h.output().platform_output.commands);
    h.event(egui::Event::PointerButton {
        pos: to,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    });
    h.event(egui::Event::PointerButton {
        pos: to,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    h.run();
    assert_eq!(h.state().media_view.chosen_text(), None, "a click lets it go");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_locked_pdf_asks_its_password_then_shows_its_outline() {
    let (dir, mut s) = vault("media-locked");
    std::fs::write(dir.join("locked.pdf"), include_bytes!("../../../engine/src/media/testdata/locked.pdf")).unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "locked.pdf"})).unwrap();
    let mut h = harness(s);
    h.run();
    // The password field and its button.
    h.get_by_label("Unlock PDF");
    h.state_mut().run("media.unlock", json!({"password": "sesame"}));
    h.run();
    assert_eq!(h.state().session.tab.media.as_ref().unwrap().pages, 2);
    // The right sidebar's Outline view (owner's request, 2026-11-12): the outline's entries, a
    // thumbnail per page; an entry leads to its page.
    h.state_mut().run("media.showOutline", json!({"show": true}));
    h.run();
    h.run();
    let w = &h.state().session.workspace;
    assert!(w.right_sidebar && w.right_view == pyrite_engine::RightView::Outline);
    assert_eq!(h.state().media_view.thumbs_len(), 2);
    h.get_by_label("Été").click();
    h.run();
    assert_eq!(h.state().session.tab.media.as_ref().unwrap().page, 1);
    assert!(h.state().look.unknown.is_empty(), "{:?}", h.state().look.unknown);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A picture's corner dragged in a note being edited makes it wider: the width goes into the
/// embed when the button is let go.
#[test]
fn a_pictures_corner_dragged_resizes_it() {
    let (dir, mut s) = vault("resize-picture");
    let img = image::RgbaImage::from_pixel(200, 100, image::Rgba([30, 120, 200, 255]));
    img.save(dir.join("blue.png")).unwrap();
    std::fs::write(dir.join("Host.md"), "top\n![[blue.png]]\nend").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "Host.md"})).unwrap();
    let mut h = harness(s);
    h.run();
    let picture = h.state().editor.embed_rect(1).expect("the picture");
    let from = picture.right_bottom() - egui::vec2(4.0, 4.0);
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    h.event(egui::Event::PointerMoved(from));
    h.run();
    h.event(button(from, true));
    h.run();
    let to = from + egui::vec2(-80.0, 0.0);
    for i in 1..=4 {
        h.event(egui::Event::PointerMoved(from + (to - from) * (i as f32 / 4.0)));
        h.run();
    }
    h.event(button(to, false));
    h.run();
    h.run();
    let text = h.state().session.tab.doc.block(1).map(|b| b.text.clone());
    assert_eq!(text.as_deref(), Some("![[blue.png|120]]"));
    assert_eq!(h.state().editor.embed_rect(1).map(|r| r.width().round()), Some(120.0));
    let _ = std::fs::remove_dir_all(&dir);
}

/// What a test's player was asked, and what it says it hears.
#[derive(Default)]
struct FakePlayer {
    asked: std::rc::Rc<std::cell::RefCell<Vec<String>>>,
}

impl crate::sound::Player for FakePlayer {
    fn play(&mut self, file: &std::path::Path, from: f64) -> Result<(), String> {
        let name = file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        self.asked.borrow_mut().push(format!("play {name} {from}"));
        Ok(())
    }
    fn pause(&mut self) {
        self.asked.borrow_mut().push("pause".into());
    }
    fn resume(&mut self) {
        self.asked.borrow_mut().push("resume".into());
    }
    fn seek(&mut self, at: f64) -> Result<(), String> {
        self.asked.borrow_mut().push(format!("seek {}", at.round()));
        Ok(())
    }
    fn stop(&mut self) {
        self.asked.borrow_mut().push("stop".into());
    }
    fn heard(&mut self) -> pyrite_engine::sound::Heard {
        pyrite_engine::sound::Heard { at: 5.0, duration: Some(40.0), ..Default::default() }
    }
}

/// A player of videos: each picture a 4×2 red image.
struct FakeFilm {
    asked: std::rc::Rc<std::cell::RefCell<Vec<String>>>,
}

impl crate::sound::Player for FakeFilm {
    fn play(&mut self, file: &std::path::Path, _: f64) -> Result<(), String> {
        let name = file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        self.asked.borrow_mut().push(format!("play {name}"));
        Ok(())
    }
    fn pause(&mut self) {
        self.asked.borrow_mut().push("pause".into());
    }
    fn resume(&mut self) {}
    fn seek(&mut self, _: f64) -> Result<(), String> {
        Ok(())
    }
    fn stop(&mut self) {}
    fn heard(&mut self) -> pyrite_engine::sound::Heard {
        pyrite_engine::sound::Heard { at: 1.0, duration: Some(8.0), ..Default::default() }
    }
    fn picture(&mut self) -> Option<egui::ColorImage> {
        Some(egui::ColorImage::new([4, 2], vec![egui::Color32::RED; 8]))
    }
}

/// A video embedded in a note shows a screen over its bar: a click on the screen plays it and
/// its pictures show there; another click pauses it. Its tab shows the same.
#[test]
fn a_video_in_a_note_plays_on_its_screen() {
    let dir = temp_root().join(format!("pyrite-ui-video-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("trip.mp4"), b"....ftyp").unwrap();
    std::fs::write(dir.join("Trip.md"), "# Trip\n\n![[trip.mp4]]\n\nafter\n").unwrap();
    let mut s = Session::new(sample_document());
    s.access = pyrite_engine::FileAccess::Unrestricted;
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "Trip.md"})).unwrap();
    s.run("select.set", &json!({"anchor": {"block": 4, "off": 0}, "focus": {"block": 4, "off": 0}})).unwrap();
    let mut h = harness(s);
    let asked = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    h.state_mut().player = Some(Box::new(FakeFilm { asked: asked.clone() }));
    h.run();
    assert_eq!(h.state().editor.embeds_of(2).0.first().map(|x| x.0), Some("video"));
    let r = h.state().editor.embed_rect(2).expect("the video");
    assert!(r.width() <= crate::sound::MAX_VIDEO_WIDTH);
    assert!(r.height() > r.width() * 0.5, "a 16:9 screen over the bar");
    tap(&mut h, r.center() - egui::vec2(0.0, 20.0));
    h.run_steps(3);
    assert!(h.state().session.sound.playing);
    let file = h.state().session.sound.file.clone().unwrap();
    assert!(crate::sound::picture_of(&h.ctx, &file).is_some(), "its picture, shown");
    tap(&mut h, r.center() - egui::vec2(0.0, 20.0));
    h.run_steps(3);
    assert!(!h.state().session.sound.playing);
    assert_eq!(asked.borrow().clone(), ["play trip.mp4", "pause"]);
    h.state_mut().run("file.open", json!({"path": "trip.mp4"}));
    h.run_steps(3);
    assert!(h.query_by_label("Play or Pause Video").is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A recorder that writes a few bytes and says how long it has recorded.
struct FakeRecorder {
    asked: std::rc::Rc<std::cell::RefCell<Vec<String>>>,
}

impl crate::record::Recorder for FakeRecorder {
    fn start(&mut self, file: &std::path::Path) -> Result<(), String> {
        std::fs::write(file, b"RIFF").map_err(|e| e.to_string())?;
        self.asked.borrow_mut().push("start".into());
        Ok(())
    }
    fn stop(&mut self) -> Result<(), String> {
        self.asked.borrow_mut().push("stop".into());
        Ok(())
    }
    fn captured(&mut self) -> pyrite_engine::recorder::Captured {
        pyrite_engine::recorder::Captured { seconds: 75.0, error: None }
    }
}

/// The audio recorder: the status bar shows the time while it records, a click there stops it
/// and the recording is embedded in the note. Without a recorder, the window says so.
#[test]
fn a_recording_shows_in_the_status_bar_and_lands_in_the_note() {
    let dir = temp_root().join(format!("pyrite-ui-record-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("Memo.md"), "Memo").unwrap();
    let mut s = Session::new(sample_document());
    s.access = pyrite_engine::FileAccess::Unrestricted;
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "Memo.md"})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    let mut h = harness(s);
    let asked = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    h.state_mut().recorder = Some(Box::new(FakeRecorder { asked: asked.clone() }));
    h.state_mut().run("audio.toggleRecording", json!({}));
    h.run_steps(3);
    assert!(h.state().session.recorder.recording);
    let label = h.get_by_label("Recording 1:15");
    let at = label.rect().center();
    tap(&mut h, at);
    h.run();
    assert!(!h.state().session.recorder.recording);
    assert_eq!(asked.borrow().clone(), ["start", "stop"]);
    let text = h.state().session.tab.doc.plain_text();
    assert!(text.starts_with("Memo![[Recording ") && text.ends_with(".wav]]"), "{text}");
    assert!(h.query_by_label("Recording 1:15").is_none(), "the status bar no longer says it");
    // Without a recorder: why it doesn't record.
    h.state_mut().recorder = None;
    h.state_mut().run("audio.toggleRecording", json!({}));
    h.run();
    assert!(!h.state().session.recorder.recording);
    assert_eq!(h.state().session.recorder.error.as_deref(), Some("This window can't record sound"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A sound embedded in a note shows its bar: its button plays and pauses it, a click on its
/// track moves through it; its tab has the same bar. Without a player, the bar says so.
#[test]
fn a_sound_in_a_note_plays_from_its_bar() {
    let dir = temp_root().join(format!("pyrite-ui-sound-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("memo.mp3"), b"ID3").unwrap();
    std::fs::write(dir.join("Talk.md"), "# Talk\n\n![[memo.mp3]]\n\nafter\n").unwrap();
    let mut s = Session::new(sample_document());
    s.access = pyrite_engine::FileAccess::Unrestricted;
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "Talk.md"})).unwrap();
    s.run("select.set", &json!({"anchor": {"block": 4, "off": 0}, "focus": {"block": 4, "off": 0}})).unwrap();
    let mut h = harness(s);
    let asked = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    h.state_mut().player = Some(Box::new(FakePlayer { asked: asked.clone() }));
    h.run();
    assert_eq!(h.state().editor.embeds_of(2).0.first().map(|x| x.0), Some("audio"));
    let bar = h.state().editor.embed_rect(2).expect("the bar");
    assert!(bar.width() <= crate::sound::MAX_WIDTH && (bar.height() - crate::sound::HEIGHT).abs() < 0.5);
    // The button, on the left.
    tap(&mut h, bar.left_center() + egui::vec2(24.0, 0.0));
    h.run_steps(3);
    assert!(h.state().session.sound.playing);
    assert_eq!(h.state().session.sound.duration, Some(40.0), "what the player hears");
    // Half way along the track: to the middle of the sound.
    let bar = h.state().editor.embed_rect(2).unwrap();
    tap(&mut h, egui::pos2(bar.right() - 20.0, bar.center().y));
    h.run_steps(3);
    tap(&mut h, bar.left_center() + egui::vec2(24.0, 0.0));
    h.run();
    assert!(!h.state().session.sound.playing);
    let asked: Vec<String> = asked.borrow().clone();
    assert_eq!(asked.first().map(String::as_str), Some("play memo.mp3 0"));
    assert!(asked.iter().any(|a| a.starts_with("seek ")), "{asked:?}");
    assert_eq!(asked.last().map(String::as_str), Some("pause"));
    // Its tab: the same bar.
    h.state_mut().run("file.open", json!({"path": "memo.mp3"}));
    h.run();
    assert!(h.query_by_label("Play or Pause Sound").is_some());
    // Without a player: why it doesn't play.
    h.state_mut().player = None;
    h.state_mut().run("embed.audio", json!({"action": "play"}));
    h.run();
    assert_eq!(h.state().session.sound.error.as_deref(), Some("This window can't play sounds"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A server on this machine answering every request with `body` (a PNG): what the internet
/// would serve, without leaving it. Its address.
fn picture_server(body: Vec<u8>) -> String {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming().take(4) {
            let Ok(mut stream) = stream else { continue };
            let mut buf = [0u8; 2048];
            let _ = stream.read(&mut buf);
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(&body);
        }
    });
    format!("http://{addr}")
}

/// A note with a picture from the internet: its address in its place and a banner asking
/// first; Show them loads it (from a server on this machine); the setting's Never keeps it out.
#[test]
fn a_picture_from_the_internet_loads_after_the_banner() {
    let dir = temp_root().join(format!("pyrite-ui-remote-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut png = Vec::new();
    image::RgbaImage::from_pixel(40, 20, image::Rgba([10, 120, 200, 255]))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    let server = picture_server(png);
    std::fs::write(dir.join("Web.md"), format!("# Web\n\n![]({server}/blue.png)\n\nafter\n")).unwrap();
    let mut s = Session::new(sample_document());
    s.access = pyrite_engine::FileAccess::Unrestricted;
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "Web.md"})).unwrap();
    s.run("select.set", &json!({"anchor": {"block": 4, "off": 0}, "focus": {"block": 4, "off": 0}})).unwrap();
    let mut h = harness(s);
    h.run();
    assert_eq!(h.state().editor.embeds_of(2).0.first().map(|x| x.0), Some("remote"), "its address, not loaded");
    h.get_by_label("Show them").click();
    h.run();
    assert!(h.query_by_label("Show them").is_none(), "the banner goes");
    // Fetched on another thread.
    for _ in 0..200 {
        if h.state().editor.embeds_of(2).0.first().map(|x| x.0) == Some("image") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
        h.step();
    }
    assert_eq!(h.state().editor.embeds_of(2).0.first().map(|x| x.0), Some("image"));
    // Never: not even the banner.
    h.state_mut().run("embed.setRemotePictures", json!({"value": "never"}));
    h.run();
    assert_eq!(h.state().editor.embeds_of(2).0.first().map(|x| x.0), Some("remote"));
    assert!(h.query_by_label("Show them").is_none());
    h.state_mut().run("embed.setRemotePictures", json!({"value": "ask"}));
    h.state_mut().session.remote_shown.clear();
    h.run();
    h.get_by_label("Always for this vault").click();
    h.run();
    assert_eq!(h.state().session.options.remote_pictures, pyrite_engine::remote::RemotePictures::Always);
    let _ = std::fs::remove_dir_all(&dir);
}
