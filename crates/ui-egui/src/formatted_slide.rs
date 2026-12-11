//! Beamer's frames in the formatted view (docs/ROADMAP.md, F6): each a card of the presentation's
//! shape, all of one size, under a handle that moves it.
//!
//! - **Size:** every card is the column's width and as tall as the slides' aspect ratio makes it
//!   (`aspectratio=` of `\documentclass[…]{beamer}`, beamer's 4:3 without one). Content taller
//!   than the card is not cut: the card grows. The view's text is larger than the slide's, and the
//!   card as narrow as the column, so that alone says nothing of the PDF: a slide is marked
//!   "Longer than the slide", with a dashed line where it would end, only when an estimate of how
//!   beamer sets its content, in lines of the slide's own text, clearly exceeds what its page holds
//!   (`texcraft_latex::slides::overfull`).
//! - **Handle:** the "SLIDE 3" row over the title. Dragged, it moves the slide to the place
//!   between blocks nearest the pointer (between slides, before or after a section's heading),
//!   shown by a line; Escape cancels. Clicked, the caret goes to the slide's title. With the
//!   keyboard on it, Alt+Up and Alt+Down move the slide, Shift+F10 or the Menu key open its menu.
//! - **New Slide:** under a card while the pointer is over it or the caret is in it, and always
//!   under the last one: a new empty slide after it, the caret in its title.
//! - **Hide Slide:** a slide left out of the presentation (`\begin{frame}<0>`: beamer sets none of
//!   it and does not count it) keeps its card, still editable, its content dimmed, and its handle
//!   says "Hidden slide" with a crossed-out eye: not by its shade alone. The other cards are
//!   numbered as the PDF numbers them, without it. Show Slide puts it back.
//!
//! - **The PDF:** a page clicked once (or Enter on it) shows its slide, the caret in its title;
//!   the caret going to another slide shows that slide's page, scrolled to only when out of view
//!   ([`from_pdf_page`], [`follow_caret`]).
//!
//! The edits are the engine's `slide.insert`, `slide.move` and `slide.hide`: one undoable edit
//! each.

use std::ops::Range;

use egui::{Align, FontId, Rect, Sense, Stroke, StrokeKind, Vec2, pos2, vec2};
use texcraft_latex::slides::{Target, Unit};
use texcraft_latex::view::{Block, Field};

use super::{Cx, aligned, field};
use crate::theme::Tokens;

/// What the slides of the shown file need, and what their cards report.
#[derive(Default)]
pub(super) struct Slides<'a> {
    /// The top-level blocks of the file shown.
    pub units: &'a [Unit],
    /// The slides' page: its shape, and the size of its text.
    pub page: texcraft_latex::slides::Page,
    /// Out: where each top-level block was drawn, by its unit.
    pub drawn: Vec<(usize, Rect)>,
    /// Out: the frame whose handle is dragged (its unit), and whether it was let go this frame.
    pub drag: Option<(usize, bool)>,
    /// Out: what a card asked for.
    pub action: Option<Action>,
    /// Out: the first byte of the frame whose handle has the keyboard.
    pub handle_focus: Option<usize>,
    /// The first byte of the frame whose handle takes the keyboard (after it moved).
    pub focus_handle: Option<usize>,
    /// The shortcuts of New Slide, Move Slide Up, Move Slide Down and Hide Slide, for the
    /// handle's menu.
    pub shortcuts: [Option<String>; 4],
    /// While a card's content is drawn: what is in it is set as on the slide (a figure compact,
    /// its image at its share of the slide's text width).
    pub in_card: bool,
    /// Out: the block carried ([`Slides::drag`]) is a figure, by its card's frame (#149).
    pub drag_figure: bool,
    /// Out: a figure to move: its first byte, where to, and whether the keyboard moved it.
    pub figure_move: Option<(usize, Target, bool)>,
    /// The first byte of the figure whose image takes the keyboard (after it moved).
    pub focus_figure: Option<usize>,
}

/// What a card asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    /// A new slide after the frame starting at this byte.
    New(usize),
    /// The frame starting at `at` moved, by its handle (`handle`: the keyboard stays there) or
    /// dropped.
    Move { at: usize, to: Target, handle: bool },
    /// The frame starting at `at` hidden (`on`) or shown again.
    Hide { at: usize, on: bool },
    /// The caret to the title of the frame starting at this byte.
    Enter(usize),
    /// The caret to this byte (a click in a card's free space: its content's end).
    Caret(usize),
}

/// "Slide 3", or "Slide" for a frame the view does not number (in an included file), or "Hidden
/// slide" for one left out of the presentation.
fn name(number: Option<usize>, hidden: bool) -> String {
    match number {
        _ if hidden => tl!("Hidden slide").to_owned(),
        Some(n) => tl!("Slide {n}").replace("{n}", &n.to_string()),
        None => tl!("Slide").to_owned(),
    }
}

/// The number the PDF gives the frame of unit `k`: the frames up to it, the hidden ones not
/// counted.
pub(super) fn number_of(units: &[Unit], k: usize) -> usize {
    units.iter().take(k + 1).filter(|u| u.frame && !u.hidden).count()
}

/// The plain text of a frame's title, for its handle's name.
fn title_text(titles: &[Field]) -> String {
    let mut s = String::new();
    for i in titles.first().map(|f| f.text.as_slice()).unwrap_or_default() {
        if let texcraft_latex::view::InlineKind::Text { text, .. } = &i.kind {
            s.push_str(text);
        }
    }
    s.trim().to_owned()
}

/// A beamer frame as a slide: a card of the slides' shape with its handle, its title as a heading
/// (its subtitle under it) and its content as text.
pub(super) fn card(ui: &mut egui::Ui, cx: &mut Cx<'_>, range: &Range<usize>, titles: &[Field], blocks: &[Block], (depth, align): (usize, Align)) {
    let t = cx.t;
    let unit = if cx.within.is_empty() { cx.slides.units.iter().position(|u| u.frame && u.range.start == range.start) } else { None };
    let number = unit.map(|k| number_of(cx.slides.units, k));
    let hidden = unit.and_then(|k| cx.slides.units.get(k)).map_or_else(|| texcraft_latex::slides::hidden(cx.text, range.start), |u| u.hidden);
    let width = ui.available_width();
    let height = width / (cx.slides.page.width / cx.slides.page.height).clamp(0.5, 4.0);
    // Whether beamer would likely set more than the slide holds, which the card's own height
    // cannot tell.
    let over = {
        // The shapes of its images, as the view loaded them.
        let shapes: Vec<(String, f32)> = texcraft_latex::slides::images(cx.text, blocks)
            .into_iter()
            .filter_map(|name| {
                let (_, size) = super::picture(ui, cx, &name).ok()?;
                Some((name, size.y / size.x.max(1.0)))
            })
            .collect();
        let shape = |name: &str| shapes.iter().find(|(n, _)| n == name).map(|(_, s)| *s);
        texcraft_latex::slides::overfull(cx.text, blocks, !titles.is_empty(), &cx.slides.page, &shape)
    };
    let margin = 4.0 * t.unit;
    let top = ui.cursor().top();
    let slide_bottom = top + height;
    let card = egui::Frame::new()
        .stroke(Stroke::new(1.0, t.control_border))
        .corner_radius(t.corner_large())
        .inner_margin(egui::Margin::same(margin.round() as i8));
    let shown = card.show(ui, |ui| {
        ui.set_width(ui.available_width());
        let head = handle_row(ui, cx, range, unit, (number, hidden));
        if cx.text.get(range.start..).is_some_and(|s| s.starts_with('{')) {
            settings_row(ui, cx, range);
        }
        // A hidden slide's content dimmed (its handle says so in words).
        if hidden {
            ui.multiply_opacity(0.7);
        }
        let size = t.heading_sizes.get(3).copied().unwrap_or(t.reading_size);
        if let Some(r) = titles.first().and_then(|f| field(ui, cx, f, (size, true, t.text, egui::Role::Heading))) {
            let _ = ui.ctx().accesskit_node_builder(r.id, |node| node.set_level(3));
        }
        if let Some(sub) = titles.get(1) {
            let _ = field(ui, cx, sub, (t.reading_size, false, t.text_muted, egui::Role::Paragraph));
        }
        ui.add_space(t.reading_size * 0.5);
        let outer = std::mem::replace(&mut cx.slides.in_card, true);
        let first_line = cx.lines.len();
        aligned(ui, cx, blocks, depth, align);
        cx.slides.in_card = outer;
        // The end of the last line of its content (an empty slide's empty line).
        let content_end = cx.lines.get(first_line..).and_then(|l| l.last()).and_then(|d| d.line.span()).map(|s| s.end);
        // Down to the slide's end (egui's minimum height counts from the cursor, not the top):
        // a click there puts the caret at the end of the content, as below a document's text.
        let room = slide_bottom - margin - ui.min_rect().bottom();
        if room > 0.0 {
            let (_, free) = ui.allocate_exact_size(vec2(ui.available_width(), room), Sense::click());
            if let Some(end) = content_end.filter(|_| unit.is_some()) {
                if free.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
                }
                if free.clicked() {
                    cx.slides.action = Some(Action::Caret(end));
                }
            }
        }
        if over {
            overflow_note(ui, cx, head.rect);
        }
        head
    });
    let rect = shown.response.rect;
    let head = shown.inner;
    if over {
        // Where the slide would end.
        let y = slide_bottom.min(rect.bottom());
        let stroke = Stroke::new(1.0, t.warning);
        ui.painter().extend(egui::Shape::dashed_line(&[pos2(rect.left() + t.unit, y), pos2(rect.right() - t.unit, y)], stroke, 6.0, 4.0));
    }
    let Some(k) = unit else { return };
    handle_input(ui, cx, &head, rect, (range.start, k), (number, hidden, &title_text(titles)));
    new_slide_row(ui, cx, rect, (range.start, k), (number, hidden));
}

/// The commands a slide is set with in the group around it (`{\setbeamertemplate{background}{…}`
/// before its `\begin{frame}`: issue #72), folded under a row that names them; opened, their
/// source, edited where it is.
fn settings_row(ui: &mut egui::Ui, cx: &mut Cx<'_>, range: &Range<usize>) {
    let t = cx.t;
    let begin = texcraft_latex::slides::frame_begin(cx.text, range.start);
    let src = cx.text.get(range.start..begin).unwrap_or_default().trim_end();
    // The commands at the group's level, each named once.
    let mut names: Vec<&str> = Vec::new();
    let (mut depth, mut i) = (0usize, 0usize);
    while let Some(c) = src.get(i..).and_then(|r| r.chars().next()) {
        match c {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            '%' => i += src.get(i..).and_then(|r| r.find('\n')).unwrap_or(src.len() - i),
            '\\' => {
                let rest = src.get(i + 1..).unwrap_or_default();
                let len = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_alphabetic()).len();
                if let Some(name) =
                    src.get(i..i + 1 + len).filter(|_| depth == 1 && len > 0 && !names.contains(&src.get(i..i + 1 + len).unwrap_or_default()))
                {
                    names.push(name);
                }
                i += len.max(1);
            }
            _ => {}
        }
        i += c.len_utf8();
    }
    let id = egui::Id::unique(("slide-settings", cx.path.as_str(), range.start));
    let open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    let height = t.small_size * 1.9;
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    let label = tl!("Slide settings");
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, open, label));
    ui.ctx().accesskit_node_builder(r.id, |node| node.set_expanded(open));
    if r.hovered() || r.has_focus() {
        ui.painter().rect_filled(rect, t.corner(), t.hover);
    }
    let chevron = Rect::from_min_size(rect.min, vec2(t.icon_size, height));
    crate::icons::paint(ui, chevron, if open { "chevron-down" } else { "chevron-right" }, t.icon_size - 2.0, t.text_muted);
    let x = chevron.right() + t.unit;
    let title = ui.painter().text(pos2(x, rect.center().y), egui::Align2::LEFT_CENTER, label, t.small(), t.text_muted);
    let summary = names.join(" ");
    if !summary.is_empty() {
        let at = pos2(title.right() + 2.0 * t.unit, rect.center().y);
        let font = FontId::new(t.small_size, egui::FontFamily::Monospace);
        let g = ui.painter().layout(summary, font, t.text_muted, (rect.right() - at.x).max(0.0));
        ui.painter().with_clip_rect(rect).galley(pos2(at.x, at.y - g.size().y / 2.0), g, t.text_muted);
    }
    crate::widgets::focus_ring(ui, &t, &r, rect, t.corner());
    if r.clicked() {
        ui.data_mut(|d| d.insert_temp(id, !open));
    }
    let _ = r.on_hover_text(tl!("What this slide is set with, in a group around it (a background, colours): click to show its source."));
    if open {
        let _ = super::code(ui, cx, src, range.start, None, None);
        ui.add_space(t.unit);
    }
}

/// The handle: "SLIDE 3" with a grip, over the title.
fn handle_row(
    ui: &mut egui::Ui,
    cx: &mut Cx<'_>,
    range: &Range<usize>,
    unit: Option<usize>,
    (number, hidden): (Option<usize>, bool),
) -> egui::Response {
    let t = cx.t;
    let font = FontId::new(t.small_size, crate::fonts::semibold());
    let row = t.small_size * 1.9;
    let sense = if unit.is_some() { Sense::click_and_drag() } else { Sense::hover() };
    let id = egui::Id::unique(("slide-handle", cx.path.as_str(), range.start));
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), row), Sense::hover());
    let r = ui.interact(rect, id, sense);
    let active = unit.is_some() && (r.hovered() || r.dragged() || r.has_focus());
    let color = if active { t.text } else { t.text_muted };
    let mut x = rect.left();
    if unit.is_some() {
        // Six dots: something to take hold of.
        let dot = 1.6;
        let cy = rect.center().y;
        for (dx, dy) in [(0.0, -4.5), (0.0, 0.0), (0.0, 4.5), (4.5, -4.5), (4.5, 0.0), (4.5, 4.5)] {
            ui.painter().circle_filled(pos2(x + 2.0 + dx, cy + dy), dot, color);
        }
        x += 4.5 + 4.0 + 2.0 * t.unit;
    }
    if hidden {
        let icon = Rect::from_min_size(pos2(x, rect.top()), vec2(t.icon_size, rect.height()));
        crate::icons::paint(ui, icon, "eye-off", t.icon_size - 2.0, color);
        x += t.icon_size + t.unit;
    }
    // Letter-spaced, as the other small capitals of the view.
    let job = {
        let mut j = egui::text::LayoutJob::default();
        j.append(
            &name(number, hidden).to_uppercase(),
            0.0,
            egui::TextFormat { font_id: font, color, extra_letter_spacing: 1.2, ..Default::default() },
        );
        ui.fonts_mut(|f| f.layout_job(j))
    };
    ui.painter().galley(pos2(x, rect.center().y - job.size().y / 2.0), job, color);
    if unit.is_some() {
        if r.hovered() && !r.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }
        crate::widgets::focus_ring(ui, &t, &r, rect.expand(t.unit * 0.5), t.corner());
        eye(ui, cx, rect, range.start, (number, hidden));
    }
    r
}

/// The width the eye takes at the handle row's right.
fn eye_width(t: &Tokens) -> f32 {
    t.icon_size + 3.0 * t.unit
}

/// Hide Slide or Show Slide, at the top right of the card: an eye (crossed out on a hidden
/// slide), in the muted colour until the pointer or the keyboard is on it (issue #61).
fn eye(ui: &mut egui::Ui, cx: &mut Cx<'_>, row: Rect, start: usize, (number, hidden): (Option<usize>, bool)) {
    let t = cx.t;
    let side = row.height().max(t.icon_size + 2.0 * t.unit);
    let rect = Rect::from_center_size(pos2(row.right() - eye_width(&t) / 2.0, row.center().y), vec2(eye_width(&t), side));
    let id = egui::Id::unique(("slide-eye", cx.path.as_str(), start));
    let r = ui.interact(rect, id, Sense::click());
    let label = match (hidden, number) {
        (true, _) => tl!("Show Hidden Slide").to_owned(),
        (false, Some(n)) => tl!("Hide Slide {n}").replace("{n}", &n.to_string()),
        (false, None) => tl!("Hide Slide").to_owned(),
    };
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
    let strong = r.hovered() || r.has_focus();
    if strong {
        ui.painter().rect_filled(rect, t.corner(), t.hover);
    }
    let color = if strong { t.text } else { t.text_muted };
    crate::icons::paint(ui, rect, if hidden { "eye-off" } else { "eye" }, t.icon_size - 2.0, color);
    crate::widgets::focus_ring(ui, &t, &r, rect, t.corner());
    if r.clicked() {
        cx.slides.action = Some(Action::Hide { at: start, on: !hidden });
    }
    let _ = r.on_hover_text(if hidden { tl!("Show Slide: put it back in the PDF") } else { tl!("Hide Slide: leave it out of the PDF") });
}

/// "Longer than the slide", at the handle's right.
fn overflow_note(ui: &mut egui::Ui, cx: &Cx<'_>, head: Rect) {
    let t = cx.t;
    let text = tl!("Longer than the slide");
    let galley = ui.painter().layout_no_wrap(text.to_owned(), t.small(), t.text);
    let w = galley.size().x + t.icon_size + t.unit;
    // Left of the eye.
    let right = head.right() - eye_width(&t) - t.unit;
    let at = Rect::from_min_max(pos2(right - w, head.top()), pos2(right, head.bottom()));
    crate::icons::paint(
        ui,
        Rect::from_min_size(at.left_top(), vec2(t.icon_size, at.height())),
        "triangle-exclamation-point",
        t.icon_size - 2.0,
        t.warning,
    );
    let label = Rect::from_min_max(pos2(at.left() + t.icon_size + t.unit, at.top()), at.right_bottom());
    let note = ui.put(label, egui::Label::new(egui::RichText::new(text).font(t.small()).color(t.text)).selectable(false));
    note.on_hover_text(tl!(
        "The view cannot tell how the PDF sets this slide, but this much text would likely not fit on it: it is shown whole, and the dashed line marks where the slide ends."
    ));
}

/// The handle's pointer and keys: a drag moves the slide, a click or Enter puts the caret in its
/// title, its context menu has the slide's commands.
fn handle_input(
    ui: &mut egui::Ui,
    cx: &mut Cx<'_>,
    r: &egui::Response,
    card: Rect,
    (start, k): (usize, usize),
    (number, hidden, title): (Option<usize>, bool, &str),
) {
    let t = cx.t;
    let label = if title.is_empty() { name(number, hidden) } else { format!("{}: {title}", name(number, hidden)) };
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
    let _ = ui.ctx().accesskit_node_builder(r.id, |node| {
        node.set_description(tl!("Drag to move the slide, or press Alt+Up or Alt+Down. Enter goes to its title."));
    });
    if cx.slides.focus_handle == Some(start) {
        r.request_focus();
    }
    if r.has_focus() {
        cx.focused = true;
        cx.slides.handle_focus = Some(start);
    }
    let cancel = r.id.with("cancelled");
    if r.drag_started() {
        ui.data_mut(|d| d.remove::<bool>(cancel));
    }
    if r.dragged() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        ui.data_mut(|d| d.insert_temp(cancel, true));
    }
    let cancelled = ui.data(|d| d.get_temp::<bool>(cancel)).unwrap_or(false);
    if (r.dragged() || r.drag_stopped()) && !cancelled {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        cx.slides.drag = Some((k, r.drag_stopped()));
        // The card dimmed while it is carried, and its name by the pointer.
        ui.painter().rect_filled(card, t.corner_large(), t.surface.gamma_multiply(0.6));
        if let Some(p) = ui.ctx().pointer_latest_pos() {
            let layer = egui::LayerId::new(egui::Order::Tooltip, r.id.with("ghost"));
            let painter = ui.ctx().layer_painter(layer);
            let g = painter.layout_no_wrap(label.clone(), t.body(), t.text);
            let bg = Rect::from_min_size(p + vec2(14.0, 10.0), g.size() + vec2(4.0 * t.unit, 2.0 * t.unit));
            painter.rect(bg, t.corner(), t.raised, Stroke::new(1.0, t.control_border), StrokeKind::Inside);
            painter.galley(bg.min + vec2(2.0 * t.unit, t.unit), g, t.text);
        }
    }
    if r.clicked() || (r.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) {
        cx.slides.action = Some(Action::Enter(start));
    }
    menu(ui, cx, r, (start, hidden));
}

/// The handle's context menu (right-click, Shift+F10 or the Menu key).
fn menu(ui: &egui::Ui, cx: &mut Cx<'_>, r: &egui::Response, (start, hidden): (usize, bool)) {
    let t = cx.t;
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
        popup = popup.at_position(r.rect.left_bottom());
    }
    let units = cx.slides.units;
    let k = units.iter().position(|u| u.range.start == start);
    let can_up = k.is_some_and(|k| k > 0);
    let can_down = k.is_some_and(|k| k + 1 < units.len());
    let mut chosen = None;
    let shown = popup.show(|ui| {
        ui.set_min_width(220.0);
        let entries: [(&str, Option<&str>, Action, bool); 3] = [
            (tl!("New Slide"), Some("plus"), Action::New(start), true),
            (tl!("Move Slide Up"), Some("arrow-up"), Action::Move { at: start, to: Target::Up, handle: true }, can_up),
            (tl!("Move Slide Down"), Some("arrow-down"), Action::Move { at: start, to: Target::Down, handle: true }, can_down),
        ];
        for ((label, icon, action, can), shortcut) in entries.into_iter().zip(cx.slides.shortcuts.clone().into_iter().take(3)) {
            let enabled = if can { Ok(()) } else { Err(tl!("The slide is at that end already.").to_owned()) };
            let item = crate::top_bar::item_response(ui, &t, icon, label, shortcut, enabled);
            if item.clicked() && can {
                chosen = Some(action);
            }
        }
        ui.separator();
        let (label, shortcut) = (if hidden { tl!("Show Slide") } else { tl!("Hide Slide") }, cx.slides.shortcuts[3].clone());
        if crate::top_bar::item_response(ui, &t, Some("eye-off"), label, shortcut, Ok(())).clicked() {
            chosen = Some(Action::Hide { at: start, on: !hidden });
        }
        if chosen.is_some() {
            ui.close();
        }
    });
    if shown.is_none() {
        ui.data_mut(|d| d.remove::<bool>(by_key));
    }
    if chosen.is_some() {
        cx.slides.action = chosen;
    }
}

/// Under a card: New Slide, while the pointer is over the card or the caret in it, and always
/// under the last slide. The row is there either way, so the cards do not move.
fn new_slide_row(ui: &mut egui::Ui, cx: &mut Cx<'_>, card: Rect, (start, k): (usize, usize), (number, hidden): (Option<usize>, bool)) {
    let t = cx.t;
    let h = t.toolbar_height;
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    let id = egui::Id::unique(("new-slide", cx.path.as_str(), start));
    let last = !cx.slides.units.iter().skip(k + 1).any(|u| u.frame);
    let near = ui.rect_contains_pointer(card.union(row)) && cx.slides.drag.is_none();
    let caret_in = cx.edit_caret.is_some_and(|c| cx.slides.units.get(k).is_some_and(|u| u.range.start <= c && c <= u.range.end));
    if !(last || near || caret_in) {
        return;
    }
    let text = tl!("New Slide");
    let label = tl!("New Slide after {slide}").replace("{slide}", &name(number, hidden).to_lowercase());
    let w = crate::widgets::framed_button_width(&t, ui.painter().layout_no_wrap(text.to_owned(), t.body(), t.text).size().x, true);
    let at = Rect::from_center_size(pos2(row.center().x, row.center().y + t.unit * 0.5), vec2(w, t.toolbar_height - 3.0 * t.unit));
    let r = ui
        .scope_builder(egui::UiBuilder::new().max_rect(at).id_salt(id), |ui| crate::widgets::framed_button(ui, &t, Some("plus"), text, &label, true))
        .inner;
    if r.clicked() {
        cx.slides.action = Some(Action::New(start));
    }
}

/// While a handle (or a figure's frame) is dragged: the place between top-level blocks nearest the
/// pointer, shown by a line, and on release the move there. Near the window's top or bottom the view scrolls.
pub(super) fn drop_zone(ui: &mut egui::Ui, cx: &mut Cx<'_>) {
    let Some((k, released)) = cx.slides.drag else { return };
    let Some(p) = ui.ctx().pointer_latest_pos() else { return };
    let t = cx.t;
    let units = cx.slides.units;
    let mut drawn = cx.slides.drawn.clone();
    drawn.sort_by_key(|(u, _)| *u);
    let n = units.len();
    let rect_of = |u: usize| drawn.iter().find(|(i, _)| *i == u).map(|(_, r)| *r);
    // The places: before each block, and after the last; not next to the slide itself, nor next
    // to a block that shares its line.
    let mut best: Option<(usize, f32, f32)> = None;
    // A figure carried stays where it is nearest its own place.
    let stay = cx.slides.drag_figure;
    for g in 0..=n {
        if (g == k || g == k + 1) && !stay {
            continue;
        }
        let edge = if g < n { units.get(g) } else { units.last() };
        if edge.is_none_or(|u| u.core.is_none()) {
            continue;
        }
        let y = match (g.checked_sub(1).and_then(rect_of), rect_of(g)) {
            (Some(a), Some(b)) => (a.bottom() + b.top()) / 2.0,
            (None, Some(b)) => b.top() - t.unit,
            (Some(a), None) => a.bottom() + t.unit,
            (None, None) => continue,
        };
        let d = (y - p.y).abs();
        if best.is_none_or(|(_, _, bd)| d < bd) {
            best = Some((g, y, d));
        }
    }
    let x = drawn.first().map(|(_, r)| r.x_range()).unwrap_or(ui.max_rect().x_range());
    if let Some((g, y, _)) = best.filter(|(g, _, _)| *g != k && *g != k + 1) {
        let stroke = Stroke::new(3.0, t.accent);
        ui.painter().line_segment([pos2(x.min, y), pos2(x.max, y)], stroke);
        ui.painter().circle_filled(pos2(x.min, y), 4.0, t.accent);
        ui.painter().circle_filled(pos2(x.max, y), 4.0, t.accent);
        if released && let Some(at) = units.get(k).map(|u| u.range.start) {
            let to = match units.get(g) {
                Some(u) if g < n => Target::Before(u.range.start),
                _ => Target::After(units.last().map_or(0, |u| u.range.start)),
            };
            if cx.slides.drag_figure {
                cx.slides.figure_move = Some((at, to, false));
            } else {
                cx.slides.action = Some(Action::Move { at, to, handle: false });
            }
        }
    }
    // Carried near an edge of the window, the view scrolls.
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
}

/// The byte the slide commands act at: the slide whose handle has the keyboard (last frame, in the
/// formatted view shown now), else the caret.
fn command_at(app: &crate::App, path: &texcraft_engine::project::ProjectPath) -> (usize, bool) {
    let handle = app.editor.formatted.slide_focus.filter(|_| app.editor.formatted.shows(path));
    (handle.unwrap_or_else(|| crate::formatted_edit::caret_byte(app)), handle.is_some())
}

/// Whether the slide the commands act at is hidden: Hide Slide reads Show Slide then.
pub(crate) fn hidden_at(app: &crate::App) -> bool {
    let Some(path) = app.session.current() else { return false };
    let text = app.editor.source.doc.buffer.text();
    if !text.contains("\\begin{frame}<") {
        return false;
    }
    let (at, _) = command_at(app, path);
    let units = texcraft_latex::slides::units(&text);
    texcraft_latex::slides::frame_at(&units, at).and_then(|k| units.get(k)).is_some_and(|u| u.hidden)
}

/// `edit.new_slide`, `edit.move_slide_up`, `edit.move_slide_down`, `edit.hide_slide` (`{hidden}`,
/// or toggled): on the slide whose handle has the keyboard, else the one holding the caret, in
/// either view.
pub(crate) fn command(app: &mut crate::App, id: &str, params: &serde_json::Value) {
    let Some(path) = app.session.current().cloned() else {
        app.view.status = Some((tl!("Open a presentation to work on its slides.").to_owned(), true));
        return;
    };
    let (at, handle) = command_at(app, &path);
    match id {
        "edit.new_slide" => new_slide(app, &path, at),
        "edit.hide_slide" => {
            let on = params.get("hidden").and_then(serde_json::Value::as_bool).unwrap_or_else(|| !hidden_at(app));
            hide_slide(app, &path, at, on);
        }
        _ => {
            let to = if id == "edit.move_slide_up" { Target::Up } else { Target::Down };
            move_slide(app, &path, at, to, handle);
        }
    }
}

/// Whether the slide commands can run: the file shown has a slide at the caret (or a slide's
/// handle has the keyboard), or why not.
pub(crate) fn enabled(app: &crate::App, id: &str) -> Result<(), String> {
    let text = app.editor.source.doc.buffer.text();
    if !text.contains("\\begin{frame}") && id != "edit.new_slide" {
        return Err(tl!("This file has no slides (beamer frames).").to_owned());
    }
    if app.editor.suggest {
        return Err(tl!("Slides are added and moved in the file itself: stop suggesting changes first.").to_owned());
    }
    Ok(())
}

/// Whether the file shown is a presentation's: its slide commands are in the menus then.
pub(crate) fn shown(app: &crate::App) -> bool {
    app.session.current().is_some() && app.editor.source.doc.buffer.text().contains("\\begin{frame}")
}

pub(super) fn chars(text: &str, byte: usize) -> usize {
    text.get(..byte).map_or(0, |s| s.chars().count())
}

/// `slide.insert` after the top-level block holding byte `at`, the caret then in the new slide's
/// title.
pub(super) fn new_slide(app: &mut crate::App, path: &texcraft_engine::project::ProjectPath, at: usize) {
    if let Err(why) = enabled(app, "edit.new_slide") {
        app.view.status = Some((why, true));
        return;
    }
    crate::editor::send_edits(app);
    let Ok(text) = app.session.project().text(path).map(str::to_owned) else { return };
    let Some(done) = app.run("slide.insert", serde_json::json!({"path": path.as_str(), "at": chars(&text, at.min(text.len()))})) else { return };
    let title = done["title"].as_u64().unwrap_or(0) as usize;
    crate::editor::select_after_edit(app, path, title, title);
    app.editor.formatted.slide_focus = None;
    app.editor.formatted.editing.focus = true;
    app.editor.formatted.editing.reveal = true;
    app.view.status = Some((tl!("New slide: type its title.").to_owned(), false));
}

/// `slide.move` of the top-level frame holding byte `at`; the caret stays where it was in it, and
/// with `handle` the keyboard stays on its handle. Says where it is now, or why it did not move.
pub(super) fn move_slide(app: &mut crate::App, path: &texcraft_engine::project::ProjectPath, at: usize, to: Target, handle: bool) {
    if let Err(why) = enabled(app, "edit.move_slide_up") {
        app.view.status = Some((why, true));
        return;
    }
    crate::editor::send_edits(app);
    let Ok(text) = app.session.project().text(path).map(str::to_owned) else { return };
    let units = texcraft_latex::slides::units(&text);
    let refused = |r: texcraft_latex::slides::Refusal| {
        use texcraft_latex::slides::Refusal;
        match r {
            Refusal::NoFrame | Refusal::NoFigure => tl!("Put the caret in a slide (a beamer frame) to move it."),
            Refusal::SharesLine => {
                tl!("This slide, or the one next to it, shares a line with other text: put each on lines of its own in the source.")
            }
            Refusal::AtEdge => tl!("The slide is at that end already."),
            Refusal::NoTarget => tl!("There is nothing there to move the slide next to."),
            Refusal::Shared => tl!("This slide shares a group, and its settings, with other slides: move it in the source."),
        }
    };
    let placed = match texcraft_latex::slides::move_in(&text, &units, at, to) {
        Ok(p) if p.changes.is_empty() => return,
        Ok(p) => p,
        Err(r) => {
            app.view.status = Some((refused(r).to_owned(), false));
            return;
        }
    };
    let Some(k) = texcraft_latex::slides::frame_at(&units, at) else { return };
    let start = units.get(k).map_or(0, |u| u.range.start);
    let caret = crate::formatted_edit::caret_byte(app);
    let inside = units.get(k).and_then(|u| (u.range.start <= caret && caret <= u.range.end).then(|| caret - u.range.start));
    let mut params = serde_json::json!({"path": path.as_str(), "at": chars(&text, start)});
    match to {
        Target::Up => params["direction"] = "up".into(),
        Target::Down => params["direction"] = "down".into(),
        Target::Before(b) => params["before"] = chars(&text, b).into(),
        Target::After(b) => params["after"] = chars(&text, b).into(),
    }
    if app.run("slide.move", params).is_none() {
        return;
    }
    let Ok(now) = app.session.project().text(path).map(str::to_owned) else { return };
    let new_start = placed.start.min(now.len());
    // The caret where it was in the slide, or at its title.
    let caret = match inside {
        Some(off) => new_start + off,
        None => texcraft_latex::slides::title_slot(&now, new_start).unwrap_or(new_start),
    };
    let c = chars(&now, caret.min(now.len()));
    crate::editor::catch_up_now(app);
    let len = app.editor.source.doc.buffer.len_chars();
    app.editor.source.select(c.min(len), c.min(len));
    app.editor.source.reveal = true;
    if handle {
        app.editor.formatted.focus_handle = Some(new_start);
    } else {
        app.editor.formatted.editing.focus = true;
        app.editor.focus = true;
    }
    app.editor.formatted.editing.reveal = true;
    let after = texcraft_latex::slides::units(&now);
    let total = after.iter().filter(|u| u.frame).count();
    let n = after.iter().take_while(|u| u.range.start != new_start).filter(|u| u.frame).count() + 1;
    let said = tl!("Slide moved: now slide {n} of {total}.").replace("{n}", &n.to_string()).replace("{total}", &total.to_string());
    app.view.status = Some((said, false));
}

/// `slide.hide` of the top-level frame holding byte `at`, on or off; says what it did, or why
/// not.
pub(super) fn hide_slide(app: &mut crate::App, path: &texcraft_engine::project::ProjectPath, at: usize, on: bool) {
    if let Err(why) = enabled(app, "edit.hide_slide") {
        app.view.status = Some((why, true));
        return;
    }
    crate::editor::send_edits(app);
    let Ok(text) = app.session.project().text(path).map(str::to_owned) else { return };
    match texcraft_latex::slides::hide_frame(&text, at, on) {
        Err(texcraft_latex::slides::HideRefusal::NoFrame) => {
            app.view.status = Some((tl!("Put the caret in a slide (a beamer frame) to hide it.").to_owned(), false));
            return;
        }
        Err(texcraft_latex::slides::HideRefusal::HasSpec(spec)) => {
            let said =
                tl!("This slide has its own overlay specification (<{spec}>): edit it in the source to hide the slide.").replace("{spec}", &spec);
            app.view.status = Some((said, false));
            return;
        }
        Ok(p) if p.changes.is_empty() => return,
        Ok(_) => {}
    }
    if app.run("slide.hide", serde_json::json!({"path": path.as_str(), "at": chars(&text, at), "hidden": on})).is_none() {
        return;
    }
    // The editor takes the edit, the caret mapped through it.
    crate::editor::catch_up_now(app);
    app.editor.formatted.editing.reveal = true;
    let said = if on { tl!("Slide hidden: it is left out of the PDF.") } else { tl!("Slide shown: it is in the PDF again.") };
    app.view.status = Some((said.to_owned(), false));
}

/// The caret to the title of the frame starting at byte `start` (its start when it has none), the
/// keyboard to the text.
pub(super) fn enter(app: &mut crate::App, text: &str, start: usize) {
    let at = texcraft_latex::slides::title_slot(text, start).unwrap_or(start);
    let c = chars(text, at);
    let len = app.editor.source.doc.buffer.len_chars();
    app.editor.source.select(c.min(len), c.min(len));
    app.editor.formatted.editing.focus = true;
    app.editor.formatted.editing.reveal = true;
}

/// What a card asked for, after the view was drawn.
pub(super) fn act(app: &mut crate::App, path: &texcraft_engine::project::ProjectPath, text: &str, action: Action) {
    match action {
        Action::New(start) => new_slide(app, path, start),
        Action::Move { at, to, handle } => move_slide(app, path, at, to, handle),
        Action::Hide { at, on } => {
            hide_slide(app, path, at, on);
            app.editor.formatted.focus_handle = Some(at);
        }
        Action::Enter(start) => enter(app, text, start),
        Action::Caret(at) => {
            let c = chars(text, at.min(text.len()));
            let len = app.editor.source.doc.buffer.len_chars();
            app.editor.source.select(c.min(len), c.min(len));
            app.editor.formatted.editing.focus = true;
            app.editor.formatted.editing.reveal = true;
        }
    }
}

/// The page of the last build the frame of `u` starts on (from 0), by SyncTeX: from the first
/// of its lines that has a place in the PDF.
pub(super) fn first_page(app: &crate::App, path: &texcraft_engine::project::ProjectPath, text: &str, u: &Unit) -> Option<usize> {
    if !u.frame || u.hidden {
        return None;
    }
    let first = text.get(..u.range.start).map_or(0, |s| s.matches('\n').count()) as u32 + 1;
    let last = text.get(..u.range.end).map_or(0, |s| s.matches('\n').count()) as u32 + 1;
    (first..=last.min(first + 6)).find_map(|line| app.session.locate(path, line).first().map(|r| r.page as usize))
}

/// The PDF follows the caret from slide to slide (issue #66): when the caret goes to another
/// slide of a presentation shown formatted (a card's handle or free space clicked, its text
/// entered, the arrows), the PDF shows that slide's first page, scrolling only when it is out of
/// view and without marking it. Moving in a slide leaves the PDF alone.
pub(super) fn follow_caret(app: &mut crate::App, path: &texcraft_engine::project::ProjectPath, text: &str, units: &[Unit]) {
    let caret = crate::formatted_edit::caret_byte(app);
    let k = texcraft_latex::slides::frame_at(units, caret);
    let now = k.map(|k| (path.clone(), k));
    if app.editor.formatted.followed == now {
        return;
    }
    app.editor.formatted.followed = now;
    if let Some(page) = k.and_then(|k| units.get(k)).and_then(|u| first_page(app, path, text, u)) {
        app.pdf.follow_page(page);
    }
}

/// The slide of the shown presentation that page `page` (from 0) of the PDF is a page of: the
/// one holding the source of the point clicked (`point`, PDF points), else the last to start on
/// that page or before it (a slide with overlays has several pages) while a slide of the file
/// starts after it, or the file is the main document.
fn slide_of_page(
    app: &crate::App,
    path: &texcraft_engine::project::ProjectPath,
    text: &str,
    units: &[Unit],
    (page, point): (usize, Option<(f32, f32)>),
) -> Option<usize> {
    if let Some((file, line)) = point.and_then(|(x, y)| app.session.source_at(page as u32, x, y))
        && &file == path
    {
        let byte: usize = text.split_inclusive('\n').take(line.saturating_sub(1) as usize).map(str::len).sum();
        if let Some(k) = texcraft_latex::slides::frame_at(units, byte) {
            return Some(k);
        }
    }
    let starts: Vec<(usize, usize)> = units.iter().enumerate().filter_map(|(k, u)| Some((k, first_page(app, path, text, u)?))).collect();
    let (k, _) = starts.iter().rev().find(|(_, p)| *p <= page)?;
    let main = app.session.project().main().is_none_or(|m| m == path);
    (main || starts.iter().any(|(_, p)| *p > page)).then_some(*k)
}

/// A page of the PDF clicked once, or chosen with the keyboard (`point` is then `None`): in a
/// presentation shown formatted, the view goes to the page's slide (issue #66), the caret in its
/// title, its card (or its tile in the overview) brought into view; the keyboard stays in the
/// PDF; the overview shown from the source view (#114) does the same. Elsewhere (an article,
/// the source view) nothing happens: a double click or Ctrl+click goes to the source line.
pub(crate) fn from_pdf_page(app: &mut crate::App, page: usize, point: Option<(f32, f32)>) {
    let Some(path) = app.session.current().cloned() else { return };
    if !app.editor.formatted.shows(&path) && !app.editor.formatted.overview {
        return;
    }
    let text = app.editor.source.doc.buffer.text();
    if !text.contains("\\begin{frame}") {
        return;
    }
    let units = texcraft_latex::slides::units(&text);
    let Some(k) = slide_of_page(app, &path, &text, &units, (page, point)) else { return };
    let Some(u) = units.get(k) else { return };
    // The PDF stays on the page clicked, not on the slide's first page.
    app.editor.formatted.followed = Some((path, k));
    let at = texcraft_latex::slides::title_slot(&text, u.range.start).unwrap_or(u.range.start);
    let c = chars(&text, at).min(app.editor.source.doc.buffer.len_chars());
    app.editor.source.select(c, c);
    app.editor.formatted.editing.reveal = true;
    app.editor.formatted.overview_reveal = true;
    if point.is_none() {
        // From the keyboard, which stays on the page: the change in the editor is said.
        let said = tl!("The editor shows slide {n}.").replace("{n}", &number_of(&units, k).to_string());
        app.view.status = Some((said, false));
    }
}
