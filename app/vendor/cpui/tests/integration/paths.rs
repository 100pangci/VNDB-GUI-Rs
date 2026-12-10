//! Paths a canvas fills and strokes.

use cpui::{App, Color, Context, FillRule, Offscreen, Path, StrokeStyle, Theme, Ui};

struct Shapes {
    rule: FillRule,
    dash_offset: f32,
    path: Path,
}

impl App for Shapes {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let (path, rule, offset) = (&mut self.path, self.rule, self.dash_offset);
        ui.canvas(120, 60).paint(|p| {
            // A square in a square, both clockwise.
            path.clear();
            for (a, b) in [(5.0, 55.0), (20.0, 40.0)] {
                path.move_to(a, a).line_to(b, a).line_to(b, b).line_to(a, b).close();
            }
            p.fill_path(path, rule, Color::hex(0x2563eb));
            path.clear();
            path.move_to(70.0, 30.0).line_to(118.0, 30.0);
            let dashes = [12.0, 12.0];
            let style = StrokeStyle::new(4.0).dash(&dashes, offset);
            p.stroke_path(path, style, Color::hex(0xdc2626));
        });
    }
}

#[test]
fn canvas_paths_fill_by_rule_and_stroke_dashed() {
    let mut target = Offscreen::new(120.0, 60.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::light());
    let mut app = Shapes {
        rule: FillRule::NonZero,
        dash_offset: 0.0,
        path: Path::new(),
    };
    let (blue, red) = (0xff25_63eb, 0xffdc_2626);
    let at = |target: &Offscreen, x: u32, y: u32| {
        let snap = target.snapshot();
        snap.pixels[(y * snap.width + x) as usize]
    };
    ctx.frame(&mut target, &mut app);
    let background = at(&target, 1, 1);
    // The inner square is filled; the first dash covers x 70–82, the first gap x 82–94.
    let probes = [(10, 30), (30, 30), (76, 30), (88, 30)];
    let drawn = probes.map(|(x, y)| at(&target, x, y));
    assert_eq!(drawn, [blue, blue, red, background]);
    assert_eq!(ctx.frame(&mut target, &mut app).damaged, 0.0);

    // Even-odd leaves a hole, and moved dashes trade places with their gaps.
    (app.rule, app.dash_offset) = (FillRule::EvenOdd, 12.0);
    assert!(ctx.frame(&mut target, &mut app).damaged > 0.0);
    let drawn = probes.map(|(x, y)| at(&target, x, y));
    assert_eq!(drawn, [blue, background, background, red]);
}
