use std::f32::consts::TAU;
use std::time::Instant;

use cpui::{
    accesskit::Role, Align, App, Appearance, Color, CursorIcon, Easing, Font, Key, Painter, Rect,
    Response, Sizing, Style, Theme, Ui,
};

use crate::app::{Generator, ReleaseList, Side, Status, COPY_DURATION, FEEDBACK_DURATION};
use crate::appearance::{card, enter, progress, themed_color, CLEAR, EASE, PALETTES, WHITE};
use crate::dialogs::{candidate_dialog, FormatEditor, CANDIDATE_DIALOG, FORMAT_DIALOG};
use crate::releases::{self, PLACEHOLDER};
use crate::vndb::VNReleaseDto;

const PROJECT_URL: &str = "https://github.com/100pangci/VNDB-GUI-Rs";
const CARD_EASE: Easing = Easing::CubicBezier(0.2, 0.7, 0.3, 1.0);
const ROW_HEIGHT: f32 = 49.0;

#[derive(Default)]
pub(crate) struct ViewState {
    opened: Option<Instant>,
    palette_opened: Option<Instant>,
    candidates_opened: Option<Instant>,
    theme_changed: Option<Instant>,
    pub(crate) status: Status,
    pub(crate) status_changed: Option<Instant>,
    preview: String,
    preview_changed: Option<Instant>,
    copied: Option<(CopyKind, Instant)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CopyKind {
    Simple,
    Filename,
}

impl App for Generator {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.expire_status();
        self.on_search_result(ui);
        let opened = *self.view.opened.get_or_insert_with(Instant::now);
        ui.column()
            .fill()
            .px(20)
            .pt(14)
            .pb(12)
            .gap(10)
            .children(|ui| {
                self.header(ui, opened);
                self.search_bar(ui, opened);
                self.release_lists(ui, opened);
                self.filename_controls(ui, opened);
                self.preview(ui, opened);
                self.footer(ui, opened);
            });

        if !self.candidates.is_empty() {
            let at = *self.view.candidates_opened.get_or_insert_with(Instant::now);
            if let Some(id) = candidate_dialog(ui, &self.candidates, at) {
                self.choose_candidate(ui, id);
            } else if !ui.is_dialog_open(CANDIDATE_DIALOG) {
                self.candidates.clear();
                self.status = Status::Info("已取消选择".into());
                ui.request_repaint();
            }
        }
        if self.candidates.is_empty() {
            self.view.candidates_opened = None;
        }
        if let Some(editor) = &mut self.format_editor {
            if let Some((templates, active_name)) = editor.ui(ui) {
                self.config.format_templates = templates;
                self.config.format_template_name = active_name;
                self.save_config();
                ui.request_repaint();
            }
            if !ui.is_dialog_open(FORMAT_DIALOG) {
                self.format_editor = None;
            }
        }
    }
}

impl Generator {
    fn header(&mut self, ui: &mut Ui<'_>, opened: Instant) {
        let theme = ui.theme();
        let dark = match self.appearance {
            Appearance::System => theme.is_dark(),
            Appearance::Light => false,
            Appearance::Dark => true,
        };
        let show = EASE.at(progress(ui, opened, 0, 250));
        let shine = progress(ui, opened, 250, 650);
        let icon = self
            .view
            .theme_changed
            .map_or(1.0, |at| EASE.at(progress(ui, at, 0, 400)));
        ui.row()
            .w_fill()
            .h(52)
            .gap(12)
            .pb(6)
            .opacity(show)
            .children(|ui| {
                ui.canvas(38, 38).paint(|p| draw_logo(p, theme, shine));
                ui.column().w_fill().min_w(0).gap(2).children(|ui| {
                    ui.row().w_fill().gap(9).children(|ui| {
                        ui.text("VNDB").text_size(21).font_bold().truncate();
                        ui.text("视觉小说文件名生成器")
                            .font_bold()
                            .text_size(21)
                            .text_color(theme.accent)
                            .w_fill()
                            .truncate();
                    });
                    ui.text("输入 VNDB ID 或游戏原名，自动生成标准文件名")
                        .text_size(12.5)
                        .muted()
                        .w_fill()
                        .truncate();
                });
                ui.row().gap(8).children(|ui| {
                    self.palette_menu(ui, theme);
                    let mut look = ButtonLook::outline(theme, 70.0, 28.0);
                    look.font = Font::ui(12.0);
                    let response = look.show(
                        ui,
                        if dark { "浅色" } else { "深色" },
                        |p, w, h, hovered, ink| {
                            draw_theme_icon(p, (w / 2.0 - 14.0, h / 2.0), dark, icon, ink);
                            look.label(
                                p,
                                (w / 2.0 + 8.0, h / 2.0),
                                if dark { "浅色" } else { "深色" },
                                hovered,
                            );
                        },
                    );
                    if activated(ui, &response) {
                        self.appearance = if dark {
                            Appearance::Light
                        } else {
                            Appearance::Dark
                        };
                        self.view.theme_changed = Some(Instant::now());
                        ui.set_appearance(self.appearance);
                        self.save_config();
                    }
                });
            });
    }

    fn palette_menu(&mut self, ui: &mut Ui<'_>, theme: Theme) {
        // CPUI's popover uses the trigger's activation to provide keyboard and outside-click dismissal.
        let response = ui.stack().size(70, 28).children(|ui| {
            let response = ui
                .button("　配色")
                .small()
                .outline()
                .w(70)
                .aria_label("配色")
                .response();
            ui.row()
                .size(14, 14)
                .self_center()
                .justify_self_start()
                .offset(10, 0)
                .rounded_full()
                .bg(Color::hex(PALETTES[self.palette].dark[0]))
                .border(2, theme.surface);
            response
        });
        let choice = ui
            .popover(&response)
            .align(Align::End)
            .w(240)
            .children(|ui| {
                let opened = *self.view.palette_opened.get_or_insert_with(Instant::now);
                let show = EASE.at(progress(ui, opened, 0, 180));
                ui.container(enter(Style::column().w_fill().gap(3), show, -8.0))
                    .children(|ui| {
                        ui.text("配色方案").text_size(11.5).font_bold().muted();
                        let mut selected = None;
                        for (index, palette) in PALETTES.iter().enumerate() {
                            let active = self.palette == index;
                            let mut look = ButtonLook::outline(theme, 212.0, 30.0);
                            look.radius = 6.0;
                            look.font = Font::ui(12.5);
                            look.fill = if active { theme.secondary } else { CLEAR };
                            look.border = if active { theme.accent } else { CLEAR };
                            look.hover_border = look.border;
                            let response = look.show(ui, palette.name, |p, w, h, _, ink| {
                                let y = h / 2.0;
                                disc(p, (26.0, y), 7.5, Color::hex(palette.light[0]));
                                disc(p, (15.0, y), 7.5, Color::hex(palette.dark[0]));
                                p.text(
                                    look.font,
                                    (42.0, y - look.font.size / 2.0),
                                    palette.name,
                                    ink,
                                );
                                if active {
                                    p.text(
                                        Font::ui(13.0).bold(),
                                        (w - 24.0, y - 6.5),
                                        "✓",
                                        theme.accent,
                                    );
                                }
                            });
                            if activated(ui, &response) {
                                selected = Some(index);
                            }
                        }
                        if selected.is_some() {
                            ui.close_popover();
                        }
                        selected
                    })
            });
        if choice.is_none() {
            self.view.palette_opened = None;
        }
        if let Some(Some(index)) = choice {
            self.palette = index;
            let (light, dark) = self.themes();
            ui.set_themes(light, dark);
            self.save_config();
            ui.request_repaint();
        }
    }

    fn search_bar(&mut self, ui: &mut Ui<'_>, opened: Instant) {
        let theme = ui.theme();
        let blocked = self.searching();
        let searching = blocked && self.candidates.is_empty();
        let show = card_progress(ui, opened, 0);
        if self.view.status != self.status {
            self.view.status = self.status.clone();
            self.view.status_changed = Some(Instant::now());
        }
        let (message, color) = match &self.status {
            Status::Empty => ("", theme.muted_foreground),
            Status::Info(text) => (text.as_str(), theme.muted_foreground),
            Status::Success(text) => (text.as_str(), theme.success),
            Status::Error(text) => (text.as_str(), theme.danger),
        };
        let status_width = ui
            .font_system()
            .measure(Font::mono(11.5), message)
            .ceil()
            .min(340.0)
            .min(ui.window_size().0 * 0.42);
        let status_show = self
            .view
            .status_changed
            .filter(|_| !message.is_empty())
            .map_or(1.0, |at| EASE.at(progress(ui, at, 0, 300)));
        let style = card(theme)
            .flex_row()
            .w_fill()
            .h(58)
            .px(14)
            .gap(10)
            .items_center();
        let search = ui.container(enter(style, show, 10.0)).children(|ui| {
            let search_input = ui
                .text_input(&mut self.query)
                .placeholder("输入 VNDB ID 或游戏原名…")
                .aria_label("VNDB ID 或游戏原名")
                .response();
            crate::context_menu::text_input(ui, &search_input);
            let submitted = search_input.submitted();
            let green_hover = themed_color(theme, 0x177a4c, 0x2a9c66);
            let mut look = ButtonLook::solid(
                theme.success,
                green_hover,
                if searching { 108.0 } else { 92.0 },
                36.0,
            );
            look.disabled = blocked;
            let label = if searching {
                "搜索中…"
            } else {
                "搜索 API"
            };
            let phase = if searching && theme.motion > 0.0 {
                ui.request_repaint();
                self.view
                    .status_changed
                    .map_or(0.0, |at| at.elapsed().as_secs_f32() / 0.7)
            } else {
                0.0
            };
            let response = look.show(ui, label, |p, w, h, hovered, ink| {
                if searching {
                    draw_spinner(p, (w / 2.0 - 28.0, h / 2.0), phase, ink);
                }
                look.label(
                    p,
                    (w / 2.0 + if searching { 9.0 } else { 0.0 }, h / 2.0),
                    label,
                    hovered,
                );
            });
            ui.text(message)
                .mono()
                .text_size(11.5)
                .text_color(color.alpha(status_show))
                .w(status_width)
                .offset(0, (1.0 - status_show) * 4.0)
                .truncate();
            submitted || activated(ui, &response)
        });
        if search {
            self.search_query(ui);
            ui.request_repaint();
        }
    }

    fn release_lists(&mut self, ui: &mut Ui<'_>, opened: Instant) {
        let releases = self
            .vn
            .as_ref()
            .map_or(&[][..], |vn| vn.releases.as_slice());
        let show = card_progress(ui, opened, 70);
        let arrived = self.releases_at;
        let theme = ui.theme();
        let selection = ui
            .container(enter(Style::row().fill().min_h(0).gap(2), show, 10.0))
            .children(|ui| {
                let left = release_panel(ui, Side::Original, releases, &mut self.original, arrived);
                let line = theme.border;
                ui.canvas(2, Sizing::FILL).paint(|p| {
                    let (w, h) = p.size();
                    p.rect(Rect::new(0.0, 4.0, w, (h - 8.0).max(0.0)), line);
                });
                let right = release_panel(ui, Side::Chinese, releases, &mut self.chinese, arrived);
                left.map(|row| (Side::Original, row))
                    .or_else(|| right.map(|row| (Side::Chinese, row)))
            });
        if let Some((side, row)) = selection {
            self.select(side, row);
            ui.request_repaint();
        }
    }

    fn filename_controls(&mut self, ui: &mut Ui<'_>, opened: Instant) {
        let theme = ui.theme();
        let show = card_progress(ui, opened, 140);
        let style = card(theme).flex_col().w_fill().px(14).py(10).gap(8);
        ui.container(enter(style, show, 10.0)).children(|ui| {
            ui.row().w_fill().gap(14).children(|ui| {
                ui.row()
                    .p(3)
                    .rounded(8)
                    .bg(theme.surface)
                    .border(1, theme.border)
                    .children(|ui| {
                        for (release, label, width) in
                            [(false, "游戏标题", 74.0), (true, "发行版标题", 86.0)]
                        {
                            let mut look = if self.use_release_title == release {
                                ButtonLook::solid(theme.accent, theme.accent_hover, width, 24.0)
                            } else {
                                let mut look = ButtonLook::outline(theme, width, 24.0).borderless();
                                look.ink = theme.muted_foreground;
                                look.hover_ink = theme.foreground;
                                look.hover_fill = CLEAR;
                                look
                            };
                            look.radius = 6.0;
                            look.font = Font::ui(11.5);
                            if self.use_release_title == release {
                                look.font = look.font.bold();
                            }
                            if look.clicked(ui, label) {
                                self.use_release_title = release;
                                ui.request_repaint();
                            }
                        }
                    });
                ui.text("附加信息（点击中文发行列表自动填入）")
                    .text_size(15)
                    .font_bold()
                    .w_fill()
                    .truncate();
            });
            ui.row().w_fill().gap(8).children(|ui| {
                ui.text("汉化组：").text_size(12).font_bold().truncate();
                let group_input = ui
                    .text_input(&mut self.group)
                    .small()
                    .aria_label("汉化组")
                    .placeholder("如：XXX汉化组（点击中文发行列表自动填入）")
                    .response();
                crate::context_menu::text_input(ui, &group_input);
                if group_input.changed() {
                    ui.request_repaint();
                }
            });
        });
    }

    fn preview(&mut self, ui: &mut Ui<'_>, opened: Instant) {
        let theme = ui.theme();
        let show = card_progress(ui, opened, 210);
        let style = card(theme).flex_col().w_fill().px(14).py(10).gap(8);
        ui.container(enter(style, show, 10.0)).children(|ui| {
            ui.row().w_fill().gap(10).children(|ui| {
                ui.text("文件名预览").text_size(15).font_bold().truncate();
                ui.spacer();
                self.link_button(ui, theme);
                if self.can_merge() {
                    ui.switch(&mut self.merge_languages, "合并语言标签");
                }
                ui.switch(&mut self.sanitize, "非法字符替换");
            });

            let filename = self.filename();
            let can_copy = !filename.is_empty();
            let text = if self.vn.is_none() {
                "（等待搜索）"
            } else if !can_copy {
                "（请选择原版发行）"
            } else {
                &filename
            };
            if self.view.preview != text {
                self.view.preview_changed = self.vn.as_ref().map(|_| Instant::now());
                self.view.preview = text.to_owned();
            }
            let fade = self
                .view
                .preview_changed
                .map_or(1.0, |at| EASE.at(progress(ui, at, 0, 350)));
            ui.row().w_fill().gap(10).items_start().children(|ui| {
                ui.key(text, |ui| preview_box(ui, text, theme, fade));
                ui.column().w(110).gap(6).children(|ui| {
                    if self.copy_button(
                        ui,
                        CopyKind::Simple,
                        theme,
                        self.vn.is_some()
                            && (!self.original.rows.is_empty() || !self.chinese.rows.is_empty()),
                    ) {
                        if let Some(title) = self.simple_title() {
                            ui.copy_text(title);
                            self.show_copy(ui, CopyKind::Simple, "✓ 已复制简要标题");
                        }
                    }
                    if self.copy_button(ui, CopyKind::Filename, theme, can_copy) {
                        ui.copy_text(&filename);
                        self.show_copy(ui, CopyKind::Filename, "✓ 已复制到剪贴板");
                    }
                });
            });
        });
    }

    fn link_button(&mut self, ui: &mut Ui<'_>, theme: Theme) {
        let waiting = self.link_at.filter(|at| at.elapsed() < FEEDBACK_DURATION);
        let mut look =
            ButtonLook::outline(theme, if waiting.is_some() { 119.0 } else { 94.0 }, 28.0);
        look.ink = theme.accent;
        look.hover_ink = theme.accent;
        look.hover_fill = theme.secondary;
        look.radius = 14.0;
        look.font = Font::ui(11.5).bold();
        // Like the original, the controls stay visible before a search.
        look.disabled = self.vn.is_none();
        look.dim_disabled = false;
        if let Some(at) = waiting {
            look.fill = theme.secondary;
            look.border = theme.accent;
            if theme.motion > 0.0 {
                ui.request_repaint();
                let cycle = at.elapsed().as_secs_f32() / 1.2;
                let pulse = (1.0 - (cycle * TAU).cos()) / 2.0;
                let style = Style::row().rounded(14).shadow(
                    3.0 + 5.0 * pulse,
                    0,
                    theme.accent.alpha(0.35 * (1.0 - pulse)),
                );
                if ui
                    .container(style)
                    .children(|ui| look.clicked(ui, "再次点击打开链接"))
                {
                    self.page_link(ui);
                    ui.request_repaint();
                }
                return;
            }
        }
        if look.clicked(
            ui,
            if waiting.is_some() {
                "再次点击打开链接"
            } else {
                "复制页面链接"
            },
        ) {
            self.page_link(ui);
            ui.request_repaint();
        }
    }

    fn copy_button(&self, ui: &mut Ui<'_>, kind: CopyKind, theme: Theme, enabled: bool) -> bool {
        let done = self
            .view
            .copied
            .filter(|(copied, at)| *copied == kind && at.elapsed() < COPY_DURATION);
        let simple = kind == CopyKind::Simple;
        let mut look = match (simple, done.is_some()) {
            (true, false) => {
                let mut look = ButtonLook::outline(theme, 110.0, 34.0);
                look.ink = theme.accent;
                look.hover_ink = theme.accent;
                look.border = theme.accent;
                look.hover_fill = theme.secondary;
                look
            }
            (false, true) => ButtonLook::solid(theme.success, theme.success, 110.0, 34.0),
            _ => ButtonLook::solid(theme.accent, theme.accent_hover, 110.0, 34.0),
        };
        look.disabled = !enabled;
        look.dim_disabled = false;
        look.font = Font::ui(13.0).bold();
        if let Some((_, at)) = done {
            let amount = progress(ui, at, 0, 350);
            let bounce = if amount < 0.4 {
                EASE.at(amount / 0.4)
            } else {
                1.0 - EASE.at((amount - 0.4) / 0.6)
            };
            look.scale = 1.0 + 0.06 * bounce;
        }
        let label = if done.is_some() {
            "已复制 ✓"
        } else if simple {
            "复制简要标题"
        } else {
            "一键复制"
        };
        look.clicked(ui, label)
    }

    fn show_copy(&mut self, ui: &mut Ui<'_>, kind: CopyKind, message: &str) {
        self.view.copied = Some((kind, Instant::now()));
        self.copy_feedback(ui, message, true);
        ui.request_repaint();
    }

    fn footer(&mut self, ui: &mut Ui<'_>, opened: Instant) {
        let theme = ui.theme();
        let show = card_progress(ui, opened, 280);
        ui.container(enter(Style::row().w_fill().h(26).gap(14), show, 10.0))
            .children(|ui| {
                let mut format = ButtonLook::outline(theme, 110.0, 26.0);
                format.border = theme.border_strong;
                format.font = Font::ui(12.0);
                format.ink = themed_color(theme, 0x5a6170, 0xb9c0cf);
                format.hover_ink = theme.accent;
                if format.clicked(ui, "自定义拼接格式") {
                    self.format_editor = Some(FormatEditor::new(
                        self.config.format_templates.clone(),
                        &self.config.format_template_name,
                    ));
                    ui.open_dialog(FORMAT_DIALOG);
                }
                ui.text(
                    "基于 VNDB API v2  |  自动过滤 Windows 非法字符  |  缺失信息显示「NO DATA」",
                )
                .mono()
                .text_size(11)
                .muted()
                .w_fill()
                .truncate();
                let font = Font::mono(11.0).bold();
                let width = ui.font_system().measure(font, PROJECT_URL).ceil();
                let mut look = ButtonLook::outline(theme, width, 26.0).borderless();
                look.font = font;
                look.ink = theme.accent;
                look.hover_ink = theme.accent;
                look.hover_fill = CLEAR;
                let response = look.show(ui, PROJECT_URL, |p, w, h, hovered, ink| {
                    look.label(p, (w / 2.0, h / 2.0), PROJECT_URL, hovered);
                    if hovered {
                        p.line((0.0, h / 2.0 + 6.5), (w, h / 2.0 + 6.5), 1.0, ink);
                    }
                });
                if activated(ui, &response) {
                    self.open_link(PROJECT_URL);
                }
            });
    }
}

fn card_progress(ui: &mut Ui<'_>, opened: Instant, delay_ms: u64) -> f32 {
    CARD_EASE.at(progress(ui, opened, delay_ms, 450))
}

fn release_panel(
    ui: &mut Ui<'_>,
    side: Side,
    releases: &[VNReleaseDto],
    list: &mut ReleaseList,
    arrived: Option<Instant>,
) -> Option<usize> {
    let theme = ui.theme();
    let chinese = side == Side::Chinese;
    let (heading, empty) = if chinese {
        ("中文发行", "（无中文版本）")
    } else {
        ("非中文发行", "（无发行版本）")
    };
    let mut style = card(theme).flex_col().fill().min_w(0).min_h(0).p(8);
    let (head_bg, marker) = if chinese {
        let warm = theme.background.mix(Color::hex(0xd67a42), 0.06);
        style = style
            .bg(warm)
            .border(1, themed_color(theme, 0xdfc3a4, 0x4a3a2c));
        (
            themed_color(theme, 0xf7ede1, 0x2a2119),
            themed_color(theme, 0xc9762b, 0xd9822f),
        )
    } else {
        (theme.muted, theme.accent)
    };
    let mut clicked = None;
    ui.key(side, |ui| {
        ui.container(style).children(|ui| {
            ui.row()
                .w_fill()
                .h(28)
                .px(10)
                .gap(8)
                .rounded(6)
                .bg(head_bg)
                .children(|ui| {
                    ui.row().size(4, 10).rounded(1).bg(marker);
                    ui.text(heading).text_size(12.5).font_bold().truncate();
                });
            ui.column().fill().min_h(0).pt(6).children(|ui| {
                ui.column()
                    .fill()
                    .min_h(0)
                    .p(4)
                    .rounded(6)
                    .bg(theme.surface)
                    .border(1, theme.border)
                    .children(|ui| {
                        if list.rows.is_empty() {
                            ui.row().w_fill().pt(24).justify_center().children(|ui| {
                                ui.text(empty).text_size(12).muted();
                            });
                            return;
                        }
                        let rows = ui.list(list.rows.len()).fill().row_height(ROW_HEIGHT).show(
                            |ui, row| {
                                let release = &releases[list.rows[row]];
                                let entered = arrived.map_or(1.0, |at| {
                                    EASE.at(progress(ui, at, row.min(10) as u64 * 22, 300))
                                });
                                let selected = row == list.selected;
                                let indicator =
                                    list.selected_at.filter(|_| selected).map_or(1.0, |at| {
                                        0.2 + 0.8 * EASE.at(progress(ui, at, 0, 300))
                                    });
                                let flash = list
                                    .highlight
                                    .filter(|(target, _)| *target == row)
                                    .map_or(1.0, |(_, at)| progress(ui, at, 0, 1600));
                                let motion = RowMotion {
                                    entered,
                                    indicator,
                                    flash,
                                };
                                if release_row(ui, release, chinese, selected, motion, theme) {
                                    clicked = Some(row);
                                }
                            },
                        );
                        if let Some(row) = list.scroll_to.take() {
                            ui.scroll_to_row(&rows, row);
                        }
                    });
            });
            ui.row().w_fill().h(20).px(8).pt(3).children(|ui| {
                ui.text(format_args!("共 {} 个版本", list.rows.len()))
                    .mono()
                    .text_size(11)
                    .muted();
            });
        });
    });
    clicked
}

struct RowMotion {
    entered: f32,
    indicator: f32,
    flash: f32,
}

fn release_row(
    ui: &mut Ui<'_>,
    release: &VNReleaseDto,
    chinese: bool,
    selected: bool,
    motion: RowMotion,
    theme: Theme,
) -> bool {
    let title = releases::release_display_title(release);
    let title_font = if !chinese && release.languages.iter().any(|lang| lang == "ja") {
        crate::fonts::JAPANESE_TITLE
    } else {
        cpui::FontKind::Ui
    };
    let date = if release.released.is_empty() {
        "????-??-??"
    } else {
        &release.released
    };
    let mut language = releases::language_tag_string(release, !chinese);
    let details = if chinese {
        let group = releases::non_developer_group_name(release);
        let group = if group.is_empty() || group == PLACEHOLDER {
            "无汉化组数据"
        } else {
            &group
        };
        if language.is_empty() || language == PLACEHOLDER {
            format!("{group}  |  {date}")
        } else {
            format!("{group}  |  {date}  |  {language}")
        }
    } else {
        let developer = releases::developer_name(release);
        let developer = if developer.is_empty() || developer == PLACEHOLDER {
            "?"
        } else {
            &developer
        };
        if language.is_empty() || language == PLACEHOLDER {
            language = releases::languages_display(release);
        }
        let platforms = releases::platforms_display(release);
        format!("{developer}  |  {date}  |  {platforms}  |  {language}")
    };
    let accent = theme.accent;
    let bg = if selected {
        themed_color(theme, 0xe3edfa, 0x1f2c42)
    } else {
        themed_color(theme, 0xffffff, 0x1e222c)
    };
    let flashing = motion.flash < 1.0;
    let to_tint = EASE.at((motion.flash / 0.4).min(1.0));
    let to_rest = EASE.at(((motion.flash - 0.4) / 0.6).max(0.0));
    let bg = accent.mix(theme.secondary, to_tint).mix(bg, to_rest);
    let hover = if selected || flashing {
        bg
    } else {
        themed_color(theme, 0xf0f3f8, 0x262b37)
    };
    let title_ink = if selected { accent } else { theme.foreground };
    let title_ink = if flashing {
        WHITE.mix(title_ink, to_tint)
    } else {
        title_ink
    };
    let height = ROW_HEIGHT - 2.0;
    let style = Style::stack()
        .w_fill()
        .h(height)
        .rounded(6)
        .bg(bg)
        .when(flashing, |style| {
            style.border(2, accent.alpha(1.0 - to_rest)).shadow(
                14.0 * (1.0 - to_tint),
                0,
                accent.alpha(0.65 * (1.0 - to_tint)),
            )
        });
    ui.container(enter(style, motion.entered, -8.0))
        .hover(|style| style.bg(hover))
        .children(|ui| {
            let clicked = row_hit_area(ui, height, &format!("{title} | {details}"));
            ui.row()
                .w_fill()
                .h(height)
                .pl(4)
                .pr(8)
                .gap(6)
                .children(|ui| {
                    ui.column()
                        .w(3)
                        .h(34.0 * motion.indicator)
                        .rounded(1)
                        .bg(if selected { accent } else { CLEAR });
                    ui.column().w_fill().min_w(0).gap(2).children(|ui| {
                        ui.text(&title)
                            .font(title_font)
                            .font_semibold()
                            .text_size(12.5)
                            .text_color(title_ink)
                            .truncate()
                            .w_fill();
                        ui.text(&details).text_size(11).muted().truncate().w_fill();
                    });
                });
            clicked
        })
}

pub(crate) fn row_hit_area(ui: &mut Ui<'_>, height: f32, label: &str) -> bool {
    let response = ui
        .canvas(Sizing::FILL, height)
        .rounded(6)
        .keys(&[Key::Enter, Key::Space])
        .aria_role(Role::Button)
        .aria_label(label)
        .paint(|_| {});
    if response.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    activated(ui, &response)
}

fn preview_box(ui: &mut Ui<'_>, text: &str, theme: Theme, fade: f32) {
    let border = theme.accent.mix(theme.border, fade);
    ui.stack()
        .w_fill()
        .min_w(0)
        .h(96)
        .rounded(8)
        .bg(theme.secondary.mix(theme.surface, fade))
        .children(|ui| {
            ui.canvas(Sizing::FILL, 96).paint(|p| {
                let (w, h) = p.size();
                for x in (6..(w - 6.0) as i32).step_by(5) {
                    let x = x as f32;
                    let end = (x + 2.0).min(w - 6.0);
                    p.line((x, 0.5), (end, 0.5), 1.0, border);
                    p.line((x, h - 0.5), (end, h - 0.5), 1.0, border);
                }
                for y in (6..(h - 6.0) as i32).step_by(5) {
                    let y = y as f32;
                    let end = (y + 2.0).min(h - 6.0);
                    p.line((0.5, y), (0.5, end), 1.0, border);
                    p.line((w - 0.5, y), (w - 0.5, end), 1.0, border);
                }
            });
            ui.scroll().w_fill().h(96).px(12).py(9).children(|ui| {
                let response = ui
                    .text(text)
                    .text_size(12.5)
                    .w_fill()
                    .selectable()
                    .aria_label("文件名预览")
                    .response();
                crate::context_menu::selectable(ui, &response);
            });
        });
}

// Draw the few controls with colors or shapes that CPUI's fixed button variants cannot express.
// A canvas keeps a stable hit area through the bounce and participates in the focus order.
struct ButtonLook {
    width: f32,
    height: f32,
    radius: f32,
    font: Font,
    fill: Color,
    hover_fill: Color,
    border: Color,
    hover_border: Color,
    ink: Color,
    hover_ink: Color,
    disabled: bool,
    dim_disabled: bool,
    scale: f32,
}

impl ButtonLook {
    fn solid(fill: Color, hover_fill: Color, width: f32, height: f32) -> Self {
        Self {
            width,
            height,
            radius: 8.0,
            font: Font::ui(13.0).bold(),
            fill,
            hover_fill,
            border: CLEAR,
            hover_border: CLEAR,
            ink: WHITE,
            hover_ink: WHITE,
            disabled: false,
            dim_disabled: true,
            scale: 1.0,
        }
    }

    fn outline(theme: Theme, width: f32, height: f32) -> Self {
        Self {
            border: theme.border,
            hover_border: theme.accent,
            ink: theme.foreground,
            hover_ink: theme.foreground,
            ..Self::solid(CLEAR, theme.muted, width, height)
        }
    }

    fn borderless(mut self) -> Self {
        self.border = CLEAR;
        self.hover_border = CLEAR;
        self
    }

    fn label(&self, p: &mut Painter<'_>, (x, y): (f32, f32), text: &str, hovered: bool) {
        let mut font = self.font;
        font.size *= self.scale;
        let width = p.measure(font, text);
        let ink = if hovered { self.hover_ink } else { self.ink };
        p.text(font, (x - width / 2.0, y - font.size / 2.0), text, ink);
    }

    fn show(
        &self,
        ui: &mut Ui<'_>,
        name: &str,
        draw: impl FnOnce(&mut Painter<'_>, f32, f32, bool, Color),
    ) -> Response {
        let response = ui
            .stack()
            .size(self.width, self.height)
            .disabled(self.disabled)
            .opacity(if self.disabled && self.dim_disabled {
                0.55
            } else {
                1.0
            })
            .children(|ui| {
                ui.canvas(self.width, self.height)
                    .rounded(self.radius)
                    .keys(&[Key::Enter, Key::Space])
                    .aria_label(name)
                    .aria_role(Role::Button)
                    .paint(|p| {
                        let (w, h) = (self.width, self.height);
                        let response = p.response();
                        let hovered = !self.disabled && response.hovered();
                        let pressed = !self.disabled && response.pressed();
                        let scale = if pressed { 0.97 } else { self.scale };
                        let rect = Rect::new(
                            w * (1.0 - scale) / 2.0,
                            h * (1.0 - scale) / 2.0,
                            w * scale,
                            h * scale,
                        );
                        let border = if hovered {
                            self.hover_border
                        } else {
                            self.border
                        };
                        let fill = if hovered { self.hover_fill } else { self.fill };
                        if border.a > 0.0 {
                            p.rounded(rect, self.radius, border);
                            p.rounded(
                                Rect::new(rect.x + 1.0, rect.y + 1.0, rect.w - 2.0, rect.h - 2.0),
                                self.radius - 1.0,
                                if fill.a == 0.0 {
                                    themed_color(*p.theme(), 0xffffff, 0x1a1d26)
                                } else {
                                    fill
                                },
                            );
                        } else if fill.a > 0.0 {
                            p.rounded(rect, self.radius, fill);
                        }
                        draw(
                            p,
                            w,
                            h,
                            hovered,
                            if hovered { self.hover_ink } else { self.ink },
                        );
                    })
            });
        if !self.disabled && response.hovered() {
            ui.set_cursor(CursorIcon::Pointer);
        }
        response
    }

    fn clicked(&self, ui: &mut Ui<'_>, label: &str) -> bool {
        let response = self.show(ui, label, |p, w, h, hovered, _| {
            self.label(p, (w / 2.0, h / 2.0), label, hovered)
        });
        activated(ui, &response)
    }
}

fn activated(ui: &Ui<'_>, response: &Response) -> bool {
    response.clicked()
        || ui.key_pressed_on(response, Key::Enter)
        || ui.key_pressed_on(response, Key::Space)
}

fn draw_logo(p: &mut Painter<'_>, theme: Theme, shine: f32) {
    p.rounded(Rect::new(0.0, 0.0, 38.0, 38.0), 8.0, theme.accent_hover);
    for y in 0..38 {
        let y = y as f32;
        let corner = (8.0 - (y + 0.5).min(37.5 - y)).max(0.0);
        let inset = 8.0 - (64.0 - corner * corner).sqrt();
        let color = theme.accent.mix(theme.accent_hover, y / 37.0);
        p.rect(Rect::new(inset, y, 38.0 - 2.0 * inset, 1.0), color);
        if shine > 0.0 && shine < 1.0 {
            let x = -24.0 + shine * 88.0 + (19.0 - y) * 0.35;
            for strip in 0..8 {
                let left = x + strip as f32 * 2.0;
                let right = (left + 2.0).min(38.0 - inset);
                let left = left.max(inset);
                if right > left {
                    let alpha = (1.0 - ((strip as f32 - 3.5) / 4.0).abs()) * 0.40;
                    p.rect(Rect::new(left, y, right - left, 1.0), WHITE.alpha(alpha));
                }
            }
        }
    }
    let font = Font::mono(19.0).bold();
    let width = p.measure(font, "V");
    p.text(font, ((38.0 - width) / 2.0, 9.5), "V", WHITE);
}

fn draw_theme_icon(p: &mut Painter<'_>, center: (f32, f32), sun: bool, show: f32, ink: Color) {
    let (x, y) = center;
    let size = 0.6 + 0.4 * show;
    let angle = (show - 1.0) * TAU / 3.0;
    let ink = ink.alpha(show);
    if sun {
        disc(p, center, 3.4 * size, ink);
        for ray in 0..8 {
            let (sin, cos) = (angle + ray as f32 * TAU / 8.0).sin_cos();
            p.line(
                (x + cos * 4.6 * size, y + sin * 4.6 * size),
                (x + cos * 6.3 * size, y + sin * 6.3 * size),
                1.0,
                ink,
            );
        }
    } else {
        for ray in 0..12 {
            let at = |n: i32| {
                let (sin, cos) = (angle + 0.1 * TAU + n as f32 * TAU / 18.0).sin_cos();
                (x + cos * 4.8 * size, y + sin * 4.8 * size)
            };
            p.line(at(ray), at(ray + 1), 2.0, ink);
        }
    }
}

fn draw_spinner(p: &mut Painter<'_>, (x, y): (f32, f32), phase: f32, ink: Color) {
    p.circle((x, y), 5.6, 1.8, ink.alpha(0.35));
    for step in 0..6 {
        let point = |n| {
            let (sin, cos) = (phase * TAU + n as f32 * TAU / 22.0).sin_cos();
            (x + 5.6 * cos, y + 5.6 * sin)
        };
        p.line(point(step), point(step + 1), 1.8, ink);
    }
}

fn disc(p: &mut Painter<'_>, (x, y): (f32, f32), radius: f32, ink: Color) {
    p.rounded(
        Rect::new(x - radius, y - radius, 2.0 * radius, 2.0 * radius),
        radius,
        ink,
    );
}
