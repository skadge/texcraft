//! Combo boxes and drop-down menus whose menu follows its contents' height while it is open.
//!
//! **A local copy (AGENTS.md rule 9).** This is craft-ui's `combo` module, copied from
//! storytold/craft-libs at `f8c3cef36fbf8f735b373b66c4f81911993aba1f` (`crates/ui/src/combo.rs`
//! and `crates/ui/src/combo/tests.rs`), MIT OR Apache-2.0, Copyright (c) 2026 ArtCraft Team and
//! the craft-libs contributors (NOTICE). craft-libs' `main` removed it with no public
//! replacement: its pickers are framework components that need its UI runtime and draw in its
//! theme, so TeXCraft's drop-downs would change their look. It keeps only what TeXCraft uses:
//! [`ComboBox::from_id_salt`] with `width`, `height`, `selected_text` and `show_ui`, and
//! [`Menu::new`] with `height`, `open` and `show_ui_with_header`; no labels, icons, wrap and
//! close settings, row lists or footers. Drop this copy once TeXCraft takes craft-libs' pickers.
//!
//! egui lays a popup out in the size it had on the previous pass, and egui's combo box puts its
//! menu in a [`ScrollArea`] that takes no more than that height. Contents that shrink (a search
//! with no matches) shrink the menu; contents that grow again (the search cleared) only scroll
//! inside it, and the menu stays small until it is closed (emilk/egui#5225). [`ComboBox`] is
//! egui's combo box with a menu that offers its contents the full height on every pass, so the
//! menu grows back. [`Menu`] is that menu under a field an app draws itself; a searchable menu
//! keeps its header in place and scrolls only its list ([`Menu::show_ui_with_header`]).

use egui::{
    Align, Align2, AsIdSalt, Atom, AtomExt as _, Atoms, Context, Direction, Frame, Id, IdSalt, InnerResponse, IntoAtoms, LayerId, NumExt as _, Order,
    Painter, Popup, PopupCloseBehavior, Rect, RectAlign, Response, Role, ScrollArea, Sense, Shape, SizedContainerAtom, TextStyle, TextWrapMode, Ui,
    Vec2, WidgetAtom, WidgetInfo,
    class::{ClassName, Classes, HasClasses},
    style::{StyleModifier, WidgetVisuals},
    vec2,
    widget_style::ButtonStyle,
};

/// egui's combo box with a menu that grows when its contents do.
///
/// The button's look and what the methods return are egui 0.37's. It differs in two ways. The
/// menu's scroll area is offered the full [`Self::height`] on every pass instead of the menu's
/// height on the previous pass, so a menu whose contents shrink and grow again while it is open
/// (a filtered list) grows back. When the button cuts the selected text short, hovering it shows
/// the full text in a tooltip, as a truncated [`egui::Label`] does.
#[must_use = "You should call .show*"]
pub(crate) struct ComboBox<'a> {
    id_salt: IdSalt,
    selected_text: Atoms<'a>,
    width: Option<f32>,
    height: Option<f32>,
    classes: Classes,
}

impl<'a> ComboBox<'a> {
    /// Present on the button of every combo box, as on egui's, so themes style both alike.
    const CLASS: ClassName = ClassName::from_static("egui::combo_box");

    /// Present on the button of a combo box while its menu is open, as on egui's.
    const CLASS_OPEN: ClassName = ClassName::from_static("egui::combo_box::open");

    /// A combo box without a label, its id from `id_salt`.
    pub(crate) fn from_id_salt(id_salt: impl AsIdSalt) -> Self {
        let mut combo =
            Self { id_salt: IdSalt::new(id_salt), selected_text: Atoms::default(), width: None, height: None, classes: Classes::default() };
        combo.add_class(Self::CLASS);
        combo
    }

    /// The button's minimum width. Default: [`egui::Spacing::combo_width`].
    #[inline]
    pub(crate) fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// The maximum height of the menu's contents, inside its frame. Default:
    /// [`egui::Spacing::combo_height`].
    #[inline]
    pub(crate) fn height(mut self, height: f32) -> Self {
        self.height = Some(height);
        self
    }

    /// What the button shows as the selected value.
    #[inline]
    pub(crate) fn selected_text(mut self, selected_text: impl IntoAtoms<'a>) -> Self {
        self.selected_text = selected_text.into_atoms();
        self
    }

    /// Shows the button, and `menu_contents` in the menu while it is open. `inner` is what
    /// `menu_contents` returned, or `None` while the menu is closed.
    pub(crate) fn show_ui<R>(self, ui: &mut Ui, menu_contents: impl FnOnce(&mut Ui) -> R) -> InnerResponse<Option<R>> {
        let button_id = ui.make_persistent_id(self.id_salt);
        show(ui, button_id, self, |menu| menu.show_ui(menu_contents))
    }
}

impl HasClasses for ComboBox<'_> {
    fn classes(&self) -> &Classes {
        &self.classes
    }

    fn classes_mut(&mut self) -> &mut Classes {
        &mut self.classes
    }
}

fn popup_id(button_id: Id) -> Id {
    button_id.with("popup")
}

// The button is egui 0.37's `combo_box_dyn`, so a combo box looks the same as egui's.
fn show<R>(ui: &mut Ui, button_id: Id, mut combo: ComboBox<'_>, open: impl FnOnce(Menu<'_>) -> Option<R>) -> InnerResponse<Option<R>> {
    let is_popup_open = Popup::is_id_open(ui.ctx(), popup_id(button_id));
    let wrap_mode = ui.wrap_mode();
    combo.set_class(ComboBox::CLASS_OPEN, is_popup_open);
    let ComboBox { selected_text, width, height, classes, .. } = combo;

    // Built from the same atoms and style as a `Button`, so the two line up when put side by side.
    let ButtonStyle { atom_layout: atom_layout_style } = ui.widget_style(button_id, &classes);

    // The visuals passed to the icon painter, from the interaction state at the start of the pass.
    let visuals = if is_popup_open {
        ui.visuals().widgets.open
    } else if let Some(response) = ui.ctx().read_response(button_id) {
        *ui.style().interact(&response)
    } else {
        ui.visuals().widgets.inactive
    };

    let min_width = width.unwrap_or_else(|| ui.spacing().combo_width);
    let min_size = Vec2::new(min_width, 0.0).at_least(atom_layout_style.min_size);

    let rtl = ui.style().right_to_left;
    let icon_atom = Atom::paint(Vec2::splat(ui.spacing().icon_width), move |ui, args| {
        let rect = args.rect.expand(visuals.expansion);
        paint_default_icon(ui.painter(), rect, &visuals);
    })
    .atom_grow(true)
    .atom_align(if rtl { Align2::LEFT_CENTER } else { Align2::RIGHT_CENTER });
    let direction = if rtl { Direction::RightToLeft } else { Direction::LeftToRight };

    let accessible_text = selected_text.text().map(String::from).unwrap_or_default();
    let button = atom_layout_style
        .apply(
            WidgetAtom::new((selected_text, icon_atom))
                .id(button_id)
                .sense(Sense::click())
                .fallback_font(TextStyle::Button)
                .wrap_mode(wrap_mode)
                .direction(direction),
        )
        .min_size(min_size);

    let button = button.measure(ui, ui.available_size());
    let elided = cut_short(&button.container);
    let button_response = button.allocate(ui).paint(ui).response;
    // A selected text cut short shows in full on hover, as a truncated `Label`'s does: all of
    // its text atoms, as screen readers receive them. `on_hover_ui` rather than `on_hover_text`,
    // which would also make the text the button's accessible name and description.
    let button_response = if elided {
        button_response.on_hover_ui(|ui| {
            ui.set_max_width(ui.spacing().tooltip_width);
            ui.add(egui::Label::new(accessible_text.as_str()).wrap());
        })
    } else {
        button_response
    };

    button_response.widget_info(|| {
        let mut info = WidgetInfo::new(Role::ComboBox);
        info.enabled = ui.is_enabled();
        info.current_text_value = Some(accessible_text.clone());
        info
    });

    let popup = Popup::menu(&button_response).id(popup_id(button_id));
    let mut menu = Menu::with_popup(popup, ui, &button_response);
    // The menu takes the `Ui`'s style, not egui's menu style, as egui's combo box's does.
    menu.style = StyleModifier::default();
    if let Some(height) = height {
        menu = menu.height(height);
    }
    let inner = open(menu);

    InnerResponse { inner, response: button_response }
}

/// Whether the button cut any of its selected text short.
fn cut_short(button: &SizedContainerAtom<'_>) -> bool {
    button.iter_texts().any(|galley| galley.elided)
}

fn paint_default_icon(painter: &Painter, rect: Rect, visuals: &WidgetVisuals) {
    let rect = Rect::from_center_size(rect.center(), vec2(rect.width() * 0.7, rect.height() * 0.45));
    painter.add(Shape::rotated_triangle(rect, 0.0, visuals.fg_stroke.color));
}

/// The menu of a combo box, under a field an app draws itself: [`ComboBox`]'s menu without the
/// button. A click on the field opens and closes it, or the caller does with [`Self::open`]; the
/// menu is at least as wide as the field.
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
        Self::with_popup(Popup::menu(field), ui, field)
    }

    fn with_popup(popup: Popup<'a>, ui: &Ui, field: &Response) -> Self {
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

    /// Shows `add` in the menu while it is open, scrolling when it is taller than the menu.
    /// Returns what `add` returned, or `None` while the menu is closed.
    fn show_ui<R>(self, add: impl FnOnce(&mut Ui) -> R) -> Option<R> {
        self.show(|_| (), |scroll, ui, ()| scroll.show(ui, add).inner)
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
