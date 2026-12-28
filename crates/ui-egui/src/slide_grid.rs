//! The overview of a presentation's slides, in the presenter view only: every slide as a
//! miniature with its number, to go straight to one. The audience's window does not know of it; it
//! changes when a slide is chosen. With one screen there is none: the audience would see it.
//!
//! A slide with several steps is one miniature, of its last step, which has all of it; choosing it
//! goes to its first. The miniatures come as they are drawn, those in view first, and the grid is
//! there without waiting for them.

use std::ops::Range;

use egui::{FontId, Rect, RichText, Sense, StrokeKind, vec2};
use serde_json::Value;

use crate::{App, widgets};

/// The least width of a miniature.
const TILE_WIDTH: f32 = 230.0;

/// Where a key goes in the overview.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Move {
    Left,
    Right,
    Up,
    Down,
    PageUp,
    PageDown,
    First,
    Last,
}

/// The overview, while it is open.
#[derive(Debug, Clone, Default)]
pub(crate) struct Grid {
    /// The slide chosen, from 0.
    at: usize,
    /// How many are on a row, and how many rows are in view, as last drawn.
    columns: usize,
    rows: usize,
    /// The slide chosen is to be brought into view.
    follow: bool,
}

/// The slides, each as its pages' positions in the presentation; each page one when they are not
/// known.
fn slides(app: &App) -> Vec<Range<usize>> {
    let deck = app.pdf.deck();
    if deck.slides().is_empty() { (0..deck.len()).map(|i| i..i + 1).collect() } else { deck.slides().to_vec() }
}

/// Where `to` leads from slide `at` of `count`, in rows of `columns` with `rows` in view.
fn moved(at: usize, to: Move, count: usize, columns: usize, rows: usize) -> usize {
    let (last, columns) = (count.saturating_sub(1), columns.max(1));
    let page = columns * rows.max(1);
    let up = |by: usize| if at >= by { at - by } else { at % columns };
    // Down from above a shorter last row goes to its end.
    let down = |by: usize| if at / columns == last / columns { at } else { (at + by).min(last) };
    match to {
        Move::Left => at.saturating_sub(1),
        Move::Right => (at + 1).min(last),
        Move::Up => up(columns),
        Move::Down => down(columns),
        Move::PageUp => up(page),
        Move::PageDown => down(page),
        Move::First => 0,
        Move::Last => last,
    }
}

pub(crate) fn key(app: &mut App, to: Move) {
    let count = slides(app).len();
    if let Some(grid) = &mut app.presenter.grid {
        grid.at = moved(grid.at.min(count.saturating_sub(1)), to, count, grid.columns, grid.rows);
        grid.follow = true;
    }
}

/// Goes to the slide chosen, and closes the overview.
pub(crate) fn choose(app: &mut App) {
    let Some(grid) = app.presenter.grid.take() else { return };
    go_to(app, grid.at);
}

/// The first step of slide `n`, from 0.
fn go_to(app: &mut App, n: usize) {
    if let Some(slide) = slides(app).get(n) {
        let page = app.pdf.deck().page(slide.start);
        app.pdf.present_page(page);
    }
}

/// `view.present.overview` (`{on}`, or switched), and `view.present.go_to` (`{slide}` or `{page}`,
/// from 1, as `ui.inspect` counts them).
pub(crate) fn command(app: &mut App, id: &str, params: &Value) {
    if id == "view.present.go_to" {
        let number = |key: &str| params.get(key).and_then(Value::as_u64).and_then(|n| usize::try_from(n).ok()?.checked_sub(1));
        let (slides, pages) = (slides(app).len(), app.pdf.deck().len());
        match (number("slide"), number("page")) {
            (Some(n), _) if n < slides => go_to(app, n),
            (None, Some(n)) if n < pages => {
                let page = app.pdf.deck().page(n);
                app.pdf.present_page(page);
            }
            _ => {
                let why = tf!("Give the slide as a number from 1 to {slides}, or the page from 1 to {pages}.", slides = slides, pages = pages);
                app.view.status = Some((why, true));
                return;
            }
        }
        app.presenter.grid = None;
        return;
    }
    let on = params.get("on").and_then(Value::as_bool).unwrap_or(app.presenter.grid.is_none());
    if !on {
        app.presenter.grid = None;
    } else if app.presenter.grid.is_none() {
        let now = app.pdf.deck().position(app.pdf.presenting().unwrap_or_default());
        let at = slides(app).iter().position(|s| s.contains(&now)).unwrap_or_default();
        // The slide is not under the mouse any more.
        crate::slide_tools::lock(&app.pdf.tools).leave();
        app.presenter.grid = Some(Grid { at, follow: true, ..Grid::default() });
    }
}

/// The grid, in the place of the presenter's slides.
pub(crate) fn show(app: &mut App, ui: &mut egui::Ui) {
    let t = app.tokens;
    let slides = slides(app);
    let Some(grid) = &mut app.presenter.grid else { return };
    // A build may have left fewer.
    grid.at = grid.at.min(slides.len().saturating_sub(1));
    let (at, follow) = (grid.at, std::mem::take(&mut grid.follow));
    let deck = std::sync::Arc::clone(app.pdf.deck());
    let now = deck.position(app.pdf.presenting().unwrap_or_default());
    ui.label(RichText::new(tl!("Slides")).font(t.strong()).color(t.text));
    ui.label(RichText::new(tl!("Arrows choose a slide, Enter goes to it, Tab or Escape goes back.")).font(t.small()).color(t.text_muted));
    ui.add_space(2.0 * t.unit);

    let gap = 4.0 * t.unit;
    let width = ui.available_width() - ui.spacing().scroll.bar_width - 2.0 * t.unit;
    let columns = (((width + gap) / (TILE_WIDTH + gap)).floor() as usize).max(1);
    let tile = (width - gap * (columns - 1) as f32) / columns as f32;
    let shape = |s: &Range<usize>| app.pdf.slide_size(deck.page(s.start)).map_or(0.75, |s| s.y / s.x);
    let picture = tile * slides.iter().map(shape).fold(0.1, f32::max).min(2.0);
    let row = picture + t.small_size + 3.0 * t.unit;
    let view = ui.available_height();
    if let Some(grid) = &mut app.presenter.grid {
        (grid.columns, grid.rows) = (columns, ((view / (row + gap)).floor() as usize).max(1));
    }

    let mut chosen = None;
    let region = egui::UiBuilder::new().accessibility_role(egui::accesskit::Role::ListBox).accessibility_label(tl!("Slides"));
    let area = egui::ScrollArea::vertical().id_salt("presenter-overview").auto_shrink([false, false]);
    ui.scope_builder(region, |ui| {
        area.show_viewport(ui, |ui, seen| {
            let rows = slides.len().div_ceil(columns);
            ui.set_height(rows as f32 * (row + gap));
            let origin = ui.min_rect().min;
            let place = |i: usize| {
                let at = vec2((i % columns) as f32 * (tile + gap), (i / columns) as f32 * (row + gap));
                Rect::from_min_size(origin + at + vec2(3.0, 3.0), vec2(tile - 6.0, row - 6.0))
            };
            if follow {
                ui.scroll_to_rect(place(at).expand(gap), None);
            }
            // The page each miniature is of: the slide's last step. Those in view first, then a
            // view's worth around them.
            let near = |i: usize| ((i / columns) as f32 * (row + gap) - seen.min.y - (seen.height() - row) / 2.0).abs();
            let mut wanted: Vec<usize> = (0..slides.len()).filter(|i| near(*i) < 2.0 * seen.height()).collect();
            wanted.sort_by(|a, b| near(*a).total_cmp(&near(*b)));
            let page = |i: usize| slides.get(i).map_or(0, |s| deck.page(s.end.saturating_sub(1)));
            let widest = wanted.iter().filter_map(|i| app.pdf.slide_size(page(*i))).map(|s| s.x).fold(1.0, f32::max);
            let scale = ui.ctx().pixels_per_point() * tile / widest;
            let drawn = app.pdf.slide_miniatures(ui.ctx(), &wanted.iter().map(|i| page(*i)).collect::<Vec<_>>(), scale);

            for (i, slide) in slides.iter().enumerate() {
                let rect = place(i);
                let r = ui.interact(rect, ui.scope_id().with(("overview-slide", i)), Sense::click());
                let current = slide.contains(&now);
                let mut name = tf!("Slide {n}", n = i + 1);
                if slide.len() > 1 {
                    name = tf!("{slide}, {n} steps", slide = name, n = slide.len());
                }
                if current {
                    name = tf!("{slide}, now shown", slide = name);
                }
                widgets::item_info(&r, egui::Role::ListBoxOption, true, i == at, &name);
                if i == at {
                    r.request_focus();
                    // The keys are the overview's: egui does not move the focus by them.
                    let keys = egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true };
                    ui.memory_mut(|m| m.set_focus_lock_filter(r.id, keys));
                }
                if r.clicked() {
                    chosen = Some(i);
                }
                if !ui.is_rect_visible(rect) {
                    continue;
                }
                let room = rect.with_max_y(rect.top() + picture - 6.0);
                let size = app.pdf.slide_size(page(i)).unwrap_or(room.size());
                let fit = (room.width() / size.x).min(room.height() / size.y);
                let paper = egui::Align2::CENTER_CENTER.align_size_within_rect(size * fit, room);
                crate::pdf_view::paint_slide(ui, paper, drawn.get(&page(i)));
                ui.painter().rect_stroke(paper, 0.0, t.hairline(), StrokeKind::Outside);
                if r.hovered() {
                    ui.painter().rect_stroke(paper, 0.0, egui::Stroke::new(1.0, t.control_border), StrokeKind::Outside);
                }
                if i == at {
                    ui.painter().rect_stroke(paper.expand(1.0), 2.0, egui::Stroke::new(3.0, t.accent), StrokeKind::Outside);
                }
                // Its number under it, and the one the audience sees said in words.
                let line = rect.bottom() - t.small_size / 2.0;
                let font = if current { FontId::new(t.small_size, crate::fonts::semibold()) } else { t.small() };
                let text = match (current, slide.len()) {
                    (true, _) => tf!("{n}: now shown", n = i + 1),
                    (false, 1) => (i + 1).to_string(),
                    (false, steps) => tf!("{n} ({steps} steps)", n = i + 1, steps = steps),
                };
                let color = if current { t.text } else { t.text_muted };
                ui.painter().text(egui::pos2(paper.center().x, line), egui::Align2::CENTER_CENTER, text, font, color);
            }
        });
    });
    if let Some(i) = chosen {
        if let Some(grid) = &mut app.presenter.grid {
            grid.at = i;
        }
        choose(app);
    }
}

/// For `ui.inspect`: the slide chosen in the overview, from 1, while it is open.
pub(crate) fn inspect(app: &App) -> Value {
    app.presenter.grid.as_ref().map_or(Value::Null, |g| serde_json::json!({"slide": g.at + 1, "slides": slides(app).len()}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keys_stay_in_the_grid_and_reach_a_short_last_row() {
        // Rows of 4: 0 to 3, 4 to 7, 8 and 9.
        let go = |at, to| moved(at, to, 10, 4, 2);
        assert_eq!([go(0, Move::Left), go(9, Move::Right), go(2, Move::Up), go(9, Move::Down)], [0, 9, 2, 9]);
        assert_eq!([go(3, Move::Right), go(1, Move::Down), go(7, Move::Down), go(9, Move::Up)], [4, 5, 9, 5]);
        assert_eq!([go(0, Move::PageDown), go(9, Move::PageUp), go(6, Move::PageUp)], [8, 1, 2]);
        assert_eq!(moved(0, Move::Down, 0, 0, 0), 0);
    }
}
