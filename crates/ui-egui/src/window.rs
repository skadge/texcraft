//! The window's own frame, for a desktop window the system draws no frame around (docs/design.md,
//! Regions): the window's controls at the right of the top bar, the bar's empty space to move the
//! window (a double-click maximizes or restores it), and the window's edges to resize it.
//!
//! The PDF's own window has the same frame, on its toolbar: its Close puts the PDF back.
//!
//! The browser has no window to control: there the shell leaves the frame off.

use craft_ui::runtime::windows::{ResizeEdge, WindowAction, act};
use egui::{Align, Layout, Sense, ViewportCommand, vec2};

use crate::App;
use crate::theme::Tokens;

/// How far from the window's edge the pointer resizes it, in points.
const EDGE: f32 = 5.0;
/// From a corner, how far along each side the pointer resizes diagonally.
const CORNER: f32 = 14.0;

fn maximized(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.viewport().maximized.unwrap_or(false))
}

/// Runs a window command (`window.minimize`, `window.maximize`, `window.close`) on the window being
/// drawn; false for others.
pub(crate) fn run(app: &mut App, id: &str) -> bool {
    let ctx = app.ctx.clone();
    match id {
        "window.minimize" => ctx.send_viewport_cmd(ViewportCommand::Minimized(true)),
        "window.maximize" => ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized(&ctx))),
        // Closing asks about unsaved changes first, as the system's close button does.
        "window.close" => ctx.send_viewport_cmd(ViewportCommand::Close),
        _ => return false,
    }
    true
}

/// The bar's empty space: dragging it moves the window, a double-click maximizes or restores it.
/// Call before the bar's own controls, which then take the pointer over this.
pub(crate) fn bar_space(app: &mut App, ui: &mut egui::Ui, bar: egui::Rect) {
    if !app.bar_is_title_bar() {
        return;
    }
    // A drag moves the window, a double-click does what the system says (macOS's setting;
    // maximize elsewhere), and the bar's controls keep their own clicks.
    crate::title_bar::empty_area(ui, bar);
}

/// After the frame: on macOS, whether a drag in the title-bar band moves the window (not from the
/// bar's controls). The craft-ui runtime sets the window's `movable` flag from it at the end of the
/// pass; it is the flag's one owner, so the two never set it apart.
pub(crate) fn after_frame(app: &App, ctx: &egui::Context) {
    if matches!(app.window_frame(), craft_window::policy::Frame::Inset(_)) {
        craft_ui::shell::title_bar::set_window_movable(ctx, crate::title_bar::window_movable(ctx));
    }
}

/// The window's buttons on one end of the bar, in the desktop's order (GNOME's `button-layout`,
/// KDE's): `left` for the bar's start.
fn buttons(app: &App, left: bool) -> Vec<craft_window::Button> {
    match app.window_frame() {
        craft_window::policy::Frame::Integrated(c) => {
            if left {
                c.layout.left
            } else {
                c.layout.right
            }
        }
        _ => Vec::new(),
    }
}

/// The window's buttons the desktop puts at the bar's start (none on most desktops).
pub(crate) fn controls_at_start(app: &mut App, ui: &mut egui::Ui, close: &str) {
    draw_controls(app, ui, close, &buttons(app, true));
}

/// The window's buttons at the bar's end, in the desktop's order.
pub(crate) fn controls(app: &mut App, ui: &mut egui::Ui) {
    controls_closing(app, ui, "window.close");
}

/// The window's buttons at the bar's end, its Close running command `close` (the PDF's own window
/// puts the PDF back).
pub(crate) fn controls_closing(app: &mut App, ui: &mut egui::Ui, close: &str) {
    draw_controls(app, ui, close, &buttons(app, false));
}

/// Whether the desktop puts window buttons at the bar's end.
pub(crate) fn has_end_controls(app: &App) -> bool {
    !buttons(app, false).is_empty()
}

fn draw_controls(app: &mut App, ui: &mut egui::Ui, close: &str, which: &[craft_window::Button]) {
    if which.is_empty() {
        return;
    }
    let t = app.tokens;
    let is_max = maximized(ui.ctx());
    let restore = if is_max { tl!("Restore") } else { tl!("Maximize") };
    let mut chosen = None;
    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = t.unit;
        for b in which {
            let (id, icon, label, danger) = match b {
                craft_window::Button::Minimize => ("window.minimize", "minus", tl!("Minimize"), false),
                craft_window::Button::Maximize => ("window.maximize", if is_max { "copy" } else { "square" }, restore, false),
                craft_window::Button::Close => ("window.close", "x", tl!("Close"), true),
                // A button craft-window adds later is not drawn until TeXCraft knows it.
                _ => continue,
            };
            if button(ui, &t, icon, label, danger).clicked() {
                chosen = Some(id);
            }
        }
    });
    match chosen {
        Some("window.close") => crate::ui_cmd::run(app, close),
        Some(id) => {
            run(app, id);
        }
        None => {}
    }
}

/// A round window button: the icon in muted text, a soft fill under the pointer (the close button's
/// in the error colour, its icon then white).
fn button(ui: &mut egui::Ui, t: &Tokens, icon: &str, label: &str, danger: bool) -> egui::Response {
    let side = t.toolbar_height - 2.0 * t.unit;
    let (rect, r) = ui.allocate_exact_size(vec2(side, side), Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    if ui.is_rect_visible(rect) {
        let active = r.hovered() || r.has_focus() || r.is_pointer_button_down_on();
        let (fill, color) = match (active, danger) {
            (true, true) => (Some(t.error), egui::Color32::WHITE),
            (true, false) => (Some(crate::theme::blend(t.frame, if r.is_pointer_button_down_on() { t.pressed } else { t.hover })), t.text),
            (false, _) => (None, t.text_muted),
        };
        if let Some(fill) = fill {
            ui.painter().circle_filled(rect.center(), side / 2.0 - 2.0, fill);
        }
        crate::icons::paint(ui, rect, icon, t.icon_size - 2.0, color);
        crate::widgets::focus_ring(ui, t, &r, rect, side / 2.0);
    }
    r.on_hover_text(label)
}

/// Resizing from the window's edges and corners, when it is not maximized: the pointer shows the
/// direction, and a press there hands the resize to the system. The system keeps that press's release
/// too, so the craft-ui runtime ends the press ([`act`]): else the button would count as held, and
/// no edge would resize, until the next click (#240).
pub(crate) fn edges(app: &App, ctx: &egui::Context) {
    if !app.own_frame() || maximized(ctx) || ctx.input(|i| i.viewport().fullscreen.unwrap_or(false)) {
        return;
    }
    let screen = ctx.content_rect();
    let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) else {
        return;
    };
    let Some(edge) = edge_at(screen, pos) else {
        return;
    };
    // Not while a drag that started elsewhere (a selection, a splitter) passes the edge.
    if ctx.input(|i| i.pointer.any_down() && !i.pointer.any_pressed()) {
        return;
    }
    ctx.set_cursor_icon(match edge {
        ResizeEdge::Top | ResizeEdge::Bottom => egui::CursorIcon::ResizeVertical,
        ResizeEdge::Right | ResizeEdge::Left => egui::CursorIcon::ResizeHorizontal,
        ResizeEdge::TopLeft | ResizeEdge::BottomRight => egui::CursorIcon::ResizeNwSe,
        ResizeEdge::TopRight | ResizeEdge::BottomLeft => egui::CursorIcon::ResizeNeSw,
        // `edge_at` finds only the eight above.
        _ => return,
    });
    if ctx.input(|i| i.pointer.primary_pressed()) {
        act(ctx, ctx.viewport_id(), WindowAction::StartResize(edge));
    }
}

/// The edge or corner of `screen` that `pos` is near enough to resize from, if any.
fn edge_at(screen: egui::Rect, pos: egui::Pos2) -> Option<ResizeEdge> {
    if !screen.contains(pos) {
        return None;
    }
    let near = |d: f32, within: f32| d >= 0.0 && d < within;
    let (left, right, top, bottom) = (pos.x - screen.left(), screen.right() - pos.x, pos.y - screen.top(), screen.bottom() - pos.y);
    let on_side = |a: f32, b: f32| near(a, EDGE) || near(b, EDGE);
    if !on_side(left, right) && !on_side(top, bottom) {
        return None;
    }
    let west = near(left, if near(top, CORNER) || near(bottom, CORNER) { CORNER } else { EDGE });
    let east = near(right, if near(top, CORNER) || near(bottom, CORNER) { CORNER } else { EDGE });
    let north = near(top, if near(left, CORNER) || near(right, CORNER) { CORNER } else { EDGE });
    let south = near(bottom, if near(left, CORNER) || near(right, CORNER) { CORNER } else { EDGE });
    Some(match (north, south, west, east) {
        (true, _, true, _) => ResizeEdge::TopLeft,
        (true, _, _, true) => ResizeEdge::TopRight,
        (_, true, true, _) => ResizeEdge::BottomLeft,
        (_, true, _, true) => ResizeEdge::BottomRight,
        (true, _, _, _) => ResizeEdge::Top,
        (_, true, _, _) => ResizeEdge::Bottom,
        (_, _, true, _) => ResizeEdge::Left,
        (_, _, _, true) => ResizeEdge::Right,
        _ => return None,
    })
}
