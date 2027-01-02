//! Frames that only paint the animated areas again, without running `ui`.

use std::time::{Duration, Instant};

use cpui_render::Renderer;

use super::{Context, FrameOutput, FrameTiming};
use crate::app::App;
use crate::paint::paint;

impl Context {
    /// Whether a frame asked for by the animation clock can leave `ui` out: nothing but animated
    /// areas asks for it, and what was last drawn still stands.
    pub(super) fn only_animates(&self, renderer: &Renderer) -> bool {
        self.current
            && !self.repaint
            && !self.redraws_all(renderer)
            // Popup windows are drawn from a run of `ui`.
            && self.detached.is_empty()
            // A held button may act without asking for frames.
            && !self.input.down
            && !self.input.middle_down
            && !self.contacts.has_events()
            && self.animates()
    }

    /// Paints the animated areas, and what is over and under them, as `ui` last declared them.
    pub(super) fn draw_animated<A: App>(
        &mut self,
        renderer: &mut Renderer,
        app: &mut A,
        app_frame: bool,
    ) -> FrameOutput {
        let start = self.timing.then(Instant::now);
        self.sync_renderer(renderer);
        // The renderer takes these with each frame it draws.
        self.declare_hints(renderer);
        let damaged = self.declare_animated(renderer);
        let painted = self.timing.then(Instant::now);
        let drawn = renderer.draw_frame(app_frame, |frame| paint(self, frame, app));
        if let (Some(start), Some(painted)) = (start, painted) {
            self.keep_timing(FrameTiming {
                input: Duration::ZERO,
                layout: Duration::ZERO,
                paint: painted.elapsed(),
                total: start.elapsed(),
            });
        }
        // The input is left for the next run of `ui`.
        self.output(renderer, drawn, None, damaged)
    }
}

#[cfg(test)]
mod tests;
