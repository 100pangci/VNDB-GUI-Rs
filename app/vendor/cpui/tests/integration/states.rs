//! Hover, press and focus-within looks with motion, and clickable containers.

use crate::common::rect_center;
use std::time::{Duration, Instant};

use cpui::{App, Color, Context, IconName, Offscreen, Rect, Response, Sizing, Theme, Ui};

const BASE: u32 = 0xffffff;
const HOVER: u32 = 0x102030;
const ACTIVE: u32 = 0x405060;

#[derive(Default)]
struct Card {
    text: String,
    card: Option<Response>,
    card_clicks: u32,
    button: Rect,
    button_clicks: u32,
    input: Rect,
    /// An icon, a progress bar and a spinner in the card, with whether each is hovered; and an
    /// icon on its own.
    shows: [(Rect, bool); 3],
    alone: Rect,
    alone_clicks: u32,
}

impl App for Card {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let card = ui
            .column()
            .w(200)
            .h(120)
            .p(10)
            .gap(10)
            .bg(Color::hex(BASE))
            .hover(|s| s.bg(Color::hex(HOVER)))
            .active(|s| s.bg(Color::hex(ACTIVE)))
            .focus_within(|s| s.border(4, Color::hex(0xff0000)));
        let (_, card) = card.children_with_response(|ui| {
            let button = ui.button("按钮").response();
            self.button = button.rect();
            self.button_clicks += u32::from(button.clicked());
            self.input = ui.text_input(&mut self.text).response().rect();
            ui.row().gap(10).children(|ui| {
                self.shows = [
                    ui.icon(IconName::Folder).response(),
                    ui.progress(0.5).w(40).response(),
                    ui.spinner().response(),
                ]
                .map(|shown| (shown.rect(), shown.hovered()));
            });
        });
        self.card_clicks += u32::from(card.clicked());
        self.card = Some(card);
        let alone = ui.icon(IconName::Folder).response();
        self.alone = alone.rect();
        self.alone_clicks += u32::from(alone.clicked());
    }
}

struct Driver {
    target: Offscreen,
    ctx: Context,
    app: Card,
    start: Instant,
    ms: u64,
}

impl Driver {
    fn new(motion: f32) -> Driver {
        let theme = Theme {
            motion,
            ..Theme::light()
        };
        let mut d = Driver {
            target: Offscreen::new(300.0, 200.0, 1.0).unwrap(),
            ctx: Context::new(theme),
            app: Card::default(),
            start: Instant::now(),
            ms: 0,
        };
        d.frame();
        d.frame();
        d
    }

    fn frame(&mut self) {
        self.ms += 16;
        self.ctx.input.time = Some(self.start + Duration::from_millis(self.ms));
        self.ctx.frame(&mut self.target, &mut self.app);
    }

    fn pointer(&mut self, at: (f32, f32)) {
        self.ctx.input.pointer = Some(at);
        self.frame();
    }

    fn press(&mut self) {
        self.ctx.input.pressed = true;
        self.frame();
    }

    fn release(&mut self) {
        self.ctx.input.released = true;
        self.frame();
    }

    /// Inside the bottom right corner: the plain card background.
    fn color(&self) -> u32 {
        let image = self.target.snapshot();
        let (x, y) = (190, 110);
        image.pixels[(y * image.width + x) as usize] & 0x00ff_ffff
    }

    /// The border at the top left.
    fn edge(&self) -> u32 {
        let image = self.target.snapshot();
        image.pixels[(image.width + 1) as usize] & 0x00ff_ffff
    }
}

#[test]
fn hover_and_press_change_the_look_and_reach_ancestors() {
    let mut d = Driver::new(0.0);
    assert_eq!(d.color(), BASE);
    d.pointer((190.0, 110.0));
    assert_eq!(d.color(), HOVER);
    assert!(d.app.card.unwrap().hovered());
    // Over its button the card is still hovered.
    d.pointer(rect_center(d.app.button));
    assert_eq!(d.color(), HOVER);
    assert!(d.app.card.unwrap().hovered());
    d.press();
    assert_eq!(d.color(), ACTIVE);
    d.release();
    assert_eq!(d.color(), HOVER);
    d.pointer((290.0, 190.0));
    assert_eq!(d.color(), BASE);
}

#[test]
fn clicks_on_a_control_inside_belong_to_it_and_on_a_decoration_to_the_card() {
    let mut d = Driver::new(0.0);
    d.pointer((190.0, 110.0));
    d.press();
    d.release();
    assert_eq!(d.app.card_clicks, 1, "a click on the card's empty area");
    d.pointer(rect_center(d.app.button));
    d.press();
    d.release();
    assert_eq!(d.app.button_clicks, 1);
    assert_eq!(
        d.app.card_clicks, 1,
        "a click on the button goes to the button"
    );
    // What only shows something: the card takes its click, and it is hovered for a tooltip.
    for (i, clicks) in (2..5).enumerate() {
        d.pointer(rect_center(d.app.shows[i].0));
        assert!(d.app.shows[i].1 && d.app.card.unwrap().hovered(), "{i}");
        d.press();
        assert_eq!(d.color(), ACTIVE);
        d.release();
        assert_eq!(d.app.card_clicks, clicks, "{i}");
    }
    d.pointer(rect_center(d.app.alone));
    d.press();
    d.release();
    assert_eq!(
        d.app.alone_clicks, 1,
        "an icon in no card takes its own click"
    );
}

/// A canvas in a card and art drawn over a button, both letting the pointer through.
#[derive(Default)]
struct Drawn {
    card: Option<Response>,
    card_clicks: u32,
    canvas: Rect,
    button: Rect,
    button_clicks: u32,
}

impl App for Drawn {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let (_, card) = ui.row().p(10).children_with_response(|ui| {
            self.canvas = ui.canvas(20, 20).pointer_events_none().paint(|_| {}).rect();
        });
        self.card_clicks += u32::from(card.clicked());
        self.card = Some(card);
        ui.row().children(|ui| {
            let button = ui.button("Open").response();
            self.button = button.rect();
            self.button_clicks += u32::from(button.clicked());
            ui.custom_area(0, Sizing::FILL, Sizing::FILL)
                .absolute()
                .inset(0)
                .pointer_events_none();
        });
    }
}

#[test]
fn drawings_the_pointer_passes_through_leave_their_clicks_to_what_is_under_them() {
    let (mut target, mut ctx, mut app) = (
        Offscreen::new(300.0, 200.0, 1.0).unwrap(),
        Context::new(Theme::light()),
        Drawn::default(),
    );
    ctx.frame(&mut target, &mut app);
    let mut click = |at: Rect, ctx: &mut Context, app: &mut Drawn| {
        ctx.input.pointer = Some(rect_center(at));
        ctx.frame(&mut target, app);
        ctx.input.pressed = true;
        ctx.frame(&mut target, app);
        ctx.input.released = true;
        ctx.frame(&mut target, app);
    };
    click(app.canvas, &mut ctx, &mut app);
    assert!(app.card.unwrap().hovered());
    assert_eq!(app.card_clicks, 1);
    click(app.button, &mut ctx, &mut app);
    assert_eq!(app.button_clicks, 1);
}

#[test]
fn focus_inside_changes_the_look() {
    let mut d = Driver::new(0.0);
    assert_eq!(d.edge(), BASE);
    d.pointer(rect_center(d.app.input));
    d.press();
    d.release();
    d.pointer((290.0, 190.0));
    assert_eq!(d.edge(), 0xff0000, "the input holds focus");
}

#[test]
fn state_changes_ease_over_the_motion_duration() {
    let mut d = Driver::new(0.12);
    d.pointer((190.0, 110.0));
    let midway = d.color();
    assert!(
        midway != BASE && midway != HOVER,
        "mid transition: {midway:06x}"
    );
    for _ in 0..12 {
        d.frame();
    }
    assert_eq!(d.color(), HOVER);
}
