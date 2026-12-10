//! Interface zoom: the layout, the pointer and assistive technology follow it.

use crate::common::Driver;
use cpui::accesskit::Role;
use cpui::{App, Ui};

#[derive(Default)]
struct Zoomed {
    zoom: Option<f32>,
    size: (f32, f32),
    clicks: u32,
}

impl App for Zoomed {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        if let Some(zoom) = self.zoom.take() {
            ui.set_zoom(zoom);
        }
        self.size = ui.window_size();
        ui.column().p(10).children(|ui| {
            self.clicks += u32::from(ui.button("Click").clicked());
        });
    }
}

#[test]
fn zoom_scales_the_layout_the_pointer_and_assistive_technology() {
    let mut d = Driver::with_size(Zoomed::default(), 400.0, 300.0);
    d.app.zoom = Some(2.0);
    d.frame();
    // The window keeps its size, so the interface has half the room.
    assert_eq!(d.app.size, (200.0, 150.0));
    let tree = d.ctx.accessibility();
    let root = tree.nodes.iter().find(|(id, _)| *id == tree.tree.as_ref().unwrap().root);
    let scale = root.unwrap().1.transform().unwrap().as_coeffs();
    assert_eq!(scale, [2.0, 0.0, 0.0, 2.0, 0.0, 0.0]);
    d.click(Role::Button, "Click");
    assert_eq!(d.app.clicks, 1);
    // Zoom stays within the range the text size has.
    for (asked, zoom) in [(10.0, 3.0), (0.1, 0.5), (f32::NAN, 1.0)] {
        d.app.zoom = Some(asked);
        d.frame();
        assert_eq!(d.ctx.zoom(), zoom, "{asked}");
    }
}
