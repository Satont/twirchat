//! The button of a widget that opens a popup under it: selects, comboboxes and date pickers.

use std::ops::Range;

use super::{Kind, Response, Ui};
use crate::element::Content;
use crate::id::Id;
use crate::input::KeySet;
use crate::style::{Sizing, Style};

/// The state of such a button this frame.
pub(super) struct PopupButton {
    pub(super) id: Id,
    pub(super) response: Response,
    pub(super) disabled: bool,
    /// Keyboard focus is on the button.
    pub(super) focused: bool,
    ring: f32,
    /// The popup is shown this frame.
    pub(super) open: bool,
    /// The popup opened this frame.
    pub(super) opened: bool,
}

/// Size of the button's box: width, height, horizontal padding and gap.
pub(super) type ButtonBox = (Sizing, f32, f32, f32);

impl Ui<'_> {
    /// Starts the button: a click or an activating key shows or hides its popup, and a disabled
    /// one closes it. `keys` are the keys the button takes while focused. A `menu` popup opens by
    /// the press, as a menu does (see [`menu_toggle`](Ui::menu_toggle)).
    pub(super) fn popup_button(&mut self, keys: KeySet, menu: bool) -> PopupButton {
        let id = self.next_id(Kind::Select);
        let disabled = self.disabled;
        if disabled {
            self.ctx.popups.remove(&id);
        }
        let response = self.respond(id);
        let (focused, ring) = self.take_focus(id, keys);
        let activated = self.activated(focused);
        let toggle = if menu {
            self.menu_toggle(&response, activated)
        } else {
            response.clicked || activated
        };
        let (open, opened) = self.popup_toggle(id, toggle);
        PopupButton {
            id,
            response,
            disabled,
            focused,
            ring,
            open,
            opened,
        }
    }

    /// Declares the button's box around `content` and returns its node and what `content`
    /// returns.
    pub(super) fn popup_button_box<R>(
        &mut self,
        button: &PopupButton,
        (width, height, px, gap): ButtonBox,
        content: impl FnOnce(&mut Ui<'_>) -> R,
    ) -> (u32, R) {
        let t = self.ctx.theme;
        let hovered = if button.response.hovered { 1.0 } else { 0.0 };
        let hover = self.ctx.animate(button.id, 0, hovered);
        // Open, the border takes the accent as with focus, without the ring.
        let open = if button.open { 1.0 } else { 0.0 };
        let style = Style::row()
            .w(width)
            .gap(gap)
            .h(height)
            .px(px)
            .bg(t.surface)
            .field_frame(&t, (hover, open, button.ring), self.invalid)
            .rounded(t.radius)
            .dimmed(&t, button.disabled);
        let node = self.open(style, Content::Box);
        self.interactive(button.id, node);
        let shown = self.nested(button.id, content);
        self.ctx.tree.close();
        (node, shown)
    }

    /// Closes the popup when it is dismissed: Escape or a press outside it and the button.
    ///
    /// `refocus` returns focus to the button on Escape, for popups that take focus; an outside
    /// press lets focus follow the pointer.
    pub(super) fn popup_dismiss(&mut self, button: &mut PopupButton, refocus: bool) {
        let focus = self.ctx.focus;
        if button.open && self.popup_dismissed(button.id, button.response.last_rect) {
            button.open = false;
            if !refocus {
                self.ctx.focus = focus;
            }
        }
    }

    /// Closes the popup after a choice and returns focus to the button.
    pub(super) fn popup_close(&mut self, button: &PopupButton) {
        self.ctx.popups.remove(&button.id);
        self.ctx.focus = Some(button.id);
    }

    /// Describes the button to assistive technology: the text it `shown`, its `placeholder`
    /// if it has one, and whether the popup is shown.
    pub(super) fn popup_describe(
        &mut self,
        button: &PopupButton,
        node: u32,
        shown: Range<u32>,
        placeholder: Option<Range<u32>>,
    ) {
        let expanded = self.ctx.popups.contains_key(&button.id);
        let access = self.describe(button.id, node, accesskit::Role::ComboBox);
        (access.value, access.expanded) = (shown, Some(expanded));
        if let Some(placeholder) = placeholder {
            access.placeholder = placeholder;
        }
        access.disabled = button.disabled;
    }
}
