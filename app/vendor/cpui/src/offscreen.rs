//! Drawing into memory without a window.

use cpui_render::{Color, FontSet, Renderer, Snapshot};

use crate::app::Error;

/// An in-memory target sized in logical or physical pixels at a display scale.
///
/// Draw with [`Context::frame`](crate::Context::frame), read with [`Offscreen::snapshot`].
///
/// # Examples
///
/// ```
/// use cpui::{Context, Offscreen, Theme};
///
/// # fn main() -> Result<(), cpui::Error> {
/// # struct Hello;
/// # impl cpui::App for Hello {
/// #     fn ui(&mut self, ui: &mut cpui::Ui<'_>) {
/// #         ui.text("Hello");
/// #     }
/// # }
/// # let mut app = Hello;
/// let mut target = Offscreen::new(200.0, 100.0, 2.0)?;
/// let mut ctx = Context::new(Theme::dark());
/// ctx.frame(&mut target, &mut app);
///
/// let snapshot = target.snapshot();
/// assert_eq!((snapshot.width, snapshot.height), (400, 200));
/// assert_eq!(snapshot.pixels.len(), 400 * 200);
/// # Ok(())
/// # }
/// ```
pub struct Offscreen {
    pub(crate) renderer: Renderer,
}

impl Offscreen {
    /// Creates a target in logical pixels using the platform's default fonts.
    ///
    /// # Errors
    ///
    /// Returns an error when no usable font can be found.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Offscreen;
    ///
    /// # fn main() -> Result<(), cpui::Error> {
    /// let target = Offscreen::new(320.0, 240.0, 2.0)?;
    /// // The size is converted to physical pixels by the scale factor.
    /// assert_eq!(target.snapshot().width, 640);
    /// # Ok(())
    /// # }
    /// ```
    pub fn new(width: f32, height: f32, scale: f32) -> Result<Offscreen, Error> {
        Self::with_fonts(width, height, scale, &FontSet::default())
    }

    /// Creates a target with the host's physical pixel dimensions and the default fonts.
    ///
    /// Pass a window or texture size directly. The scale sets the logical viewport size.
    /// A nonpositive or nonfinite scale uses 1. Sizes too large to represent give an empty image.
    ///
    /// # Errors
    ///
    /// Returns an error when no usable font can be found.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Offscreen;
    ///
    /// # fn main() -> Result<(), cpui::Error> {
    /// let target = Offscreen::new_physical(901, 600, 1.75)?.transparent(true);
    /// let image = target.snapshot();
    /// assert_eq!((image.width, image.height), (901, 600));
    /// # Ok(())
    /// # }
    /// ```
    pub fn new_physical(width_px: u32, height_px: u32, scale: f32) -> Result<Offscreen, Error> {
        let background = Color::hex(0xffffff);
        Self::from_renderer(Renderer::offscreen_physical(
            width_px, height_px, scale, background,
        ))
    }

    /// Like [`Self::new`], drawing with `fonts`, as the app's own embedded with
    /// [`FontSpec::Bytes`](crate::FontSpec::Bytes); the platform's serve the characters they lack.
    /// A browser has no fonts of its own, so a target there is created this way. To change the
    /// fonts later, replace the target: the interface's state stays in its
    /// [`Context`](crate::Context).
    ///
    /// # Errors
    ///
    /// Returns an error when no usable font can be found.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{FontSet, FontSpec, Offscreen};
    ///
    /// # fn main() -> Result<(), cpui::Error> {
    /// let mut fonts = FontSet::default();
    /// fonts.ui = vec![FontSpec::Name("Georgia".into())];
    /// let target = Offscreen::with_fonts(320.0, 240.0, 2.0, &fonts)?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn with_fonts(
        width: f32,
        height: f32,
        scale: f32,
        fonts: &FontSet,
    ) -> Result<Offscreen, Error> {
        let background = Color::hex(0xffffff);
        Self::from_renderer(Renderer::offscreen_with(
            width, height, scale, background, fonts,
        ))
    }

    fn from_renderer(result: Result<Renderer, cpui_render::Error>) -> Result<Self, Error> {
        result.map(|renderer| Offscreen { renderer }).map_err(|e| Error(e.to_string()))
    }

    /// Creates a target that keeps per-pixel alpha, for a host that composites the pixels itself,
    /// such as a texture over a game scene. It draws no window background, so what the interface
    /// leaves empty stays transparent.
    ///
    /// [`Offscreen::snapshot`] returns pixels premultiplied by their alpha in sRGB-encoded space,
    /// where CPUI blends; a host that blends in linear space converts them first. Text is drawn
    /// for the theme's background, as in a window. Canvases keep alpha, so a frame is drawn once,
    /// in the areas it changes. A frame that paints what the last one did is not drawn again: its
    /// [`damaged`](crate::FrameOutput::damaged) area is 0, and
    /// [`App::paint`](crate::App::paint) does not run.
    ///
    /// # Errors
    ///
    /// Returns an error when no usable font can be found.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Context, Offscreen, Theme};
    ///
    /// # fn main() -> Result<(), cpui::Error> {
    /// # struct Hello;
    /// # impl cpui::App for Hello {
    /// #     fn ui(&mut self, ui: &mut cpui::Ui<'_>) {
    /// #         ui.button("Hello");
    /// #     }
    /// # }
    /// # let mut app = Hello;
    /// let mut target = Offscreen::new_transparent(200.0, 100.0, 1.0)?;
    /// let mut ctx = Context::new(Theme::light());
    /// ctx.frame(&mut target, &mut app);
    ///
    /// // The corner is empty and clear; the button is opaque.
    /// let snapshot = target.snapshot();
    /// assert_eq!(snapshot.pixels[0] >> 24, 0);
    /// assert!(snapshot.pixels.iter().any(|pixel| pixel >> 24 == 0xff));
    /// // Nothing changed, so the next frame is not drawn again.
    /// assert_eq!(ctx.frame(&mut target, &mut app).damaged, 0.0);
    /// # Ok(())
    /// # }
    /// ```
    pub fn new_transparent(width: f32, height: f32, scale: f32) -> Result<Offscreen, Error> {
        Offscreen::new(width, height, scale).map(|target| target.transparent(true))
    }

    /// Sets whether the target keeps per-pixel alpha, as one from [`Self::new_transparent`] does.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{FontSet, Offscreen};
    ///
    /// # fn main() -> Result<(), cpui::Error> {
    /// let fonts = FontSet::default();
    /// let target = Offscreen::with_fonts(320.0, 240.0, 1.0, &fonts)?.transparent(true);
    /// # Ok(())
    /// # }
    /// ```
    #[must_use]
    pub fn transparent(mut self, transparent: bool) -> Offscreen {
        self.renderer.set_transparent(transparent);
        self
    }

    /// Resizes the target in logical pixels at the given display scale, keeping its fonts,
    /// glyph cache and transparency.
    ///
    /// A change in physical size gives a blank snapshot. A change in size or scale redraws
    /// the whole next frame. Nonpositive dimensions give an empty image. A nonpositive or
    /// nonfinite scale uses 1.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Offscreen;
    ///
    /// # fn main() -> Result<(), cpui::Error> {
    /// let mut target = Offscreen::new_transparent(200.0, 100.0, 1.0)?;
    /// target.resize(320.0, 180.0, 1.5);
    /// let image = target.snapshot();
    /// assert_eq!((image.width, image.height), (480, 270));
    /// # Ok(())
    /// # }
    /// ```
    pub fn resize(&mut self, width: f32, height: f32, scale: f32) {
        self.renderer.resize_offscreen(width, height, scale);
    }

    /// Resizes the target like [`Self::resize`], taking the width and height in physical pixels.
    ///
    /// As with [`Self::new_physical`], sizes too large to represent give an empty image.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Offscreen;
    ///
    /// # fn main() -> Result<(), cpui::Error> {
    /// let mut target = Offscreen::new_physical(901, 600, 1.75)?;
    /// target.resize_physical(915, 908, 1.75);
    /// let image = target.snapshot();
    /// assert_eq!((image.width, image.height), (915, 908));
    /// # Ok(())
    /// # }
    /// ```
    pub fn resize_physical(&mut self, width_px: u32, height_px: u32, scale: f32) {
        self.renderer.resize_offscreen_physical(width_px, height_px, scale);
    }

    /// Returns the most recently completed frame, or a blank image after a change in pixel size.
    ///
    /// # Examples
    ///
    /// ```
    /// # struct Hello;
    /// # impl cpui::App for Hello {
    /// #     fn ui(&mut self, ui: &mut cpui::Ui<'_>) {
    /// #         ui.button("Hello");
    /// #     }
    /// # }
    /// # fn main() -> Result<(), cpui::Error> {
    /// # let mut target = cpui::Offscreen::new(200.0, 100.0, 1.0)?;
    /// # let mut ctx = cpui::Context::new(cpui::Theme::light());
    /// # let mut app = Hello;
    /// # ctx.frame(&mut target, &mut app);
    /// let snapshot = target.snapshot();
    /// assert_eq!((snapshot.width, snapshot.height), (200, 100));
    /// // Each pixel is 0xAARRGGBB; the top-left corner is the white background.
    /// assert_eq!(snapshot.pixels[0] & 0x00ff_ffff, 0xffffff);
    /// # Ok(())
    /// # }
    /// ```
    pub fn snapshot(&self) -> &Snapshot {
        let Some(image) = self.renderer.snapshot() else {
            unreachable!("an offscreen renderer always has an image");
        };
        image
    }

    /// Redraws all of the next frame.
    ///
    /// # Examples
    ///
    /// ```
    /// # struct Hello;
    /// # impl cpui::App for Hello {
    /// #     fn ui(&mut self, ui: &mut cpui::Ui<'_>) {
    /// #         ui.button("Hello");
    /// #     }
    /// # }
    /// # fn main() -> Result<(), cpui::Error> {
    /// # let mut target = cpui::Offscreen::new(200.0, 100.0, 1.0)?;
    /// # let mut ctx = cpui::Context::new(cpui::Theme::light());
    /// # let mut app = Hello;
    /// # ctx.frame(&mut target, &mut app);
    /// target.invalidate();
    /// let output = ctx.frame(&mut target, &mut app);
    /// assert!(output.drawn);
    /// # Ok(())
    /// # }
    /// ```
    pub fn invalidate(&mut self) {
        self.renderer.invalidate();
    }

    /// Hints glyphs or not, whatever the platform's default (off on macOS, on elsewhere).
    #[doc(hidden)]
    #[must_use]
    pub fn with_hinting(self, hinting: bool) -> Offscreen {
        Self {
            renderer: self.renderer.with_hinting(hinting),
        }
    }

    /// Limits drawing threads: 1 disables parallel drawing, 0 (default) decides by redrawn area.
    #[doc(hidden)]
    #[must_use]
    pub fn with_threads(self, threads: usize) -> Offscreen {
        Self {
            renderer: self.renderer.with_threads(threads),
        }
    }

    /// Cycles through `buffers` images, like a window's buffers, to test partial redraws.
    #[doc(hidden)]
    #[must_use]
    pub fn with_buffers(self, buffers: usize) -> Offscreen {
        Self {
            renderer: self.renderer.with_buffers(buffers),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Offscreen;
    use crate::{App, Context, TextAntialias, Theme, Ui};

    struct Card;

    impl App for Card {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.column().p(24).children(|ui| {
                let card = ui.column().p(12).rounded_md().shadow_md().bg_surface();
                card.children(|ui| {
                    ui.text("Overlay");
                });
            });
        }
    }

    #[test]
    fn a_context_draws_a_new_target_as_it_drew_the_first() {
        let mut ctx = Context::new(Theme::dark());
        let mut draw = || {
            let mut target = Offscreen::new(160.0, 100.0, 1.0).unwrap();
            ctx.frame(&mut target, &mut Card);
            target.snapshot().pixels.clone()
        };
        let first = draw();
        assert_eq!(draw(), first);
    }

    #[test]
    fn resizing_an_overlay_redraws_exactly_the_new_texture_once() {
        let mut target = Offscreen::new_physical(901, 160, 1.75).unwrap().transparent(true);
        let mut ctx = Context::new(Theme::dark());
        ctx.frame(&mut target, &mut Card);
        let original = target.snapshot().pixels.clone();

        // 901 / 1.75 * 1.75 rounds down. A scale change alone needs a full upload.
        target.resize_physical(901, 160, 1.25);
        let output = ctx.frame(&mut target, &mut Card);
        let [whole] = output.damaged_rects() else {
            panic!("a resize needs one full upload");
        };
        assert_eq!(
            (whole.x, whole.y, whole.width, whole.height),
            (0, 0, 901, 160)
        );
        assert!(target.snapshot().pixels != original);
        target.resize_physical(901, 160, 1.25);
        assert!(ctx.frame(&mut target, &mut Card).damaged_rects().is_empty());

        target.resize(0.0, -1.0, 1.0);
        assert!(ctx.frame(&mut target, &mut Card).damaged_rects().is_empty());
        target.resize_physical(901, 160, 1.75);
        ctx.frame(&mut target, &mut Card);
        assert_eq!(target.snapshot().width, 901);
        assert!(target.snapshot().pixels == original);
    }

    #[test]
    fn a_transparent_frame_over_the_background_is_the_opaque_frame() {
        let theme = Theme::dark();
        let mut opaque = Offscreen::new(160.0, 100.0, 2.0).unwrap();
        Context::new(theme).frame(&mut opaque, &mut Card);
        let mut target = Offscreen::new_transparent(160.0, 100.0, 2.0).unwrap();
        let mut ctx = Context::new(theme);
        ctx.frame(&mut target, &mut Card);

        let (drawn, kept) = (opaque.snapshot(), target.snapshot());
        assert_eq!(kept.pixels[0] >> 24, 0, "empty pixels are clear");
        let background = drawn.pixels[0];
        // Composited over the background; 8-bit premultiplied color is off by at most one.
        let matches = |kept: u32, drawn: u32| {
            let alpha = kept >> 24;
            [16, 8, 0].into_iter().all(|shift| {
                let [c, b, d] = [kept, background, drawn].map(|p| (p >> shift) & 0xff);
                (c + ((255 - alpha) * b + 127) / 255).abs_diff(d) <= 1
            })
        };
        assert!(kept.pixels.iter().zip(&drawn.pixels).all(|(&k, &d)| matches(k, d)));

        assert_eq!(ctx.frame(&mut target, &mut Card).damaged, 0.0);
        ctx.set_text_antialias(TextAntialias::System);
        assert!(ctx.frame(&mut target, &mut Card).damaged > 0.0);
        target.invalidate();
        assert!(ctx.frame(&mut target, &mut Card).damaged > 0.0);
    }
}
