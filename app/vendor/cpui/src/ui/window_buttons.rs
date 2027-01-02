//! The window's buttons in an integrated title bar, which cpui draws where the system has none of
//! its own there: on Windows and Linux.

use crate::window::TitleBarInsets;
use crate::{IconName, Id, Style, Ui, layout::Place};

/// Logical pixels of one button along the bar, and the bar's height.
const WIDTH: f32 = if cfg!(windows) { 46.0 } else { 36.0 };
const HEIGHT: f32 = 32.0;

/// One of the window's buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Control {
    Minimize,
    Maximize,
    Close,
}

/// The buttons at each end of the title bar, from left to right.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Controls {
    left: [Option<Control>; 3],
    right: [Option<Control>; 3],
}

impl Controls {
    /// All three on the right, as Windows and most desktops have them.
    pub(crate) const DEFAULT: Controls = Controls {
        left: [None; 3],
        right: [
            Some(Control::Minimize),
            Some(Control::Maximize),
            Some(Control::Close),
        ],
    };

    /// A desktop's button layout, such as `menu:minimize,maximize,close`: the names before the
    /// colon are on the left. Names of anything but these three buttons are skipped.
    #[cfg_attr(
        not(all(unix, not(any(target_vendor = "apple", target_os = "android")))),
        allow(dead_code, reason = "only Linux desktops arrange the buttons")
    )]
    pub(crate) fn from_layout(layout: &str) -> Controls {
        let side = |names: &str| {
            compact(names.split(',').filter_map(|name| match name.trim() {
                "minimize" => Some(Control::Minimize),
                "maximize" => Some(Control::Maximize),
                "close" => Some(Control::Close),
                _ => None,
            }))
        };
        let (left, right) = layout.split_once(':').unwrap_or((layout, ""));
        Controls {
            left: side(left),
            right: side(right),
        }
    }

    /// Without the buttons `keep` turns down.
    pub(crate) fn retain(self, keep: impl Fn(Control) -> bool) -> Controls {
        let side = |side: [Option<Control>; 3]| {
            compact(side.into_iter().flatten().filter(|&control| keep(control)))
        };
        Controls {
            left: side(self.left),
            right: side(self.right),
        }
    }

    /// The room the buttons take of the title bar.
    pub(crate) fn insets(&self) -> TitleBarInsets {
        let width = |side: &[Option<Control>; 3]| side.iter().flatten().count() as f32 * WIDTH;
        let (left, right) = (width(&self.left), width(&self.right));
        let height = if left + right > 0.0 { HEIGHT } else { 0.0 };
        TitleBarInsets::new(left, right, height)
    }
}

fn compact(controls: impl Iterator<Item = Control>) -> [Option<Control>; 3] {
    let mut side = [None; 3];
    for (slot, control) in side.iter_mut().zip(controls) {
        *slot = Some(control);
    }
    side
}

impl Ui<'_> {
    /// Draws the window's buttons over the top corners, above the app's content and dialogs.
    pub(crate) fn window_buttons(&mut self) {
        let controls = self.ctx.window_controls;
        if controls == Controls::default() {
            return;
        }
        let bar = self.ctx.title_bar_insets;
        let row = Style::row().items_start();
        self.float_layer(Place::Fill, row, false, |ui| {
            let ends = [(controls.left, bar.left), (controls.right, bar.right)];
            for (end, (side, room)) in ends.into_iter().enumerate() {
                // The second end is flush right.
                if end == 1 {
                    ui.spacer();
                }
                let width = room / side.iter().flatten().count().max(1) as f32;
                for control in side.into_iter().flatten() {
                    ui.window_button(control, width, bar.height);
                }
            }
        });
    }

    fn window_button(&mut self, control: Control, width: f32, height: f32) {
        let (locale, maximized) = (self.ctx.locale, self.ctx.window_maximized);
        let (icon, label) = match control {
            Control::Minimize => (IconName::Minus, locale.minimize),
            Control::Maximize if maximized => (IconName::WindowRestore, locale.restore),
            Control::Maximize => (IconName::WindowMaximize, locale.maximize),
            Control::Close => (IconName::Close, locale.close),
        };
        // Not of the app's widgets, so what the app builds never changes it.
        let id = Id::ROOT.with(("window button", control as u8));
        // Out of the Tab order, as the system's buttons are.
        let response = self.respond_with_focus(id, false);
        if response.press_started {
            // A press leaves the focus where it was, as on the system's title bar.
            self.ctx.focus_claimed = true;
        }
        if response.clicked {
            match control {
                Control::Minimize => self.minimize_window(),
                Control::Maximize => self.set_window_maximized(!maximized),
                Control::Close => self.request_close(),
            }
        }
        if control == Control::Maximize {
            // Windows 11 opens Snap Layouts over it.
            self.ctx.maximize_button = Some(id);
        }
        let t = self.ctx.theme;
        let hover = if response.hovered { 1.0 } else { 0.0 };
        let hover = self.ctx.animate(id, 0, hover);
        let (over, down, ink) = match control {
            Control::Close => (t.danger, t.danger_active, t.danger_foreground),
            _ => (t.muted, t.muted.mix(t.foreground, 0.06), t.foreground),
        };
        let background = match response.pressed {
            true => down,
            false => over.alpha(0.0).mix(over, hover),
        };
        let rest = match self.ctx.window_focused {
            true => t.foreground,
            false => t.muted_foreground,
        };
        let color = if response.pressed {
            ink
        } else {
            rest.mix(ink, hover)
        };
        let style = Style::row().w(width).h(height).center().bg(background);
        let node = self.open(style, crate::element::Content::Box);
        self.ctx.widgets.push((id, node));
        self.icon_leaf(icon, height / 2.0, color);
        self.ctx.tree.close();
        let label = self.push_text(label);
        self.describe(id, node, accesskit::Role::Button).label = label;
    }
}
