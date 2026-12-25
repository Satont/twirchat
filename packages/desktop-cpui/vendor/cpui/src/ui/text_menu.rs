//! The edit menu a right click opens on a text input or selectable text.

use super::Ui;
use crate::context::EditCommand;
use crate::id::Id;
use crate::input::{Key, Shortcut};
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

impl Ui<'_> {
    /// Shows the edit menu of the text input or selectable text a right click was on, unless the
    /// app gives it a context menu of its own, and sends the chosen command to it.
    pub(crate) fn text_menu(&mut self) {
        let ctx = &mut *self.ctx;
        // Selectable text follows its selection, which it updates after building.
        if let Some(menu) = ctx.text_menu.as_mut().filter(|m| !m.editable) {
            let target = menu.target;
            let selection = ctx.text_selection.filter(|&(s, _)| s == target);
            menu.commands[1] = selection.is_some_and(|(_, c)| c.has_selection());
        }
        let Some(menu) = ctx.text_menu else {
            return;
        };
        // The app's own takes its place.
        if ctx.context_menu_targets.contains(&menu.target) {
            ctx.text_menu = None;
            return;
        }
        // Gone with its text.
        if !ctx.widgets.iter().any(|&(w, _)| w == menu.target) {
            ctx.menus.remove(&menu.target);
            ctx.text_menu = None;
            return;
        }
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
            ui.key("cpui-text-menu", |ui| {
                ui.context_menu(&target).children(|ui| {
                    shown = true;
                    for (command, text, key) in items {
                        if !menu.editable
                            && matches!(command, EditCommand::Cut | EditCommand::Paste)
                        {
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
            })
        });
        let ctx = &mut *self.ctx;
        if !shown {
            ctx.text_menu = None;
            // Escape closes the menu alone: the input keeps the keyboard.
            if menu.editable && ctx.input.keys.contains(&Key::Escape) {
                ctx.focus = Some(menu.target);
            }
        }
        if let Some(command) = chosen {
            ctx.edit_command = Some((menu.target, command));
            // The input keeps the keyboard, as after its keys.
            if menu.editable {
                ctx.focus = Some(menu.target);
            }
        }
    }
}
