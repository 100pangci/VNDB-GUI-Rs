//! Partial redraws over rotating buffers match full redraws pixel for pixel.

use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::common::rect_center;
use cpui::{
    App, Bitmap, Color, Context, Edges, Frame, FrameOutput, Gradient, IconName, Offscreen, Rect,
    Sizing, Style, Theme, Ui,
};

#[test]
fn rebuilding_a_bitmap_from_reused_pixels_repaints_it() {
    struct Picture {
        pixels: Arc<[u8]>,
        red: u8,
    }

    impl App for Picture {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            // The previous frame's Bitmap has been dropped by the time this runs.
            Arc::get_mut(&mut self.pixels).unwrap()[0] = self.red;
            let bitmap = Bitmap::from_rgba(1, 1, self.pixels.clone()).unwrap();
            ui.image(&bitmap).size(16, 16);
        }
    }

    let mut target = Offscreen::new(64.0, 64.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::light());
    let mut app = Picture {
        pixels: Arc::from([0, 0, 255, 255]),
        red: 0,
    };
    let pixel = |target: &Offscreen| target.snapshot().pixels[8 * 64 + 8] & 0x00ff_ffff;
    ctx.frame(&mut target, &mut app);
    assert_eq!(pixel(&target), 0x0000ff);
    app.red = 255;
    ctx.frame(&mut target, &mut app);
    assert_eq!(pixel(&target), 0xff00ff);
}

#[derive(Default)]
struct Scene {
    count: u32,
    agree: bool,
    name: String,
    level: u64,
    button: Rect,
    input: Rect,
    check: Rect,
}

impl App for Scene {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let muted = ui.theme().muted_foreground;
        ui.container(Style::column().p(16.0).gap(10.0).w_fill()).children(|ui| {
            ui.heading("局部重画");
            ui.text(format_args!("点了 {} 次，等级 {}", self.count, self.level))
                .text_color(muted);
            ui.row().gap(8).children(|ui| {
                let r = ui.button(format_args!("点击 {}", self.count)).response();
                self.button = r.rect();
                if r.clicked() {
                    self.count += 1;
                    self.level += 1;
                }
                self.check = ui.checkbox(&mut self.agree, "同意").response().rect();
                // A gradient and a dashed border with per-corner radii, which the checkbox turns.
                let tone = Color::hex(if self.agree { 0x16a34a } else { 0x2563eb });
                let fade = Gradient::linear(90.0, tone, tone.alpha(0.0));
                ui.row().size(60, 24).rounded(8).rounded_br(0).bg_gradient(fade);
                let dashed = ui.row().size(60, 24).rounded(6).border(1, muted);
                dashed.when(self.agree, |row| row.border_dashed());
            });
            self.input = ui.text_input(&mut self.name).placeholder("输入文字").response().rect();
            ui.custom_area(1, Sizing::Fixed(120.0), Sizing::Fixed(40.0))
                .opaque()
                .revision(self.level);
        });
        ui.list(500).row_height(22.0).style(Style::column().fill()).show(|ui, i| {
            let bg = if i % 2 == 0 {
                Color::hex(0xf0f3f6)
            } else {
                Color::hex(0xffffff)
            };
            ui.container(Style::row().fill().bg(bg)).children(|ui| {
                ui.text(format_args!("第 {i} 行"));
            });
        });
    }

    fn paint(&mut self, _key: u32, frame: &mut Frame<'_>, rect: Rect) {
        frame.rect(rect, Color::hex(0x202830));
        let w = rect.w * (self.level % 10 + 1) as f32 / 10.0;
        frame.rounded(
            Rect::new(rect.x + 4.0, rect.y + 8.0, w - 8.0, rect.h - 16.0),
            4.0,
            Color::hex(0x3574f0),
        );
    }
}

/// `partial` redraws parts of three rotating buffers; `full` redraws every frame.
struct Pair {
    partial: (Offscreen, Context, Scene),
    full: (Offscreen, Context, Scene),
    frame: usize,
    /// Shared 16.7 ms clock, so motion matches.
    start: std::time::Instant,
    /// Whether the targets keep alpha, which the frame compared must show.
    transparent: bool,
}

impl Pair {
    fn new(target: fn() -> Offscreen, transparent: bool) -> Pair {
        Pair {
            partial: (
                target().with_buffers(3),
                Context::new(Theme::light()),
                Scene::default(),
            ),
            full: (target(), Context::new(Theme::light()), Scene::default()),
            frame: 0,
            start: std::time::Instant::now(),
            transparent,
        }
    }

    /// Feeds both sides `input`, compares a frame and returns the partial side's output.
    fn step(&mut self, input: impl Fn(&mut Context)) -> FrameOutput {
        self.frame += 1;
        let time = Some(self.start + std::time::Duration::from_micros(16_667 * self.frame as u64));
        let (r, ctx, app) = &mut self.partial;
        ctx.input.time = time;
        input(ctx);
        let out = ctx.frame(r, app);
        let (fr, fctx, fapp) = &mut self.full;
        fctx.input.time = time;
        input(fctx);
        fr.invalidate();
        fctx.frame(fr, fapp);

        let (a, b) = (r.snapshot(), fr.snapshot());
        if self.transparent && self.frame == 1 {
            // Otherwise both sides could be opaque and still match: the run would prove nothing
            // about the path that keeps alpha.
            assert!(
                a.pixels.iter().any(|pixel| pixel >> 24 == 0),
                "a target that keeps alpha leaves pixels clear"
            );
            assert!(
                b.pixels.iter().any(|pixel| pixel >> 24 == 0),
                "a target that keeps alpha leaves pixels clear"
            );
        }
        let diff: Vec<usize> =
            (0..a.pixels.len()).filter(|&i| a.pixels[i] != b.pixels[i]).collect();
        if let (Some(&first), Some(&last)) = (diff.first(), diff.last()) {
            let w = a.width as usize;
            panic!(
                "frame {} has {} differing pixels, from ({}, {}) to ({}, {})",
                self.frame,
                diff.len(),
                first % w,
                first / w,
                last % w,
                last / w
            );
        }
        out
    }

    fn scene(&self) -> &Scene {
        &self.partial.2
    }
}

#[test]
fn partial_frames_match_full_frames() {
    exercise(&mut Pair::new(
        || Offscreen::new(480.0, 360.0, 2.0).unwrap(),
        false,
    ));
}

/// A frame that keeps alpha redraws only what changed too, and its alpha stays recovered.
#[test]
fn transparent_partial_frames_match_full_frames() {
    exercise(&mut Pair::new(
        || Offscreen::new_transparent(480.0, 360.0, 2.0).unwrap(),
        true,
    ));
}

fn exercise(p: &mut Pair) {
    let window = 480.0 * 360.0;
    for _ in 0..3 {
        p.step(|_| {});
    }

    let idle = p.step(|_| {});
    assert_eq!(idle.damaged, 0.0);

    let at = rect_center(p.scene().button);
    let hover = p.step(|c| c.input.pointer = Some(at));
    assert!(
        hover.damaged > 0.0 && hover.damaged < window * 0.05,
        "hover repainted {}",
        hover.damaged
    );

    p.step(|c| c.input.pressed = true);
    p.step(|c| c.input.released = true);
    assert_eq!(p.scene().count, 1);
    for _ in 0..3 {
        p.step(|_| {});
    }

    let at = rect_center(p.scene().check);
    p.step(|c| (c.input.pointer, c.input.pressed) = (Some(at), true));
    p.step(|c| c.input.released = true);
    assert!(p.scene().agree);
    let at = rect_center(p.scene().input);
    p.step(|c| (c.input.pointer, c.input.pressed) = (Some(at), true));
    p.step(|c| c.input.released = true);
    p.step(|c| c.input.text.push_str("你好 CPUI"));
    p.step(|c| c.input.preedit = "shi'jie".into());
    p.step(|c| c.input.preedit.clear());
    p.step(|c| c.input.keys.push(cpui::Key::Backspace));
    assert_eq!(p.scene().name, "你好 CPU");

    // Scroll far, then wait for every buffer to catch up.
    let at = (240.0, 330.0);
    for dy in [37.0, 210.0, -15.0, 1000.0, 3.0] {
        p.step(|c| (c.input.pointer, c.input.scroll) = (Some(at), dy));
    }
    for _ in 0..4 {
        p.step(|_| {});
    }

    p.step(|c| c.input.pointer = Some((470.0, 5.0)));
    p.step(|c| c.set_theme(Theme::dark()));
    p.step(|_| {});
    p.step(|c| c.set_theme(Theme::light()));
    for _ in 0..4 {
        p.step(|_| {});
    }
}

/// Wrapped text squeezed shorter than its lines leaves no stale lines behind.
#[test]
fn text_overflowing_its_squeezed_box_is_fully_redrawn() {
    struct Squeezed {
        text: &'static str,
    }
    impl App for Squeezed {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.container(Style::column().p(10)).children(|ui| {
                ui.container(Style::row().w(120).h(20).items_stretch()).children(|ui| {
                    ui.text(self.text);
                });
            });
        }
    }
    let first = "aaaa bbbb cccc dddd eeee ffff gggg";
    let second = "zzzz yyyy xxxx wwww vvvv uuuu tttt";
    let theme = Theme {
        motion: 0.0,
        ..Theme::light()
    };
    let mut partial = Offscreen::new(200.0, 120.0, 1.0).unwrap();
    let mut ctx = Context::new(theme);
    let mut app = Squeezed { text: first };
    ctx.frame(&mut partial, &mut app);
    ctx.frame(&mut partial, &mut app);
    app.text = second;
    ctx.frame(&mut partial, &mut app);

    let mut full = Offscreen::new(200.0, 120.0, 1.0).unwrap();
    let mut fresh = Context::new(theme);
    fresh.frame(&mut full, &mut Squeezed { text: second });
    let (a, b) = (partial.snapshot(), full.snapshot());
    let differ = a.pixels.iter().zip(&b.pixels).filter(|(x, y)| x != y).count();
    assert_eq!(differ, 0, "partial repaint left {differ} stale pixels");
}

/// Glyphs taller than their lines leave nothing behind when the text changes.
#[test]
fn text_taller_than_its_lines_is_fully_redrawn() {
    struct Tight(Color);
    impl App for Tight {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.column().p(20).children(|ui| {
                ui.text("Ågjpqy").text_size(28).line_height(8).text_color(self.0);
            });
        }
    }
    let mut twins = Twins::new(|| Tight(Color::hex(0x111111)), (480.0, 360.0), 1.0, 1);
    twins.step(|_| {});
    twins.each(|_, app| app.0 = Color::hex(0x2563eb));
    twins.step(|_| {});
}

/// Two copies of an application given the same input: one drawn with partial redraws into
/// rotating buffers, the other redrawn whole every frame.
struct Twins<A> {
    partial: (Offscreen, Context, A),
    full: (Offscreen, Context, A),
    start: Instant,
    ms: u64,
}

impl<A: App> Twins<A> {
    fn new(app: impl Fn() -> A, (w, h): (f32, f32), scale: f32, buffers: usize) -> Self {
        let offscreen = || Offscreen::new(w, h, scale).unwrap();
        let context = || Context::new(Theme::light());
        Twins {
            partial: (offscreen().with_buffers(buffers), context(), app()),
            full: (offscreen(), context(), app()),
            start: Instant::now(),
            ms: 0,
        }
    }

    fn each(&mut self, f: impl Fn(&mut Context, &mut A)) {
        f(&mut self.partial.1, &mut self.partial.2);
        f(&mut self.full.1, &mut self.full.2);
    }

    /// Draws both 16 ms after the last frame, after `input`, and asserts that they match.
    fn step(&mut self, input: impl Fn(&mut Context)) -> FrameOutput {
        self.ms += 16;
        let time = Some(self.start + Duration::from_millis(self.ms));
        self.each(|ctx, _| {
            ctx.input.time = time;
            input(ctx);
        });
        let (renderer, ctx, app) = &mut self.partial;
        let out = ctx.frame(renderer, app);
        let (renderer, ctx, app) = &mut self.full;
        renderer.invalidate();
        ctx.frame(renderer, app);
        let (a, b) = (self.partial.0.snapshot(), self.full.0.snapshot());
        let differ = a.pixels.iter().zip(&b.pixels).filter(|(x, y)| x != y).count();
        assert_eq!(differ, 0, "{differ} stale pixels at {} ms", self.ms);
        out
    }

    /// Drags a finger at `at` by `dy`.
    fn drag(&mut self, at: (f32, f32), dy: f32) -> FrameOutput {
        self.step(|c| {
            (c.input.pointer, c.input.scroll) = (Some(at), dy);
            (c.input.touch_scroll, c.input.down) = (true, true);
        })
    }

    /// Lifts the finger and lets the fling run out.
    fn lift(&mut self) {
        self.step(|c| (c.input.released, c.input.down) = (true, false));
        for _ in 0..40 {
            self.step(|c| c.input.pointer = None);
        }
    }

    /// Scrolls the wheel by each of `steps` at `at`, then moves the pointer away.
    fn wheel(&mut self, at: (f32, f32), steps: &[f32]) {
        for &dy in steps {
            self.step(|c| (c.input.pointer, c.input.scroll) = (Some(at), dy));
        }
        for _ in 0..6 {
            self.step(|c| c.input.pointer = None);
        }
    }
}

/// Cards with shadows, which cost more to draw again than to copy, one of them changing.
#[derive(Default)]
struct Feed {
    tick: u32,
    on: bool,
    toggle: Rect,
}

impl App for Feed {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.row().w_fill().h(36).px(12).bg(Color::hex(0xf3f4f6)).children(|ui| {
            ui.text("动态 Feed");
        });
        // Tags, scrolled sideways.
        ui.scroll().flex_row().w_fill().h(64).p(8).gap(8).children(|ui| {
            for k in 0..12 {
                let tag = ui.row().w(96).h(40).px(8).bg_surface().rounded_md();
                tag.shadow_sm().children(|ui| {
                    ui.text(format_args!("标签 {k}"));
                });
            }
        });
        ui.scroll().fill().children(|ui| {
            ui.column().w_fill().p(12).gap(10).children(|ui| {
                for i in 0..18 {
                    // Sixths of a pixel put edges and text on half physical pixels at 3×.
                    let pad = 10.0 + (i % 5) as f32 / 6.0;
                    let card = ui.column().w_fill().p(pad).gap(4).bg_surface().rounded_md();
                    card.shadow_sm().children(|ui| {
                        ui.heading(format_args!("卡片 Card {i}"));
                        if i == 2 {
                            ui.text(format_args!("Tick {}", self.tick));
                        } else {
                            ui.text("中文测试内容");
                        }
                        if i % 3 == 0 {
                            ui.button(format_args!("Action {i}"));
                        }
                        if i == 1 {
                            self.toggle = ui.switch(&mut self.on, "开关").response().rect();
                        }
                    });
                }
                ui.scroll().w_fill().h(90).children(|ui| {
                    for j in 0..12 {
                        ui.text(format_args!("Nested 嵌套 {j}"));
                    }
                });
            });
        });
    }
}

/// A custom area with a revision, and a square elsewhere that may reach into it.
struct Chart {
    square: (f32, f32),
    revision: u32,
    painted: usize,
}

impl App for Chart {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let (x, y) = self.square;
        let square = Style::default().absolute().left(x).top(y).size(8, 8);
        ui.container(Style::stack().fill()).children(|ui| {
            ui.custom_area(0, 60, 40).revision(self.revision.into());
            ui.container(square.bg(Color::hex(0x28538b))).children(|_| {});
        });
    }

    fn paint(&mut self, _tag: u32, frame: &mut Frame<'_>, rect: Rect) {
        self.painted += 1;
        frame.rect(rect, Color::hex(0x438af2 + self.revision));
    }
}

#[test]
fn custom_paint_runs_only_for_what_is_redrawn() {
    let (apart, into) = ((150.0, 70.0), (56.0, 36.0));
    let chart = || Chart {
        square: (120.0, 20.0),
        revision: 0,
        painted: 0,
    };
    let mut t = Twins::new(chart, (200.0, 100.0), 1.25, 1);
    t.step(|_| {});
    // A change elsewhere, one reaching into the area and leaving it, and the area's own.
    for (square, revision, painted) in [(apart, 0, 0), (into, 0, 1), (apart, 0, 1), (apart, 1, 1)] {
        t.each(|_, app| (app.square, app.revision, app.painted) = (square, revision, 0));
        t.step(|_| {});
        assert_eq!(t.partial.2.painted, painted, "{square:?} {revision}");
    }
}

#[test]
fn scrolled_content_matches_full_frames() {
    let (w, h) = (360.0, 520.0);
    // A top inset of a fraction of a pixel puts the edges of the scroll areas inside pixels.
    let scales = [(1.0, 0.0), (2.0, 0.0), (2.0, 0.25), (1.5, 0.4), (3.0, 0.0)];
    for (scale, top) in scales {
        for buffers in 1..=3 {
            let mut twins = Twins::new(Feed::default, (w, h), scale, buffers);
            twins.each(|ctx, _| {
                ctx.set_insets(Edges {
                    top,
                    ..Edges::default()
                })
            });
            for _ in 0..=buffers {
                twins.step(|_| {});
            }
            // Pixels are copied at any scale, whatever the edges of the scroll areas.
            for dx in [30.0, 45.0, -20.0, 60.0] {
                let at = Some((180.0, 70.0));
                let damaged =
                    twins.step(|c| (c.input.pointer, c.input.scroll_x) = (at, dx)).damaged;
                assert!(damaged < w * 64.0 / 2.0, "{scale}× {buffers}: {damaged}");
            }
            // Drag the switch just above the area, under the 36 high bar and the 64 high tags:
            // the knob's shadow still reaches into it.
            let dy = twins.partial.2.toggle.bottom() - (100.0 + top) + 0.5 / scale;
            twins.drag((180.0, 300.0), dy);
            for dy in [18.0, 23.4, 41.7, -12.1, -35.6, 55.0, -28.0, 28.0] {
                twins.each(|_, app| app.tick += 1);
                let damaged = twins.drag((180.0, 300.0), dy).damaged;
                assert!(damaged < w * h * 0.45, "{scale}× {buffers}: {damaged}");
            }
            twins.lift();
            twins.wheel((120.0, 260.0), &[24.0, 30.0, -26.0, -18.0, 40.0]);
        }
    }
}

#[test]
fn a_virtual_list_keeps_copying_across_rows() {
    struct Rows;
    impl App for Rows {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.row().w_fill().h(32).px(12).children(|ui| {
                ui.text("Header");
            });
            ui.list(1000).row_height(28.7).fill().show(|ui, i| {
                ui.row().fill().px(12).bg_surface().shadow_sm().children(|ui| {
                    ui.text(format_args!("第 {i} 行 Row"));
                });
            });
            ui.row().w_fill().h(24).px(12).children(|ui| {
                ui.text("Footer");
            });
        }
    }

    let (w, h) = (480.0, 360.0);
    for buffers in 1..=3 {
        let mut twins = Twins::new(|| Rows, (w, h), 2.0, buffers);
        for _ in 0..=buffers {
            twins.step(|_| {});
        }
        // Far down, the rows lay out below a spacer of many rows. Each crossing of a row adds and
        // drops rows at the ends, and moves the others by rounding error.
        twins.step(|c| (c.input.pointer, c.input.scroll) = (Some((240.0, 180.0)), 700.0));
        for dy in [7.0, 7.0, 7.0, 7.0, 14.0, 35.0, -7.0, -28.0, -14.0] {
            let out =
                twins.step(|c| (c.input.pointer, c.input.scroll) = (Some((240.0, 180.0)), dy));
            assert!(
                out.damaged < w * h * 0.45,
                "{buffers} by {dy}: {}",
                out.damaged
            );
        }
    }
}

#[test]
fn an_area_scrolling_both_ways_copies_diagonally() {
    struct Grid;
    impl App for Grid {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.scroll().both_axes().fill().p(8).gap(8).children(|ui| {
                for row in 0..30 {
                    ui.row().gap(8).children(|ui| {
                        for column in 0..12 {
                            let card = ui.row().w(90).h(40).p(6).bg_surface().shadow_sm();
                            card.children(|ui| {
                                ui.text(format_args!("{row}:{column}"));
                            });
                        }
                    });
                }
            });
        }
    }
    let (w, h) = (360.0, 280.0);
    for scale in [1.0, 2.0, 1.5] {
        let mut twins = Twins::new(|| Grid, (w, h), scale, 2);
        for _ in 0..=2 {
            twins.step(|_| {});
        }
        for (dx, dy) in [(13.0, 7.0), (-5.0, 21.0), (40.0, -9.0), (7.5, 7.5)] {
            let at = Some((180.0, 140.0));
            let out =
                twins.step(|c| (c.input.pointer, c.input.scroll_x, c.input.scroll) = (at, dx, dy));
            assert!(
                out.damaged < w * h / 2.0,
                "{scale}× by {dx}, {dy}: {}",
                out.damaged
            );
        }
    }
}

#[test]
fn content_on_half_pixels_scrolls_past_the_window_top_as_drawn_again() {
    // Quarters of logical pixels put edges and icons on half physical pixels at 2×.
    struct Quarters;
    impl App for Quarters {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.scroll().fill().children(|ui| {
                ui.column().w_fill().p(1.25).gap(0.75).children(|ui| {
                    for i in 0..40 {
                        let card = ui.row().w_fill().p(1.25).gap(4).bg_surface();
                        card.rounded_md().shadow_sm().children(|ui| {
                            ui.icon(IconName::File);
                            ui.text(format_args!("Row {i} crosses the top of the window"));
                        });
                    }
                });
            });
        }
    }
    let (w, h) = (320.0, 480.0);
    for buffers in 1..=3 {
        let mut twins = Twins::new(|| Quarters, (w, h), 2.0, buffers);
        for _ in 0..=buffers {
            twins.step(|_| {});
        }
        // Three physical pixels at a time: each row crosses the top in view, and is copied.
        for _ in 0..32 {
            let damaged = twins.drag((160.0, 240.0), 1.5).damaged;
            assert!(damaged < w * h / 10.0, "{buffers}: {damaged}");
        }
        twins.lift();
    }
}
