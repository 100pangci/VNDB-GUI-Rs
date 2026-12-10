//! The accessibility tree and actions from assistive technology.

use crate::common::Driver;
use cpui::accesskit::{Action, ActionData, ActionRequest, Node, NodeId, Role, Toggled, TreeId};
use cpui::{App, Bitmap, Context, Key, Offscreen, Response, Style, Theme, Ui, Widget};

#[derive(Default)]
struct Form {
    name: String,
    agree: bool,
    clicks: u32,
    volume: f64,
    fruit: usize,
    tab: usize,
    dialog: bool,
    read_only: bool,
}

impl App for Form {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.container(Style::column().p(20).gap(10).w(300)).children(|ui| {
            ui.heading("设置");
            ui.text("说明文字");
            ui.text_input(&mut self.name)
                .placeholder("名字")
                .when(self.read_only, |input| input.read_only());
            self.clicks += u32::from(ui.button("提交").clicked());
            ui.checkbox(&mut self.agree, "同意条款");
            ui.slider(&mut self.volume, 0.0..=10.0).step(1.0);
            ui.select(&mut self.fruit, &[(0, "苹果"), (1, "香蕉")]);
            ui.tabs(&mut self.tab, &[(0, "一"), (1, "二")]);
            ui.progress(0.25);
            if self.dialog {
                ui.open_dialog("confirm");
            }
            ui.dialog("confirm").title("确认删除").children(|ui| {
                ui.text("删除后无法恢复");
            });
            self.dialog = ui.is_dialog_open("confirm");
        });
    }
}

#[test]
fn a_modal_blocks_background_typing_and_accessibility_and_restores_focus() {
    let mut d = form(Form {
        name: "original".into(),
        ..Form::default()
    });
    act(&mut d, Role::TextInput, Action::Focus, None);
    let (field, _) = d.first_of(Role::TextInput);
    let (target_node, _) = d.first_of(Role::Button);
    d.app.dialog = true;
    d.frame();
    assert!(d.nodes().iter().all(|(id, _)| *id != field && *id != target_node));
    assert!(!d.ctx.accessibility_action(ActionRequest {
        action: Action::Click,
        target_tree: TreeId::ROOT,
        target_node,
        data: None,
    }));
    d.ctx.input.text.push_str("background");
    d.frame();
    assert_eq!(d.app.name, "original");
    assert_eq!(d.app.clicks, 0);

    // Stop sending the open request, then dismiss the dialog as a user would.
    d.app.dialog = false;
    d.ctx.input.keys.push(Key::Escape);
    d.frame();
    d.frame();
    assert_eq!(d.ctx.accessibility().focus, field);
}

/// The form on a screen at twice the scale, with its second frame built.
fn form(app: Form) -> Driver<Form> {
    let mut d = Driver::with_scale(app, 400.0, 500.0, 2.0);
    d.frame();
    d
}

/// Sends `action` to the first node of `role`, then draws an idle frame.
fn act(d: &mut Driver<Form>, role: Role, action: Action, data: Option<ActionData>) {
    let request = ActionRequest {
        action,
        target_tree: TreeId::ROOT,
        target_node: d.first_of(role).0,
        data,
    };
    assert!(d.ctx.accessibility_action(request));
    d.frame();
    d.frame();
}

#[test]
fn widgets_describe_their_role_name_and_state() {
    let d = form(Form {
        name: "张三".into(),
        agree: true,
        volume: 4.0,
        ..Form::default()
    });
    let update = d.ctx.accessibility();
    let root = update.tree.as_ref().unwrap().root;
    let (_, window) = update.nodes.iter().find(|(id, _)| *id == root).unwrap();
    assert_eq!(window.role(), Role::Window);
    assert!(!window.children().is_empty());

    assert_eq!(d.first(Role::Heading).label(), Some("设置"));
    assert_eq!(d.first(Role::Label).value(), Some("说明文字"));
    assert_eq!(d.first(Role::TextInput).value(), Some("张三"));
    assert_eq!(d.first(Role::Button).label(), Some("提交"));
    let check = d.first(Role::CheckBox);
    assert_eq!(
        (check.label(), check.toggled()),
        (Some("同意条款"), Some(Toggled::True))
    );
    let slider = d.first(Role::Slider);
    let range = (slider.min_numeric_value(), slider.max_numeric_value());
    assert_eq!(
        (slider.numeric_value(), range),
        (Some(4.0), (Some(0.0), Some(10.0)))
    );
    let combo = d.first(Role::ComboBox);
    assert_eq!(
        (combo.value(), combo.is_expanded()),
        (Some("苹果"), Some(false))
    );
    let tabs = d.first(Role::TabList);
    assert_eq!(tabs.children().len(), 2);
    assert_eq!(d.first(Role::Tab).is_selected(), Some(true));
    assert_eq!(d.first(Role::ProgressIndicator).numeric_value(), Some(0.25));
    assert!(d.first(Role::Button).bounds().is_some_and(|b| b.x1 > b.x0));
}

#[test]
fn text_inside_a_widget_is_not_listed_twice() {
    let d = form(Form::default());
    let labels: Vec<_> = (d.nodes().into_iter())
        .filter(|(_, n)| n.role() == Role::Label)
        .map(|(_, n)| n.value().unwrap_or_default().to_owned())
        .collect();
    assert_eq!(
        labels,
        ["说明文字"],
        "the select expresses its own \"苹果\""
    );
}

/// Their inner text is not listed, or screen readers would read it twice.
#[test]
fn keys_and_alerts_are_read_once() {
    struct Page;
    impl App for Page {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.kbd("⌘K");
            ui.text("");
            ui.alert("已保存").title("完成");
        }
    }
    let mut target = Offscreen::new(300.0, 200.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::light());
    ctx.frame(&mut target, &mut Page);
    let update = ctx.accessibility();
    let spoken: Vec<_> = (update.nodes.iter())
        .filter(|(_, n)| n.role() != Role::Window)
        .map(|(_, n)| (n.role(), n.label(), n.value()))
        .collect();
    assert_eq!(
        spoken,
        [
            (Role::Label, None, Some("⌘K")),
            (Role::Alert, Some("完成"), Some("已保存")),
        ]
    );
}

#[test]
fn a_closable_alert_reports_its_button_apart_from_a_press_on_it() {
    /// Wider than the window, with nowhere to wrap.
    const LONG: &str =
        "averyveryveryveryveryveryveryveryveryveryveryverylongfilenamewithnowheretowrap";

    #[derive(Default)]
    struct Page {
        pressed: bool,
        closed: bool,
    }

    impl App for Page {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.alert("Plain");
            ui.alert("Short").closable();
            if !self.closed {
                let alert = ui.alert(LONG).closable().response();
                self.pressed |= alert.clicked();
                self.closed = alert.closed();
            }
        }
    }

    let mut d = Driver::new(Page::default());
    let alert = |text: &str| {
        let nodes = d.nodes().into_iter().map(|(_, node)| node);
        let found = |node: &Node| node.role() == Role::Alert && node.value() == Some(text);
        nodes.into_iter().find(found).unwrap()
    };
    let (plain, short, saved) = (alert("Plain"), alert("Short"), alert(LONG));
    let tall = |node: &Node| node.bounds().unwrap().height();
    assert_eq!(tall(&short), tall(&plain), "the button adds no height");
    assert!(
        tall(&saved) > tall(&plain),
        "the long word breaks onto more lines"
    );
    d.click_node(&saved);
    assert!(d.app.pressed && !d.app.closed);
    // The button is listed by its name, and takes the keyboard; the first Tab is the short one's.
    d.node(Role::Button, "Close");
    d.key(Key::Tab);
    d.key(Key::Tab);
    d.key(Key::Enter);
    assert!(d.app.closed);
}

/// A widget in a field is named by it unless it has its own name.
#[test]
fn controls_are_named_by_their_aria_label() {
    #[derive(Default)]
    struct Page(f64, f64, usize, String);
    impl App for Page {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.slider(&mut self.0, 0.0..=10.0).aria_label("音量");
            ui.progress(0.5).aria_label("进度");
            ui.number_input(&mut self.1, 0.0..=9.0).aria_label("席位");
            ui.select(&mut self.2, &[(0, "苹果"), (1, "香蕉")]).aria_label("水果");
            ui.field("名字").children(|ui| {
                ui.text_input(&mut self.3).aria_label("全名");
            });
        }
    }
    let mut target = Offscreen::new(300.0, 400.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::light());
    ctx.frame(&mut target, &mut Page::default());
    let update = ctx.accessibility();
    let name = |role: Role| {
        let node = update.nodes.iter().find(|(_, n)| n.role() == role);
        node.and_then(|(_, n)| n.label().map(str::to_owned))
    };
    assert_eq!(name(Role::Slider).as_deref(), Some("音量"));
    assert_eq!(name(Role::ProgressIndicator).as_deref(), Some("进度"));
    assert_eq!(name(Role::SpinButton).as_deref(), Some("席位"));
    assert_eq!(name(Role::ComboBox).as_deref(), Some("水果"));
    assert_eq!(name(Role::TextInput).as_deref(), Some("全名"));
}

/// Images without `alt` are decorative and not listed.
#[test]
fn images_are_named_by_their_alt_text() {
    struct Page(Bitmap);
    impl App for Page {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.image(&self.0);
            ui.image(&self.0).alt("头像");
        }
    }
    let bitmap = Bitmap::from_rgba(4, 4, vec![0x80; 4 * 4 * 4]).unwrap();
    let mut target = Offscreen::new(300.0, 200.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::light());
    ctx.frame(&mut target, &mut Page(bitmap));
    let update = ctx.accessibility();
    let images: Vec<_> = (update.nodes.iter())
        .filter(|(_, n)| n.role() == Role::Image)
        .map(|(_, n)| n.label())
        .collect();
    assert_eq!(images, [Some("头像")]);
}

#[test]
fn dialogs_are_modal_and_named_by_their_title() {
    let d = form(Form {
        dialog: true,
        ..Form::default()
    });
    let dialog = d.first(Role::Dialog);
    assert_eq!(
        (dialog.label(), dialog.is_modal()),
        (Some("确认删除"), true)
    );
    assert_eq!(dialog.children().len(), 2, "title and body");
}

#[test]
fn focus_follows_the_keyboard() {
    let mut d = form(Form::default());
    d.ctx.input.keys.push(Key::Tab);
    d.frame();
    d.frame();
    let (input, _) = d.first_of(Role::TextInput);
    assert_eq!(d.ctx.accessibility().focus, input);
}

#[test]
fn assistive_actions_click_set_values_and_step_sliders() {
    let mut d = form(Form::default());
    act(&mut d, Role::Button, Action::Click, None);
    assert_eq!(d.app.clicks, 1);
    act(&mut d, Role::CheckBox, Action::Click, None);
    assert!(d.app.agree);
    act(
        &mut d,
        Role::TextInput,
        Action::SetValue,
        Some(ActionData::Value("李四".into())),
    );
    assert_eq!(d.app.name, "李四");
    act(&mut d, Role::Slider, Action::Increment, None);
    act(&mut d, Role::Slider, Action::Increment, None);
    assert_eq!(d.app.volume, 2.0);
    act(&mut d, Role::Slider, Action::Decrement, None);
    assert_eq!(d.app.volume, 1.0);
    act(&mut d, Role::Button, Action::Focus, None);
    let (button, _) = d.first_of(Role::Button);
    assert_eq!(d.ctx.accessibility().focus, button);
}

#[test]
fn trees_are_valid_for_the_platform_adapters() {
    // `accesskit_consumer`, used by platform adapters, fails on incomplete trees.
    let mut d = form(Form {
        dialog: true,
        ..Form::default()
    });
    let tree = accesskit_consumer::Tree::new(d.ctx.accessibility(), true);
    assert!(tree.state().root().children().count() > 0);
    d.app.dialog = false;
    d.ctx.input.keys.push(Key::Escape);
    d.frame();
    act(&mut d, Role::ComboBox, Action::Click, None);
    assert_eq!(d.first(Role::ComboBox).is_expanded(), Some(true));
    assert_eq!(d.first(Role::ListBox).children().len(), 2);
    let tree = accesskit_consumer::Tree::new(d.ctx.accessibility(), true);
    assert!(tree.state().root().children().count() > 0);
}

#[test]
fn duplicate_keys_keep_the_tree_valid() {
    // Two items under one key share an id, and a screen reader is often the first to see it.
    struct Duplicates;
    impl App for Duplicates {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.column().gap(8).children(|ui| {
                for name in ["Ada", "Ada", "Grace"] {
                    ui.key(name, |ui| {
                        ui.button(name);
                        ui.text_input(&mut String::new()).placeholder(name);
                    });
                }
            });
        }
    }
    let mut r = Offscreen::new(300.0, 300.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::light());
    ctx.frame(&mut r, &mut Duplicates);
    ctx.frame(&mut r, &mut Duplicates);
    let update = ctx.accessibility();
    let buttons = (update.nodes.iter()).filter(|(_, n)| n.role() == Role::Button);
    assert_eq!(buttons.count(), 2);
    let tree = accesskit_consumer::Tree::new(update, true);
    assert!(tree.state().root().children().count() > 0);
}

#[test]
fn focus_on_a_control_the_tree_leaves_out_falls_on_the_window() {
    // A widget described as a button speaks for what it contains, so the input is not listed.
    struct Card;
    impl Widget for Card {
        fn show(self, ui: &mut Ui<'_>) -> Response {
            let ((), response) = ui.container(Style::column().p(8)).children_with_response(|ui| {
                ui.text_input(&mut String::new()).placeholder("Name");
            });
            response
        }
    }
    struct Form;
    impl App for Form {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.add(Card).aria_role(Role::Button).aria_label("Card");
        }
    }
    let mut r = Offscreen::new(300.0, 200.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::light());
    ctx.frame(&mut r, &mut Form);
    ctx.input.keys.push(Key::Tab);
    ctx.frame(&mut r, &mut Form);
    ctx.frame(&mut r, &mut Form);
    let update = ctx.accessibility();
    assert!(update.nodes.iter().all(|(_, n)| n.role() != Role::TextInput));
    assert_eq!(update.focus, update.tree.as_ref().unwrap().root);
    accesskit_consumer::Tree::new(update, true);
}

#[test]
fn read_only_inputs_only_advertise_and_accept_focus() {
    let mut d = form(Form {
        name: "original".into(),
        read_only: true,
        ..Form::default()
    });
    let (target_node, node) = d.first_of(Role::TextInput);
    assert!(node.supports_action(Action::Focus));
    assert!(!node.supports_action(Action::SetValue));
    let accepted = d.ctx.accessibility_action(ActionRequest {
        action: Action::SetValue,
        target_tree: TreeId::ROOT,
        target_node,
        data: Some(ActionData::Value("replacement".into())),
    });
    assert!(!accepted);
    d.frame();
    assert_eq!(d.app.name, "original");
}

/// Pairs of controls for requests queued before one frame.
struct Pair {
    sliders: [f64; 2],
    text: [String; 2],
    clicks: [u32; 2],
}

impl App for Pair {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.column().gap(8).children(|ui| {
            for (i, value) in self.sliders.iter_mut().enumerate() {
                ui.slider(value, 0.0..=10.0).step(1.0).aria_label(format!("Slider {i}"));
            }
            for (i, text) in self.text.iter_mut().enumerate() {
                ui.text_input(text).aria_label(format!("Text {i}"));
            }
            for (i, clicks) in self.clicks.iter_mut().enumerate() {
                *clicks += u32::from(ui.button(format!("Button {i}")).clicked());
            }
        });
    }
}

fn pair() -> (Offscreen, Context, Pair) {
    let mut r = Offscreen::new(400.0, 320.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::light());
    let mut app = Pair {
        sliders: [2.0, 6.0],
        text: ["old 0".into(), "old 1".into()],
        clicks: [0, 0],
    };
    ctx.frame(&mut r, &mut app);
    (r, ctx, app)
}

/// Sends `action` to the node labeled `label`.
fn request(ctx: &mut Context, label: &str, action: Action, data: Option<ActionData>) {
    let nodes = ctx.accessibility().nodes;
    let (target_node, _) = nodes
        .iter()
        .find(|(_, n)| n.label() == Some(label))
        .unwrap_or_else(|| panic!("no {label}"));
    let request = ActionRequest {
        action,
        target_tree: TreeId::ROOT,
        target_node: *target_node,
        data,
    };
    assert!(ctx.accessibility_action(request), "{label}");
}

fn node_of(ctx: &Context, label: &str) -> NodeId {
    let nodes = ctx.accessibility().nodes;
    nodes
        .into_iter()
        .find(|(_, n)| n.label() == Some(label))
        .map(|(id, _)| id)
        .unwrap()
}

#[test]
fn requests_queued_before_a_frame_each_reach_their_target() {
    let (mut r, mut ctx, mut app) = pair();
    request(&mut ctx, "Slider 0", Action::Increment, None);
    request(&mut ctx, "Slider 1", Action::Increment, None);
    for i in 0..2 {
        let value = Some(ActionData::Value(format!("new {i}").into()));
        request(&mut ctx, &format!("Text {i}"), Action::SetValue, value);
    }
    request(&mut ctx, "Button 0", Action::Click, None);
    request(&mut ctx, "Button 1", Action::Click, None);
    // Six requests, one per pass: they may take a second frame.
    assert!(ctx.frame(&mut r, &mut app).repaint);
    ctx.frame(&mut r, &mut app);
    assert_eq!(app.sliders, [3.0, 7.0]);
    assert_eq!(app.text, ["new 0", "new 1"]);
    assert_eq!(app.clicks, [1, 1]);
}

#[test]
fn a_step_then_a_focus_elsewhere_steps_the_first_control() {
    let (mut r, mut ctx, mut app) = pair();
    request(&mut ctx, "Slider 0", Action::Increment, None);
    request(&mut ctx, "Text 1", Action::Focus, None);
    ctx.frame(&mut r, &mut app);
    assert_eq!(app.sliders, [3.0, 6.0]);
    assert_eq!(ctx.accessibility().focus, node_of(&ctx, "Text 1"));
}

#[test]
fn requests_beyond_a_frame_carry_over_in_order() {
    let (mut r, mut ctx, mut app) = pair();
    for _ in 0..4 {
        request(&mut ctx, "Slider 0", Action::Increment, None);
        request(&mut ctx, "Slider 1", Action::Decrement, None);
    }
    let mut frames = 0;
    while ctx.frame(&mut r, &mut app).repaint {
        frames += 1;
        assert!(frames < 10, "settles");
    }
    assert_eq!(app.sliders, [6.0, 2.0]);
    assert_eq!(ctx.accessibility().focus, node_of(&ctx, "Slider 1"));
}

#[test]
fn typed_text_reaches_the_focused_field_before_a_request_moves_focus() {
    let (mut r, mut ctx, mut app) = pair();
    request(&mut ctx, "Text 0", Action::Focus, None);
    ctx.frame(&mut r, &mut app);
    ctx.input.text.push('!');
    request(&mut ctx, "Text 1", Action::Focus, None);
    ctx.frame(&mut r, &mut app);
    assert_eq!(app.text, ["old 0!", "old 1"]);
    assert_eq!(ctx.accessibility().focus, node_of(&ctx, "Text 1"));
}

#[test]
fn a_pointer_click_and_a_requested_click_in_one_frame_both_count() {
    let (mut r, mut ctx, mut app) = pair();
    let nodes = ctx.accessibility().nodes;
    let (_, button) = nodes.iter().find(|(_, n)| n.label() == Some("Button 0")).unwrap();
    let b = button.bounds().unwrap();
    ctx.input.pointer = Some((((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32));
    ctx.input.pressed = true;
    ctx.frame(&mut r, &mut app);
    request(&mut ctx, "Button 1", Action::Click, None);
    ctx.input.released = true;
    ctx.frame(&mut r, &mut app);
    assert_eq!(app.clicks, [1, 1]);
}

#[test]
fn a_request_behind_a_dialog_an_earlier_one_opened_is_dropped() {
    #[derive(Default)]
    struct Confirm {
        behind: u32,
    }
    impl App for Confirm {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            if ui.button("Delete").clicked() {
                ui.open_dialog("confirm");
            }
            self.behind += u32::from(ui.button("Behind").clicked());
            ui.dialog("confirm").title("Delete the file?").children(|ui| {
                ui.text("It cannot be restored.");
            });
        }
    }
    let mut r = Offscreen::new(400.0, 320.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::light());
    let mut app = Confirm::default();
    ctx.frame(&mut r, &mut app);
    request(&mut ctx, "Delete", Action::Click, None);
    request(&mut ctx, "Behind", Action::Click, None);
    ctx.frame(&mut r, &mut app);
    ctx.frame(&mut r, &mut app);
    let nodes = ctx.accessibility().nodes;
    assert!(nodes.iter().any(|(_, n)| n.role() == Role::Dialog), "open");
    assert_eq!(app.behind, 0);
}

#[test]
fn controls_are_described_by_the_app_else_by_their_tooltip() {
    #[derive(Default)]
    struct Settings {
        sync: bool,
        name: String,
        fruit: usize,
    }

    impl App for Settings {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.switch(&mut self.sync, "Sync")
                .tooltip("Syncs now")
                .aria_description("Every hour");
            ui.button("Save").tooltip("Writes the file");
            ui.button("Close").tooltip("Close");
            ui.combobox(&mut self.fruit, &[(0, "Pear")])
                .aria_label("Fruit")
                .aria_description("One a day");
            ui.field("Name").description("As on the passport").children(|ui| {
                ui.text_input(&mut self.name).tooltip("Your name");
            });
        }
    }

    let d = Driver::new(Settings::default());
    for (role, name, description) in [
        (Role::Switch, "Sync", Some("Every hour")),
        (Role::Button, "Save", Some("Writes the file")),
        // The tooltip only repeats the name.
        (Role::Button, "Close", None),
        (Role::TextInput, "Name", Some("As on the passport")),
        // The input inside a combobox is what is named and described.
        (Role::ComboBox, "Fruit", Some("One a day")),
    ] {
        assert_eq!(d.node(role, name).description(), description, "{name}");
    }
}
