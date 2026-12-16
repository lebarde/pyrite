//! Something that comes in from an edge of the window and follows a finger (#35, the owner's
//! request of 2026-11-24): a phone's drawers, a menu's sheet. How much of it shows, from 0
//! (away) to 1 (all of it): held by a finger, where the finger puts it; let go, it ends shown
//! or away (as the finger flung it, else the nearer), then moves there by itself; opened or
//! closed by a button, it moves there too.

/// How long it takes to come in all the way, or to go, in seconds.
const DURATION: f32 = 0.2;
/// How fast a finger must fling it (its whole size a second) to send it the way it went,
/// whatever it shows.
const FLING: f32 = 1.5;

#[derive(Default)]
pub(crate) struct Slide {
    shown: f32,
    held: bool,
}

impl Slide {
    /// Held by a finger, `share` of it showing.
    pub fn hold(&mut self, share: f32) {
        self.shown = share.clamp(0.0, 1.0);
        self.held = true;
    }

    /// Let go at `speed` (its size a second, toward showing positive): whether it ends shown.
    pub fn let_go(&mut self, speed: f32) -> bool {
        self.held = false;
        if speed.abs() >= FLING { speed > 0.0 } else { self.shown >= 0.5 }
    }

    /// Whether any of it shows (held, moving, or all in).
    pub fn showing(&self) -> bool {
        self.shown > 0.0
    }

    /// No finger holds it any more (it went elsewhere): it goes where `shown` says.
    pub fn free(&mut self) {
        self.held = false;
    }

    /// This frame's share showing: held, where the finger put it; else a step toward `shown`
    /// (the next frame asked for while it moves).
    pub fn frame(&mut self, ctx: &egui::Context, shown: bool) -> f32 {
        if !self.held {
            let target = if shown { 1.0 } else { 0.0 };
            let step = ctx.input(|i| i.stable_dt) / DURATION;
            self.shown =
                if self.shown < target { (self.shown + step).min(target) } else { (self.shown - step).max(target) };
            if self.shown != target {
                ctx.request_repaint();
            }
        }
        self.shown
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn let_go_it_ends_where_it_was_flung_else_the_nearer() {
        let mut s = Slide::default();
        s.hold(0.3);
        assert!(!s.let_go(0.0), "nearer away");
        s.hold(0.3);
        assert!(s.let_go(2.0), "flung in");
        s.hold(0.8);
        assert!(s.let_go(0.5), "nearer shown");
        s.hold(0.8);
        assert!(!s.let_go(-2.0), "flung away");
    }

    #[test]
    fn it_moves_toward_where_it_goes() {
        let ctx = egui::Context::default();
        let mut s = Slide::default();
        let mut seen = Vec::new();
        for _ in 0..30 {
            let mut out = ctx.run_ui(egui::RawInput { predicted_dt: 0.05, ..Default::default() }, |ui| {
                seen.push(s.frame(ui.ctx(), true));
            });
            out.textures_delta.clear();
        }
        assert!(seen.first().is_some_and(|f| *f > 0.0 && *f < 1.0), "{seen:?}");
        assert!(seen.windows(2).all(|w| w[0] <= w[1]));
        assert_eq!(seen.last(), Some(&1.0));
        s.hold(0.4);
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| assert_eq!(s.frame(ui.ctx(), true), 0.4, "held"));
        out.textures_delta.clear();
    }
}
