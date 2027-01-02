//! The edit menu a right click opens on a text input or selectable text.

use super::Ui;
use crate::context::{Context, EditCommand};
use crate::id::Id;
use crate::input::{Key, KeySet, Shortcut};
use crate::theme::Theme;

/// The open edit menu: the text it is for, whether that is an input, which of cut, copy, paste
/// and select all apply, and the theme the text was built under, which the menu takes.
#[derive(Debug, Clone, Copy)]
pub(crate) struct TextMenu {
    pub(crate) target: Id,
    editable: bool,
    commands: [bool; 4],
    theme: Theme,
}

impl TextMenu {
    fn id(&self) -> Id {
        self.target.with("text menu")
    }

    /// The menu of a text input, which the input brings up to date as it is built.
    pub(crate) fn input(target: Id, commands: [bool; 4], theme: Theme) -> TextMenu {
        TextMenu {
            target,
            editable: true,
            commands,
            theme,
        }
    }

    /// The menu of selectable text: copy, once some is selected, and select all.
    pub(crate) fn label(target: Id, theme: Theme) -> TextMenu {
        TextMenu {
            target,
            editable: false,
            commands: [false, false, false, true],
            theme,
        }
    }
}

impl Context {
    /// The label owns editing keys until its menu closes, including during arrow navigation.
    pub(crate) fn label_menu_target(&self) -> Option<Id> {
        let menu = self.text_menu.as_ref()?;
        (!menu.editable && self.menus.contains_key(&menu.id())).then_some(menu.target)
    }
}

impl Ui<'_> {
    /// Shows the edit menu of the text input or selectable text a right click was on, unless the
    /// app gives it a context menu of its own, and sends the chosen command to it.
    pub(crate) fn text_menu(&mut self) {
        let ctx = &mut *self.ctx;
        let Some(mut menu) = ctx.text_menu else {
            return;
        };
        // The app replaces the menu, or the text is gone.
        if ctx.context_menu_targets.contains(&menu.target)
            || !ctx.widgets.iter().any(|&(w, _)| w == menu.target)
        {
            ctx.text_menu = None;
            return;
        }
        if !menu.editable {
            menu.commands[EditCommand::Copy as usize] = ctx
                .text_selection
                .is_some_and(|(id, cursor)| id == menu.target && cursor.has_selection());
        }
        let id = menu.id();
        let escape = ctx.input.keys.contains(&Key::Escape) && ctx.menus.contains_key(&id);
        let target = self.respond(menu.target);
        let l = self.ctx.locale;
        let items = [
            (EditCommand::Cut, l.cut, 'x'),
            (EditCommand::Copy, l.copy, 'c'),
            (EditCommand::Paste, l.paste, 'v'),
            (EditCommand::SelectAll, l.select_all, 'a'),
        ];
        let (mut shown, mut chosen) = (false, None);
        self.with_theme(menu.theme, |ui| {
            ui.context_menu(&target).show(id, |ui| {
                shown = true;
                for (command, text, key) in items {
                    if !menu.editable && matches!(command, EditCommand::Cut | EditCommand::Paste) {
                        continue;
                    }
                    if command == EditCommand::SelectAll {
                        ui.menu_separator();
                    }
                    let item = ui.menu_item(text).shortcut(Shortcut::command(key));
                    if item.disabled(!menu.commands[command as usize]).clicked() {
                        chosen = Some(command);
                    }
                }
            })
        });
        let ctx = &mut *self.ctx;
        // On the opening frame no time may have elapsed for the fade yet.
        let open = ctx.menus.contains_key(&id);
        if open && !menu.editable {
            ctx.claim_keys(KeySet::EDITING);
        }
        if !shown && !open {
            ctx.text_menu = None;
        }
        if let Some(command) = chosen {
            ctx.edit_command = Some((menu.target, command));
        }
        // Return the keyboard when the menu closes, before the fade ends.
        if menu.editable && (chosen.is_some() || (escape && !open)) {
            ctx.focus = Some(menu.target);
        }
    }
}
