//! The toolbars' Table button (#138): a grid to choose the new table's rows and columns, as in
//! Overleaf. The pointer or the arrows grow the table from the top-left corner; a click or Enter
//! inserts it (`edit.table {rows, columns}`), Escape closes the grid.

use egui::{Align2, Rect, Response, Sense, Ui, vec2};

use crate::theme::Tokens;
use crate::widgets;

/// The grid's rows and columns: the largest table it offers.
const MAX: usize = 10;
/// The size it starts at: a header row and a row under it, two columns.
const START: (usize, usize) = (2, 2);
const CELL: f32 = 16.0;
const GAP: f32 = 3.0;

fn key() -> egui::Id {
    egui::Id::unique("table-pick")
}

/// The size chosen this frame, once: the toolbar inserts a table of it.
pub(crate) fn take(ctx: &egui::Context) -> Option<(usize, usize)> {
    ctx.data_mut(|d| d.remove_temp::<(usize, usize)>(key().with("chosen")))
}

/// The Table button, its grid opening under it.
pub(crate) fn button(ui: &mut Ui, t: &Tokens, label: &str) -> Response {
    let button = widgets::icon_button(ui, t, "table", label, true);
    widgets::keyboard_menu(ui, &button);
    if button.clicked() {
        ui.ctx().data_mut(|d| d.insert_temp(key().with("at"), START));
    }
    egui::Popup::menu(&button).show(|ui| grid(ui, t));
    button
}

/// `rows` × `columns`, as the grid and its name say it.
fn size_text(rows: usize, columns: usize) -> String {
    tl!("{rows} × {columns} table").replace("{rows}", &rows.to_string()).replace("{columns}", &columns.to_string())
}

fn grid(ui: &mut Ui, t: &Tokens) {
    let ctx = ui.ctx().clone();
    let at_id = key().with("at");
    let mut at = ctx.data(|d| d.get_temp::<(usize, usize)>(at_id)).unwrap_or(START);
    let side = MAX as f32 * (CELL + GAP) - GAP;
    let (rect, r) = ui.allocate_exact_size(vec2(side, side), Sense::click());
    // The pointer over a cell: the table up to it.
    if let Some(p) = r.hover_pos() {
        let cell = |v: f32| ((v / (CELL + GAP)).floor() as usize).min(MAX - 1) + 1;
        at = (cell(p.y - rect.top()), cell(p.x - rect.left()));
    }
    // The arrows, while the grid has the keyboard.
    if r.has_focus() {
        ui.input_mut(|i| {
            use egui::{Key, Modifiers};
            if i.consume_key(Modifiers::NONE, Key::ArrowDown) {
                at.0 = (at.0 + 1).min(MAX);
            }
            if i.consume_key(Modifiers::NONE, Key::ArrowUp) {
                at.0 = at.0.saturating_sub(1).max(1);
            }
            if i.consume_key(Modifiers::NONE, Key::ArrowRight) {
                at.1 = (at.1 + 1).min(MAX);
            }
            if i.consume_key(Modifiers::NONE, Key::ArrowLeft) {
                at.1 = at.1.saturating_sub(1).max(1);
            }
        });
    }
    ctx.data_mut(|d| d.insert_temp(at_id, at));
    let name = size_text(at.0, at.1);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{} {name}", tl!("Table size:"))));
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        for row in 0..MAX {
            for column in 0..MAX {
                let min = rect.min + vec2(column as f32 * (CELL + GAP), row as f32 * (CELL + GAP));
                let cell = Rect::from_min_size(min, vec2(CELL, CELL));
                let inside = row < at.0 && column < at.1;
                let fill = if inside { t.accent_soft } else { t.frame };
                let stroke = egui::Stroke::new(1.0, if inside { t.accent } else { t.control_border });
                painter.rect(cell, 2.0, fill, stroke, egui::StrokeKind::Inside);
            }
        }
        widgets::focus_ring(ui, t, &r, rect.expand(2.0), t.corner());
    }
    let chosen = r.clicked() || (r.has_focus() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)));
    ui.add_space(t.unit);
    let (text_rect, _) = ui.allocate_exact_size(vec2(side, t.small().size + 4.0), Sense::hover());
    ui.painter().text(text_rect.center(), Align2::CENTER_CENTER, &name, t.small(), t.text);
    if chosen {
        ctx.data_mut(|d| d.insert_temp(key().with("chosen"), at));
        ui.close();
    }
}
