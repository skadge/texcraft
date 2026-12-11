//! The slide overview (docs/ROADMAP.md, F6): a beamer presentation's slides as a grid of small
//! frames in place of the formatted view or the source, to see the whole talk at once and put it in order.
//!
//! - **Tiles:** each slide at the slides' shape, its page of the last build when the PDF is up to
//!   date with the text (found by SyncTeX), else its title and the start of its text drawn small.
//!   Under it, its number as the PDF numbers it, and its title. A section's heading parts the
//!   grid, a row of its own.
//! - **Selection:** the slide holding the caret: a click, or the arrow keys on the tiles (Home and
//!   End for the first and the last), move the caret to the slide's title. The selected tile is
//!   framed in the accent and its number set in bold (not by colour alone).
//! - **Moving:** a tile dragged drops before or after the tile under the pointer, shown by a line;
//!   Alt with an arrow moves the selected slide one place; Escape while dragging cancels. The
//!   edits are the slides' own (`slide.move`), one undo each.
//! - **Opening:** Enter or a double-click goes back to the slides as cards, the caret in the
//!   slide's title; from the source view (#114), back to the source, the caret there and its line
//!   in view. Escape leaves the overview where it is.
//! - **Menu** (right-click, Shift+F10 or the Menu key on a tile): open, new slide, move, hide or
//!   show.
//!
//! The overview is `view.slide_overview`: the toolbar's button, View › Slide Overview, its
//! shortcut, and a command for agents.

use egui::{FontId, Rect, Sense, Stroke, StrokeKind, Vec2, pos2, vec2};
use texcraft_engine::project::ProjectPath;
use texcraft_latex::slides::{Page, Target, Unit};
use texcraft_latex::view::{Block, BlockKind, CommandKind, Inline, InlineKind};

use super::slide::{self, Action};
use crate::App;

/// What a tile asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ask {
    /// The caret to the slide starting at this byte.
    Select(usize),
    /// Back to the cards, the caret in this slide's title.
    Open(usize),
    /// A slide's own action (new, move, hide).
    Slide(Action),
    /// Out of the overview.
    Leave,
}

/// A place in the grid.
enum Item {
    /// A section's heading, its words.
    Heading(String),
    /// A slide: its unit.
    Tile(usize),
}

/// The plain text of `inlines`, as the view shows it.
fn plain(inlines: &[Inline], out: &mut String) {
    for i in inlines {
        match &i.kind {
            InlineKind::Text { text, .. } => out.push_str(text),
            InlineKind::Link { text, .. } | InlineKind::Command { text, kind: CommandKind::Defined | CommandKind::Active, .. } => plain(text, out),
            InlineKind::LineBreak => out.push(' '),
            _ => {}
        }
    }
}

/// The lines a slide's content shows, plainly: its paragraphs, its list items with a bullet, an
/// image's name; at most `max`.
fn lines_of(blocks: &[Block], out: &mut Vec<String>, max: usize) {
    for b in blocks {
        if out.len() >= max {
            return;
        }
        match &b.kind {
            BlockKind::Paragraph(inlines) => {
                let mut s = String::new();
                plain(inlines, &mut s);
                let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
                if !s.is_empty() {
                    out.push(s);
                }
            }
            BlockKind::List { items, .. } => {
                for item in items {
                    let mut inner = Vec::new();
                    lines_of(&item.blocks, &mut inner, 1);
                    if let Some(first) = inner.into_iter().next() {
                        if out.len() >= max {
                            return;
                        }
                        out.push(format!("• {first}"));
                    }
                }
            }
            BlockKind::Figure { image, caption, .. } => {
                let mut s = String::new();
                plain(caption, &mut s);
                let name = image.as_ref().map(|i| i.path.clone()).unwrap_or_default();
                out.push(format!("▣ {}", if s.trim().is_empty() { name } else { s.trim().to_owned() }));
            }
            BlockKind::Container { blocks, .. } | BlockKind::Theorem { blocks, .. } => lines_of(blocks, out, max),
            BlockKind::Formula { .. } => out.push("∑ …".to_owned()),
            BlockKind::Table(_) | BlockKind::UnsupportedTable(_) => out.push("▦ …".to_owned()),
            // A title page: the talk's title and author.
            BlockKind::Title { title, author, .. } => {
                for part in [title, author] {
                    let mut s = String::new();
                    plain(part, &mut s);
                    if !s.trim().is_empty() && out.len() < max {
                        out.push(s.trim().to_owned());
                    }
                }
                if out.is_empty() {
                    out.push(tl!("Title page").to_owned());
                }
            }
            _ => {}
        }
    }
}

/// The frame of unit `u`: its title, and its content.
fn frame_of<'a>(blocks: &'a [Block], u: &Unit) -> Option<(String, &'a [Block])> {
    let b = blocks.iter().find(|b| b.range.start == u.range.start)?;
    let BlockKind::Container { titles, blocks, .. } = &b.kind else { return None };
    let mut title = String::new();
    if let Some(f) = titles.first() {
        plain(&f.text, &mut title);
    }
    Some((title.trim().to_owned(), blocks.as_slice()))
}

/// The words of a sectioning command's heading.
fn heading_of(text: &str, blocks: &[Block], u: &Unit) -> String {
    let src = text.get(u.range.clone()).unwrap_or_default();
    if let Some(Block { kind: BlockKind::Heading { content: inlines, .. }, .. }) = blocks.iter().find(|b| b.range.start == u.range.start) {
        let mut s = String::new();
        plain(inlines, &mut s);
        if !s.trim().is_empty() {
            return s.trim().to_owned();
        }
    }
    src.trim().to_owned()
}

/// The page of the last build each frame starts on (from 0), when the PDF is the text's: by
/// SyncTeX, from the first of its lines that has a place in the PDF.
fn pages(app: &App, path: &ProjectPath, text: &str, units: &[Unit]) -> Vec<Option<usize>> {
    let fresh = app.session.pdf().is_some() && !app.session.is_stale() && !app.session.is_building();
    units.iter().map(|u| if fresh { slide::first_page(app, path, text, u) } else { None }).collect()
}

/// The overview of the slides of `path`, in place of the cards.
pub(super) fn show(app: &mut App, ui: &mut egui::Ui, path: &ProjectPath, (text, blocks): (&str, &[Block]), (units, page): (&[Unit], Page)) {
    let t = app.tokens;
    let caret = crate::formatted_edit::caret_byte(app);
    let selected = texcraft_latex::slides::frame_at(units, caret).or_else(|| units.iter().position(|u| u.frame));
    let focus_now = std::mem::take(&mut app.editor.formatted.overview_focus);
    let reveal = std::mem::take(&mut app.editor.formatted.overview_reveal);
    // The PDF's pages, while the PDF is the text's.
    app.pdf.sync(app.view.draft.as_ref().map(|d| &d.pdf).or(app.session.pdf()));
    let on_pages = pages(app, path, text, units);
    let aspect = (page.width / page.height).clamp(0.5, 4.0);
    let gap = 4.0 * t.unit;
    let mut ask: Option<Ask> = None;
    let mut tile_focused = None;
    let area = egui::ScrollArea::vertical().id_salt(("slide-overview", path.as_str())).auto_shrink([false, false]);
    let margin = 6.0 * t.unit;
    area.show(ui, |ui| {
        let avail = (ui.available_width() - 2.0 * margin).max(60.0);
        // Larger or smaller with the text (Ctrl with the mouse wheel, the text size commands: issue
        // #75).
        let zoom = t.reading_size / crate::theme::Tokens::dark().reading_size;
        let least = (t.thumbnail_width * 1.6).max(140.0) * zoom;
        let cols = (((avail + gap) / (least + gap)).floor() as usize).clamp(1, 8);
        let tile_w = ((avail - gap * (cols - 1) as f32) / cols as f32).max(60.0);
        let tile_h = tile_w / aspect;
        let label_h = t.small_size * 1.5 + 2.0 * t.unit;
        let heading_h = t.reading_size * 2.4;
        // Where each item goes.
        let origin = ui.cursor().min + vec2(margin, margin);
        let mut placed: Vec<(Item, Rect)> = Vec::new();
        let (mut col, mut y) = (0usize, 0.0f32);
        for (k, u) in units.iter().enumerate() {
            if u.heading {
                if col > 0 {
                    y += tile_h + label_h + gap;
                    col = 0;
                }
                let r = Rect::from_min_size(origin + vec2(0.0, y), vec2(avail, heading_h));
                placed.push((Item::Heading(heading_of(text, blocks, u)), r));
                y += heading_h;
            } else if u.frame {
                if col == cols {
                    y += tile_h + label_h + gap;
                    col = 0;
                }
                let r = Rect::from_min_size(origin + vec2(col as f32 * (tile_w + gap), y), vec2(tile_w, tile_h));
                placed.push((Item::Tile(k), r));
                col += 1;
            }
        }
        let height = if col > 0 { y + tile_h + label_h } else { y };
        let (_, _) = ui.allocate_exact_size(vec2(avail + 2.0 * margin, height.max(tile_h) + 2.0 * margin), Sense::hover());
        // The PDF's pages for the tiles in view, drawn at their size.
        let clip = ui.clip_rect();
        let wanted: Vec<usize> = placed
            .iter()
            .filter_map(|(item, r)| match item {
                Item::Tile(k) if clip.intersects(*r) => on_pages.get(*k).copied().flatten(),
                _ => None,
            })
            .collect();
        let widest = page.width.max(1.0);
        let scale = ui.ctx().pixels_per_point() * tile_w / widest;
        let drawn = app.pdf.miniatures(ui.ctx(), &wanted, scale);
        let tiles: Vec<(usize, Rect)> = placed.iter().filter_map(|(i, r)| if let Item::Tile(k) = i { Some((*k, *r)) } else { None }).collect();
        let region = egui::UiBuilder::new().accessibility_role(egui::accesskit::Role::ListBox).accessibility_label(tl!("Slides"));
        ui.scope_builder(region, |ui| {
            let mut dragging: Option<(usize, Rect)> = None;
            for (item, rect) in &placed {
                match item {
                    Item::Heading(words) => {
                        let id = egui::Id::unique(("overview-heading", path.as_str(), rect.top() as i64));
                        let r = ui.interact(*rect, id, Sense::hover());
                        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Heading, true, words));
                        let font = FontId::new(t.reading_size, crate::fonts::semibold());
                        let g = ui.painter().layout(words.clone(), font, t.text, rect.width());
                        ui.painter().galley(pos2(rect.left(), rect.center().y - g.size().y / 2.0 + t.unit), g, t.text);
                        let line = rect.bottom() - t.unit;
                        ui.painter().hline(rect.x_range(), line, Stroke::new(1.0, t.separator));
                    }
                    Item::Tile(k) => {
                        let Some(u) = units.get(*k) else { continue };
                        let (title, content) = frame_of(blocks, u).unwrap_or_default();
                        let number = slide::number_of(units, *k);
                        let texture = on_pages.get(*k).copied().flatten().and_then(|p| drawn.get(&p));
                        let tile =
                            Tile { k: *k, start: u.range.start, rect: *rect, label_h, hidden: u.hidden, number, selected: selected == Some(*k) };
                        let r = draw_tile(ui, app, path, &tile, (&title, content), texture);
                        if let Some(a) = tile_eye(ui, app, path, (&tile, &title), &r) {
                            ask = Some(a);
                        }
                        if focus_now && tile.selected {
                            r.request_focus();
                        }
                        if r.has_focus() {
                            tile_focused = Some(*k);
                        }
                        if r.gained_focus() || (reveal && tile.selected) {
                            ui.scroll_to_rect(rect.expand(gap), None);
                        }
                        if r.dragged() || r.drag_stopped() {
                            dragging = Some((*k, *rect));
                        }
                        if let Some(a) = tile_input(ui, app, &r, &tile, (&tiles, units)) {
                            ask = Some(a);
                        }
                    }
                }
            }
            if let Some((k, from)) = dragging
                && let Some(a) = drop_zone(ui, &t, units, &tiles, (k, from), gap)
            {
                ask = Some(a);
            }
        });
    });
    // The keyboard on a tile: the slide commands act on the slide holding the caret.
    app.editor.formatted.slide_focus = None;
    if tile_focused.is_some() {
        app.region(
            crate::Region::Editor,
            egui::Id::unique(("overview-tile", path.as_str(), units.get(tile_focused.unwrap_or(0)).map_or(0, |u| u.range.start))),
        );
    }
    let Some(ask) = ask else { return };
    let had_keyboard = tile_focused.is_some();
    match ask {
        Ask::Select(start) => {
            select(app, text, start);
            app.editor.formatted.overview_focus = had_keyboard;
        }
        Ask::Open(start) if !app.editor.formatted.shows(path) => {
            select(app, text, start);
            to_source(app);
        }
        Ask::Open(start) => {
            app.editor.formatted.overview = false;
            slide::enter(app, text, start);
            app.editor.focus = true;
        }
        Ask::Slide(action) => {
            select(
                app,
                text,
                match action {
                    Action::New(at) | Action::Enter(at) | Action::Caret(at) | Action::Hide { at, .. } | Action::Move { at, .. } => at,
                },
            );
            match action {
                Action::Move { at, to, .. } => slide::move_slide(app, path, at, to, false),
                Action::New(at) => slide::new_slide(app, path, at),
                Action::Hide { at, on } => slide::hide_slide(app, path, at, on),
                Action::Enter(at) | Action::Caret(at) => slide::enter(app, text, at),
            }
            // The keyboard stays on the tiles, on the slide moved or made.
            app.editor.formatted.overview_focus = true;
        }
        Ask::Leave => {
            if app.editor.formatted.shows(path) {
                app.editor.formatted.overview = false;
                app.editor.formatted.editing.focus = true;
                app.editor.focus = true;
            } else {
                to_source(app);
            }
            app.view.status = Some((tl!("Slide overview closed.").to_owned(), false));
        }
    }
}

/// Out of the overview opened from the source view, back to the source: the caret's line (in the
/// slide chosen) brought into view and marked, the keyboard in the text.
fn to_source(app: &mut App) {
    app.editor.formatted.overview = false;
    let now = app.ctx.input(|i| i.time);
    let source = &mut app.editor.source;
    let line = source.doc.buffer.char_to_line(source.doc.selection.primary().head.min(source.doc.buffer.len_chars()));
    source.flash_line(line, now);
    source.reveal = true;
    app.editor.focus = true;
}

/// The caret to the title of the slide starting at `start`, the keyboard staying where it is.
fn select(app: &mut App, text: &str, start: usize) {
    let at = texcraft_latex::slides::title_slot(text, start).unwrap_or(start);
    let c = text.get(..at.min(text.len())).map_or(0, |s| s.chars().count());
    let len = app.editor.source.doc.buffer.len_chars();
    app.editor.source.select(c.min(len), c.min(len));
}

/// A tile as drawn.
struct Tile {
    k: usize,
    start: usize,
    rect: Rect,
    label_h: f32,
    hidden: bool,
    number: usize,
    selected: bool,
}

/// "Slide 3: Title", or "Hidden slide: Title".
fn tile_name(tile: &Tile, title: &str) -> String {
    let name = if tile.hidden { tl!("Hidden slide").to_owned() } else { tl!("Slide {n}").replace("{n}", &tile.number.to_string()) };
    if title.is_empty() { name } else { format!("{name}: {title}") }
}

/// A slide drawn small: its PDF page, or its title and the start of its text; its number and
/// title under it.
fn draw_tile(
    ui: &mut egui::Ui,
    app: &App,
    path: &ProjectPath,
    tile: &Tile,
    (title, content): (&str, &[Block]),
    texture: Option<&egui::TextureHandle>,
) -> egui::Response {
    let t = app.tokens;
    let rect = tile.rect;
    let whole = Rect::from_min_max(rect.min, pos2(rect.right(), rect.bottom() + tile.label_h));
    let id = egui::Id::unique(("overview-tile", path.as_str(), tile.start));
    let r = ui.interact(whole, id, Sense::click_and_drag());
    let name = tile_name(tile, title);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ListBoxOption, true, &name));
    let _ = ui.ctx().accesskit_node_builder(r.id, |node| {
        node.set_selected(tile.selected);
        node.set_description(tl!("Enter opens the slide; Alt with an arrow moves it; drag to move it."));
    });
    if !ui.is_rect_visible(whole) {
        return r;
    }
    let painter = ui.painter().clone();
    let fill = if r.hovered() { crate::theme::blend(t.surface, t.hover) } else { t.surface };
    match texture {
        Some(tex) => {
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            painter.rect_filled(rect, 2.0, app.pdf.paper);
            painter.image(tex.id(), rect, uv, app.pdf.paper);
        }
        None => {
            painter.rect_filled(rect, t.corner(), fill);
            // The slide drawn small: its title, then its first lines.
            let inner = rect.shrink(rect.width() * 0.06);
            let title_size = (rect.width() / 16.0).clamp(8.0, t.reading_size);
            let body_size = (title_size * 0.8).max(7.0);
            let ink = t.text;
            let mut y = inner.top();
            if !title.is_empty() {
                let g = painter.layout(title.to_owned(), FontId::new(title_size, crate::fonts::semibold()), ink, inner.width());
                let h = g.size().y;
                painter.with_clip_rect(inner).galley(pos2(inner.left(), y), g, ink);
                y += h + body_size * 0.6;
            }
            let mut lines = Vec::new();
            lines_of(content, &mut lines, 8);
            for line in lines {
                if y > inner.bottom() {
                    break;
                }
                let g = painter.layout(line, FontId::proportional(body_size), t.text_muted, inner.width());
                let h = g.size().y;
                painter.with_clip_rect(inner).galley(pos2(inner.left(), y), g, t.text_muted);
                y += h + body_size * 0.3;
            }
        }
    }
    // The selected one framed in the accent; the others outlined.
    let stroke = if tile.selected { Stroke::new(3.0, t.accent) } else { Stroke::new(1.0, t.control_border) };
    painter.rect_stroke(rect, t.corner(), stroke, StrokeKind::Outside);
    if tile.hidden {
        // Dim stripes across the slide: hidden, not only paler (issue #74); the crossed-out eye
        // at its top right and its label say so in words.
        stripes(&painter.with_clip_rect(rect.intersect(painter.clip_rect())), rect, &t);
    }
    // Its number (bold when selected) and its title, under it.
    let label = Rect::from_min_max(pos2(rect.left(), rect.bottom() + t.unit), whole.right_bottom());
    let number = if tile.hidden { tl!("Hidden").to_owned() } else { tile.number.to_string() };
    let font = if tile.selected { FontId::new(t.small_size, crate::fonts::semibold()) } else { t.small() };
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = label.width();
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    job.append(&number, 0.0, egui::TextFormat { font_id: font.clone(), color: t.text, ..Default::default() });
    if !title.is_empty() {
        job.append(&format!("  {title}"), 0.0, egui::TextFormat { font_id: t.small(), color: t.text_muted, ..Default::default() });
    }
    let g = ui.fonts_mut(|f| f.layout_job(job));
    painter.galley(pos2(label.left(), label.center().y - g.size().y / 2.0), g, t.text);
    crate::widgets::focus_ring(ui, &t, &r, rect, t.corner());
    r.on_hover_text(name)
}

/// Faint diagonal stripes in the theme's muted text colour over `rect`, through `painter`
/// (clipped to it).
fn stripes(painter: &egui::Painter, rect: Rect, t: &crate::theme::Tokens) {
    let step = 6.0 * t.unit;
    let stroke = Stroke::new(2.0 * t.unit, t.text_muted.gamma_multiply(0.3));
    let mut x = rect.left() - rect.height();
    while x < rect.right() {
        painter.line_segment([pos2(x, rect.bottom()), pos2(x + rect.height(), rect.top())], stroke);
        x += step;
    }
}

/// Hide Slide or Show Hidden Slide in one click, at the tile's top right (issue #74): a crossed-out
/// eye always on a hidden slide, an eye on the others while the pointer or the keyboard is on the
/// tile.
fn tile_eye(ui: &mut egui::Ui, app: &App, path: &ProjectPath, (tile, title): (&Tile, &str), tile_r: &egui::Response) -> Option<Ask> {
    let t = app.tokens;
    let side = t.icon_size + t.unit;
    let rect = Rect::from_min_size(tile.rect.right_top() + vec2(-(side + t.unit), t.unit), Vec2::splat(side));
    let id = egui::Id::unique(("overview-eye", path.as_str(), tile.start));
    let r = ui.interact(rect, id, Sense::click());
    let mut label = if tile.hidden { tl!("Show Hidden Slide").to_owned() } else { tl!("Hide Slide {n}").replace("{n}", &tile.number.to_string()) };
    if !title.is_empty() {
        label = format!("{label}: {title}");
    }
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
    let on_tile = tile_r.hovered() || tile_r.has_focus() || tile.selected;
    let strong = r.hovered() || r.has_focus();
    if (tile.hidden || on_tile || strong) && ui.is_rect_visible(rect) {
        let fill = if strong { crate::theme::blend(t.raised, t.hover) } else { t.raised };
        ui.painter().rect(rect, t.corner(), fill, Stroke::new(1.0, t.control_border), StrokeKind::Inside);
        crate::icons::paint(ui, rect, if tile.hidden { "eye-off" } else { "eye" }, t.icon_size - 2.0, if strong { t.text } else { t.text_muted });
        crate::widgets::focus_ring(ui, &t, &r, rect, t.corner());
    }
    let clicked = r.clicked();
    let _ = r.on_hover_text(if tile.hidden { tl!("Show Slide: put it back in the PDF") } else { tl!("Hide Slide: leave it out of the PDF") });
    clicked.then_some(Ask::Slide(Action::Hide { at: tile.start, on: !tile.hidden }))
}

/// The tile's pointer and keys.
fn tile_input(ui: &mut egui::Ui, app: &App, r: &egui::Response, tile: &Tile, (tiles, units): (&[(usize, Rect)], &[Unit])) -> Option<Ask> {
    let mut ask = None;
    if r.double_clicked() {
        return Some(Ask::Open(tile.start));
    }
    if r.clicked() {
        r.request_focus();
        ask = Some(Ask::Select(tile.start));
    }
    if r.has_focus() {
        let pos = tiles.iter().position(|(k, _)| *k == tile.k);
        let start_of = |i: usize| tiles.get(i).and_then(|(k, _)| units.get(*k)).map(|u| u.range.start);
        // The tile nearest above or below, in the row before or after.
        let vertical = |down: bool| -> Option<usize> {
            let here = tile.rect;
            tiles
                .iter()
                .filter(|(_, r)| if down { r.top() > here.bottom() } else { r.bottom() < here.top() })
                .min_by(|(_, a), (_, b)| {
                    let key = |r: &Rect| ((r.center().y - here.center().y).abs(), (r.center().x - here.center().x).abs());
                    let (ka, kb) = (key(a), key(b));
                    ka.0.total_cmp(&kb.0).then(ka.1.total_cmp(&kb.1))
                })
                .and_then(|(k, _)| units.get(*k).map(|u| u.range.start))
        };
        let keys = ui.input_mut(|i| {
            let none = egui::Modifiers::NONE;
            let alt = egui::Modifiers::ALT;
            // With Alt first: without a modifier, egui's match takes Alt+arrow as well.
            let move_up = i.consume_key(alt, egui::Key::ArrowLeft) || i.consume_key(alt, egui::Key::ArrowUp);
            let move_down = i.consume_key(alt, egui::Key::ArrowRight) || i.consume_key(alt, egui::Key::ArrowDown);
            [
                i.consume_key(none, egui::Key::ArrowLeft),
                i.consume_key(none, egui::Key::ArrowRight),
                i.consume_key(none, egui::Key::ArrowUp),
                i.consume_key(none, egui::Key::ArrowDown),
                i.consume_key(none, egui::Key::Home),
                i.consume_key(none, egui::Key::End),
                move_up,
                move_down,
                i.consume_key(none, egui::Key::Enter),
            ]
        });
        let [left, right, up, down, home, end, move_up, move_down, enter] = keys;
        let to = if left {
            pos.and_then(|p| p.checked_sub(1)).and_then(start_of)
        } else if right {
            pos.and_then(|p| start_of(p + 1))
        } else if up {
            vertical(false)
        } else if down {
            vertical(true)
        } else if home {
            start_of(0)
        } else if end {
            tiles.len().checked_sub(1).and_then(start_of)
        } else {
            None
        };
        if let Some(s) = to {
            ask = Some(Ask::Select(s));
        }
        if move_up || move_down {
            let to = if move_up { Target::Up } else { Target::Down };
            ask = Some(Ask::Slide(Action::Move { at: tile.start, to, handle: false }));
        }
        if enter {
            ask = Some(Ask::Open(tile.start));
        }
    }
    // Escape: egui takes the keyboard from the tile before it is drawn; it had it last frame.
    if app.view.focused_last == Some(r.id) && !r.dragged() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        ask = Some(Ask::Leave);
    }
    if let Some(a) = menu(ui, app, r, tile, units) {
        ask = Some(a);
    }
    ask
}

/// An entry of a tile's menu: its command (for its shortcut; none for Open Slide), its label, its
/// icon, what it asks for, and whether it can run.
type MenuEntry<'a> = (&'a str, &'a str, Option<&'a str>, Ask, Result<(), String>);

/// The tile's context menu (right-click, Shift+F10 or the Menu key).
fn menu(ui: &egui::Ui, app: &App, r: &egui::Response, tile: &Tile, units: &[Unit]) -> Option<Ask> {
    let t = app.tokens;
    let by_key = r.id.with("menu-by-key");
    let mut popup = egui::Popup::context_menu(r);
    let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(r));
    let mut opened = false;
    if r.has_focus()
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, egui::Key::F10) || i.consume_key(egui::Modifiers::NONE, egui::Key::Menu))
    {
        ui.data_mut(|d| d.insert_temp(by_key, true));
        popup = popup.open_memory(egui::SetOpenCommand::Bool(true));
        opened = !open;
    }
    crate::widgets::keyboard_popup(ui, r, opened, open);
    if ui.data(|d| d.get_temp::<bool>(by_key)).unwrap_or(false) {
        popup = popup.at_position(r.rect.center());
    }
    let k = tile.k;
    let start = tile.start;
    let (can_up, can_down) = (k > 0, k + 1 < units.len());
    let mut chosen = None;
    let shown = popup.show(|ui| {
        ui.set_min_width(220.0);
        let edge = || Err(tl!("The slide is at that end already.").to_owned());
        let entries: [MenuEntry<'_>; 5] = [
            ("", tl!("Open Slide"), None, Ask::Open(start), Ok(())),
            ("edit.new_slide", tl!("New Slide"), Some("plus"), Ask::Slide(Action::New(start)), Ok(())),
            (
                "edit.move_slide_up",
                tl!("Move Slide Up"),
                Some("arrow-up"),
                Ask::Slide(Action::Move { at: start, to: Target::Up, handle: false }),
                if can_up { Ok(()) } else { edge() },
            ),
            (
                "edit.move_slide_down",
                tl!("Move Slide Down"),
                Some("arrow-down"),
                Ask::Slide(Action::Move { at: start, to: Target::Down, handle: false }),
                if can_down { Ok(()) } else { edge() },
            ),
            (
                "edit.hide_slide",
                if tile.hidden { tl!("Show Slide") } else { tl!("Hide Slide") },
                Some("eye-off"),
                Ask::Slide(Action::Hide { at: start, on: !tile.hidden }),
                Ok(()),
            ),
        ];
        for (id, label, icon, ask, enabled) in entries {
            let can = enabled.is_ok();
            let shortcut = if id.is_empty() { Some("Enter".to_owned()) } else { app.keys.shortcut_text(id) };
            if crate::top_bar::item_response(ui, &t, icon, label, shortcut, enabled).clicked() && can {
                chosen = Some(ask);
            }
        }
        if chosen.is_some() {
            ui.close();
        }
    });
    if shown.is_none() {
        ui.data_mut(|d| d.remove::<bool>(by_key));
    }
    chosen
}

/// While a tile is dragged: the place before or after the tile nearest the pointer, shown by a
/// line at its side, and on release the move there. Escape cancels.
fn drop_zone(
    ui: &mut egui::Ui,
    t: &crate::theme::Tokens,
    units: &[Unit],
    tiles: &[(usize, Rect)],
    (k, from): (usize, Rect),
    gap: f32,
) -> Option<Ask> {
    let p = ui.ctx().pointer_latest_pos()?;
    let id = egui::Id::unique(("overview-drag-cancel", k));
    let released = ui.input(|i| i.pointer.primary_released());
    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        ui.data_mut(|d| d.insert_temp(id, true));
    }
    if ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false) {
        if released {
            ui.data_mut(|d| d.remove::<bool>(id));
        }
        return None;
    }
    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    ui.painter().rect_filled(from, t.corner(), t.surface.gamma_multiply(0.6));
    let (nearest, rect) = tiles.iter().min_by(|(_, a), (_, b)| a.distance_sq_to_pos(p).total_cmp(&b.distance_sq_to_pos(p))).copied()?;
    let after = p.x > rect.center().x;
    let x = if after { rect.right() + gap / 2.0 } else { rect.left() - gap / 2.0 };
    let stroke = Stroke::new(3.0, t.accent);
    ui.painter().line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], stroke);
    ui.painter().circle_filled(pos2(x, rect.top()), 4.0, t.accent);
    ui.painter().circle_filled(pos2(x, rect.bottom()), 4.0, t.accent);
    // Near the window's top or bottom, the view scrolls.
    let clip = ui.clip_rect();
    let band = 6.0 * t.unit;
    let speed = if p.y < clip.top() + band {
        band - (p.y - clip.top())
    } else if p.y > clip.bottom() - band {
        -(band - (clip.bottom() - p.y))
    } else {
        0.0
    };
    if speed != 0.0 && !released {
        ui.scroll_with_delta(Vec2::new(0.0, speed.clamp(-band, band) * 0.5));
        ui.ctx().request_repaint();
    }
    if !released || nearest == k {
        return None;
    }
    let at = units.get(k)?.range.start;
    let next = units.get(nearest)?.range.start;
    let to = if after { Target::After(next) } else { Target::Before(next) };
    Some(Ask::Slide(Action::Move { at, to, handle: false }))
}

/// Whether the overview shows for `path` now: it is on, and the file has slides.
pub(super) fn shows(app: &App, units: &[Unit]) -> bool {
    app.editor.formatted.overview && units.iter().any(|u| u.frame)
}

/// `view.slide_overview` (`{on}`, or toggled): the slide overview of the presentation shown, in
/// the view it is shown in (source or formatted, #114); off, back to that view at the slide
/// chosen.
pub(crate) fn command(app: &mut App, params: &serde_json::Value) {
    if let Err(why) = enabled(app) {
        app.view.status = Some((why, true));
        return;
    }
    let Some(path) = app.session.current().cloned() else { return };
    let on = params.get("on").and_then(serde_json::Value::as_bool).unwrap_or(!app.editor.formatted.overview);
    if !on && app.editor.formatted.overview && !app.editor.formatted.shows(&path) {
        to_source(app);
    }
    app.editor.formatted.overview = on;
    app.editor.formatted.overview_focus = on;
    if !on && app.editor.formatted.shows(&path) {
        app.editor.formatted.editing.focus = true;
        app.editor.formatted.editing.reveal = true;
    }
    let said = if on { tl!("Slide overview: arrows choose a slide, Alt+arrows move it, Enter opens it.") } else { tl!("Slide overview closed.") };
    app.view.status = Some((said.to_owned(), false));
}

/// Whether the overview can be shown: the file shown is a presentation, or why not.
pub(crate) fn enabled(app: &App) -> Result<(), String> {
    let Some(path) = app.session.current() else { return Err(tl!("Open a presentation to see its slides.").to_owned()) };
    if !crate::formatted::available(path) || !app.editor.source.doc.buffer.text().contains("\\begin{frame}") {
        return Err(tl!("This file has no slides (beamer frames).").to_owned());
    }
    Ok(())
}
