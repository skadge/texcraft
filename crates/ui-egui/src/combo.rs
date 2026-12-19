//! A drop-down menu under a field an app draws itself, which follows its contents' height while
//! it is open.
//!
//! **A local copy (AGENTS.md rule 9).** This is the menu of craft-ui's `combo` module, copied
//! from storytold/craft-libs at `f8c3cef36fbf8f735b373b66c4f81911993aba1f`
//! (`crates/ui/src/combo.rs` and `crates/ui/src/combo/tests.rs`), MIT OR Apache-2.0, Copyright (c)
//! 2026 ArtCraft Team and the craft-libs contributors (NOTICE). craft-libs' `main` removed it with
//! no public replacement. TeXCraft's fixed-choice drop-downs are the suite's `Select` now
//! (`widgets::select`); this menu stays for the project field of the forge pickers, a text field
//! whose suggestions arrive from the network while it keeps the keyboard. It keeps only
//! [`Menu::new`] with `height`, `open` and `show_ui_with_header`. Drop this copy once that field
//! is the suite's.
//!
//! egui lays a popup out in the size it had on the previous pass, and egui's combo box puts its
//! menu in a [`ScrollArea`] that takes no more than that height. Contents that shrink (a search
//! with no matches) shrink the menu; contents that grow again (the search cleared) only scroll
//! inside it, and the menu stays small until it is closed (emilk/egui#5225). [`Menu`] offers its
//! contents the full height on every pass, so the menu grows back; a searchable menu keeps its
//! header in place and scrolls only its list ([`Menu::show_ui_with_header`]).

use egui::{
    Align, Context, Frame, Id, LayerId, Order, Popup, PopupCloseBehavior, Rect, RectAlign, Response, Role, ScrollArea, TextWrapMode, Ui,
    style::StyleModifier,
};

/// The menu of a combo box, under a field an app draws itself. The caller opens it with
/// [`Self::open`]; the menu is at least as wide as the field.
///
/// The menu opens below the field, or above it when there is more room there, and stays on that
/// side while it is open. It is never taller than the room on that side: a long list scrolls.
#[must_use = "You should call .show*"]
pub(crate) struct Menu<'a> {
    popup: Popup<'a>,
    ctx: Context,
    field: Rect,
    field_id: Id,
    height: f32,
    style: StyleModifier,
    open: Option<&'a mut bool>,
}

impl<'a> Menu<'a> {
    /// The menu under `field`, a widget in `ui`.
    pub(crate) fn new(ui: &Ui, field: &Response) -> Self {
        let popup = Popup::menu(field);
        // Below the field or above it, never beside it.
        let flipped: &'static [RectAlign] = if ui.ctx().global_style().right_to_left { &[RectAlign::TOP_END] } else { &[RectAlign::TOP_START] };
        Self {
            popup: popup.align_alternatives(flipped),
            ctx: field.ctx.clone(),
            field: field.rect,
            field_id: field.id,
            height: ui.spacing().combo_height,
            style: StyleModifier::from(egui::containers::menu::menu_style),
            open: None,
        }
    }

    /// The maximum height of the menu's contents, inside its frame, kept to the room on its side
    /// of the field. Default: [`egui::Spacing::combo_height`].
    #[inline]
    pub(crate) fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }

    /// Shows the menu while `*open`, for a field that isn't a button, such as a text field that
    /// searches the menu while it keeps the keyboard focus. The caller sets `*open` to open the
    /// menu, and the menu clears it when it closes: on a click outside it, Escape, [`Ui::close`]
    /// inside it, or the field losing the focus to anything but the menu. Clicks on the field
    /// neither open nor close it. The menu doesn't take the focus.
    #[inline]
    pub(crate) fn open(mut self, open: &'a mut bool) -> Self {
        self.open = Some(open);
        self
    }

    /// Shows `header` at the top of the menu and `list` under it while the menu is open, and
    /// returns what `list` returned. `list` gets what `header` returned, such as the rows a
    /// search field's text matches. Only `list` scrolls; the header stays in place. The menu is
    /// as tall as both, up to its height. `list` lays out in a vertical scroll area: give it
    /// rows, not a scroll area of its own.
    pub(crate) fn show_ui_with_header<H, R>(self, header: impl FnOnce(&mut Ui) -> H, list: impl FnOnce(&mut Ui, H) -> R) -> Option<R> {
        self.show(header, |scroll, ui, h| scroll.show(ui, |ui| list(ui, h)).inner)
    }

    fn show<H, R>(self, header: impl FnOnce(&mut Ui) -> H, list: impl FnOnce(ScrollArea, &mut Ui, H) -> R) -> Option<R> {
        let Self { popup, ctx, field, field_id, height, style, open } = self;
        let mut close_behavior = PopupCloseBehavior::CloseOnClick;
        let id = popup.get_id();
        let popup = match open {
            Some(open) => {
                let focus_key = id.with("craft-field-focus");
                let focused = ctx.memory(|m| m.has_focus(field_id));
                let had_focus = ctx.data_mut(|d| std::mem::replace(d.get_temp_mut_or_default::<bool>(focus_key), focused));
                if had_focus && !focused && !moved_into(&ctx, id) {
                    *open = false;
                }
                // A click in the field (moving a text field's cursor) leaves the menu open.
                if ctx.input(|i| i.pointer.interact_pos()).is_some_and(|pos| field.contains(pos)) {
                    close_behavior = PopupCloseBehavior::IgnoreClicks;
                }
                popup.open_bool(open)
            }
            None => popup,
        };
        let (align, settled) = side(&popup);
        // Until the side is settled, the menu is measured against the whole screen.
        let room = match popup.get_anchor_rect() {
            Some(anchor) if settled => room(align, anchor, ctx.content_rect()),
            _ => ctx.content_rect().height(),
        };
        let mut popup_style = (*ctx.global_style()).clone();
        style.apply(&mut popup_style);
        let frame = Frame::popup(&popup_style).total_margin().sum().y;
        let height = height.min(room - frame).max(0.0);
        let inner = popup
            .align(align)
            .align_alternatives(&[])
            .width(field.width())
            .style(style)
            .close_behavior(close_behavior)
            .show(|ui| {
                ui.set_min_width(ui.available_width());
                // The popup offers last pass's height. Offer the full height instead: the scroll
                // area takes what the header leaves of it, then shrinks to the list.
                ui.set_max_height(height);
                let header = header(ui);
                // Labels widen a narrow menu rather than wrap early, as in egui's combo box. A
                // list left with no room keeps ScrollArea's minimum scrolled height.
                ui.style_mut().wrap_mode = Some(TextWrapMode::Extend);
                list(ScrollArea::vertical().max_height(ui.available_height().max(0.0)), ui, header)
            })
            .map(|r| r.inner);
        if inner.is_some() {
            ctx.accesskit_node_builder(id, |node| node.set_role(Role::ListBox));
        }
        inner
    }
}

/// Whether the pointer or the keyboard focus went into the menu `popup` this pass.
fn moved_into(ctx: &Context, popup: Id) -> bool {
    // The pointer counts only on a press or click: a resting mouse says nothing about focus.
    let pointer = ctx.input(|i| (i.pointer.any_pressed() || i.pointer.any_click()).then(|| i.pointer.interact_pos())).flatten();
    let in_menu = ctx.memory(|m| m.area_rect(popup)).zip(pointer).is_some_and(|(menu, pos)| menu.contains(pos));
    let focused = ctx.memory(|m| m.focused()).and_then(|id| ctx.read_response(id));
    in_menu || focused.is_some_and(|r| r.layer_id == LayerId::new(Order::Foreground, popup))
}

/// The side of its field `popup` shows on, and whether it is settled. The side is settled on the
/// first pass after the menu was shown and measured: the side egui picks when the menu fits
/// there, else the one with more room. It is kept while the menu stays open, so a menu that
/// shrinks or grows while open doesn't jump to the other side.
fn side(popup: &Popup<'_>) -> (RectAlign, bool) {
    let ctx = popup.ctx();
    let key = popup.get_id().with("craft-side");
    if !popup.is_open() || ctx.read_response(popup.get_id()).is_none() {
        ctx.data_mut(|d| d.remove::<RectAlign>(key));
        return (popup.get_best_align(), false);
    }
    if let Some(align) = ctx.data(|d| d.get_temp::<RectAlign>(key)) {
        return (align, true);
    }
    // Outside the data lock: these read the popup's state from memory.
    let mut align = popup.get_best_align();
    if let (Some(size), Some(anchor)) = (popup.get_expected_size(), popup.get_anchor_rect()) {
        let screen = ctx.content_rect();
        let flipped = align.flipped_y();
        if room(align, anchor, screen) < size.y && room(flipped, anchor, screen) > room(align, anchor, screen) {
            align = flipped;
        }
    }
    ctx.data_mut(|d| d.insert_temp(key, align));
    (align, true)
}

/// The height a menu on the `align` side of `anchor` has inside `screen`.
fn room(align: RectAlign, anchor: Rect, screen: Rect) -> f32 {
    match (align.parent.y(), align.child.y()) {
        (Align::Max, Align::Min) => screen.bottom() - anchor.bottom(),
        (Align::Min, Align::Max) => anchor.top() - screen.top(),
        _ => screen.height(),
    }
}

#[cfg(test)]
mod tests;
