//! Records draw commands in `ui.canvas` and animates at the refresh rate.

use std::time::Duration;

use cpui::{App, Color, Options, Rect, Sizing, Ui};

const BARS: usize = 48;

struct Waves {
    /// When the last frame was drawn, on the interface's clock.
    last: Option<Duration>,
    /// The average time between frames, in seconds.
    frame: f32,
    paused: bool,
}

impl App for Waves {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let now = ui.elapsed();
        if let Some(last) = self.last.replace(now) {
            let dt = (now - last).as_secs_f32();
            // A second pass of one frame has its time, and a pause is not a slow frame.
            if dt > 0.0 && dt < 0.25 {
                self.frame = self.frame * 0.9 + dt * 0.1;
            }
        }
        ui.row().w_fill().px(16).py(10).gap(12).children(|ui| {
            if ui.button(if self.paused { "Resume" } else { "Pause" }).clicked() {
                self.paused = !self.paused;
            }
            // The rate of the average time: averaging rates would overstate uneven frames.
            let fps = if self.paused { 0.0 } else { 1.0 / self.frame };
            ui.text(format_args!("{fps:.0} fps")).muted();
        });

        let t = now.as_secs_f32();
        ui.canvas(Sizing::FILL, Sizing::FILL).paint(|p| {
            let (w, h) = p.size();
            p.rect(Rect::new(0.0, 0.0, w, h), Color::hex(0x101418));
            p.opaque();
            let bar = w / BARS as f32;
            for i in 0..BARS {
                let phase = i as f32 * 0.35;
                let level = 0.5 + 0.45 * (t * 2.2 + phase).sin() * (t * 0.7 + phase * 0.5).cos();
                let hue = i as f32 / BARS as f32;
                let color = Color {
                    r: 0.25 + 0.6 * hue,
                    g: 0.55,
                    b: 0.95 - 0.5 * hue,
                    a: 1.0,
                };
                let height = level * h * 0.85;
                let rect = Rect::new(i as f32 * bar + 2.0, h - height, bar - 4.0, height);
                p.rounded(rect, 3.0, color);
            }
        });
        if !self.paused {
            ui.request_repaint();
        }
    }
}

fn main() -> Result<(), cpui::Error> {
    let options = Options::new("CPUI Canvas");
    cpui::run(
        options,
        Waves {
            last: None,
            frame: 1.0 / 60.0,
            paused: false,
        },
    )
}
