//! The popup windows of one window: where the popups that reach past it are drawn, and the input
//! they send back to it.

use std::sync::Arc;

use cpui_render::{Rect, Renderer};
use winit::dpi::{PhysicalPosition, PhysicalSize, Position, Size};
use winit::event::WindowEvent;
use winit::event_loop::ActiveEventLoop;
use winit::window::{Window as WinitWindow, WindowId};

use super::view::{View, window_level, winit_cursor};
use crate::app::App;
use crate::input::CursorIcon;
use crate::platform;

struct PopupWindow {
    window: Arc<WinitWindow>,
    renderer: Renderer,
    /// Where it was last put, in physical pixels of the screen: left, top, width and height.
    placed: Option<(i32, i32, u32, u32)>,
    cursor: Option<CursorIcon>,
    shown: bool,
}

/// The popup windows of a window that lets popups reach past it.
#[derive(Default)]
pub(super) struct Popups {
    windows: Vec<PopupWindow>,
    /// The popup window the pointer is over.
    pointer: Option<usize>,
    /// The screen around the window, in physical pixels from its content, and whether popups
    /// can show shadows; read again once forgotten.
    screen: Option<(Option<Rect>, bool)>,
}

impl Popups {
    /// Whether any popup has a window.
    pub(super) fn open(&self) -> bool {
        !self.windows.is_empty()
    }

    /// Whether the pointer is over a popup window, and so has not left the window.
    pub(super) fn has_pointer(&self) -> bool {
        self.pointer.is_some()
    }

    /// The pointer is over the window itself again.
    pub(super) fn pointer_returned(&mut self) {
        self.pointer = None;
    }

    /// Reads the screen again before the next frame: the window moved or changed screens.
    pub(super) fn forget_screen(&mut self) {
        self.screen = None;
    }

    pub(super) fn index_of(&self, id: WindowId) -> Option<usize> {
        self.windows.iter().position(|popup| popup.window.id() == id)
    }
}

impl View {
    /// On Apple platforms detached popups have their own reclaimable surfaces.
    pub(super) fn idle_renderers(&mut self) -> impl Iterator<Item = &mut Renderer> {
        let main = self.surface.iter_mut().map(|surface| &mut surface.renderer);
        #[cfg(target_vendor = "apple")]
        let main = main.chain(self.popups.windows.iter_mut().map(|popup| &mut popup.renderer));
        main
    }

    /// Tells the next frame how far popups may reach, if they may leave the window.
    pub(super) fn place_popups(&mut self) {
        if !self.options.popups_outside {
            return;
        }
        let Some(window) = self.window().cloned() else {
            return;
        };
        let (screen, shadows) = *self.popups.screen.get_or_insert_with(|| {
            let screen = platform::popup::screen_around(&window);
            // Asked only where popups leave the window: it takes a connection to X.
            let shadows = screen.is_some() && platform::popup::shows_alpha();
            (screen, shadows)
        });
        // An X11 popup window stays above other applications, so only the focused window has any.
        let x11 = cfg!(all(
            unix,
            not(any(target_vendor = "apple", target_os = "android"))
        ));
        let screen = screen.filter(|_| !x11 || self.ctx.window_focused);
        let scale = self.input_scale() as f32;
        let screen = screen.map(|area| {
            Rect::new(
                area.x / scale,
                area.y / scale,
                area.w / scale,
                area.h / scale,
            )
        });
        self.ctx.set_screen(screen, shadows);
    }

    /// Keep the indices of surviving popups and drop presses that can no longer end.
    pub(super) fn truncate_popups(&mut self, count: usize) {
        if count < self.popups.windows.len() {
            self.other_buttons.retain(|&(_, popup)| popup.is_none_or(|index| index < count));
            self.popups.windows.truncate(count);
            self.popups.pointer = self.popups.pointer.filter(|&at| at < count);
        }
    }

    /// Gives each popup of the frame just drawn its window, and draws it.
    pub(super) fn draw_popups<A: App>(&mut self, event_loop: &ActiveEventLoop, app: &mut A) {
        let count = self.ctx.detached().len();
        self.truncate_popups(count);
        if count == 0 || !self.shown {
            return;
        }
        let Some(surface) = &self.surface else {
            return;
        };
        let host = Arc::clone(&surface.window);
        let fonts = surface.renderer.font_system().clone();
        let Ok(content) = host.inner_position() else {
            return;
        };
        let display = host.scale_factor();
        let shadows = self.popups.screen.is_some_and(|(_, shadows)| shadows);
        for index in 0..count {
            let (x0, y0, x1, y1) = self.ctx.detached()[index].pixels;
            let placed = (
                content.x + x0,
                content.y + y0,
                (x1 - x0).max(1) as u32,
                (y1 - y0).max(1) as u32,
            );
            // macOS places windows in points of the desktop, other systems in pixels.
            let (position, size) = geometry(placed, display);
            if index == self.popups.windows.len() {
                let attributes = WinitWindow::default_attributes()
                    .with_title(self.options.title.clone())
                    .with_decorations(false)
                    .with_resizable(false)
                    .with_active(false)
                    .with_visible(false)
                    // Windows needs no transparency from winit for its bitmap.
                    .with_transparent(shadows && !cfg!(windows))
                    .with_window_level(window_level(self.options.always_on_top))
                    .with_position(position)
                    .with_inner_size(size);
                let attributes = platform::popup::attributes(attributes, &host);
                let created = event_loop.create_window(attributes).ok().and_then(|window| {
                    let window = Arc::new(window);
                    platform::popup::created(&window);
                    let background = self.ctx.theme().background;
                    let renderer =
                        Renderer::with_font_system(Arc::clone(&window), background, fonts.clone());
                    let mut renderer = renderer.ok()?;
                    self.configure_renderer(&mut renderer, shadows);
                    Some(PopupWindow {
                        window,
                        renderer,
                        placed: None,
                        cursor: None,
                        shown: false,
                    })
                });
                // Where no window can be had, popups stay in the window from the next frame.
                let Some(popup) = created else {
                    self.popups.screen = Some((None, shadows));
                    self.redraw();
                    return;
                };
                self.popups.windows.push(popup);
            }
            let popup = &mut self.popups.windows[index];
            if popup.placed.replace(placed) != Some(placed) {
                popup.window.set_outer_position(position);
                let _ = popup.window.request_inner_size(size);
                // AppKit keeps the bottom edge of a window without a title bar.
                if cfg!(target_os = "macos") {
                    popup.window.set_outer_position(position);
                }
            }
            if popup.cursor.replace(self.cursor) != Some(self.cursor) {
                popup.window.set_cursor(winit_cursor(self.cursor));
            }
            // A window on a screen of another scale draws at the scale of its host.
            let zoom = f64::from(self.ctx.zoom()) * display / popup.window.scale_factor();
            popup.renderer.set_zoom(zoom as f32);
            // The host may already be idle. Retry a missed popup frame on its next refresh.
            if !self.ctx.draw_detached(index, &mut popup.renderer, app) {
                self.set_ticking(true);
                continue;
            }
            if !popup.shown {
                platform::show_window(&popup.window, false, Some(&host));
                popup.shown = true;
            }
        }
    }

    /// Input and events of popup window `index`, which are those of the window at other places.
    pub(super) fn popup_event(&mut self, index: usize, event: WindowEvent, trace: bool) {
        if matches!(event, WindowEvent::Destroyed) {
            // The next frame recreates any still-open popup at its original index.
            if self.popups.pointer.is_some_and(|at| at >= index) {
                self.ctx.cancel_pointer();
                self.ctx.pointer_left();
            }
            self.truncate_popups(index);
            self.redraw();
            return;
        }
        // From the popup window's corner to the window's content.
        let Some(&(x, y, ..)) = self.ctx.detached().get(index).map(|popup| &popup.pixels) else {
            return;
        };
        let shift = |at: PhysicalPosition<f64>| {
            PhysicalPosition::new(at.x + f64::from(x), at.y + f64::from(y))
        };
        match event {
            #[cfg(target_vendor = "apple")]
            WindowEvent::Occluded(occluded) => {
                self.popups.windows[index].renderer.set_occluded(occluded);
                if !occluded {
                    self.redraw();
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.popups.pointer = Some(index);
                let at = shift(position).to_logical::<f32>(self.input_scale());
                self.pointer_at(at.x, at.y);
            }
            WindowEvent::CursorEntered { .. } => self.popups.pointer = Some(index),
            WindowEvent::CursorLeft { .. } => {
                if self.popups.pointer == Some(index) {
                    self.popups.pointer = None;
                    self.pointer_gone();
                }
            }
            WindowEvent::Touch(mut touch) => {
                touch.location = shift(touch.location);
                self.input(WindowEvent::Touch(touch), trace);
            }
            WindowEvent::MouseInput { button, state, .. } => {
                self.mouse_button(button, state, Some(index), trace)
            }
            WindowEvent::MouseWheel { .. }
            | WindowEvent::PinchGesture { .. }
            | WindowEvent::ModifiersChanged(_) => self.input(event, trace),
            WindowEvent::RedrawRequested
            | WindowEvent::Resized(_)
            | WindowEvent::ScaleFactorChanged { .. } => self.redraw(),
            _ => {}
        }
    }
}

/// `placed` as winit takes a position and a size, for a host of `display` scale.
fn geometry((x, y, width, height): (i32, i32, u32, u32), display: f64) -> (Position, Size) {
    let position = PhysicalPosition::new(x, y);
    let size = PhysicalSize::new(width, height);
    if cfg!(target_os = "macos") {
        return (
            position.to_logical::<f64>(display).into(),
            size.to_logical::<f64>(display).into(),
        );
    }
    (position.into(), size.into())
}
