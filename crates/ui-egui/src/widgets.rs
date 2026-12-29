//! TeXCraft's own controls, drawn from the theme tokens (docs/design.md). Each reports its role,
//! a name that starts with its visible label (or its tooltip, for icon-only controls), its state,
//! and draws a 2 px accent ring when it has keyboard focus (AGENTS.md rule 21).

use egui::{Align2, Color32, CornerRadius, Rect, Response, Role, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, vec2};

use crate::icons;
use crate::theme::{Tokens, blend, contrast};

/// Background for an interactive control in its current state.
pub fn state_fill(t: &Tokens, r: &Response, base: Color32) -> Color32 {
    if r.is_pointer_button_down_on() {
        blend(base, t.pressed)
    } else if r.hovered() || r.has_focus() {
        blend(base, t.hover)
    } else {
        base
    }
}

/// The focus ring, outside `rect`.
pub fn focus_ring(ui: &Ui, t: &Tokens, r: &Response, rect: Rect, radius: impl Into<CornerRadius>) {
    if r.has_focus() {
        ui.painter().rect_stroke(rect.expand(2.0), radius, Stroke::new(2.0, t.accent), StrokeKind::Outside);
    }
}

/// A square button showing one icon; `label` is its tooltip and accessible name.
pub fn icon_button(ui: &mut Ui, t: &Tokens, icon: &str, label: &str, enabled: bool) -> Response {
    icon_button_tip(ui, t, icon, (label, label), enabled)
}

/// [`icon_button`] whose tooltip is `tip`, `label` staying its accessible name: a tooltip with
/// more than the name (its shortcut). A second `on_hover_text` would be shown under the first.
pub fn icon_button_tip(ui: &mut Ui, t: &Tokens, icon: &str, (label, tip): (&str, &str), enabled: bool) -> Response {
    let side = t.toolbar_height - 2.0 * t.unit;
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, r) = ui.allocate_exact_size(Vec2::splat(side), sense);
    r.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, label));
    if ui.is_rect_visible(rect) {
        let base = t.frame;
        let fill = if enabled { state_fill(t, &r, base) } else { base };
        if fill != base {
            ui.painter().rect_filled(rect, t.corner(), fill);
        }
        let color = if !enabled {
            t.text_muted.gamma_multiply(0.55)
        } else if r.hovered() {
            t.text
        } else {
            t.text_muted
        };
        icons::paint(ui, rect, icon, t.icon_size, color);
        focus_ring(ui, t, &r, rect, t.corner());
    }
    r.on_hover_text(tip)
}

/// An icon button that opens a menu: the icon, and a small chevron after it that says so. `label`
/// is its tooltip and accessible name.
pub fn icon_menu_button(ui: &mut Ui, t: &Tokens, icon: &str, label: &str) -> Response {
    let side = t.toolbar_height - 2.0 * t.unit;
    let chevron = t.icon_size - 4.0;
    let (rect, r) = ui.allocate_exact_size(vec2(side + chevron, side), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    if ui.is_rect_visible(rect) {
        let fill = state_fill(t, &r, t.frame);
        if fill != t.frame {
            ui.painter().rect_filled(rect, t.corner(), fill);
        }
        let color = if r.hovered() { t.text } else { t.text_muted };
        icons::paint(ui, Rect::from_min_size(rect.min, Vec2::splat(side)), icon, t.icon_size, color);
        let at = Rect::from_center_size(egui::pos2(rect.right() - chevron / 2.0 - 1.0, rect.center().y), Vec2::splat(chevron));
        icons::paint(ui, at, "chevron-down", chevron, t.text_muted);
        focus_ring(ui, t, &r, rect, t.corner());
    }
    r.on_hover_text(label)
}

/// A square icon button that stays highlighted while `on`.
pub fn icon_toggle(ui: &mut Ui, t: &Tokens, icon: &str, label: &str, on: bool) -> Response {
    icon_toggle_tip(ui, t, icon, (label, label), on)
}

/// [`icon_toggle`] whose tooltip is `tip`, `label` staying its accessible name.
pub fn icon_toggle_tip(ui: &mut Ui, t: &Tokens, icon: &str, (label, tip): (&str, &str), on: bool) -> Response {
    let side = t.toolbar_height - 2.0 * t.unit;
    let (rect, r) = ui.allocate_exact_size(Vec2::splat(side), Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, label));
    if ui.is_rect_visible(rect) {
        let base = if on { blend(t.frame, t.accent_soft) } else { t.frame };
        let fill = state_fill(t, &r, base);
        if fill != t.frame {
            ui.painter().rect_filled(rect, t.corner(), fill);
        }
        let color = if on {
            t.accent
        } else if r.hovered() {
            t.text
        } else {
            t.text_muted
        };
        icons::paint(ui, rect, icon, t.icon_size, color);
        focus_ring(ui, t, &r, rect, t.corner());
    }
    r.on_hover_text(tip)
}

/// A button showing `text` in the interface font, without a frame until hovered. Its text wraps
/// when it is wider than the room left (a narrow side panel), rather than run past the edge.
pub fn text_button(ui: &mut Ui, t: &Tokens, text: &str, enabled: bool) -> Response {
    let pad = 4.0 * t.unit;
    let color = if enabled { t.text } else { t.text_muted.gamma_multiply(0.55) };
    let wrap = (ui.available_width() - pad).max(4.0 * t.icon_size);
    let galley = ui.painter().layout(text.to_owned(), t.body(), color, wrap);
    let size = vec2(galley.size().x + pad, (t.toolbar_height - 2.0 * t.unit).max(galley.size().y + 2.0 * t.unit));
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, r) = ui.allocate_exact_size(size, sense);
    r.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, text));
    if ui.is_rect_visible(rect) {
        let fill = state_fill(t, &r, t.frame);
        if fill != t.frame && enabled {
            ui.painter().rect_filled(rect, t.corner(), fill);
        }
        ui.painter().galley(rect.center() - galley.size() / 2.0, galley, color);
        focus_ring(ui, t, &r, rect, t.corner());
    }
    r
}

/// A button that looks like one: a border (the theme's control border, 3:1 against the frame),
/// an icon before its text when given, and `name` as its accessible name and tooltip when it says
/// more than the text (counts, what it does).
pub fn framed_button(ui: &mut Ui, t: &Tokens, icon: Option<&str>, text: &str, name: &str, enabled: bool) -> Response {
    framed(ui, t, icon, (text, name), (enabled, false), |enabled| WidgetInfo::labeled(Role::Button, enabled, name))
}

/// A [`framed_button`] that stays down while what it does is `on`: filled, with a check mark for an
/// icon, and said as pressed.
pub fn framed_toggle(ui: &mut Ui, t: &Tokens, icon: Option<&str>, text: &str, name: &str, on: bool) -> Response {
    let icon = if on { Some("check") } else { icon };
    framed(ui, t, icon, (text, name), (true, on), |enabled| WidgetInfo::selected(Role::Button, enabled, on, name))
}

fn framed(
    ui: &mut Ui,
    t: &Tokens,
    icon: Option<&str>,
    (text, name): (&str, &str),
    (enabled, on): (bool, bool),
    info: impl Fn(bool) -> WidgetInfo,
) -> Response {
    let font = t.body();
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font.clone(), t.text);
    let icon_room = if icon.is_some() { t.icon_size + t.unit } else { 0.0 };
    let size = vec2(framed_button_width(t, galley.size().x, icon.is_some()), t.toolbar_height - 3.0 * t.unit);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, r) = ui.allocate_exact_size(size, sense);
    r.widget_info(|| info(enabled));
    if ui.is_rect_visible(rect) {
        let base = if on { blend(t.frame, t.accent_soft) } else { t.frame };
        let fill = if enabled { state_fill(t, &r, base) } else { t.frame };
        ui.painter().rect_filled(rect, t.corner(), fill);
        let border = if enabled { t.control_border } else { t.control_border.gamma_multiply(0.55) };
        ui.painter().rect_stroke(rect, t.corner(), Stroke::new(1.0, border), StrokeKind::Inside);
        let color = if enabled { t.text } else { t.text_muted.gamma_multiply(0.55) };
        let mut x = rect.left() + 2.5 * t.unit;
        if let Some(icon) = icon {
            let at = Rect::from_min_size(egui::pos2(x, rect.top()), vec2(t.icon_size, rect.height()));
            icons::paint(ui, at, icon, t.icon_size - 2.0, color);
            x += icon_room;
        }
        ui.painter().text(egui::pos2(x, rect.center().y), Align2::LEFT_CENTER, text, font, color);
        focus_ring(ui, t, &r, rect, t.corner());
    }
    if name == text { r } else { r.on_hover_text(name) }
}

/// The button of a section's one main action: filled with the accent, an icon before its text
/// when given, `height` high; `name` is its accessible name and tooltip when it says more than the
/// text. Disabled, it is drawn faded, its text still in words.
pub fn accent_button(ui: &mut Ui, t: &Tokens, icon: Option<&str>, (text, name): (&str, &str), enabled: bool, height: f32) -> Response {
    let font = t.strong();
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, t.on_accent);
    let icon_room = if icon.is_some() { t.icon_size + 1.5 * t.unit } else { 0.0 };
    let size = vec2(galley.size().x + icon_room + 6.0 * t.unit, height);
    let (rect, r) = ui.allocate_exact_size(size, if enabled { Sense::click() } else { Sense::hover() });
    r.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, name));
    if ui.is_rect_visible(rect) {
        let fill = if !enabled {
            t.accent.gamma_multiply(0.45)
        } else if r.is_pointer_button_down_on() {
            blend(t.accent, Color32::from_black_alpha(40))
        } else if r.hovered() {
            blend(t.accent, Color32::from_black_alpha(20))
        } else {
            t.accent
        };
        ui.painter().rect_filled(rect, t.corner(), fill);
        let mut x = rect.left() + 3.0 * t.unit;
        if let Some(icon) = icon {
            let at = Rect::from_min_size(egui::pos2(x, rect.top()), vec2(t.icon_size, rect.height()));
            icons::paint(ui, at, icon, t.icon_size - 2.0, t.on_accent);
            x += icon_room;
        }
        ui.painter().galley(egui::pos2(x, rect.center().y - galley.size().y / 2.0), galley, t.on_accent);
        focus_ring(ui, t, &r, rect, t.corner());
    }
    if name == text { r } else { r.on_hover_text(name) }
}

/// A button that reads as a link: `text` in the accent colour (an icon before it when given), no
/// frame until hovered. For a light action beside a heading ("+ Invite", "Open Settings").
pub fn link_button(ui: &mut Ui, t: &Tokens, icon: Option<&str>, text: &str, name: &str) -> Response {
    let font = egui::FontId::new(t.font_size, crate::fonts::semibold());
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, t.accent);
    let icon_room = if icon.is_some() { t.icon_size - 2.0 + t.unit } else { 0.0 };
    let size = vec2(galley.size().x + icon_room + 2.0 * t.unit, (galley.size().y + 2.0 * t.unit).max(6.0 * t.unit));
    let (rect, r) = ui.allocate_exact_size(size, Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    if ui.is_rect_visible(rect) {
        let fill = state_fill(t, &r, t.frame);
        if fill != t.frame {
            ui.painter().rect_filled(rect, t.corner(), fill);
        }
        let mut x = rect.left() + t.unit;
        if let Some(icon) = icon {
            let at = Rect::from_min_size(egui::pos2(x, rect.top()), vec2(t.icon_size - 2.0, rect.height()));
            icons::paint(ui, at, icon, t.icon_size - 2.0, t.accent);
            x += icon_room;
        }
        ui.painter().galley(egui::pos2(x, rect.center().y - galley.size().y / 2.0), galley, t.accent);
        focus_ring(ui, t, &r, rect, t.corner());
    }
    if name == text { r } else { r.on_hover_text(name) }
}

/// An entry of a menu, as wide as the menu: an icon, its label, and a muted detail at its end
/// ("saved 14:32"). Chosen, it closes the menu. Returns whether it was chosen.
pub fn menu_row(ui: &mut Ui, t: &Tokens, icon: Option<&str>, label: &str, detail: Option<&str>, enabled: bool) -> bool {
    menu_entry(ui, t, icon, label, detail, enabled, None)
}

/// An entry of a menu that is one of a choice ("Can edit", "Can view"): a check mark on the one
/// in force, said as checked. Returns whether it was chosen.
pub fn menu_choice(ui: &mut Ui, t: &Tokens, label: &str, checked: bool) -> bool {
    menu_entry(ui, t, checked.then_some("check"), label, None, true, Some(checked))
}

fn menu_entry(ui: &mut Ui, t: &Tokens, icon: Option<&str>, label: &str, detail: Option<&str>, enabled: bool, checked: Option<bool>) -> bool {
    let width = ui.available_width().max(48.0 * t.unit);
    let (rect, r) = ui.allocate_exact_size(vec2(width, 8.0 * t.unit), if enabled { Sense::click() } else { Sense::hover() });
    let name = match detail {
        Some(d) => format!("{label}, {d}"),
        None => label.to_owned(),
    };
    match checked {
        Some(on) => r.widget_info(|| WidgetInfo::selected(Role::MenuItemRadio, enabled, on, &name)),
        None => r.widget_info(|| WidgetInfo::labeled(Role::MenuItem, enabled, &name)),
    }
    if ui.is_rect_visible(rect) {
        let base = ui.visuals().window_fill;
        let fill = if r.has_focus() {
            blend(base, t.accent_soft)
        } else if enabled {
            state_fill(t, &r, base)
        } else {
            base
        };
        if fill != base {
            ui.painter().rect_filled(rect, t.corner(), fill);
        }
        let color = if enabled { t.text } else { t.text_muted.gamma_multiply(0.55) };
        let x = rect.left() + 2.0 * t.unit;
        if let Some(icon) = icon {
            let at = Rect::from_min_size(egui::pos2(x, rect.top()), vec2(t.icon_size, rect.height()));
            let tint = if checked == Some(true) {
                t.accent
            } else if enabled {
                t.text_muted
            } else {
                color
            };
            icons::paint(ui, at, icon, t.icon_size - 1.0, tint);
        }
        // The labels of a menu start on one edge, with an icon or without.
        let x = x + t.icon_size + 2.0 * t.unit;
        ui.painter().text(egui::pos2(x, rect.center().y), Align2::LEFT_CENTER, label, t.body(), color);
        if let Some(detail) = detail {
            ui.painter().text(egui::pos2(rect.right() - 2.0 * t.unit, rect.center().y), Align2::RIGHT_CENTER, detail, t.small(), t.text_muted);
        }
    }
    let chosen = enabled && r.clicked();
    if chosen {
        ui.close();
    }
    chosen
}

/// A large button for the presenter view: its icon over its text. `on` is for one that stays down
/// while what it does is on, `None` for one that does not. `name` is its accessible name and tooltip.
pub fn large_button(ui: &mut Ui, t: &Tokens, icon: &str, (text, name): (&str, &str), enabled: bool, on: Option<bool>) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, r) = ui.allocate_exact_size(vec2(large_button_width(ui, t, text), t.presenter_button_height), sense);
    r.widget_info(|| match on {
        Some(on) => WidgetInfo::selected(Role::Button, enabled, on, name),
        None => WidgetInfo::labeled(Role::Button, enabled, name),
    });
    if ui.is_rect_visible(rect) {
        let down = on == Some(true);
        let base = if down { t.accent } else { t.raised };
        let fill = if enabled { state_fill(t, &r, base) } else { t.frame };
        ui.painter().rect_filled(rect, t.corner_large(), fill);
        let border = if enabled { t.control_border } else { t.control_border.gamma_multiply(0.55) };
        ui.painter().rect_stroke(rect, t.corner_large(), Stroke::new(1.0, border), StrokeKind::Inside);
        let color = match (enabled, down) {
            (false, _) => t.text_muted.gamma_multiply(0.55),
            (true, true) => t.on_accent,
            (true, false) => t.text,
        };
        let line = rect.bottom() - 2.0 * t.unit - t.font_size / 2.0;
        let above = Rect::from_min_max(rect.min, egui::pos2(rect.right(), line - t.font_size / 2.0 + t.unit / 2.0));
        icons::paint(ui, above, icon, t.presenter_icon_size, color);
        ui.painter().text(egui::pos2(rect.center().x, line), Align2::CENTER_CENTER, text, t.body(), color);
        focus_ring(ui, t, &r, rect, t.corner_large());
    }
    if name == text { r } else { r.on_hover_text(name) }
}

/// The width of a [`large_button`] with this text.
pub fn large_button_width(ui: &Ui, t: &Tokens, text: &str) -> f32 {
    let text = ui.painter().layout_no_wrap(text.to_owned(), t.body(), t.text).size().x;
    (text + 5.0 * t.unit).max(t.presenter_button_height * 1.15)
}

/// Says where the group `id` (a scope with a role) is on screen, which egui does not: a screen
/// reader's highlight and a magnifier go by it.
pub fn group_bounds(ctx: &egui::Context, id: egui::Id, rect: Rect) {
    ctx.accesskit_node_builder(id, |node| {
        let (min, max) = (rect.min, rect.max);
        node.set_bounds(egui::accesskit::Rect { x0: min.x.into(), y0: min.y.into(), x1: max.x.into(), y1: max.y.into() });
    });
}

/// The width of a [`framed_button`] whose text is `text` wide, with an icon or not.
pub fn framed_button_width(t: &Tokens, text: f32, icon: bool) -> f32 {
    let icon_room = if icon { t.icon_size + t.unit } else { 0.0 };
    text + icon_room + 5.0 * t.unit
}

/// The item `r` of a list, tree or tab row, `selected` or not: said as selected (or not), as such
/// items are, not as a checkbox ticked or not (egui's [`WidgetInfo::selected`] gives a toggled
/// state).
pub fn item_info(r: &Response, role: Role, enabled: bool, selected: bool, label: &str) {
    r.widget_info(|| WidgetInfo::labeled(role, enabled, label));
    let _ = r.ctx.accesskit_node_builder(r.id, |node| {
        node.clear_toggled();
        node.set_selected(selected);
    });
}

/// A rail section: an 18 px icon in a 36 px square, with an accent bar on its inner edge when
/// active.
pub fn rail_button(ui: &mut Ui, t: &Tokens, icon: &str, label: &str, active: Option<bool>) -> Response {
    let (rect, r) = ui.allocate_exact_size(Vec2::splat(t.rail_button), Sense::click());
    // A section's tab (selected or not), or a button that opens a dialog (`active` is `None`).
    r.widget_info(|| match active {
        Some(_) => WidgetInfo::labeled(Role::Tab, true, label),
        None => WidgetInfo::labeled(Role::Button, true, label),
    });
    if let Some(selected) = active {
        item_info(&r, Role::Tab, true, selected, label);
    }
    let active = active.unwrap_or(false);
    if ui.is_rect_visible(rect) {
        let base = if active { blend(t.frame, t.accent_soft) } else { t.frame };
        let fill = state_fill(t, &r, base);
        if fill != t.frame {
            ui.painter().rect_filled(rect, t.corner(), fill);
        }
        if active {
            let bar = Rect::from_min_size(rect.left_top() + vec2(-(t.rail_width - t.rail_button) / 2.0, 6.0), vec2(3.0, rect.height() - 12.0));
            ui.painter().rect_filled(bar, CornerRadius::same(2), t.accent);
        }
        let color = if active {
            t.accent
        } else if r.hovered() {
            t.text
        } else {
            t.text_muted
        };
        icons::paint(ui, rect, icon, t.rail_icon_size, color);
        focus_ring(ui, t, &r, rect, t.corner());
    }
    r.on_hover_text(label)
}

/// A segmented switch. `options` are (label, disabled reason); returns the index clicked.
pub fn segmented(ui: &mut Ui, t: &Tokens, id: &str, options: &[(&str, Option<&str>)], selected: usize) -> Option<usize> {
    segmented_with(ui, t, id, options, selected, SegmentIcons::None)
}

/// The icons of a [`segmented_with`] switch, one an option.
#[derive(Debug, Clone, Copy)]
pub enum SegmentIcons<'a> {
    None,
    /// Instead of the labels, for a row too narrow for them.
    Only(&'a [&'a str]),
    /// Before the labels.
    Beside(&'a [&'a str]),
}

/// The width of a [`segmented`] switch of `labels`, or with `compact`, of as many icons.
pub fn segmented_width(ui: &Ui, t: &Tokens, labels: &[&str], compact: bool) -> f32 {
    labels.iter().map(|l| segment_width(ui, t, l, compact)).sum::<f32>() + 4.0
}

fn segment_width(ui: &Ui, t: &Tokens, label: &str, compact: bool) -> f32 {
    if compact { t.icon_size + 3.0 * t.unit } else { ui.painter().layout_no_wrap(label.to_owned(), t.small(), t.text).size().x + 5.0 * t.unit }
}

/// A [`segmented`] switch with `icons`, before its labels or instead of them: an icon alone keeps
/// its label as its name and on hover.
pub fn segmented_with(
    ui: &mut Ui,
    t: &Tokens,
    id: &str,
    options: &[(&str, Option<&str>)],
    selected: usize,
    icons: SegmentIcons<'_>,
) -> Option<usize> {
    let alone = matches!(icons, SegmentIcons::Only(_));
    let small = t.icon_size - 3.0;
    let icon_room = if matches!(icons, SegmentIcons::Beside(_)) { small + t.unit } else { 0.0 };
    let height = t.toolbar_height - 3.0 * t.unit;
    let widths: Vec<f32> = options.iter().map(|(label, _)| segment_width(ui, t, label, alone) + icon_room).collect();
    let total = vec2(widths.iter().sum::<f32>() + 4.0, height);
    let (outer, _) = ui.allocate_exact_size(total, Sense::hover());
    ui.painter().rect_filled(outer, t.corner(), blend(t.frame, t.hover));
    let mut x = outer.left() + 2.0;
    let mut clicked = None;
    for (i, ((label, disabled), w)) in options.iter().zip(&widths).enumerate() {
        let rect = Rect::from_min_size(egui::pos2(x, outer.top() + 2.0), vec2(*w, height - 4.0));
        x += w;
        let enabled = disabled.is_none();
        let r = ui.interact(rect, ui.scope_id().with((id, i)), if enabled { Sense::click() } else { Sense::hover() });
        r.widget_info(|| WidgetInfo::selected(Role::RadioButton, enabled, i == selected, *label));
        if i == selected {
            ui.painter().rect_filled(rect, CornerRadius::same(t.radius.saturating_sub(1)), t.surface);
            ui.painter().rect_stroke(rect, CornerRadius::same(t.radius.saturating_sub(1)), t.hairline(), StrokeKind::Inside);
        }
        let color = if !enabled {
            t.text_muted.gamma_multiply(0.6)
        } else if i == selected {
            t.text
        } else {
            t.text_muted
        };
        match icons {
            SegmentIcons::Only(list) => icons::paint(ui, rect, list.get(i).copied().unwrap_or_default(), t.icon_size, color),
            _ => {
                let mut text = rect;
                if let SegmentIcons::Beside(list) = icons {
                    let at = Rect::from_min_size(egui::pos2(rect.left() + 2.0 * t.unit, rect.top()), vec2(small, rect.height()));
                    icons::paint(ui, at, list.get(i).copied().unwrap_or_default(), small, color);
                    text.min.x += icon_room;
                }
                let font = if i == selected { egui::FontId::new(t.small_size, crate::fonts::semibold()) } else { t.small() };
                ui.painter().text(text.center(), Align2::CENTER_CENTER, *label, font, color);
            }
        }
        focus_ring(ui, t, &r, rect, t.corner());
        let r = match disabled {
            Some(reason) => r.on_hover_text(*reason),
            None if alone => r.on_hover_text(*label),
            None => r,
        };
        if r.clicked() {
            clicked = Some(i);
        }
    }
    clicked
}

/// A row of tabs over the page they choose: each label in a tab of its own width, the selected one
/// in semibold with an accent line under it, a hairline under the row. A tab list named `name`
/// whose tabs say whether they are selected (standards/accessibility.md); Left and Right move to
/// the tab before or after (round the ends), Home and End to the first and the last, choosing it
/// as they move. Returns the index chosen.
pub fn tab_bar(ui: &mut Ui, t: &Tokens, id: &str, name: &str, labels: &[&str], selected: usize) -> Option<usize> {
    let list = egui::UiBuilder::new().accessibility_role(egui::accesskit::Role::TabList).accessibility_label(name);
    let mut chosen = None;
    let row = ui.scope_builder(list, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = t.unit;
            let mut ids = Vec::with_capacity(labels.len());
            let mut focused = None;
            for (i, label) in labels.iter().enumerate() {
                let on = i == selected;
                let font = if on { egui::FontId::new(t.font_size, crate::fonts::semibold()) } else { t.body() };
                let color = if on { t.text } else { t.text_muted };
                let galley = ui.painter().layout_no_wrap((*label).to_owned(), font, color);
                let size = vec2(galley.size().x + 6.0 * t.unit, t.tab_height);
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                let r = ui.interact(rect, ui.scope_id().with((id, i)), Sense::click());
                r.widget_info(|| WidgetInfo::selected(Role::Tab, true, on, *label));
                // A tab is selected, not toggled, for screen readers.
                ui.ctx().accesskit_node_builder(r.id, |node| {
                    node.clear_toggled();
                    node.set_selected(on);
                });
                if ui.is_rect_visible(rect) {
                    let fill = state_fill(t, &r, t.surface);
                    if fill != t.surface {
                        ui.painter().rect_filled(rect.shrink(2.0), t.corner(), fill);
                    }
                    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, color);
                    if on {
                        let line = Rect::from_min_max(
                            egui::pos2(rect.left() + 2.0 * t.unit, rect.bottom() - 2.0),
                            rect.right_bottom() - vec2(2.0 * t.unit, 0.0),
                        );
                        ui.painter().rect_filled(line, 1.0, t.accent);
                    }
                    focus_ring(ui, t, &r, rect.shrink(3.0), t.corner());
                }
                if r.has_focus() {
                    focused = Some(i);
                    // Left and Right are the tabs', not egui's moves between controls.
                    let keys = egui::EventFilter { horizontal_arrows: true, ..Default::default() };
                    ui.memory_mut(|m| m.set_focus_lock_filter(r.id, keys));
                }
                if r.clicked() {
                    chosen = Some(i);
                }
                ids.push(r.id);
            }
            if let Some(i) = focused {
                let n = labels.len();
                let to = ui.input_mut(|inp| {
                    if inp.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft) {
                        Some((i + n - 1) % n)
                    } else if inp.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight) {
                        Some((i + 1) % n)
                    } else if inp.consume_key(egui::Modifiers::NONE, egui::Key::Home) {
                        Some(0)
                    } else if inp.consume_key(egui::Modifiers::NONE, egui::Key::End) {
                        Some(n - 1)
                    } else {
                        None
                    }
                });
                if let Some(to) = to.filter(|to| *to != i) {
                    if let Some(id) = ids.get(to) {
                        ui.memory_mut(|m| m.request_focus(*id));
                    }
                    chosen = Some(to);
                }
            }
        });
    });
    let bottom = row.response.rect.bottom();
    ui.painter().hline(ui.max_rect().x_range(), bottom - 0.5, t.hairline());
    chosen.filter(|i| *i != selected)
}

/// One of a [`swatches`] row: its name (and tooltip), the colour it shows, a caption under it
/// when it needs one ("Desktop"), and why it cannot be chosen, if so.
pub struct Swatch<'a> {
    pub name: &'a str,
    pub color: Option<Color32>,
    pub caption: Option<&'a str>,
    pub disabled: Option<&'a str>,
}

/// A row of round colour swatches, a choice of one (Settings › Appearance › Accent colour),
/// wrapping where it is narrow. Each is a radio button named by its colour; the chosen one has a
/// ring and a check mark. The arrows move the keyboard between them (Home and End to the ends),
/// Space or Enter chooses. A gap follows the first `lead` swatches. Returns the index chosen.
pub fn swatches(ui: &mut Ui, t: &Tokens, id: &str, items: &[Swatch<'_>], selected: usize, lead: usize) -> Option<usize> {
    let d = 6.0 * t.unit;
    let pad = 1.5 * t.unit;
    let caption_h = if items.iter().any(|s| s.caption.is_some()) { t.small_size + t.unit } else { 0.0 };
    let mut chosen = None;
    let mut responses = Vec::with_capacity(items.len());
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(t.unit, 2.0 * t.unit);
        for (i, item) in items.iter().enumerate() {
            if i == lead && lead > 0 {
                ui.add_space(3.0 * t.unit);
            }
            let caption_w = item.caption.map_or(0.0, |c| ui.painter().layout_no_wrap(c.to_owned(), t.small(), t.text).size().x);
            let cell = vec2((d + 2.0 * pad).max(caption_w + t.unit), d + 2.0 * pad + caption_h);
            let (rect, _) = ui.allocate_exact_size(cell, Sense::hover());
            let center = egui::pos2(rect.center().x, rect.top() + pad + d / 2.0);
            let circle = Rect::from_center_size(center, Vec2::splat(d));
            let enabled = item.disabled.is_none();
            let r = ui.interact(circle, ui.scope_id().with((id, i)), if enabled { Sense::click() } else { Sense::hover() });
            r.widget_info(|| WidgetInfo::selected(Role::RadioButton, enabled, i == selected, item.name));
            let p = ui.painter();
            let radius = d / 2.0;
            match (item.color, enabled) {
                (Some(color), true) => {
                    p.circle_filled(center, radius, color);
                }
                // Nothing to show, or not to be chosen: an outline crossed out.
                _ => {
                    if let Some(color) = item.color {
                        p.circle_filled(center, radius, color.gamma_multiply(0.35));
                    }
                    p.circle_stroke(center, radius - 0.5, Stroke::new(1.0, t.control_border));
                    let off = radius * std::f32::consts::FRAC_1_SQRT_2 - 1.0;
                    p.line_segment([center + vec2(-off, off), center + vec2(off, -off)], Stroke::new(1.5, t.text_muted));
                }
            }
            if i == selected {
                p.circle_stroke(center, radius + 2.5, Stroke::new(2.0, t.text));
                if let Some(color) = item.color {
                    // The light theme's white and its text: whichever reads on the colour.
                    let (light, dark) = (Tokens::light().surface, Tokens::light().text);
                    let ink = if contrast(light, color) >= contrast(dark, color) { light } else { dark };
                    icons::paint(ui, circle, "check", t.icon_size, ink);
                }
            } else if r.hovered() && enabled {
                p.circle_stroke(center, radius + 2.5, Stroke::new(1.0, t.text_muted));
            }
            if r.has_focus() {
                ui.painter().circle_stroke(center, radius + 6.0, Stroke::new(2.0, t.accent));
            }
            if let Some(caption) = item.caption {
                let color = if enabled { t.text_muted } else { t.text_muted.gamma_multiply(0.8) };
                ui.painter().text(egui::pos2(center.x, rect.bottom()), Align2::CENTER_BOTTOM, caption, t.small(), color);
            }
            let r = r.on_hover_text(item.disabled.map_or_else(|| item.name.to_owned(), |why| format!("{}: {why}", item.name)));
            if r.clicked() {
                chosen = Some(i);
            }
            responses.push((r, enabled));
        }
    });
    swatch_arrows(ui, &responses);
    chosen
}

/// The arrows between a [`swatches`] row's swatches, in its order, past those disabled.
fn swatch_arrows(ui: &Ui, responses: &[(Response, bool)]) {
    let Some(at) = responses.iter().position(|(r, _)| r.has_focus()) else { return };
    let keys = [egui::Key::ArrowLeft, egui::Key::ArrowUp, egui::Key::ArrowRight, egui::Key::ArrowDown, egui::Key::Home, egui::Key::End];
    let Some(key) = ui.input(|i| keys.into_iter().find(|k| i.modifiers.is_none() && i.key_pressed(*k))) else { return };
    // The row's own order, in place of egui's move by geometry (the row wraps).
    ui.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
    let enabled: Vec<usize> = responses.iter().enumerate().filter(|(_, (_, on))| *on).map(|(i, _)| i).collect();
    let target = match key {
        egui::Key::ArrowLeft | egui::Key::ArrowUp => enabled.iter().rev().find(|i| **i < at),
        egui::Key::ArrowRight | egui::Key::ArrowDown => enabled.iter().find(|i| **i > at),
        egui::Key::Home => enabled.first(),
        _ => enabled.last(),
    };
    if let Some((r, _)) = target.and_then(|i| responses.get(*i)) {
        r.request_focus();
    }
}

/// How a [`primary_split`] button stands out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// Filled with the accent: the action to take (Compile).
    Accent,
    /// Outlined on the surface, as a neutral control: the action happens by itself and the
    /// button is only there to do it now (Compile while builds are automatic).
    Neutral,
}

/// The round button with an icon, a label, and a separate menu segment; `name`, its accessible
/// name, starts with the label. While `busy`, a spinner takes the icon's place and the main part
/// does not react to clicks. Returns the main part's and the menu part's responses.
pub fn primary_split(ui: &mut Ui, t: &Tokens, icon: &str, label: &str, name: &str, busy: bool, tone: Tone) -> (Response, Response) {
    let height = t.toolbar_height - 2.0 * t.unit;
    let (base, ink, line) = match tone {
        Tone::Accent => (t.accent, t.on_accent, Stroke::NONE),
        Tone::Neutral => (t.surface, t.text, Stroke::new(1.0, t.control_border)),
    };
    let text = ui.painter().layout_no_wrap(label.to_owned(), t.strong(), ink);
    let main_w = 3.0 * t.unit + t.icon_size + 2.0 * t.unit + text.size().x + 3.0 * t.unit;
    let menu_w = 7.0 * t.unit;
    let (outer, _) = ui.allocate_exact_size(vec2(main_w + menu_w, height), Sense::hover());
    let main_rect = Rect::from_min_size(outer.min, vec2(main_w, height));
    let menu_rect = Rect::from_min_size(outer.min + vec2(main_w, 0.0), vec2(menu_w, height));
    let main = ui.interact(main_rect, ui.scope_id().with(("primary", label)), if busy { Sense::hover() } else { Sense::click() });
    let menu = ui.interact(menu_rect, ui.scope_id().with(("primary-menu", label)), Sense::click());
    main.widget_info(|| WidgetInfo::labeled(Role::Button, !busy, name));
    menu.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{label} {}", tl!("options"))));
    let round = (height / 2.0) as u8;
    let fill = |r: &Response| match tone {
        Tone::Accent if r.is_pointer_button_down_on() => blend(t.accent, Color32::from_black_alpha(40)),
        Tone::Accent if r.hovered() => blend(t.accent, Color32::from_black_alpha(20)),
        Tone::Accent => t.accent,
        Tone::Neutral => state_fill(t, r, base),
    };
    let p = ui.painter();
    p.rect(main_rect, CornerRadius { nw: round, sw: round, ne: 0, se: 0 }, fill(&main), line, StrokeKind::Inside);
    p.rect(menu_rect, CornerRadius { nw: 0, sw: 0, ne: round, se: round }, fill(&menu), line, StrokeKind::Inside);
    let divider = if tone == Tone::Accent { t.on_accent.gamma_multiply(0.5) } else { t.control_border };
    p.line_segment([menu_rect.left_top() + vec2(0.0, 7.0), menu_rect.left_bottom() - vec2(0.0, 7.0)], Stroke::new(1.0, divider));
    let icon_rect =
        Rect::from_center_size(egui::pos2(main_rect.left() + 3.0 * t.unit + t.icon_size / 2.0, main_rect.center().y), Vec2::splat(t.icon_size));
    if busy {
        spinner(ui, icon_rect.center(), t.icon_size / 2.0 - 1.0, ink);
    } else {
        icons::paint(ui, icon_rect, icon, t.icon_size, ink);
    }
    p.galley(egui::pos2(icon_rect.right() + 2.0 * t.unit, main_rect.center().y - text.size().y / 2.0), text, ink);
    let chevron = if tone == Tone::Accent { ink } else { t.text_muted };
    icons::paint(ui, menu_rect, "chevron-down", t.icon_size - 2.0, chevron);
    focus_ring(ui, t, &main, main_rect, CornerRadius::same(round));
    focus_ring(ui, t, &menu, menu_rect, CornerRadius::same(round));
    (main, menu)
}

/// A round button with an icon, a label and a menu's chevron, in the neutral style beside the
/// accent of the primary one. While `busy`, a spinner takes the icon's place and it does not
/// react to clicks.
pub fn pill_menu(ui: &mut Ui, t: &Tokens, icon: &str, label: &str, busy: bool, enabled: bool) -> Response {
    let height = t.toolbar_height - 2.0 * t.unit;
    let active = enabled && !busy;
    let color = if enabled { t.text } else { t.text_muted.gamma_multiply(0.55) };
    let text = ui.painter().layout_no_wrap(label.to_owned(), t.strong(), color);
    let chevron = t.icon_size - 2.0;
    let width = 3.0 * t.unit + t.icon_size + 2.0 * t.unit + text.size().x + t.unit + chevron + 2.0 * t.unit;
    let (rect, r) = ui.allocate_exact_size(vec2(width, height), if active { Sense::click() } else { Sense::hover() });
    r.widget_info(|| WidgetInfo::labeled(Role::Button, active, label));
    if ui.is_rect_visible(rect) {
        let round = CornerRadius::same((height / 2.0) as u8);
        let fill = if active { state_fill(t, &r, t.surface) } else { t.surface };
        ui.painter().rect(rect, round, fill, Stroke::new(1.0, t.control_border), StrokeKind::Inside);
        let icon_rect = Rect::from_center_size(egui::pos2(rect.left() + 3.0 * t.unit + t.icon_size / 2.0, rect.center().y), Vec2::splat(t.icon_size));
        if busy {
            spinner(ui, icon_rect.center(), t.icon_size / 2.0 - 1.0, t.text_muted);
        } else {
            icons::paint(ui, icon_rect, icon, t.icon_size, color);
        }
        let text_at = egui::pos2(icon_rect.right() + 2.0 * t.unit, rect.center().y - text.size().y / 2.0);
        let chevron_rect =
            Rect::from_center_size(egui::pos2(text_at.x + text.size().x + t.unit + chevron / 2.0, rect.center().y), Vec2::splat(chevron));
        ui.painter().galley(text_at, text, color);
        icons::paint(ui, chevron_rect, "chevron-down", chevron, if active { t.text_muted } else { color });
        focus_ring(ui, t, &r, rect, round);
    }
    r
}

/// A turning arc, for work in progress. Asks for the next frame while shown.
pub fn spinner(ui: &Ui, center: egui::Pos2, radius: f32, color: Color32) {
    let time = ui.input(|i| i.time) as f32;
    let reduced = ui.ctx().global_style().animation_time <= 0.0;
    let start = if reduced { 0.0 } else { time * 5.0 };
    let points: Vec<egui::Pos2> = (0..=24)
        .map(|i| {
            let a = start + i as f32 / 24.0 * std::f32::consts::TAU * 0.75;
            center + radius * vec2(a.cos(), a.sin())
        })
        .collect();
    ui.painter().add(egui::Shape::line(points, Stroke::new(2.0, color)));
    if !reduced {
        ui.ctx().request_repaint();
    }
}

/// A small round count, drawn only when `count` is not zero.
pub fn badge(ui: &Ui, t: &Tokens, at: egui::Pos2, count: usize, color: Color32) {
    if count == 0 {
        return;
    }
    let text = if count > 99 { "99+".to_owned() } else { count.to_string() };
    let galley = ui.painter().layout_no_wrap(text, egui::FontId::new(10.5, crate::fonts::semibold()), t.surface);
    let size = vec2((galley.size().x + 8.0).max(16.0), 16.0);
    let rect = Rect::from_center_size(at, size);
    ui.painter().rect_filled(rect, CornerRadius::same(8), color);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, t.surface);
}

/// A small pill naming a state ("Default", "Signed in"): an icon and words on a tint of `tone`
/// ([`Tokens::tint`]); the words are in the text colour, so they read on any tint, and say the
/// state, so it is not told by colour alone.
pub fn state_badge(ui: &mut Ui, t: &Tokens, icon: Option<&str>, text: &str, tone: Color32) {
    let galley = ui.painter().layout_no_wrap(text.to_owned(), t.small(), t.text);
    let icon_room = if icon.is_some() { 16.0 } else { 0.0 };
    let size = vec2(galley.size().x + icon_room + 14.0, 20.0);
    let (rect, r) = ui.allocate_exact_size(size, Sense::hover());
    r.widget_info(|| WidgetInfo::labeled(Role::Label, true, text));
    if !ui.is_rect_visible(rect) {
        return;
    }
    ui.painter().rect_filled(rect, CornerRadius::same(10), t.tint(tone));
    let mut x = rect.left() + 7.0;
    if let Some(i) = icon {
        icons::paint(ui, Rect::from_min_size(egui::pos2(x, rect.center().y - 6.0), vec2(12.0, 12.0)), i, 12.0, tone);
        x += icon_room;
    }
    ui.painter().galley(egui::pos2(x, rect.center().y - galley.size().y / 2.0), galley, t.text);
}

/// A pane with nothing to show yet (no file open, no PDF): an icon, what is missing, and what to
/// do, in the pane's middle; the same in every pane.
pub fn pane_empty(ui: &mut Ui, t: &Tokens, icon: &str, title: &str, detail: &str) {
    ui.with_layout(egui::Layout::top_down(egui::Align::Center), |ui| {
        ui.add_space(ui.available_height() * 0.35);
        icons::decorative(ui, icon, 32.0, t.text_muted.gamma_multiply(0.6));
        ui.add_space(t.unit * 3.0);
        ui.label(egui::RichText::new(title).font(t.strong()));
        ui.add_space(t.unit);
        ui.add(egui::Label::new(egui::RichText::new(detail).color(t.text_muted)).wrap().halign(egui::Align::Center));
    });
}

/// A side panel's section with nothing in it yet (no headings, no comments, no history): what is
/// missing and, when there is one, what to do; the same in every section.
pub fn panel_empty(ui: &mut Ui, t: &Tokens, title: &str, detail: Option<&str>) {
    ui.add_space(t.unit * 3.0);
    egui::Frame::new().inner_margin(egui::Margin::symmetric((t.unit * 3.0) as i8, 0)).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = t.unit;
        ui.add(egui::Label::new(egui::RichText::new(title).font(t.strong())).wrap());
        if let Some(detail) = detail {
            ui.add(egui::Label::new(egui::RichText::new(detail).font(t.small()).color(t.text_muted)).wrap());
        }
    });
}

/// A small uppercase heading for a panel section, with room on its right for actions.
pub fn section_title(ui: &mut Ui, t: &Tokens, title: &str) -> Response {
    let font = egui::FontId::new(t.small_size - 0.5, crate::fonts::semibold());
    ui.label(egui::RichText::new(title.to_uppercase()).font(font).color(t.text_muted).extra_letter_spacing(0.6))
}

/// One row of a tree or list: indent, an optional disclosure chevron, an icon, the label, and an
/// optional trailing mark. Returns the row's response.
pub struct Row<'a> {
    pub depth: usize,
    pub icon: &'a str,
    pub label: &'a str,
    pub selected: bool,
    /// `Some(open)` for a folder row.
    pub disclosure: Option<bool>,
    /// A muted word after the label (such as "main").
    pub tag: Option<&'a str>,
    pub icon_color: Option<Color32>,
    /// Its label in the muted colour: a row that is there for context.
    pub muted: bool,
    /// Its label in italics: with `muted`, a file no version holds (#179). Never the only sign:
    /// the row says so in words too.
    pub italic: bool,
}

/// Where a [`row`] at `depth`, drawn in `rect`, has its disclosure chevron: a click there folds
/// or unfolds rather than choosing the row.
pub fn disclosure_rect(t: &Tokens, rect: Rect, depth: usize) -> Rect {
    let x = rect.left() + 2.0 * t.unit + depth as f32 * 4.0 * t.unit;
    Rect::from_min_size(egui::pos2(x, rect.top()), vec2(t.icon_size, t.row_height))
}

pub fn row(ui: &mut Ui, t: &Tokens, row: &Row<'_>) -> Response {
    row_sensing(ui, t, row, Sense::click())
}

/// A [`row`] that senses `sense`: also drags, for a row that can be dragged somewhere.
pub fn row_sensing(ui: &mut Ui, t: &Tokens, row: &Row<'_>, sense: Sense) -> Response {
    let width = ui.available_width();
    let (rect, r) = ui.allocate_exact_size(vec2(width, t.row_height), sense);
    item_info(&r, Role::TreeItem, true, row.selected, row.label);
    // A folder says whether it is open, as its chevron shows.
    if let Some(open) = row.disclosure {
        ui.ctx().accesskit_node_builder(r.id, |node| node.set_expanded(open));
    }
    if !ui.is_rect_visible(rect) {
        return r;
    }
    let base = if row.selected { blend(t.frame, t.accent_soft) } else { t.frame };
    let fill = state_fill(t, &r, base);
    if fill != t.frame {
        ui.painter().rect_filled(rect.shrink2(vec2(t.unit, 0.0)), t.corner(), fill);
    }
    let chevron = disclosure_rect(t, rect, row.depth);
    let mut x = chevron.left();
    if let Some(open) = row.disclosure {
        icons::paint(ui, chevron, if open { "chevron-down" } else { "chevron-right" }, t.icon_size - 2.0, t.text_muted);
    }
    x += t.icon_size + t.unit;
    let icon_rect = Rect::from_min_size(egui::pos2(x, rect.top()), vec2(t.icon_size, t.row_height));
    let icon_color = row.icon_color.unwrap_or(if row.selected { t.accent } else { t.text_muted });
    icons::paint(ui, icon_rect, row.icon, t.icon_size, icon_color);
    x += t.icon_size + 2.0 * t.unit;
    let font = if row.selected {
        t.strong()
    } else if row.italic {
        t.italic()
    } else {
        t.body()
    };
    let color = if row.muted { t.text_muted } else { t.text };
    let galley = ui.painter().layout_no_wrap(row.label.to_owned(), font, color);
    let text_pos = egui::pos2(x, rect.center().y - galley.size().y / 2.0);
    let label_right = text_pos.x + galley.size().x;
    ui.painter().galley(text_pos, galley, color);
    if let Some(tag) = row.tag {
        ui.painter().text(egui::pos2(label_right + 2.0 * t.unit, rect.center().y), Align2::LEFT_CENTER, tag, t.small(), t.text_muted);
    }
    focus_ring(ui, t, &r, rect.shrink2(vec2(t.unit, 0.0)), t.corner());
    r
}

/// Where the menu last opened from the keyboard was opened from: a dialog one of its entries
/// opens gives the keyboard back there, its entry gone.
pub(crate) const MENU_OWNER: &str = "texcraft-menu-owner";

/// A menu opened from the keyboard this frame: next frame, the keyboard moves from its button
/// (or row) to the first entry, drawn right after it (`App::draw`).
pub(crate) const MENU_ENTER: &str = "texcraft-menu-enter";

/// A menu that opens from `button`: call before showing it. Opened from the keyboard (Enter or
/// Space on the button), it takes the keyboard (its first entry); closed with
/// Escape, it gives the keyboard back to the button.
pub fn keyboard_menu(ui: &Ui, button: &Response) {
    let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(button));
    keyboard_popup(ui, button, !open && button.clicked() && !button.clicked_by(egui::PointerButton::Primary), open);
}

/// A popup of `owner`'s: `opened` by the keyboard this frame, or `open` since an earlier frame.
/// Opened, it moves the keyboard into its first entry, which must be drawn right after `owner`;
/// closed with Escape, back to `owner`.
pub fn keyboard_popup(ui: &Ui, owner: &Response, opened: bool, open: bool) {
    let ctx = ui.ctx();
    let entered = owner.id.with("popup-by-keyboard");
    if opened {
        ctx.data_mut(|d| {
            d.insert_temp(entered, true);
            d.insert_temp(egui::Id::unique(MENU_OWNER), owner.id);
            d.insert_temp(egui::Id::unique(MENU_ENTER), true);
        });
        ctx.request_repaint();
    } else if open && ctx.input(|i| i.key_pressed(egui::Key::Escape)) && ctx.data(|d| d.get_temp::<bool>(entered)).unwrap_or(false) {
        ctx.data_mut(|d| d.remove::<bool>(entered));
        owner.request_focus();
    } else if !open {
        ctx.data_mut(|d| {
            d.remove::<bool>(entered);
            if d.get_temp::<egui::Id>(egui::Id::unique(MENU_OWNER)) == Some(owner.id) {
                d.remove::<egui::Id>(egui::Id::unique(MENU_OWNER));
            }
        });
    }
}

/// Names the resize handle of the panel shown in `ui` with `id_salt` (egui calls every handle
/// "Resize panel"), so a screen reader can tell them apart.
pub fn name_splitter(ui: &Ui, id_salt: &str, name: &str) {
    let id = ui.scope_id().with(id_salt).with("__resize");
    ui.ctx().accesskit_node_builder(id, |node| node.set_label(name));
}

/// The room left in `ui`'s row before the controls [`right_aligned`] puts at its end under `key`
/// (as wide as they were last frame).
pub fn room_before_right(ui: &Ui, key: &str) -> f32 {
    let width: f32 = ui.data(|d| d.get_temp(ui.scope_id().with(key))).unwrap_or(0.0);
    (ui.available_width() - width - ui.spacing().item_spacing.x).max(0.0)
}

/// Whether the controls `right_aligned` last laid out under `key` fit in what is left of `ui`'s
/// row (true until they have been measured once).
pub fn fits_before_right(ui: &Ui, key: &str) -> bool {
    let width: Option<f32> = ui.data(|d| d.get_temp(ui.scope_id().with(key)));
    width.is_none_or(|w| ui.available_width() >= w + ui.spacing().item_spacing.x)
}

/// Lays out `add` left to right at the end of `ui`'s row, where a right-to-left layout would put
/// it, so the keyboard visits its controls in the order they read (a right-to-left layout makes
/// them in reverse). Its width is last pass's: a new one has egui lay the frame out again before
/// showing it.
pub fn right_aligned<R>(ui: &mut Ui, key: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    let id = ui.scope_id().with(key);
    let last: Option<f32> = ui.data(|d| d.get_temp(id));
    // Against the row's end, as a right-to-left layout would put them (over what is before them
    // when the row is too narrow).
    let row = ui.available_rect_before_wrap();
    // Not measured yet: from the row's start, so this first pass (discarded) does not reach past
    // the row's end and widen what holds it.
    let rect = Rect::from_min_max(egui::pos2(row.right() - last.unwrap_or(row.width()), row.top()), row.max);
    let inner = ui.scope_builder(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::left_to_right(egui::Align::Center)), add);
    let width = inner.response.rect.width();
    if last.is_none_or(|w| (width - w).abs() > 0.5) {
        ui.data_mut(|d| d.insert_temp(id, width));
        ui.ctx().request_discard("controls at a row's end were measured");
    }
    inner.inner
}

/// A 1 px separator across the available width.
pub fn hairline(ui: &mut Ui, t: &Tokens) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, t.separator);
}

/// The frame of every dialog: the system's popup look with room around its content, so titles,
/// tabs and buttons sit on one inner edge.
pub fn dialog_frame(ctx: &egui::Context) -> egui::Frame {
    egui::Frame::popup(&ctx.global_style()).inner_margin(egui::Margin::same(20))
}

/// A choice among fixed `choices` (value, name) as the suite's select (craft-ui's `Select`): a
/// field showing the chosen one's name that opens a list of them, the chosen one checked. Arrows,
/// Home and End step through the choices while it is closed; typing a name's first letters picks
/// it. `label` is its accessible name (the visible label beside it, where it has one); `shown`
/// stands for a `current` that none of the choices is. It is `width` wide. Returns its response
/// and the choice picked in this pass.
pub(crate) fn select<T: Clone + PartialEq + Send + Sync + 'static>(
    ui: &mut Ui,
    id_salt: impl egui::AsIdSalt,
    label: &str,
    width: f32,
    current: &T,
    shown: Option<&str>,
    choices: &[(T, String)],
) -> (Response, Option<T>) {
    let entries: Vec<craft_ui::contract::Entry<T>> =
        choices.iter().map(|(value, name)| craft_ui::contract::Entry::new(value.clone(), name.clone())).collect();
    select_entries(ui, id_salt, label, width, current, shown, &entries)
}

/// [`select`] over the suite's entries, which may hold separators.
pub(crate) fn select_entries<T: Clone + PartialEq + Send + Sync + 'static>(
    ui: &mut Ui,
    id_salt: impl egui::AsIdSalt,
    label: &str,
    width: f32,
    current: &T,
    shown: Option<&str>,
    entries: &[craft_ui::contract::Entry<T>],
) -> (Response, Option<T>) {
    use craft_ui::contract::{Bind, Props as _, Show as _, Sizing};
    let mut value = current.clone();
    let height = ui.spacing().interact_size.y;
    let inner = ui.allocate_ui_with_layout(vec2(width, height), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.set_width(width);
        let mut select =
            craft_ui::pickers::Select::new(label.to_owned(), Bind::bound(&mut value), entries).id_salt(id_salt).sizing(Sizing::FillWidth);
        if let Some(shown) = shown {
            select = select.unlisted_label(shown.to_owned());
        }
        select.show(ui).response
    });
    let picked = (value != *current).then_some(value);
    (inner.inner, picked)
}
