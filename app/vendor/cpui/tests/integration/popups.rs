//! Tooltips, popovers, selects and dialogs.

use crate::common::rect_center;
use std::time::{Duration, Instant};

use cpui::{Align, App, Context, Key, Offscreen, Rect, Response, Side, Style, Theme, Ui};

struct Driver<A> {
    r: Offscreen,
    ctx: Context,
    app: A,
    start: Instant,
    ms: u64,
}

impl<A: App> Driver<A> {
    fn new(app: A) -> Driver<A> {
        let mut d = Driver {
            r: Offscreen::new(600.0, 400.0, 1.0).unwrap(),
            ctx: Context::new(Theme::light()),
            app,
            start: Instant::now(),
            ms: 0,
        };
        d.frame();
        d.frame();
        d
    }

    fn frame(&mut self) -> cpui::FrameOutput {
        self.ms += 16;
        self.ctx.input.time = Some(self.start + Duration::from_millis(self.ms));
        self.ctx.frame(&mut self.r, &mut self.app)
    }

    fn wait(&mut self, ms: u64) {
        self.ms += ms;
    }

    fn hover(&mut self, at: (f32, f32)) {
        self.ctx.input.pointer = Some(at);
        self.frame();
    }

    fn click(&mut self, at: (f32, f32)) {
        self.ctx.input.pointer = Some(at);
        self.ctx.input.pressed = true;
        self.frame();
        self.ctx.input.released = true;
        self.frame();
        self.frame();
    }

    fn key(&mut self, key: Key) {
        self.ctx.input.keys.push(key);
        self.frame();
        self.frame();
    }
}

#[derive(Default)]
struct Tip {
    button: Rect,
}

impl App for Tip {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.container(Style::column().p(20)).children(|ui| {
            let r = ui.button("保存").tooltip("保存到磁盘").response();
            self.button = r.rect();
        });
    }
}

struct Configured {
    side: Side,
    align: Align,
    pad: f32,
    button: Rect,
}

impl Default for Configured {
    fn default() -> Self {
        Configured {
            side: Side::Bottom,
            align: Align::Start,
            pad: 20.0,
            button: Rect::default(),
        }
    }
}

impl App for Configured {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.container(Style::column().p(self.pad)).children(|ui| {
            let r = ui.button("保存").response();
            self.button = r.rect();
            ui.tooltip_with(&r, "保存到磁盘").side(self.side).align(self.align);
        });
    }
}

#[derive(Default)]
struct Pair {
    first: Rect,
    second: Rect,
}

impl App for Pair {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.container(Style::column().p(20)).children(|ui| {
            ui.row().gap(8).children(|ui| {
                let first = ui.button("保存").response();
                self.first = first.rect();
                ui.tooltip(&first, "保存到磁盘");
                let second = ui.button("关闭").response();
                self.second = second.rect();
                ui.tooltip_with(&second, "关闭窗口").delay(Duration::from_millis(600));
            });
        });
    }
}

/// The bounds of the tooltip, when one is shown.
fn tip_rect<A>(d: &Driver<A>) -> Option<Rect> {
    let nodes = d.ctx.accessibility().nodes;
    let (_, tip) = nodes.iter().find(|(_, n)| n.role() == cpui::accesskit::Role::Tooltip)?;
    let b = tip.bounds()?;
    Some(Rect::new(
        b.x0 as f32,
        b.y0 as f32,
        (b.x1 - b.x0) as f32,
        (b.y1 - b.y0) as f32,
    ))
}

#[test]
fn tooltips_wait_before_appearing() {
    let mut d = Driver::new(Tip::default());
    let shown = |d: &Driver<Tip>| {
        let nodes = d.ctx.accessibility().nodes;
        nodes.iter().any(|(_, n)| n.role() == cpui::accesskit::Role::Tooltip)
    };
    d.hover(rect_center(d.app.button));
    // The tooltip delay, a tenth of a second, has not passed: frames are 16 ms apart here.
    for _ in 0..2 {
        d.frame();
    }
    let out = d.frame();
    let wake = out.wake.expect("asks for a frame at the time the tooltip is due");
    assert!(wake > d.start + Duration::from_millis(d.ms));
    assert!(!shown(&d), "not before the delay");
    d.wait(400);
    d.frame();
    assert!(shown(&d), "after the delay");
    let button = d.app.button;
    let tip = tip_rect(&d).expect("shown after the delay");
    assert!(
        tip.y > button.bottom(),
        "below the button: {tip:?}, {button:?}"
    );
    assert!(
        (tip.x - button.x).abs() < 0.5,
        "starts where the button starts: {tip:?}, {button:?}"
    );
}

#[test]
fn a_tooltip_goes_on_the_side_and_alignment_asked_for() {
    let mut d = Driver::new(Configured {
        side: Side::Top,
        align: Align::End,
        pad: 160.0,
        ..Configured::default()
    });
    d.hover(rect_center(d.app.button));
    d.wait(400);
    d.frame();
    let button = d.app.button;
    let tip = tip_rect(&d).expect("shown after the delay");
    assert!(
        tip.bottom() < button.y,
        "above the button: {tip:?}, {button:?}"
    );
    assert!(
        (tip.right() - button.right()).abs() < 0.5,
        "ends where the button ends: {tip:?}, {button:?}"
    );
}

#[test]
fn a_tooltip_waits_for_its_own_delay_even_after_another_tooltip() {
    let mut d = Driver::new(Pair::default());
    d.hover(rect_center(d.app.first));
    d.wait(400);
    d.frame();
    assert!(
        tip_rect(&d).is_some(),
        "the default one shows after its wait"
    );
    d.hover(rect_center(d.app.second));
    let hover_at = d.start + Duration::from_millis(d.ms);
    d.wait(300);
    let out = d.frame();
    assert!(
        tip_rect(&d).is_none(),
        "not at the default delay, nor quickly after another"
    );
    assert_eq!(
        out.wake,
        Some(hover_at + Duration::from_millis(600)),
        "wakes when due"
    );
    d.wait(350);
    d.frame();
    assert!(tip_rect(&d).is_some(), "shown once its delay has passed");
}

#[test]
fn a_press_hides_the_tooltip_until_the_pointer_leaves() {
    let mut d = Driver::new(Tip::default());
    let shown = |d: &Driver<Tip>| {
        let nodes = d.ctx.accessibility().nodes;
        nodes.iter().any(|(_, n)| n.role() == cpui::accesskit::Role::Tooltip)
    };
    // Clicked as soon as the pointer arrives, as a button that opens a popover is.
    d.click(rect_center(d.app.button));
    d.wait(400);
    d.frame();
    assert!(!shown(&d), "hidden over the popup the press opened");
    d.hover((590.0, 390.0));
    d.hover(rect_center(d.app.button));
    d.wait(400);
    d.frame();
    assert!(shown(&d), "back once the pointer has left and returned");
}

#[test]
fn keyboard_focus_shows_the_tooltip_and_escape_closes_it_before_the_dialog() {
    #[derive(Default)]
    struct InDialog {
        open: bool,
        opened: bool,
        focused: bool,
        at: Option<cpui::Time>,
    }
    impl App for InDialog {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            if !std::mem::replace(&mut self.opened, true) {
                ui.open_dialog("d");
            }
            ui.dialog("d").title("对话框").children(|ui| {
                // The keyboard goes to a part of it, not to the widget's own id.
                let time = ui.time_input(&mut self.at).tooltip("保存到磁盘");
                self.focused = time.response().focused();
            });
            self.open = ui.is_dialog_open("d");
        }
    }

    let mut d = Driver::new(InDialog::default());
    let shown = |d: &Driver<InDialog>| {
        let nodes = d.ctx.accessibility().nodes;
        nodes.iter().any(|(_, n)| n.role() == cpui::accesskit::Role::Tooltip)
    };
    while !d.app.focused {
        d.key(Key::Tab);
    }
    assert!(shown(&d), "at once, without the pointer");
    d.key(Key::Escape);
    assert!(!shown(&d) && d.app.open, "the tooltip closes first");
    d.key(Key::Escape);
    assert!(!d.app.open);
}

#[derive(Default)]
struct Card {
    open: bool,
    name: Rect,
    inside: Rect,
}

impl App for Card {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.container(Style::column().p(20)).children(|ui| {
            let name = ui.button("@ada").link().response();
            self.name = name.rect();
            let shown = ui.hover_card(&name).children(|ui| {
                self.inside = ui.button("关注").response().rect();
            });
            self.open = shown.is_some();
        });
    }
}

#[test]
fn a_hover_card_opens_on_a_rest_and_stays_while_the_pointer_moves_into_it() {
    let mut d = Driver::new(Card::default());
    d.hover(rect_center(d.app.name));
    let out = d.frame();
    assert!(
        !d.app.open && out.wake.is_some(),
        "waits for the pointer to rest"
    );
    d.wait(700);
    d.frame();
    assert!(d.app.open);
    // Across the gap between the name and the card, then on the card.
    d.hover((d.app.name.x + 2.0, d.app.name.bottom() + 1.0));
    assert!(d.app.open, "a moment to cross the gap");
    d.hover(rect_center(d.app.inside));
    d.wait(400);
    d.frame();
    assert!(d.app.open, "open while the pointer is on the card");
    d.hover((590.0, 390.0));
    d.wait(400);
    d.frame();
    assert!(!d.app.open, "closed once the pointer has left both");
}

#[test]
fn the_keyboard_opens_a_hover_card_and_escape_closes_it() {
    let mut d = Driver::new(Card::default());
    let focused = |d: &Driver<Card>| {
        let tree = d.ctx.accessibility();
        let node = tree.nodes.iter().find(|(id, _)| *id == tree.focus);
        node.and_then(|(_, n)| n.label().map(str::to_owned))
    };
    d.key(Key::Tab);
    assert!(d.app.open, "focusing the trigger opens it at once");
    d.key(Key::Tab);
    d.wait(1000);
    d.frame();
    assert!(d.app.open, "open while focus is in it");
    d.key(Key::Escape);
    assert!(!d.app.open);
    assert_eq!(
        focused(&d).as_deref(),
        Some("@ada"),
        "focus back on the trigger"
    );
    d.wait(1000);
    d.frame();
    assert!(!d.app.open, "stays closed while the trigger keeps focus");
}

#[derive(Default)]
struct Pop {
    open: bool,
    toggle: Rect,
    inside: Rect,
    inside_clicks: u32,
}

impl App for Pop {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.container(Style::column().p(20)).children(|ui| {
            let r: Response = ui.button("更多").response();
            self.toggle = r.rect();
            let shown = ui.popover(&r).children(|ui| {
                let inside = ui.button("面板里的按钮").response();
                (self.inside, self.inside_clicks) = (
                    inside.rect(),
                    self.inside_clicks + u32::from(inside.clicked()),
                );
            });
            self.open = shown.is_some();
        });
    }
}

#[test]
fn popovers_close_on_escape_or_outside_press_and_fade_out() {
    let mut d = Driver::new(Pop::default());
    d.click(rect_center(d.app.toggle));
    assert!(d.app.open);
    d.click(rect_center(d.app.inside));
    assert!(d.app.open);
    d.click((590.0, 390.0));
    assert!(!d.app.open);
    d.click(rect_center(d.app.toggle));
    assert!(d.app.open);
    // The button in it, drawn as it fades out, then gone.
    let at = rect_center(d.app.inside);
    let inside = |d: &Driver<Pop>| {
        let image = d.r.snapshot();
        image.pixels[at.1 as usize * image.width as usize + at.0 as usize]
    };
    let shown = inside(&d);
    d.key(Key::Escape);
    assert!(!d.app.open);
    let fading = inside(&d);
    // A click there while it fades reaches nothing in it.
    let clicks = d.app.inside_clicks;
    d.click(at);
    assert_eq!(d.app.inside_clicks, clicks);
    for _ in 0..20 {
        d.frame();
    }
    let gone = inside(&d);
    assert!(
        shown != fading && fading != gone,
        "{shown:x} {fading:x} {gone:x}"
    );
    // A press on the toggle is not outside; its click closes.
    d.click(rect_center(d.app.toggle));
    d.click(rect_center(d.app.toggle));
    assert!(!d.app.open);
}

#[derive(Default)]
struct Choose {
    selected: usize,
    field: Rect,
    changed: u32,
}

impl App for Choose {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.container(Style::column().p(20)).children(|ui| {
            let options = [(0, "苹果"), (1, "香蕉"), (2, "很长很长的橙子")];
            let r = ui.select(&mut self.selected, &options).response();
            self.field = r.rect();
            self.changed += u32::from(r.changed());
        });
    }
}

#[test]
fn select_opens_a_menu_and_picks_an_option() {
    let mut d = Driver::new(Choose {
        selected: 2,
        ..Choose::default()
    });
    let field = d.app.field;
    assert!(
        field.w > 100.0,
        "width follows the longest option: {field:?}"
    );
    d.click(rect_center(field));
    // The first item touches the menu's top edge.
    let first = (field.x + 20.0, field.bottom() + 4.0 + 1.0 + 4.0 + 6.0);
    d.click(first);
    assert_eq!((d.app.selected, d.app.changed), (0, 1));
    assert_eq!(d.app.field, field, "width stays when the selection changes");
    d.click(first);
    assert_eq!(d.app.selected, 0);
    d.click(rect_center(field));
    d.key(Key::Escape);
    d.click(first);
    assert_eq!((d.app.selected, d.app.changed), (0, 1));
}

#[derive(Default)]
struct Modal {
    open: bool,
    base_clicks: u32,
    base: Rect,
    inside: Rect,
    inside_clicks: u32,
    close: bool,
    dismissed: u32,
}

impl App for Modal {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.container(Style::column().p(20).w_fill().h_fill()).children(|ui| {
            let b = ui.button("底层按钮").response();
            self.base = b.rect();
            self.base_clicks += u32::from(b.clicked());
            if self.open {
                ui.open_dialog("modal");
            }
            ui.dialog("modal").title("确认").children(|ui| {
                let r = ui.button("确定").response();
                self.inside = r.rect();
                self.inside_clicks += u32::from(r.clicked());
            });
            if std::mem::take(&mut self.close) {
                ui.close_dialog("modal");
            }
            self.dismissed += u32::from(ui.dialog_dismissed("modal"));
            self.open = ui.is_dialog_open("modal");
        });
    }
}

#[test]
fn dialogs_block_the_window_and_close_on_escape_or_scrim() {
    let mut d = Driver::new(Modal {
        open: true,
        ..Modal::default()
    });
    d.frame();
    d.click(rect_center(d.app.base));
    assert_eq!(
        (d.app.base_clicks, d.app.open, d.app.dismissed),
        (0, false, 1)
    );
    d.app.open = true;
    d.frame();
    d.frame();
    d.click(rect_center(d.app.inside));
    assert_eq!((d.app.inside_clicks, d.app.open), (1, true));
    d.key(Key::Escape);
    assert_eq!((d.app.open, d.app.dismissed), (false, 2));
    // The app's own close is not a dismissal.
    d.app.open = true;
    d.frame();
    d.app.close = true;
    d.frame();
    d.frame();
    assert_eq!((d.app.open, d.app.dismissed), (false, 2));
    d.click(rect_center(d.app.base));
    assert_eq!(d.app.base_clicks, 1);
}

#[test]
fn dialogs_fade_in_and_out_without_taking_input_while_closing() {
    let dialog = |d: &Driver<Modal>| {
        let nodes = d.ctx.accessibility().nodes;
        let found = nodes.into_iter().find(|(_, n)| n.role() == cpui::accesskit::Role::Dialog);
        found.map(|(_, n)| n.bounds().unwrap())
    };
    // The window's corner, under the scrim: lighter while the scrim fades in.
    let corner = |d: &Driver<Modal>| {
        let image = d.r.snapshot();
        image.pixels[(image.height as usize - 2) * image.width as usize + 1] & 0xff
    };
    let mut d = Driver::new(Modal::default());
    let clear = corner(&d);
    d.app.open = true;
    d.frame();
    assert!(dialog(&d).is_some(), "shown from the first frame");
    let fading = corner(&d);
    for _ in 0..20 {
        d.frame();
    }
    let dimmed = corner(&d);
    assert!(
        clear > fading && fading > dimmed,
        "{clear} > {fading} > {dimmed}"
    );

    d.key(Key::Escape);
    assert!(!d.app.open);
    assert!(dialog(&d).is_some(), "still drawn while it fades out");
    // A click where its button is reaches nothing in it.
    d.click(rect_center(d.app.inside));
    assert_eq!(d.app.inside_clicks, 0);
    for _ in 0..20 {
        d.frame();
    }
    assert_eq!(dialog(&d), None, "gone once faded out");
}

/// A popover on `side`, aligned by `align`, around a button in the middle of the window.
struct Placed {
    side: cpui::Side,
    align: cpui::Align,
    /// Padding around the button, which moves it in the window.
    pad: f32,
    button: Rect,
    panel: Rect,
}

impl App for Placed {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.container(Style::column().p(self.pad)).children(|ui| {
            let r = ui.button("Open").response();
            self.button = r.rect();
            ui.popover(&r).side(self.side).align(self.align).w(200).children(|ui| {
                self.panel = ui.button("Inside").w_fill().response().rect();
            });
        });
    }
}

fn placed(side: cpui::Side, align: cpui::Align, pad: f32) -> (Rect, Rect) {
    let empty = Rect::new(0.0, 0.0, 0.0, 0.0);
    let mut d = Driver::new(Placed {
        side,
        align,
        pad,
        button: empty,
        panel: empty,
    });
    d.click(rect_center(d.app.button));
    d.frame();
    (d.app.button, d.app.panel)
}

#[test]
fn a_popover_goes_on_the_side_asked_for() {
    use cpui::{Align, Side};
    let (button, panel) = placed(Side::Bottom, Align::Start, 160.0);
    assert!(panel.y > button.bottom() && panel.x >= button.x);
    let (button, panel) = placed(Side::Top, Align::Start, 160.0);
    assert!(panel.bottom() < button.y);
    let (button, panel) = placed(Side::Right, Align::Start, 160.0);
    assert!(panel.x > button.right());
    let (button, panel) = placed(Side::Left, Align::Start, 240.0);
    assert!(panel.right() < button.x);
    // Without room above, it goes below.
    let (button, panel) = placed(Side::Top, Align::Start, 20.0);
    assert!(panel.y > button.bottom());
}

#[test]
fn a_popover_is_aligned_along_its_side() {
    use cpui::{Align, Side};
    let middle = |r: Rect| r.x + r.w / 2.0;
    let (button, start) = placed(Side::Bottom, Align::Start, 240.0);
    let (_, centered) = placed(Side::Bottom, Align::Center, 240.0);
    let (_, end) = placed(Side::Bottom, Align::End, 240.0);
    assert!((middle(centered) - middle(button)).abs() < 1.0);
    assert!(start.x > centered.x && centered.x > end.x);
    // The panel's padding and border are the same on both sides.
    let inset = start.x - button.x;
    assert!((button.right() - end.right() - inset).abs() < 1.0);
}

#[derive(Default)]
struct FormPop {
    name: String,
    plan: u8,
    open: bool,
    button: Rect,
    input: Rect,
    select: Rect,
    saved: Option<String>,
}

impl App for FormPop {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.container(Style::column().p(20)).children(|ui| {
            let r = ui.button("Rename").response();
            self.button = r.rect();
            let shown = ui.popover(&r).w(260).children(|ui| {
                ui.field("Name").children(|ui| {
                    self.input = ui.text_input(&mut self.name).w_fill().response().rect();
                });
                ui.field("Plan").children(|ui| {
                    let plans = [(0, "Free"), (1, "Pro")];
                    self.select = ui.select(&mut self.plan, &plans).w_fill().response().rect();
                });
                if ui.button("Save").primary().clicked() {
                    self.saved = Some(self.name.clone());
                    ui.close_popover();
                }
            });
            self.open = shown.is_some();
        });
    }
}

#[test]
fn a_form_in_a_popover_takes_text_and_opens_its_own_popups() {
    use cpui::accesskit::Role;
    let mut d = Driver::new(FormPop::default());
    d.click(rect_center(d.app.button));
    assert!(d.app.open);
    // Typing goes to the input, and the popover stays.
    d.click(rect_center(d.app.input));
    d.ctx.input.text.push_str("Report");
    d.frame();
    assert_eq!(d.app.name, "Report");
    assert!(d.app.open);
    // A select in it opens over it, and choosing an option closes only the select.
    d.click(rect_center(d.app.select));
    let nodes = d.ctx.accessibility().nodes;
    let pro = nodes
        .iter()
        .find(|(_, n)| n.label() == Some("Pro") && n.role() != Role::ComboBox);
    let b = pro.expect("the option Pro").1.bounds().unwrap();
    d.click((((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32));
    assert_eq!(d.app.plan, 1);
    assert!(d.app.open, "choosing an option keeps the popover");
    // The button in it reads the form and closes the popover.
    let nodes = d.ctx.accessibility().nodes;
    let save = nodes
        .iter()
        .find(|(_, n)| n.role() == Role::Button && n.label() == Some("Save"));
    let b = save.unwrap().1.bounds().unwrap();
    d.click((((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32));
    assert_eq!(d.app.saved.as_deref(), Some("Report"));
    assert!(!d.app.open);
}

#[test]
fn a_right_click_on_text_opens_its_edit_menu_unless_the_app_gives_one() {
    use crate::common::{Driver, center};
    use cpui::accesskit::Role;

    struct Notes {
        body: String,
        title: String,
    }
    impl App for Notes {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            let list = ui.list(1).h(40).show(|ui, _| {
                ui.text_input(&mut self.body);
            });
            ui.context_menu(&list).children(|ui| ui.menu_item("List").clicked());
            let title = ui.text_input(&mut self.title).response();
            ui.context_menu(&title).children(|ui| ui.menu_item("Rename").clicked());
            ui.text("From a label").selectable();
        }
    }

    let mut d = Driver::new(Notes {
        body: "hello world".into(),
        title: "Draft".into(),
    });
    let menu = |d: &mut Driver<Notes>, node: cpui::accesskit::Node| {
        (d.ctx.input.pointer, d.ctx.input.secondary) = (Some(center(&node)), true);
        d.frame();
        let items = d.nodes().into_iter().filter(|(_, n)| n.role() == Role::MenuItem);
        items.map(|(_, n)| n.label().unwrap_or_default().to_owned()).collect::<Vec<_>>()
    };
    let choose = |d: &mut Driver<Notes>, item: &str| {
        let node = d.node(Role::MenuItem, item);
        d.click_at(center(&node)).clipboard
    };
    let body = d.first(Role::TextInput);
    let edit = ["Cut", "Copy", "Paste", "Select All"];
    assert_eq!(menu(&mut d, body.clone()), edit, "not the list's around it");
    choose(&mut d, "Select All");
    menu(&mut d, body);
    assert_eq!(choose(&mut d, "Cut").as_deref(), Some("hello world"));
    assert_eq!(d.app.body, "");

    let title = d.last(Role::TextInput);
    assert_eq!(menu(&mut d, title), ["Rename"], "the app's own");
    d.key(Key::Escape);

    let nodes = d.nodes().into_iter();
    let label = nodes.map(|(_, n)| n).find(|n| n.value() == Some("From a label")).unwrap();
    assert_eq!(menu(&mut d, label.clone()), ["Copy", "Select All"]);
    choose(&mut d, "Select All");
    menu(&mut d, label);
    assert_eq!(choose(&mut d, "Copy").as_deref(), Some("From a label"));
}
