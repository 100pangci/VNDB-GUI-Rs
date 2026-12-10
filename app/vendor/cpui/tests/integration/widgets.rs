//! Sliders, tabs, progress bars, bitmaps and bitmap icons.

use crate::common::Driver;
use cpui::accesskit::Role;
use cpui::{App, Bitmap, Context, Key, Offscreen, Rect, Style, Theme, Ui};

#[derive(Default)]
struct Controls {
    value: f64,
    slider: Rect,
    changed: u32,
    tab: usize,
    tabs: Rect,
    tab_changes: u32,
    progress: f64,
    bar: Rect,
    bitmap: Option<Bitmap>,
}

impl App for Controls {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.container(Style::column().p(20).gap(16).w(300)).children(|ui| {
            let r = ui.slider(&mut self.value, 0.0..=10.0).step(1.0).response();
            self.slider = r.rect();
            self.changed += u32::from(r.changed());
            let tabs = [(0, "概览"), (1, "设置"), (2, "关于")];
            let r = ui.tabs(&mut self.tab, &tabs).response();
            self.tabs = r.rect();
            self.tab_changes += u32::from(r.changed());
            self.bar = ui.progress(self.progress).response().rect();
            if let Some(bitmap) = &self.bitmap {
                ui.image(bitmap).size(4, 2);
            }
        });
    }
}

fn setup(app: Controls) -> (Offscreen, Context, Controls) {
    let (mut r, mut ctx, mut app) = (
        Offscreen::new(400.0, 300.0, 1.0).unwrap(),
        Context::new(Theme::light()),
        app,
    );
    ctx.frame(&mut r, &mut app);
    ctx.frame(&mut r, &mut app);
    (r, ctx, app)
}

#[test]
fn sliders_follow_the_pointer_and_snap_to_steps() {
    let (mut r, mut ctx, mut app) = setup(Controls::default());
    let s = app.slider;
    ctx.input.pointer = Some((s.right() - 1.0, s.y + 8.0));
    ctx.input.pressed = true;
    ctx.input.down = true;
    ctx.frame(&mut r, &mut app);
    ctx.frame(&mut r, &mut app);
    assert_eq!(app.value, 10.0);
    // About 0.43, rounded by the step to 4.
    ctx.input.pointer = Some((s.x + 8.0 + (s.w - 16.0) * 0.43, s.y + 8.0));
    ctx.frame(&mut r, &mut app);
    assert_eq!(app.value, 4.0);
    ctx.input.released = true;
    ctx.input.down = false;
    ctx.frame(&mut r, &mut app);
    ctx.input.pointer = Some((s.x + 1.0, s.y + 8.0));
    ctx.frame(&mut r, &mut app);
    assert_eq!(app.value, 4.0);
    assert_eq!(app.changed, 2);
}

#[test]
fn tabs_select_the_clicked_label() {
    let (mut r, mut ctx, mut app) = setup(Controls::default());
    let t = app.tabs;
    // Click inside the third of three similar tabs.
    let at = (t.x + t.w * 0.85, t.y + t.h / 2.0);
    ctx.input.pointer = Some(at);
    ctx.input.pressed = true;
    ctx.frame(&mut r, &mut app);
    ctx.input.released = true;
    ctx.frame(&mut r, &mut app);
    assert_eq!((app.tab, app.tab_changes), (2, 1));
}

#[test]
fn tabs_apply_navigation_keys_in_order_within_one_frame() {
    for (keys, expected) in [
        ([Key::Home, Key::Right], 1),
        ([Key::Right, Key::Home], 0),
        ([Key::End, Key::Left], 1),
        ([Key::Left, Key::End], 2),
    ] {
        for split in [true, false] {
            let (mut r, mut ctx, mut app) = setup(Controls {
                tab: 1,
                ..Controls::default()
            });
            // Tab once to the slider, then to the tabs.
            for _ in 0..2 {
                ctx.input.keys.push(Key::Tab);
                ctx.frame(&mut r, &mut app);
            }
            for key in keys {
                ctx.input.keys.push(key);
                if split {
                    ctx.frame(&mut r, &mut app);
                }
            }
            ctx.frame(&mut r, &mut app);
            assert_eq!(app.tab, expected, "keys {keys:?}, separate frames: {split}");
        }
    }
}

#[test]
fn progress_fills_its_fraction() {
    let (r, _, app) = setup(Controls {
        progress: 0.5,
        ..Controls::default()
    });
    let image = r.snapshot();
    let w = image.width as usize;
    let y = (app.bar.y + app.bar.h / 2.0) as usize;
    let px = |x: f32| image.pixels[y * w + x as usize];
    let (start, end) = (px(app.bar.x + 10.0), px(app.bar.right() - 10.0));
    assert_ne!(
        start, end,
        "left half is the accent color, right half the track color"
    );
    assert_eq!(px(app.bar.x + app.bar.w * 0.45), start);
    assert_eq!(px(app.bar.x + app.bar.w * 0.55), end);
}

#[test]
fn bitmaps_check_their_size_and_draw_without_redrawing_when_unchanged() {
    assert!(Bitmap::from_rgba(2, 2, vec![0; 15]).is_none());
    let red_green: Vec<u8> = [[255, 0, 0, 255], [0, 255, 0, 255]].concat();
    let bitmap = Bitmap::from_rgba(2, 1, red_green).unwrap();
    assert_eq!(bitmap.size(), (2, 1));
    let (mut r, mut ctx, mut app) = setup(Controls {
        bitmap: Some(bitmap),
        ..Controls::default()
    });
    let out = ctx.frame(&mut r, &mut app);
    assert_eq!(out.damaged, 0.0, "the same bitmap is not redrawn");
    // Scaled to 4×2: left red, right green.
    let image = r.snapshot();
    let reds = image.pixels.iter().filter(|&&p| p & 0xffffff == 0xff0000).count();
    let greens = image.pixels.iter().filter(|&&p| p & 0xffffff == 0x00ff00).count();
    assert_eq!((reds, greens), (4, 4));
}

#[test]
fn bitmaps_drawn_smaller_average_the_pixels_they_cover() {
    struct Images(Vec<(Bitmap, (f32, f32))>, Vec<Rect>);
    impl App for Images {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            self.1 = (self.0.iter())
                .map(|(bitmap, (w, h))| ui.image(bitmap).size(*w, *h).response().rect())
                .collect();
        }
    }
    let gray = |v: u8| [v, v, v, 255];
    // Black, white and black two pixels wide: each covers one and a half.
    let thirds = [gray(0), gray(255), gray(0)].concat();
    // A 4 × 4 checkerboard 2 × 2: each covers two white pixels of four.
    let board: Vec<u8> =
        (0..16).flat_map(|i| gray(if (i + i / 4) % 2 == 0 { 255 } else { 0 })).collect();
    // Red beside clear, one pixel wide: half covered, and still red.
    let edge = [[255, 0, 0, 255], [0, 0, 0, 0]].concat();
    let images = vec![
        (Bitmap::from_rgba(3, 1, thirds).unwrap(), (2.0, 1.0)),
        (Bitmap::from_rgba(4, 4, board).unwrap(), (2.0, 2.0)),
        (Bitmap::from_rgba(2, 1, edge).unwrap(), (1.0, 1.0)),
    ];
    let mut d = Driver::new(Images(images, Vec::new()));
    d.frame();
    let image = d.r.snapshot();
    let at = |rect: Rect, x: f32, y: f32| {
        let (x, y) = ((rect.x + x) as usize, (rect.y + y) as usize);
        image.pixels[y * image.width as usize + x] & 0xff_ffff
    };
    let [thirds, board, edge] = d.app.1[..] else {
        panic!("three images")
    };
    assert_eq!([at(thirds, 0.0, 0.0), at(thirds, 1.0, 0.0)], [0x55_5555; 2]);
    assert_eq!(
        [0.0, 1.0].map(|y| [at(board, 0.0, y), at(board, 1.0, y)]),
        [[0x80_8080; 2]; 2]
    );
    assert_eq!(
        at(edge, 0.0, 0.0),
        0xff_7f7f,
        "half red over the white background"
    );
}

#[test]
fn bitmaps_drawn_smaller_stay_averaged_as_they_scroll() {
    struct Board(Bitmap, Rect);
    impl App for Board {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.scroll().w(40).h(60).children(|ui| {
                // At 1.5×, its top is on the middle of a pixel.
                ui.column().pt(7).h(400).children(|ui| {
                    self.1 = ui.image(&self.0).size(3, 3).response().rect();
                });
            });
        }
    }
    let gray = |v: u8| [v, v, v, 255];
    // A 1-pixel checkerboard, drawn smaller: averaged, it has neither black nor white.
    let board = (0..36).flat_map(|i| gray(if (i + i / 6) % 2 == 0 { 255 } else { 0 }));
    let board = Bitmap::from_rgba(6, 6, board.collect::<Vec<u8>>()).unwrap();
    let mut target = Offscreen::new(40.0, 60.0, 1.5).unwrap();
    let mut ctx = Context::new(Theme::light());
    let mut app = Board(board, Rect::default());
    ctx.frame(&mut target, &mut app);
    for step in 0..24 {
        (ctx.input.pointer, ctx.input.scroll) = (Some((20.0, 30.0)), 0.25);
        (ctx.input.touch_scroll, ctx.input.down) = (true, true);
        ctx.frame(&mut target, &mut app);
        let image = target.snapshot();
        // Its rect is from before this step: look a pixel inside it.
        let px = |v: f32| (v * 1.5) as u32;
        let r = app.1;
        let (xs, ys) = (
            px(r.x) + 1..px(r.right()) - 1,
            px(r.y) + 1..px(r.bottom()) - 1,
        );
        for (x, y) in ys.flat_map(|y| xs.clone().map(move |x| (x, y))) {
            let p = image.pixels[(y * image.width + x) as usize] & 0xff_ffff;
            assert!(
                p != 0 && p != 0xff_ffff,
                "step {step}: {p:06x} at ({x}, {y})"
            );
        }
    }
}

#[test]
fn a_bitmap_icon_is_scaled_into_the_icon_square_without_stretching() {
    struct Service(Bitmap);
    impl App for Service {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.button("Service").icon(&self.0);
        }
    }
    // Four times an icon's size, twice as wide as tall.
    let red = Bitmap::from_rgba(64, 32, [255, 0, 0, 255].repeat(64 * 32)).unwrap();
    let theme = Theme::light();
    let mut r = Offscreen::new(200.0, 60.0, 1.0).unwrap();
    Context::new(theme).frame(&mut r, &mut Service(red));
    let image = r.snapshot();
    let (xs, ys): (Vec<u32>, Vec<u32>) = (0..image.width * image.height)
        .filter(|&i| image.pixels[i as usize] & 0xffffff == 0xff0000)
        .map(|i| (i % image.width, i / image.width))
        .unzip();
    let extent = |v: Vec<u32>| v.iter().max().unwrap() - v.iter().min().unwrap() + 1;
    let (w, h, side) = (extent(xs), extent(ys), theme.font_size as u32 + 2);
    assert!(w == side && h.abs_diff(side / 2) <= 1, "{w}×{h} in {side}");
}

/// Open files in a window too narrow for their tabs.
struct Files {
    open: Vec<u8>,
    file: u8,
    /// The tab asked to close, which the app removes when it likes.
    asked: Option<u8>,
}

impl App for Files {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let tabs: Vec<(u8, String)> =
            (self.open.iter()).map(|&n| (n, format!("文件 {n}"))).collect();
        let mut closed = None;
        ui.tabs(&mut self.file, &tabs).closable(&mut closed);
        self.asked = closed.or(self.asked);
    }
}

#[test]
fn closable_tabs_scroll_to_the_selection_and_close() {
    let files = Files {
        open: (1..=8).collect(),
        file: 1,
        asked: None,
    };
    let mut d = Driver::with_size(files, 240.0, 100.0);
    let tab = |d: &Driver<Files>, n: u8| {
        let node = d.node(Role::Tab, &format!("文件 {n}"));
        node.bounds().unwrap()
    };
    d.key(Key::Tab);
    d.key(Key::End);
    d.frame();
    assert!(tab(&d, 8).x1 <= 240.0, "the selection is shown");
    // Delete asks to close the selected tab, which stays selected until the app removes it;
    // then the one before takes its place.
    d.key(Key::Delete);
    d.frame();
    assert_eq!((d.app.asked, d.app.file), (Some(8), 8));
    d.app.open.pop();
    d.frame();
    d.frame();
    assert_eq!(d.app.file, 7);
    // A click on another tab's button asks for that one, and selects nothing.
    let before = tab(&d, 6);
    d.click_at((before.x1 as f32 - 14.0, before.y0 as f32 + 12.0));
    assert_eq!((d.app.asked, d.app.file), (Some(6), 7));
}
