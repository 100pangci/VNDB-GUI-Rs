//! Breadcrumb: links back up a path, the current page, and what screen readers are told.

use crate::common::Driver;
use cpui::accesskit::{AriaCurrent, Role};
use cpui::{App, Key, Ui};

#[derive(Default)]
struct Path {
    visited: Vec<&'static str>,
}

impl App for Path {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let visited = ui.breadcrumb().children(|path| {
            let mut clicked = None;
            for name in ["Home", "Docs"] {
                if path.item(name).clicked() {
                    clicked = Some(name);
                }
            }
            path.current("Widgets");
            clicked
        });
        self.visited.extend(visited);
    }
}

#[test]
fn a_breadcrumb_is_a_named_landmark_of_links_and_the_current_page() {
    let mut d = Driver::new(Path::default());
    assert_eq!(
        d.nodes().iter().filter(|(_, n)| n.role() == Role::Link).count(),
        2
    );
    d.node(Role::Navigation, "Breadcrumb");
    let current = d.node(Role::Label, "Widgets");
    assert_eq!(current.aria_current(), Some(AriaCurrent::Page));

    // Enter on the focused link, or a click, reports the part once; the current page is no link.
    d.key(Key::Tab);
    d.key(Key::Enter);
    assert_eq!(d.app.visited, ["Home"]);
    d.click(Role::Link, "Docs");
    assert_eq!(d.app.visited, ["Home", "Docs"]);
}

struct Icons;

impl App for Icons {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.breadcrumb().children(|path| {
            path.item("Home");
            path.item("Home").icon(cpui::IconName::Home);
        });
    }
}

#[test]
fn an_icon_goes_before_the_text_of_a_part() {
    let d = Driver::new(Icons);
    let width = |n: usize| {
        let links = d.nodes().into_iter().filter(|(_, n)| n.role() == Role::Link);
        let bounds = links.map(|(_, n)| n.bounds().unwrap()).nth(n).unwrap();
        bounds.x1 - bounds.x0
    };
    assert!(width(1) > width(0) + 12.0, "{} and {}", width(0), width(1));
}
