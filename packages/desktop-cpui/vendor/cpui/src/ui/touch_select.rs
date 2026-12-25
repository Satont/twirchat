//! Handles and the edit menu for touch text selection.

use cpui_render::Font;

use super::{Size, Ui};
use crate::context::EditCommand;
use crate::context::touch::End;
use crate::layout::Place;
use crate::style::Style;

/// Logical pixels, as are the three below.
const KNOB: f32 = 12.0;

/// Grab width of a handle.
const HANDLE_WIDTH: f32 = 28.0;

const MENU_GAP: f32 = 8.0;

const MENU_PAD: f32 = 4.0;

impl Ui<'_> {
    pub(crate) fn touch_selection(&mut self) {
        // A press on last pass's handles or menu keeps the input focused.
        if self.ctx.input.pressed && self.ctx.hot.is_some_and(|id| self.ctx.touch.contains(id)) {
            self.ctx.focus_claimed = true;
        }
        let ctx = &mut *self.ctx;
        // A finger down elsewhere hides the menu.
        let on_menu = ctx.active.or(ctx.hot).is_some_and(|id| ctx.touch.menu.contains(&id));
        let showing_menu = ctx.touch.drag.is_none() && (!ctx.input.down || on_menu);
        let touch = &mut ctx.touch;
        touch.handles = [None; 2];
        touch.menu.clear();
        if touch.owner.is_none() {
            return;
        }
        let (ends, editable, collapsed) = (touch.ends, touch.editable, touch.collapsed);
        let theme = touch.theme.unwrap_or(ctx.theme);
        // The handles and the menu belong to the selected text, and take its theme.
        self.with_theme(theme, |ui| {
            ui.key("cpui-touch-selection", |ui| {
                let accent = ui.ctx.theme.accent;
                for (end, point) in ends.iter().enumerate().filter(|_| !collapsed) {
                    let Some((x, top, bottom)) = *point else {
                        continue;
                    };
                    let line = (bottom - top).max(1.0);
                    let y = if end == 0 { top - KNOB } else { top };
                    let style = Style::column().w(HANDLE_WIDTH).items_center();
                    let (_, id, _) =
                        ui.float_layer(Place::At(x - HANDLE_WIDTH / 2.0, y), style, true, |ui| {
                            let knob =
                                Style::default().size(KNOB, KNOB).rounded(KNOB / 2.0).bg(accent);
                            let stem = Style::default().size(2, line).bg(accent);
                            for style in if end == 0 { [knob, stem] } else { [stem, knob] } {
                                ui.container(style).children(|_| {});
                            }
                        });
                    ui.ctx.grabbers.push(id);
                    ui.ctx.touch.handles[end] = Some(id);
                }
                if showing_menu {
                    ui.edit_menu(ends, editable, collapsed);
                }
            })
        });
    }

    /// The edit menu above or below the selection; sends the command to the selection's owner.
    fn edit_menu(&mut self, ends: [Option<End>; 2], editable: bool, collapsed: bool) {
        let (first, last) = match ends {
            [Some(a), Some(b)] => (a, b),
            [Some(a), None] | [None, Some(a)] => (a, a),
            [None, None] => return,
        };
        let ((x0, top, _), (x1, last_top, bottom)) = (first, last);
        let l = self.ctx.locale;
        let all: [(EditCommand, &str); 4] = [
            (EditCommand::Cut, l.cut),
            (EditCommand::Copy, l.copy),
            (EditCommand::Paste, l.paste),
            (EditCommand::SelectAll, l.select_all),
        ];
        let commands: &[(EditCommand, &str)] = if collapsed {
            &all[2..]
        } else if editable {
            &all
        } else {
            &[all[1], all[3]]
        };
        let t = self.ctx.theme;
        let (font, pad) = (Size::Small.font(&t), Size::Small.padding(&t));
        let width: f32 = commands
            .iter()
            .map(|(_, text)| self.renderer.font_system().measure(Font::ui(font), text) + 2.0 * pad)
            .sum::<f32>()
            + 2.0 * MENU_PAD;
        let height = Size::Small.height(&t) + 2.0 * MENU_PAD;
        // Center on a one-line selection, otherwise align to the start.
        let middle = if (top - last_top).abs() < 1.0 {
            (x0 + x1) / 2.0
        } else {
            x0
        };
        let above = top - KNOB - MENU_GAP - height;
        let y = if above >= MENU_GAP {
            above
        } else {
            bottom + KNOB + MENU_GAP
        };
        let style = Style::row()
            .p(MENU_PAD)
            .bg(t.surface)
            .border(1, t.border)
            .rounded(t.radius)
            .shadow(16, 4, t.shadow);
        let widgets = self.ctx.widgets.len();
        let focus = self.ctx.focus;
        let mut chosen = None;
        self.float_layer(Place::At(middle - width / 2.0, y), style, true, |ui| {
            for &(command, text) in commands {
                if ui.button(text).ghost().small().clicked() {
                    chosen = Some(command);
                }
            }
        });
        let ctx = &mut *self.ctx;
        ctx.touch.menu.extend(ctx.widgets[widgets..].iter().map(|&(id, _)| id));
        if ctx.focus.is_some_and(|id| ctx.touch.menu.contains(&id)) {
            ctx.focus = focus;
        }
        if let Some((owner, command)) = ctx.touch.owner.zip(chosen) {
            ctx.edit_command = Some((owner, command));
        }
    }
}
