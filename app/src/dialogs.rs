//! 候选选择与自定义文件名格式编辑对话框。
//!
//! 对应 Vue 侧的 `src/components/CandidateDialog.vue` 与
//! `src/components/CustomFormatDialog.vue`。
//!
//! CPUI 0.1.3 没有公开文本输入的光标/选区读写接口（`Context::carets` 与
//! `edit::Cursor` 都是 crate 私有），因此变量按钮只能把变量追加到模板末尾，
//! 无法像 Vue 版本那样插入到光标处。这里在插入后重新聚焦输入框并更换输入框
//! 的 key，让 CPUI 把光标复位到文本末尾，行为统一为「追加，光标在末尾」。

use std::time::Instant;

use cpui::{accesskit::Role, CursorIcon, Font, Key, Motion, Rect, Style, Ui};

use crate::app::{DEFAULT_FORMAT_TEMPLATE, DEFAULT_TEMPLATE_NAME};
use crate::appearance::{enter, progress, themed_color, EASE};
use crate::config::FormatTemplate;
use crate::vndb::VNCandidateDto;

/// 候选选择对话框的 key。
pub(crate) const CANDIDATE_DIALOG: &str = "candidate-dialog";
/// 自定义格式编辑对话框的 key。
pub(crate) const FORMAT_DIALOG: &str = "format-dialog";

/// 自定义格式里可插入的变量，与 CustomFormatDialog.vue 的 VARS 一致。
const VARS: [&str; 8] = [
    "{developer}",
    "{date}",
    "{title}",
    "{vid}",
    "{platform}",
    "{group}",
    "{patch_date}",
    "{language}",
];

/// 优先显示日文标题；没有日文标题时回退到 `alttitle || title`。
fn display_title(candidate: &VNCandidateDto) -> String {
    for title in &candidate.titles {
        let japanese = title.get("lang").and_then(|value| value.as_str()) == Some("ja");
        if japanese {
            if let Some(text) = title.get("title").and_then(|value| value.as_str()) {
                if !text.is_empty() {
                    return text.to_string();
                }
            }
        }
    }
    candidate
        .alttitle
        .as_deref()
        .filter(|text| !text.is_empty())
        .unwrap_or(candidate.title.as_str())
        .to_string()
}

/// 候选按钮文案：`显示标题  (其他标题)  [id]`。
fn display_text(candidate: &VNCandidateDto) -> String {
    let display = display_title(candidate);
    let extra = candidate
        .alttitle
        .as_deref()
        .filter(|text| !text.is_empty())
        .unwrap_or(candidate.title.as_str());
    if !extra.is_empty() && extra != display.as_str() {
        format!("{display}  ({extra})  [{}]", candidate.id)
    } else {
        format!("{display}  [{}]", candidate.id)
    }
}

/// 显示候选选择对话框，返回被选择的 VNDB ID。
///
/// 调用方负责在需要时 `ui.open_dialog(CANDIDATE_DIALOG)`；取消或关闭对话框时
/// 返回 `None`，调用方可用 [`Ui::is_dialog_open`] 区分「还在选择」与「已取消」。
pub(crate) fn candidate_dialog(
    ui: &mut Ui<'_>,
    candidates: &[VNCandidateDto],
    opened: Instant,
) -> Option<String> {
    let mut chosen = None;
    let _ = ui
        .dialog(CANDIDATE_DIALOG)
        .title("找到多个匹配结果，请选择一个：")
        .children(|ui| {
            if !ui.is_dialog_open(CANDIDATE_DIALOG) {
                return;
            }
            let theme = ui.theme();
            let list_height =
                (candidates.len() as f32 * 30.0 + 10.0).min((ui.window_size().1 - 210.0).max(70.0));
            ui.scroll()
                .w_fill()
                .h(list_height)
                .p(5)
                .rounded(8)
                .bg(theme.surface)
                .border(1, theme.border)
                .children(|ui| {
                    for (index, candidate) in candidates.iter().enumerate() {
                        let label = display_text(candidate);
                        let show = EASE.at(progress(ui, opened, index as u64 * 30, 250));
                        let hover = themed_color(theme, 0xf0f3f8, 0x262b37);
                        let style = Style::stack().w_fill().h(30).rounded(6);
                        let clicked = ui
                            .container(enter(style, show, 6.0))
                            .hover(|style| style.bg(hover))
                            .children(|ui| {
                                let clicked = crate::view::row_hit_area(ui, 30.0, &label);
                                ui.row().w_fill().h(30).px(10).children(|ui| {
                                    ui.text(&label).text_size(12).w_fill().truncate();
                                });
                                clicked
                            });
                        if clicked {
                            chosen = Some(candidate.id.clone());
                        }
                    }
                });
            ui.row().w_fill().justify_center().children(|ui| {
                if ui.button("取消").outline().w(100).clicked() {
                    ui.close_dialog(CANDIDATE_DIALOG);
                }
            });
        });
    if chosen.is_some() {
        ui.close_dialog(CANDIDATE_DIALOG);
    }
    chosen
}

/// 自定义文件名格式编辑器的持久状态。
///
/// 创建后每帧调用 [`FormatEditor::ui`]；保存时返回模板列表与当前模板名，
/// 取消/关闭时返回 `None`，调用方可用 [`Ui::is_dialog_open`] 判断取消。
pub(crate) struct FormatEditor {
    templates: Vec<FormatTemplate>,
    active: usize,
    editing: Option<usize>,
    edit_name: String,
    /// 请求下一帧聚焦重命名输入框。
    focus_rename: bool,
    /// 模板输入框的 key 代数；插入变量后递增以复位光标。
    input_generation: u64,
    /// 本帧插入变量后请求重新聚焦模板输入框。
    focus_template: bool,
    saved: Option<(Vec<FormatTemplate>, String)>,
}

impl FormatEditor {
    pub(crate) fn new(templates: Vec<FormatTemplate>, active_name: &str) -> Self {
        let mut templates = templates;
        if templates.is_empty() {
            templates.push(FormatTemplate {
                name: DEFAULT_TEMPLATE_NAME.to_string(),
                template: DEFAULT_FORMAT_TEMPLATE.to_string(),
            });
        }
        let active = templates
            .iter()
            .position(|template| template.name == active_name)
            .unwrap_or(0);
        Self {
            templates,
            active,
            editing: None,
            edit_name: String::new(),
            focus_rename: false,
            input_generation: 0,
            focus_template: false,
            saved: None,
        }
    }

    /// 声明对话框内容。保存时返回 `(模板列表, 当前模板名)` 并关闭对话框。
    pub(crate) fn ui(&mut self, ui: &mut Ui<'_>) -> Option<(Vec<FormatTemplate>, String)> {
        self.saved = None;
        self.focus_template = false;
        let _ = ui
            .dialog(FORMAT_DIALOG)
            .title("自定义文件名拼接格式")
            .children(|ui| {
                if !ui.is_dialog_open(FORMAT_DIALOG) {
                    return;
                }
                self.body(ui);
            });
        self.saved.take()
    }

    fn body(&mut self, ui: &mut Ui<'_>) {
        ui.column().w_fill().gap(10).children(|ui| {
            ui.text("模板：").text_sm().muted();
            self.template_chips(ui);

            ui.text("可用变量：").text_sm().muted();
            let mut insert = None;
            ui.flow().w_fill().gap(6).children(|ui| {
                for var in VARS {
                    if ui.button(var).small().outline().clicked() {
                        insert = Some(var);
                    }
                }
            });
            if let Some(var) = insert {
                self.insert_var(var);
                self.focus_template = true;
            }

            let response = {
                let generation = self.input_generation;
                ui.key(("format-template-input", generation), |ui| {
                    let active = self.active.min(self.templates.len() - 1);
                    let response = ui
                        .text_input(&mut self.templates[active].template)
                        .placeholder("在此输入文件名拼接格式…")
                        .aria_label("文件名拼接格式")
                        .response();
                    crate::context_menu::text_input(ui, &response);
                    response
                })
            };
            if self.focus_template {
                ui.focus(&response);
                self.focus_template = false;
            }
            let submitted = response.submitted();

            let mut save = submitted;
            let mut restore = false;
            let mut cancel = false;
            ui.row().w_fill().justify_end().gap(8).children(|ui| {
                save |= ui.button("保存").primary().clicked();
                restore = ui.button("恢复默认").outline().clicked();
                cancel = ui.button("取消").outline().clicked();
            });

            if save {
                // Vue 在保存时直接读取 active().name；若重命名输入框还未提交，
                // 这里先提交，语义与“输入框失焦后保存”一致。
                if self.editing.is_some() {
                    self.commit_rename();
                }
                self.save(ui);
            } else if restore {
                self.restore_default();
            } else if cancel {
                ui.close_dialog(FORMAT_DIALOG);
            }
        });
    }

    fn template_chips(&mut self, ui: &mut Ui<'_>) {
        let mut activate = None;
        let mut begin_rename = None;
        let mut commit_rename = false;
        let mut cancel_rename = false;
        let mut remove = None;
        let mut add = false;
        let count = self.templates.len();

        ui.flow().w_fill().gap(6).children(|ui| {
            for index in 0..count {
                if self.editing == Some(index) {
                    let response = ui
                        .text_input(&mut self.edit_name)
                        .w(130)
                        .placeholder("模板名称")
                        .aria_label("模板名称")
                        .response();
                    crate::context_menu::text_input(ui, &response);
                    if self.focus_rename {
                        ui.focus(&response);
                        self.focus_rename = false;
                    }
                    if response.submitted() {
                        commit_rename = true;
                    }
                    if ui.button("确定").small().primary().clicked() {
                        commit_rename = true;
                    }
                    if ui
                        .button("×")
                        .small()
                        .ghost()
                        .tooltip("取消重命名")
                        .clicked()
                    {
                        cancel_rename = true;
                    }
                } else {
                    let name = self.templates[index].name.clone();
                    // 与 Vue 版一致：删除按钮悬浮在模板标签右上角，不占流式布局的位置，
                    // 悬停标签（或按钮本身）时淡入，悬停按钮时变为危险色。
                    ui.stack().children(|ui| {
                        let mut chip = ui.button(name).small().tooltip("点击切换模板，双击重命名");
                        chip = if index == self.active {
                            chip.primary()
                        } else {
                            chip.outline()
                        };
                        let response = chip.response();
                        if response.clicked() {
                            activate = Some(index);
                        }
                        if response.double_clicked() {
                            begin_rename = Some(index);
                        }
                        if count > 1
                            && delete_badge(ui, index, response.hovered(), response.focused())
                        {
                            remove = Some(index);
                        }
                    });
                }
            }
            if ui.button("＋ 新建").small().outline().clicked() {
                add = true;
            }
        });

        if let Some(index) = activate {
            self.active = index;
        }
        if let Some(index) = begin_rename {
            self.start_rename(index);
        }
        if commit_rename {
            self.commit_rename();
        }
        if cancel_rename {
            self.cancel_rename();
        }
        if add {
            self.add_template();
        }
        if let Some(index) = remove {
            self.remove_at(index);
        }
    }

    fn start_rename(&mut self, index: usize) {
        if index >= self.templates.len() {
            return;
        }
        self.active = index;
        self.editing = Some(index);
        self.edit_name = self.templates[index].name.clone();
        self.focus_rename = true;
    }

    fn commit_rename(&mut self) {
        let Some(index) = self.editing.take() else {
            return;
        };
        if index >= self.templates.len() {
            return;
        }
        let base = self.edit_name.trim();
        let base = if base.is_empty() {
            DEFAULT_TEMPLATE_NAME.to_string()
        } else {
            base.to_string()
        };
        let name = self.unique_name(&base, Some(index));
        self.templates[index].name = name;
        self.edit_name.clear();
        self.focus_rename = false;
    }

    fn cancel_rename(&mut self) {
        self.editing = None;
        self.edit_name.clear();
        self.focus_rename = false;
    }

    fn add_template(&mut self) {
        let mut number = self.templates.len() + 1;
        let mut name = format!("{DEFAULT_TEMPLATE_NAME} {number}");
        while self.templates.iter().any(|template| template.name == name) {
            number += 1;
            name = format!("{DEFAULT_TEMPLATE_NAME} {number}");
        }
        self.templates.push(FormatTemplate {
            name: name.clone(),
            template: DEFAULT_FORMAT_TEMPLATE.to_string(),
        });
        self.active = self.templates.len() - 1;
        self.editing = Some(self.active);
        self.edit_name = name;
        self.focus_rename = true;
    }

    fn remove_at(&mut self, index: usize) {
        if self.templates.len() <= 1 || index >= self.templates.len() {
            return;
        }
        self.templates.remove(index);
        match self.editing {
            Some(editing) if editing == index => {
                self.editing = None;
                self.edit_name.clear();
                self.focus_rename = false;
            }
            Some(editing) if editing > index => {
                self.editing = Some(editing - 1);
            }
            _ => {}
        }
        if self.active >= self.templates.len() {
            self.active = self.templates.len() - 1;
        } else if index < self.active {
            self.active -= 1;
        }
    }

    /// 返回 `base`，若与除 `ignore` 之外的模板重名，则追加 ` 2`、` 3`……
    fn unique_name(&self, base: &str, ignore: Option<usize>) -> String {
        let mut name = base.to_string();
        let mut number = 2;
        while self
            .templates
            .iter()
            .enumerate()
            .any(|(index, template)| Some(index) != ignore && template.name == name)
        {
            name = format!("{base} {number}");
            number += 1;
        }
        name
    }

    fn save(&mut self, ui: &mut Ui<'_>) {
        let active = self.active.min(self.templates.len().saturating_sub(1));
        let base = self.templates[active].name.trim().to_string();
        let base = if base.is_empty() {
            DEFAULT_TEMPLATE_NAME.to_string()
        } else {
            base
        };
        let mut final_name = base.clone();
        let duplicate = self
            .templates
            .iter()
            .enumerate()
            .any(|(index, template)| index != active && template.name == final_name);
        if duplicate {
            let mut number = 2;
            while self
                .templates
                .iter()
                .any(|template| template.name == format!("{final_name} {number}"))
            {
                number += 1;
            }
            final_name = format!("{final_name} {number}");
        }
        self.templates[active].name = final_name.clone();
        self.active = active;
        self.saved = Some((self.templates.clone(), final_name));
        ui.close_dialog(FORMAT_DIALOG);
    }

    fn restore_default(&mut self) {
        let active = self.active.min(self.templates.len().saturating_sub(1));
        if let Some(template) = self.templates.get_mut(active) {
            template.template = DEFAULT_FORMAT_TEMPLATE.to_string();
        }
    }

    fn insert_var(&mut self, var: &str) {
        let active = self.active.min(self.templates.len().saturating_sub(1));
        if let Some(template) = self.templates.get_mut(active) {
            template.template.push_str(var);
        }
        // 换一个输入框 key，让 CPUI 下帧为该输入框建立新的光标状态（位于末尾）。
        self.input_generation = self.input_generation.wrapping_add(1);
    }
}

/// 模板标签右上角的圆形删除角标，对应 Vue 版 `.tpl-chip-del`。
///
/// 与标签一起放进 stack：stack 的尺寸由标签决定，角标用 `offset` 移到右上角之外，
/// 不占用流式布局的位置（偏移只影响绘制与命中测试）。悬停标签或角标时淡入，
/// 悬停角标时显示危险色边框与文字；点击（或键盘 Enter / Space）删除该模板。
fn delete_badge(ui: &mut Ui<'_>, index: usize, chip_hovered: bool, chip_focused: bool) -> bool {
    const BADGE: f32 = 16.0;
    // 右移 7px、上移 7px：圆心压在标签右上角（Vue 为 top/right: -7px）。
    const OUT: f32 = 7.0;
    let theme = ui.theme();
    // 悬停状态来自上一帧布局；用缓存驱动动画，避免在 paint 闭包里借用 Ui。
    let hovered = ui.local_mut(("badge-hover", index), || false, |kept| *kept);
    let lit = hovered || chip_hovered || chip_focused;
    let shown = ui.animate_with(
        ("badge", index),
        if lit { 1.0 } else { 0.0 },
        Motion::new(0.12),
    );
    // 角标是 canvas，命中区域与标签分离：声明后先记下悬停，下一帧动画跟进。
    let mut hot = false;
    let response = ui
        .stack()
        .size(BADGE, BADGE)
        .justify_self_end()
        .self_start()
        .offset(OUT, -OUT)
        .children(|ui| {
            let response = ui
                .canvas(BADGE, BADGE)
                .rounded(BADGE / 2.0)
                .keys(&[Key::Enter, Key::Space])
                .aria_role(Role::Button)
                .aria_label("删除模板")
                .paint(|p| {
                    hot = p.response().hovered() || p.response().focused();
                    let hovered = p.response().hovered();
                    let ink = if hovered {
                        theme.danger
                    } else {
                        theme.muted_foreground
                    };
                    let border = if hovered { theme.danger } else { theme.border };
                    // 与 Vue 的 scale(0.8 → 1) 过渡一致：几何随淡入放大。
                    let size = BADGE * (0.8 + 0.2 * shown);
                    let center = BADGE / 2.0;
                    p.rounded(
                        Rect::new(center - size / 2.0, center - size / 2.0, size, size),
                        size / 2.0,
                        theme.surface.alpha(shown),
                    );
                    p.circle((center, center), size / 2.0 - 0.5, 1.0, border.alpha(shown));
                    let font = Font::ui(11.0);
                    let width = p.measure(font, "×");
                    p.text(
                        font,
                        ((BADGE - width) / 2.0, center - 5.5),
                        "×",
                        ink.alpha(shown),
                    );
                });
            response
        });
    ui.local_mut(("badge-hover", index), || false, |kept| *kept = hot);
    if response.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
        ui.tooltip(&response, "删除模板");
    }
    response.clicked()
        || ui.key_pressed_on(&response, Key::Enter)
        || ui.key_pressed_on(&response, Key::Space)
}
