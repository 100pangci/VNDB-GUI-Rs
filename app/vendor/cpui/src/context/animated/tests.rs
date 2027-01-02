//! Tests for frames that leave `ui` out.

use crate::{App, Color, Context, Frame, FrameOutput, Offscreen, Rect, Sizing, Theme, Ui};

#[derive(Default)]
struct Meter {
    runs: u32,
    level: u8,
    repaint: bool,
}

impl App for Meter {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.runs += 1;
        if self.repaint {
            ui.request_repaint();
        }
        ui.custom_area(0, Sizing::FILL, 20).animated();
    }

    fn paint(&mut self, _tag: u32, frame: &mut Frame<'_>, rect: Rect) {
        frame.rect(rect, Color::hex(u32::from(self.level) << 16));
    }
}

struct Window {
    target: Offscreen,
    ctx: Context,
    app: Meter,
}

impl Window {
    fn new(app: Meter) -> Window {
        let target = Offscreen::new(100.0, 100.0, 1.0).unwrap();
        let mut window = Window {
            target,
            ctx: Context::new(Theme::light()),
            app,
        };
        window.frame(false);
        window.frame(false);
        window
    }

    fn frame(&mut self, ticked: bool) -> FrameOutput {
        self.ctx.ticked = ticked;
        self.ctx.frame(&mut self.target, &mut self.app)
    }

    /// The red of the pixel at the top left.
    fn red(&self) -> u8 {
        (self.target.snapshot().pixels[0] >> 16) as u8
    }
}

#[test]
fn a_tick_paints_the_animated_area_without_ui() {
    let mut window = Window::new(Meter::default());
    let runs = window.app.runs;
    for level in [40, 80, 120] {
        window.app.level = level;
        let output = window.frame(true);
        assert!(output.drawn && output.repaint);
        assert_eq!(window.red(), level);
    }
    assert_eq!(window.app.runs, runs);
    // Anything else that asked for a frame runs `ui`.
    window.frame(false);
    assert!(window.app.runs > runs);
}

#[test]
fn ui_runs_while_anything_else_animates_or_is_held() {
    let mut window = Window::new(Meter {
        repaint: true,
        ..Meter::default()
    });
    let runs = window.app.runs;
    window.frame(true);
    assert!(window.app.runs > runs);

    window.app.repaint = false;
    window.frame(false);
    window.ctx.input.down = true;
    let runs = window.app.runs;
    window.frame(true);
    assert!(window.app.runs > runs);
}
