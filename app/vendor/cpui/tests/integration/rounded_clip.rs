//! Containers with `clip` and a corner radius clip their children to the rounded corners.

use std::time::{Duration, Instant};

use cpui::{
    App, Bitmap, Color, Context, FillRule, Frame, Offscreen, Path, Rect, Sizing, Style, Theme, Ui,
};

fn pixel(target: &Offscreen, x: u32, y: u32) -> u32 {
    let snap = target.snapshot();
    snap.pixels[(y * snap.width + x) as usize]
}

#[test]
fn rounded_overflow_hidden_clips_children_borders_nested_and_toggling() {
    struct Scene {
        clip: bool,
        radius: f32,
        photo: Bitmap,
        path: Path,
    }

    impl App for Scene {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            let red = Color::hex(0xdc2626);
            let blue = Color::hex(0x2563eb);
            let green = Color::hex(0x16a34a);
            let black = Color::hex(0x111111);
            let path = &mut self.path;

            ui.column().p(8).gap(8).children(|ui| {
                ui.row().gap(8).children(|ui| {
                    // 1. Plain rounded clipped box with a square opaque child (must not hoist to base).
                    let box1 = Style::column().size(60, 60).rounded(self.radius);
                    let box1 = if self.clip {
                        box1.overflow_hidden()
                    } else {
                        box1
                    };
                    ui.container(box1).children(|ui| {
                        ui.container(Style::column().fill().bg(red));
                    });

                    // 2. Bordered rounded clipped box with full-bleed child, image, text and path.
                    ui.column()
                        .size(60, 60)
                        .bg(blue)
                        .border(2, black)
                        .rounded(14)
                        .overflow_hidden()
                        .children(|ui| {
                            ui.stack().fill().children(|ui| {
                                ui.image(&self.photo).size(60, 60);
                                ui.canvas(60, 60).paint(|p| {
                                    path.clear();
                                    path.move_to(0.0, 0.0)
                                        .line_to(60.0, 0.0)
                                        .line_to(60.0, 60.0)
                                        .line_to(0.0, 60.0)
                                        .close();
                                    p.fill_path(path, FillRule::NonZero, green.alpha(0.3));
                                });
                                ui.text("WWWW").text_size(24).text_color(Color::hex(0xffffff));
                            });
                        });

                    // 3. Odd-dimension full circle clipping a square image.
                    ui.column().size(41, 41).rounded_full().overflow_hidden().children(|ui| {
                        ui.image(&self.photo).size(41, 41);
                    });
                });

                ui.row().gap(8).children(|ui| {
                    // 4. Nested rounded clips sharing the top-left corner.
                    ui.column().size(60, 60).bg(blue).rounded(16).overflow_hidden().children(
                        |ui| {
                            ui.column().size(36, 36).rounded(8).overflow_hidden().children(|ui| {
                                ui.container(Style::column().fill().bg(red));
                            });
                        },
                    );

                    // 5. Opaque custom area inside a rounded clip must keep the background in corners.
                    ui.column().size(60, 60).rounded(16).overflow_hidden().children(|ui| {
                        ui.custom_area(1, Sizing::Fixed(60.0), Sizing::Fixed(60.0)).opaque();
                    });

                    // 6. Translucent rounded container must apply opacity once to its children.
                    ui.column().size(40, 40).rounded(10).opacity(0.5).overflow_hidden().children(
                        |ui| {
                            ui.container(Style::column().fill().bg(Color::hex(0x000000)));
                        },
                    );
                });
            });
        }

        fn paint(&mut self, _key: u32, frame: &mut Frame<'_>, rect: Rect) {
            frame.rect(rect, Color::hex(0xf59e0b));
        }
    }

    let photo = Bitmap::from_rgba(2, 2, [220_u8, 38, 38, 255].repeat(4)).unwrap();
    let mut target = Offscreen::new(220.0, 150.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::light());
    let mut app = Scene {
        clip: true,
        radius: 14.0,
        photo,
        path: Path::new(),
    };
    ctx.frame(&mut target, &mut app);
    let bg = pixel(&target, 1, 1);

    // 1. Box 1 at (8, 8): the same pixels as a rounded box of its child's color.
    struct Direct;
    impl App for Direct {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.column().p(8).children(|ui| {
                ui.container(Style::column().size(60, 60).rounded(14).bg(Color::hex(0xdc2626)));
            });
        }
    }
    let mut direct = Offscreen::new(220.0, 150.0, 1.0).unwrap();
    Context::new(Theme::light()).frame(&mut direct, &mut Direct);
    for y in 8..68 {
        for x in 8..68 {
            assert_eq!(
                pixel(&target, x, y),
                pixel(&direct, x, y),
                "box 1 differs from rounded rect at ({x}, {y})"
            );
        }
    }

    // 2. Bordered box at (76, 8, 60, 60): corners show backdrop, border stays intact over children.
    assert_eq!(pixel(&target, 77, 9), bg);
    assert_eq!(pixel(&target, 134, 66), bg);
    assert_eq!(pixel(&target, 106, 8), 0xff11_1111, "top border intact");
    assert_eq!(pixel(&target, 106, 67), 0xff11_1111, "bottom border intact");
    assert_eq!(pixel(&target, 76, 38), 0xff11_1111, "left border intact");
    assert_eq!(pixel(&target, 135, 38), 0xff11_1111, "right border intact");

    // 3. Odd 41×41 circle at (144, 8): corners show backdrop, center shows the red photo.
    assert_eq!(pixel(&target, 145, 9), bg);
    assert_eq!(pixel(&target, 183, 47), bg);
    assert_eq!(pixel(&target, 164, 28), 0xffdc_2626);

    // 4. Nested rounded clips at (8, 76): outer top-left corner shows backdrop, inner bottom-right
    // corner shows outer blue, inner center shows red.
    assert_eq!(pixel(&target, 9, 77), bg);
    assert_eq!(pixel(&target, 43, 111), 0xff25_63eb);
    assert_eq!(pixel(&target, 26, 94), 0xffdc_2626);

    // 5. Opaque custom area at (76, 76): corners show backdrop (not skipped by cover), center gold.
    assert_eq!(pixel(&target, 77, 77), bg);
    assert_eq!(pixel(&target, 106, 106), 0xfff5_9e0b);

    // 6. Faded rounded container at (144, 76): corner clipped, child blended at 0.5 (not 0.25).
    assert_eq!(pixel(&target, 145, 77), bg);
    let mid = pixel(&target, 164, 96) & 0xff;
    let bg_ch = bg & 0xff;
    assert!(
        mid.abs_diff(bg_ch / 2) <= 2,
        "expected ~{}, got {mid}",
        bg_ch / 2
    );

    // Toggling `clip` off and back on damages and updates the corners without a full invalidation.
    app.clip = false;
    assert!(ctx.frame(&mut target, &mut app).damaged > 0.0);
    assert_eq!(pixel(&target, 9, 9), 0xffdc_2626);

    app.clip = true;
    assert!(ctx.frame(&mut target, &mut app).damaged > 0.0);
    assert_eq!(pixel(&target, 9, 9), bg);

    // Changing radius damages and updates the clip shape.
    app.radius = 24.0;
    assert!(ctx.frame(&mut target, &mut app).damaged > 0.0);
    assert_eq!(pixel(&target, 14, 14), bg);
}

#[test]
fn rounded_clips_and_scroll_areas_match_full_frames_on_partial_and_transparent() {
    #[derive(Default)]
    struct Scene {
        tick: u32,
        opacity: f32,
    }

    impl App for Scene {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            let accent = if self.tick.is_multiple_of(2) {
                Color::hex(0x2563eb)
            } else {
                Color::hex(0x16a34a)
            };
            ui.column().fill().p(8).gap(8).children(|ui| {
                // 1. Rounded bordered scroll area with full-bleed colored rows.
                ui.scroll().w_fill().h(84).bordered().rounded(12).bg_surface().children(|ui| {
                    for i in 0..12 {
                        let bg = if i % 2 == 0 {
                            accent
                        } else {
                            Color::hex(0xf3f4f6)
                        };
                        ui.row().w_fill().h(24).px(8).bg(bg).children(|ui| {
                            ui.text(format_args!("Row {i} tick {}", self.tick));
                        });
                    }
                });

                // 2. Opaque square scroll area nested inside a rounded-clipped parent (must not
                // blit stale rounded corners when scrolled).
                ui.column().w_fill().h(84).rounded(14).overflow_hidden().children(|ui| {
                    ui.scroll().fill().bg_surface().children(|ui| {
                        for i in 0..12 {
                            ui.column()
                                .w_fill()
                                .p(6)
                                .bg_surface()
                                .rounded_md()
                                .shadow_sm()
                                .children(|ui| {
                                    ui.text(format_args!("Nested card {i}"));
                                });
                        }
                    });
                });

                // 3. Plain scroll area containing shadowed rounded-clipped cards (scroll-blit path).
                ui.scroll().fill().children(|ui| {
                    ui.column().w_fill().p(4).gap(6).children(|ui| {
                        for i in 0..14 {
                            let card = ui
                                .column()
                                .w_fill()
                                .h(44)
                                .rounded(10)
                                .bordered()
                                .shadow_sm()
                                .opacity(self.opacity)
                                .overflow_hidden();
                            card.children(|ui| {
                                ui.row().fill().px(8).bg(accent).children(|ui| {
                                    ui.text(format_args!("Card {i} ({})", self.tick))
                                        .text_color(Color::hex(0xffffff));
                                });
                            });
                        }
                    });
                });
            });
        }
    }

    let run = |scale: f32, transparent: bool, buffers: usize| {
        let make = || {
            if transparent {
                Offscreen::new_transparent(240.0, 320.0, scale).unwrap()
            } else {
                Offscreen::new(240.0, 320.0, scale).unwrap()
            }
        };
        let mut partial = (
            make().with_buffers(buffers),
            Context::new(Theme::light()),
            Scene {
                tick: 0,
                opacity: 0.75,
            },
        );
        let mut full = (
            make(),
            Context::new(Theme::light()),
            Scene {
                tick: 0,
                opacity: 0.75,
            },
        );
        let start = Instant::now();
        let mut ms = 0u64;
        let mut step = |tick_inc: bool, input: &dyn Fn(&mut Context)| {
            ms += 16;
            let time = Some(start + Duration::from_millis(ms));
            for (_, ctx, app) in [&mut partial, &mut full] {
                if tick_inc {
                    app.tick += 1;
                }
                ctx.input.time = time;
                input(ctx);
            }
            partial.1.frame(&mut partial.0, &mut partial.2);
            full.0.invalidate();
            full.1.frame(&mut full.0, &mut full.2);
            let (a, b) = (partial.0.snapshot(), full.0.snapshot());
            let differ = a.pixels.iter().zip(&b.pixels).filter(|(x, y)| x != y).count();
            assert_eq!(
                differ, 0,
                "scale={scale} transparent={transparent} buffers={buffers} at {ms}ms: {differ} differing pixels"
            );
        };

        for _ in 0..=buffers {
            step(false, &|_| {});
        }
        // Scroll the rounded scroll area itself.
        for dy in [11.0, 19.0, -7.0] {
            step(true, &|c| {
                (c.input.pointer, c.input.scroll) = (Some((120.0, 48.0)), dy);
            });
        }
        // Scroll the opaque scroll area inside the rounded-clipped parent.
        for dy in [17.0, 29.0, -13.0] {
            step(false, &|c| {
                (c.input.pointer, c.input.scroll) = (Some((120.0, 140.0)), dy);
            });
        }
        // Scroll the feed of shadowed rounded-clipped cards.
        for dy in [15.5, 23.0, -9.5] {
            step(true, &|c| {
                (c.input.pointer, c.input.scroll) = (Some((120.0, 250.0)), dy);
            });
        }
        for _ in 0..=buffers {
            step(false, &|c| c.input.pointer = None);
        }
    };

    for (scale, transparent, buffers) in [(1.0, false, 3), (1.5, false, 2), (2.0, true, 3)] {
        run(scale, transparent, buffers);
    }
}

#[test]
fn translucent_rounded_borders_blend_each_pixel_once_at_any_position() {
    struct Scene;

    impl App for Scene {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.column().children(|ui| {
                for x in [10.0, 10.33, 10.5, 10.7] {
                    ui.row().h(50).pl(x).items_start().children(|ui| {
                        let half = Color::hex(0x000000).alpha(0.5);
                        ui.row().size(60, 40).rounded(6).border(2, half);
                    });
                }
            });
        }
    }

    for scale in [1.0, 1.25] {
        let mut target = Offscreen::new(100.0, 200.0, scale).unwrap();
        let mut ctx = Context::new(Theme::light());
        ctx.frame(&mut target, &mut Scene);
        for (row, x) in [10.0, 10.33, 10.5, 10.7].into_iter().enumerate() {
            // Along the inner row of the top border, which starts on the nearest pixel, across
            // where the corners meet it.
            let y = (row as f32 * 50.0 * scale).round() as u32 + 1;
            let (from, to) = (((x + 5.0) * scale) as u32, ((x + 55.0) * scale) as u32);
            for px in from..to {
                let shade = pixel(&target, px, y) & 0xff;
                assert!(
                    (120..=135).contains(&shade),
                    "{shade} at {px}, {x} by {scale}"
                );
            }
        }
    }
}
