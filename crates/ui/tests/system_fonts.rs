//! A font of the system, from the settings to the screen (#5). The list of the system's fonts
//! is read once per process, and a test must not depend on the machine's fonts: this test runs
//! itself again in a process whose system fonts are a folder of its own (`PYRITE_FONT_DIRS`).

use std::path::Path;
use std::process::Command;
use std::sync::Arc;

use egui::{Color32, FontFamily, FontId};
use pyrite_engine::Session;
use pyrite_engine::model::Document;
use pyrite_engine::style::{ComputedStyle, Theme};
use pyrite_ui::look::{Look, install_fonts};
use serde_json::json;

const FAMILY: &str = "STIX Two Math";

#[test]
fn a_system_font_is_listed_read_and_shown() {
    let dir = std::env::temp_dir().join(format!("pyrite-system-fonts-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/fonts");
    for name in ["STIXTwoMath-Regular.otf", "LibertinusSans-Bold.otf"] {
        std::fs::copy(assets.join(name), dir.join(name)).unwrap();
    }
    std::fs::write(dir.join("broken.ttf"), "not a font").unwrap();
    let status = Command::new(std::env::current_exe().unwrap())
        .args(["with_fonts_of_this_test", "--exact", "--ignored", "--nocapture"])
        .env("PYRITE_FONT_DIRS", &dir)
        .status()
        .unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(status.success());
}

/// A frame of `ctx`.
fn frame(ctx: &egui::Context, mut run: impl FnMut(&egui::Context)) {
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| run(ui.ctx()));
    // (No painter takes the glyphs here.)
    output.textures_delta.clear();
}

fn width(ctx: &egui::Context, font: FontId) -> f32 {
    ctx.fonts_mut(|f| f.layout_no_wrap("Hamburgefonstiv".to_string(), font, Color32::WHITE).size().x)
}

/// Run by the test above, in its process.
#[test]
#[ignore = "run by a_system_font_is_listed_read_and_shown"]
fn with_fonts_of_this_test() {
    // Listed for agents and in the settings.
    let mut s = Session::new(Document::new());
    let listed = s.run("appearance.systemFonts", &json!({})).unwrap();
    assert!(listed["families"].as_array().unwrap().iter().any(|f| f == FAMILY), "{listed}");
    let only_bold = pyrite_engine::system_fonts::family("Libertinus Sans").unwrap();
    assert_eq!(only_bold.closest(0), Some(1), "a family without a regular face: the one it has");

    // Named by the settings: installed, then used from the next frame on.
    let ctx = egui::Context::default();
    let mut look = Look::new(Arc::new(Theme::default()));
    look.fonts_ready = true;
    frame(&ctx, install_fonts);
    let style =
        ComputedStyle { font_family: vec![FAMILY.into(), "sans-serif".into()], font_size: 16.0, ..Default::default() };
    let bundled = look.font(&style);
    assert_eq!(bundled.family, FontFamily::Name("sans".into()), "not installed: the generic family after it");
    let before = look.fonts_key();
    frame(&ctx, |c| look.sync_fonts(c, &[FAMILY]));
    assert_eq!(look.font(&style), bundled, "egui takes it at the next frame");
    frame(&ctx, |c| look.sync_fonts(c, &[FAMILY]));
    let chosen = look.font(&style);
    assert_eq!(chosen.family, FontFamily::Name(format!("system-{FAMILY}-0-style").into()));
    assert_ne!(look.fonts_key(), before, "laid-out text is laid out again");
    frame(&ctx, |c| {
        look.sync_fonts(c, &[FAMILY]);
        assert_ne!(width(c, chosen.clone()), width(c, bundled.clone()), "it shows in the font");
        // (A bold it doesn't have: its regular face, so no panic and the same width.)
        let bold = look.font(&ComputedStyle { font_weight: 700, ..style.clone() });
        assert_eq!(width(c, bold), width(c, chosen.clone()));
    });

    // A family the system lacks: back to what comes after it.
    frame(&ctx, |c| look.sync_fonts(c, &["Nowhere"]));
    frame(&ctx, |c| look.sync_fonts(c, &["Nowhere"]));
    assert_eq!(look.font(&style), bundled);
}
