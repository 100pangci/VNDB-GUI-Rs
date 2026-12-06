//! 文字右键菜单：剪切 / 复制 / 粘贴。
//!
//! 对应 Vue 侧的 `src/components/ContextMenu.vue`。内置补丁为 CPUI 增加了输入框
//! 选区与编辑命令接口（`Ui::text_input_selection`、`Ui::edit_text_input` 与
//! `Ui::selected_label_text`），这里把菜单挂到具体的输入框或可选中文字上。
//! 与 Vue 版一致：无选区时剪切 / 复制置灰，剪贴板为空时粘贴置灰，
//! 非输入框（如文件名预览）只允许复制。

use cpui::{Response, Shortcut, TextEditCommand, Ui};

/// 给文本输入框挂载右键菜单。
pub(crate) fn text_input(ui: &mut Ui<'_>, response: &Response) {
    menu(ui, response, true);
}

/// 给可选中文字（如文件名预览）挂载右键菜单，只允许复制。
pub(crate) fn selectable(ui: &mut Ui<'_>, response: &Response) {
    menu(ui, response, false);
}

fn menu(ui: &mut Ui<'_>, response: &Response, editable: bool) {
    let opening = response.secondary_clicked();
    // 打开菜单的那一帧：读取剪贴板（只在用户操作时读，Linux 下可能要等半秒），
    // 并把可选中文字的选区快照下来——点击菜单项的按下事件会先清掉标签选区。
    let clipboard = opening.then(|| ui.clipboard_text());
    if opening && !editable {
        let selected = ui.selected_label_text();
        ui.local_mut(
            ("label-selection", response.id()),
            || None::<String>,
            |kept| {
                *kept = selected;
            },
        );
    }
    let label_selection = if editable {
        None
    } else {
        ui.local(("label-selection", response.id()), || None::<String>)
    };
    // 与 Vue 版一致：剪切 / 粘贴后把焦点还给输入框；关闭菜单会丢掉焦点。
    let mut refocus = false;
    let open = ui.context_menu(response).children(|ui| {
        let has_selection = if editable {
            ui.text_input_selection(response).is_some()
        } else {
            label_selection.is_some()
        };
        let has_paste = ui.local_mut(
            ("paste", response.id()),
            || false,
            |kept| {
                if let Some(text) = clipboard.clone() {
                    *kept = text.is_some_and(|text| !text.is_empty());
                }
                *kept
            },
        );
        let can_copy = has_selection;
        let can_cut = editable && has_selection;
        let can_paste = editable && has_paste;
        if ui
            .menu_item("剪切")
            .shortcut(Shortcut::command('x'))
            .disabled(!can_cut)
            .clicked()
        {
            ui.edit_text_input(response, TextEditCommand::Cut);
            refocus = true;
        }
        if ui
            .menu_item("复制")
            .shortcut(Shortcut::command('c'))
            .disabled(!can_copy)
            .clicked()
        {
            if editable {
                ui.edit_text_input(response, TextEditCommand::Copy);
                refocus = true;
            } else if let Some(text) = label_selection.clone() {
                ui.copy_text(text);
            }
        }
        ui.menu_separator();
        if ui
            .menu_item("粘贴")
            .shortcut(Shortcut::command('v'))
            .disabled(!can_paste)
            .clicked()
        {
            ui.edit_text_input(response, TextEditCommand::Paste);
            refocus = true;
        }
    });
    if refocus {
        ui.focus(response);
    }
    // 菜单关闭后清掉快照，避免下次打开时沿用旧选区。
    if open.is_none() {
        ui.local_mut(
            ("label-selection", response.id()),
            || None::<String>,
            |kept| {
                *kept = None;
            },
        );
    }
}
