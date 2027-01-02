//! Tests for popups that reach past a small window.

use cpui_render::Rect;

use crate::app::App;
use crate::context::Context;
use crate::offscreen::Offscreen;
use crate::theme::Theme;
use crate::ui::Ui;

#[derive(Default)]
struct Pin {
    last: Rect,
    chosen: bool,
}

impl App for Pin {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let more = ui.button("More").response();
        ui.dropdown_menu(&more).children(|ui| {
            ui.menu_item("Copy");
            ui.menu_item("Save");
            ui.menu_item("Zoom");
            let close = ui.menu_item("Close").response();
            self.chosen |= close.clicked();
            self.last = close.rect();
        });
    }
}

#[test]
fn a_menu_past_a_small_window_is_laid_out_on_the_screen_and_chosen_from() {
    let mut target = Offscreen::new(80.0, 60.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::light());
    let mut app = Pin::default();
    let click = |ctx: &mut Context, target: &mut Offscreen, app: &mut Pin, at: (f32, f32)| {
        ctx.input.pointer = Some(at);
        (ctx.input.pressed, ctx.input.down) = (true, true);
        ctx.frame(target, app);
        (ctx.input.released, ctx.input.down) = (true, false);
        ctx.frame(target, app);
    };
    ctx.set_screen(Some(Rect::new(-200.0, -200.0, 600.0, 600.0)), true);
    ctx.frame(&mut target, &mut app);
    click(&mut ctx, &mut target, &mut app, (20.0, 12.0));
    ctx.frame(&mut target, &mut app);

    assert_eq!(ctx.detached().len(), 1);
    assert!(app.last.y > 60.0, "the last row is below the window");
    let row = (app.last.x + 4.0, app.last.y + app.last.h / 2.0);
    click(&mut ctx, &mut target, &mut app, row);
    assert!(app.chosen);
}
