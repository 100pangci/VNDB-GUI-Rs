//! Popups that reach past the window and are drawn in windows of their own.

use cpui_render::{Rect, Renderer};

use super::Context;
use crate::App;
use crate::layout::leaves_window;

/// A floating layer shown in a popup window.
pub(crate) struct Detached {
    node: usize,
    layer: u16,
    /// What it draws, in the window's physical pixels: left, top, right and bottom.
    pub(crate) pixels: (i32, i32, i32, i32),
}

impl Context {
    /// Lays popups out on the screen around the window, given as `screen` in the window's
    /// coordinates, or in the window with `None`. Without `shadows`, as where the desktop cannot
    /// show a window's alpha, a popup window holds the popup's box alone.
    pub(crate) fn set_screen(&mut self, screen: Option<Rect>, shadows: bool) {
        self.tree.screen = screen;
        self.popup_shadows = shadows;
    }

    /// Picks the floats of the last pass that reach past the window, and those inside them,
    /// which their windows would cover, but none under a modal. Returns whether there are more
    /// or fewer than before.
    pub(super) fn detach_floats(&mut self) -> bool {
        let before = self.detached.len();
        let mut detached = std::mem::take(&mut self.detached);
        detached.clear();
        if self.tree.screen.is_some() {
            let window = self.tree.nodes[0].rect.inset(-0.5, -0.5);
            let floor = self.modal_floor();
            for (i, node) in self.tree.nodes.iter().enumerate() {
                let Some(place) = self.tree.place_of(node) else {
                    continue;
                };
                let layer = self.layers[i];
                if layer < floor {
                    continue;
                }
                let parent = self.layer_parents[usize::from(layer)];
                let within = detached.iter().any(|d: &Detached| d.layer == parent);
                let rect = self.tree.window_rect(i);
                let outside = leaves_window(place, node.at_pointer)
                    && (rect.x < window.x
                        || rect.y < window.y
                        || rect.right() > window.right()
                        || rect.bottom() > window.bottom());
                if !(within || outside) || rect.w <= 0.0 || rect.h <= 0.0 {
                    continue;
                }
                if self.opacities[i] <= 0.0 {
                    continue;
                }
                let ink = self.shadow_ink(i).filter(|_| self.popup_shadows);
                let ink = ink.unwrap_or(rect);
                let s = self.scale;
                detached.push(Detached {
                    node: i,
                    layer,
                    pixels: (
                        (rect.x.min(ink.x) * s).floor() as i32,
                        (rect.y.min(ink.y) * s).floor() as i32,
                        (rect.right().max(ink.right()) * s).ceil() as i32,
                        (rect.bottom().max(ink.bottom()) * s).ceil() as i32,
                    ),
                });
            }
        }
        // Their windows stack in this order, so those on top come last.
        detached.sort_unstable_by_key(|d| d.layer);
        self.detached = detached;
        self.detached.len() != before
    }

    /// Whether `layer` is drawn in a popup window.
    pub(crate) fn is_detached(&self, layer: u16) -> bool {
        self.detached.iter().any(|d| d.layer == layer)
    }

    /// The popups that have windows of their own, the lowest first.
    pub(crate) fn detached(&self) -> &[Detached] {
        &self.detached
    }

    /// Draws popup `index` of the last frame into `renderer`, whose canvas is that popup's
    /// window.
    pub(crate) fn draw_detached<A: App>(
        &self,
        index: usize,
        renderer: &mut Renderer,
        app: &mut A,
    ) -> bool {
        let Some(popup) = self.detached.get(index) else {
            return false;
        };
        self.sync_renderer(renderer);
        let (x, y, ..) = popup.pixels;
        renderer.draw_frame(false, |frame| {
            frame.at_origin((x, y), |frame| {
                crate::paint::paint_detached(self, frame, app, popup.node, popup.layer);
            });
        })
    }
}

#[cfg(test)]
mod tests;
