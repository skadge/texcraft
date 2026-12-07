//! The Tabular view of a `.bib` file (docs/design/bibliography-view.md, #98): its references as a
//! table (Key, Authors, Title, Year, Type, Cited), sorted by a column's header and filtered by the
//! search, and the selected one's details beside it, with where the project cites it. The keys the
//! project cites that no `.bib` file has end the table.
//!
//! It reads only (`bib.entries`): editing comes once retex-bib gives the entries' byte ranges
//! (retex #75). Show in Source goes to an entry's text, where it is edited.

use std::collections::HashSet;

use egui::{Align, Layout, RichText, Sense, Ui, vec2};
use serde_json::{Value, json};
use texcraft_engine::project::ProjectPath;

use crate::theme::Tokens;
use crate::{App, widgets};

/// Below this width the details take the table's place.
const SIDE_BY_SIDE: f32 = 760.0;
const DETAILS_WIDTH: f32 = 320.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Column {
    Key,
    Authors,
    Title,
    Year,
    Type,
    Cited,
}

const COLUMNS: [Column; 6] = [Column::Key, Column::Authors, Column::Title, Column::Year, Column::Type, Column::Cited];

impl Column {
    fn name(self) -> &'static str {
        match self {
            Column::Key => tl!("Key"),
            Column::Authors => tl!("Authors"),
            Column::Title => tl!("Title"),
            Column::Year => tl!("Year"),
            Column::Type => tl!("Type"),
            Column::Cited => tl!("Cited"),
        }
    }

    /// Its width; the title takes what is left.
    fn width(self) -> f32 {
        match self {
            Column::Key => 150.0,
            Column::Authors => 160.0,
            Column::Title => 0.0,
            Column::Year => 52.0,
            Column::Type => 100.0,
            Column::Cited => 56.0,
        }
    }
}

/// The view's state: the files shown as tables, and the table's search, sort and selection.
#[derive(Default)]
pub(crate) struct State {
    tabular: HashSet<ProjectPath>,
    query: String,
    /// The column sorted by and whether ascending; none: the file's order.
    sort: Option<(Column, bool)>,
    /// The selected reference: its key and line (two entries can share a key).
    selected: Option<(String, u64)>,
    /// The row to give the keyboard next frame.
    focus: Option<(String, u64)>,
    /// When narrow: the details shown instead of the table.
    details: bool,
    /// `bib.entries` for (file, revision, query).
    cache: Option<(ProjectPath, u64, String, Value)>,
}

impl State {
    pub(crate) fn shows(&self, path: &ProjectPath) -> bool {
        self.tabular.contains(path)
    }
}

/// Whether `path` has a Tabular view.
pub(crate) fn available(path: &ProjectPath) -> bool {
    path.extension() == "bib"
}

/// Shows `path` as a table or as its source.
pub(crate) fn switch(app: &mut App, path: &ProjectPath, on: bool) {
    if on {
        app.bib.tabular.insert(path.clone());
    } else {
        app.bib.tabular.remove(path);
        app.editor.focus = true;
    }
}

/// A row of the table.
struct Row {
    key: String,
    kind: String,
    line: u64,
    author: String,
    authors: String,
    title: String,
    year: String,
    cited: u64,
    places: Vec<(String, u64)>,
    /// What is wrong with it, as the row's name says it; drawn as a warning.
    problems: Vec<String>,
}

fn rows(v: &Value) -> Vec<Row> {
    let s = |r: &Value, k: &str| r[k].as_str().map(texcraft_latex::bib::readable).unwrap_or_default();
    v["references"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| Row {
            key: r["key"].as_str().unwrap_or_default().to_owned(),
            kind: r["type"].as_str().unwrap_or_default().to_owned(),
            line: r["line"].as_u64().unwrap_or(1),
            author: s(r, "author"),
            authors: s(r, "authors"),
            title: s(r, "title"),
            year: s(r, "year"),
            cited: r["cited"].as_u64().unwrap_or(0),
            places: places(&r["places"]),
            problems: problems(r),
        })
        .collect()
}

/// A reference's problems, in words.
fn problems(r: &Value) -> Vec<String> {
    let has = |p: &str| r["problems"].as_array().is_some_and(|ps| ps.iter().any(|x| x == p));
    let mut out = Vec::new();
    if has("duplicate_key") {
        out.push(tl!("its key is used twice").to_owned());
    }
    if has("syntax_error") {
        let said = r["error"].as_str().unwrap_or_default();
        out.push(crate::i18n::fill(tl!("it cannot be read to its end: {error}"), &[("error", said)]));
    }
    out
}

fn places(v: &Value) -> Vec<(String, u64)> {
    v.as_array().into_iter().flatten().map(|p| (p["path"].as_str().unwrap_or_default().to_owned(), p["line"].as_u64().unwrap_or(1))).collect()
}

/// A type as the table shows it (`inproceedings`: In Proceedings).
fn kind_name(kind: &str) -> String {
    let known = match kind {
        "article" => tl!("Article"),
        "book" => tl!("Book"),
        "booklet" => tl!("Booklet"),
        "inbook" => tl!("In Book"),
        "incollection" => tl!("In Collection"),
        "inproceedings" | "conference" => tl!("In Proceedings"),
        "manual" => tl!("Manual"),
        "mastersthesis" => tl!("Master's Thesis"),
        "phdthesis" => tl!("PhD Thesis"),
        "thesis" => tl!("Thesis"),
        "misc" => tl!("Misc"),
        "online" => tl!("Online"),
        "proceedings" => tl!("Proceedings"),
        "techreport" | "report" => tl!("Report"),
        "unpublished" => tl!("Unpublished"),
        other => return other.to_owned(),
    };
    known.to_owned()
}

fn sort_rows(list: &mut [Row], sort: Option<(Column, bool)>) {
    let Some((column, ascending)) = sort else { return };
    list.sort_by(|a, b| {
        let o = match column {
            Column::Key => a.key.to_lowercase().cmp(&b.key.to_lowercase()),
            Column::Authors => a.authors.to_lowercase().cmp(&b.authors.to_lowercase()),
            Column::Title => a.title.to_lowercase().cmp(&b.title.to_lowercase()),
            Column::Year => a.year.cmp(&b.year),
            Column::Type => kind_name(&a.kind).cmp(&kind_name(&b.kind)),
            Column::Cited => a.cited.cmp(&b.cited),
        };
        if ascending { o } else { o.reverse() }
    });
}

/// The file's references, through `bib.entries`, read again when the project or the search
/// changes.
fn entries(app: &mut App, path: &ProjectPath) -> Value {
    let revision = app.session.revision();
    let query = app.bib.query.trim().to_owned();
    if let Some((p, r, q, v)) = &app.bib.cache
        && p == path
        && *r == revision
        && *q == query
    {
        return v.clone();
    }
    let v = app.session.execute("bib.entries", &json!({"path": path.as_str(), "query": query})).unwrap_or_default();
    app.bib.cache = Some((path.clone(), revision, query, v.clone()));
    v
}

pub(crate) fn show(app: &mut App, ui: &mut Ui, path: &ProjectPath) {
    let t = app.tokens;
    let v = entries(app, path);
    let mut list = rows(&v);
    sort_rows(&mut list, app.bib.sort);
    let missing: Vec<(String, Vec<(String, u64)>)> =
        v["missing"].as_array().into_iter().flatten().map(|m| (m["key"].as_str().unwrap_or_default().to_owned(), places(&m["places"]))).collect();
    if app.bib.selected.as_ref().is_some_and(|(k, l)| !list.iter().any(|r| &r.key == k && r.line == *l)) {
        app.bib.selected = None;
        app.bib.details = false;
    }
    let mut act = None;
    search_row(app, ui, &t, &v, &list);
    widgets::hairline(ui, &t);
    let wide = ui.available_width() >= SIDE_BY_SIDE;
    let selected = app.bib.selected.clone().and_then(|(k, l)| list.iter().position(|r| r.key == k && r.line == l));
    if !wide
        && app.bib.details
        && let Some(i) = selected
    {
        details(app, ui, &t, path, &list[i], true, &mut act);
    } else if wide {
        let height = ui.available_height();
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let table_width = ui.available_width() - DETAILS_WIDTH;
            ui.allocate_ui_with_layout(vec2(table_width, height), Layout::top_down(Align::Min), |ui| {
                table(app, ui, &t, &list, &missing, table_width, &mut act);
            });
            let (line, _) = ui.allocate_exact_size(vec2(1.0, height), Sense::hover());
            ui.painter().rect_filled(line, 0.0, t.separator);
            ui.allocate_ui_with_layout(vec2(DETAILS_WIDTH - 1.0, height), Layout::top_down(Align::Min), |ui| match selected {
                Some(i) => details(app, ui, &t, path, &list[i], false, &mut act),
                None => {
                    ui.add_space(4.0 * t.unit);
                    widgets::panel_empty(ui, &t, tl!("No reference selected"), Some(tl!("Choose a reference to see its details.")));
                }
            });
        });
    } else {
        let width = ui.available_width();
        table(app, ui, &t, &list, &missing, width, &mut act);
    }
    apply(app, path, act);
}

/// What the view was asked to do this frame.
enum Act {
    Select(String, u64),
    Sort(Column),
    Open(String, u64),
    ToSource(u64),
    Back,
    Copy(String),
}

fn apply(app: &mut App, path: &ProjectPath, act: Option<Act>) {
    match act {
        Some(Act::Select(key, line)) => {
            app.bib.selected = Some((key, line));
            app.bib.details = true;
        }
        Some(Act::Sort(c)) => {
            app.bib.sort = match app.bib.sort {
                Some((s, true)) if s == c => Some((c, false)),
                Some((s, false)) if s == c => None,
                _ => Some((c, true)),
            };
        }
        Some(Act::Open(file, line)) => {
            if let Ok(p) = ProjectPath::new(&file)
                && app.run("file.open", json!({"path": file})).is_some()
            {
                app.view.goto = Some((p, u32::try_from(line).unwrap_or(1)));
                app.editor.focus = true;
            }
        }
        Some(Act::ToSource(line)) => {
            switch(app, path, false);
            app.view.goto = Some((path.clone(), u32::try_from(line).unwrap_or(1)));
        }
        Some(Act::Back) => {
            app.bib.details = false;
            app.bib.focus = app.bib.selected.clone();
        }
        Some(Act::Copy(key)) => {
            app.ctx.copy_text(format!("\\cite{{{key}}}"));
            app.view.status = Some((tl!("Copied \\cite{{key}}.").replace("{key}", &key), false));
        }
        None => {}
    }
}

/// The search field, and what the file holds in words.
fn search_row(app: &mut App, ui: &mut Ui, t: &Tokens, v: &Value, list: &[Row]) {
    ui.allocate_ui_with_layout(vec2(ui.available_width(), t.toolbar_height + t.unit), Layout::left_to_right(Align::Center), |ui| {
        ui.add_space(2.0 * t.unit);
        let field = egui::TextEdit::singleline(&mut app.bib.query).id(egui::Id::unique("texcraft-bib-search")).hint_text(tl!("Search references"));
        let r = ui.add(field.desired_width(260.0));
        let _ = r.accessible_name(tl!("Search references"));
        let total = v["total"].as_u64().unwrap_or(0);
        let cited = v["cited"].as_u64().unwrap_or(0);
        let problems = list.iter().filter(|r| !r.problems.is_empty()).count() + v["missing"].as_array().map_or(0, Vec::len);
        let mut words = crate::i18n::trn(total as usize, "{n} reference", "{n} references");
        words.push_str(" · ");
        words.push_str(&crate::i18n::trn(cited as usize, "{n} cited", "{n} cited"));
        if problems > 0 {
            words.push_str(" · ");
            words.push_str(&crate::i18n::trn(problems, "{n} problem", "{n} problems"));
        }
        if !app.bib.query.trim().is_empty() {
            words = crate::i18n::trn(list.len(), "{n} found", "{n} found") + " · " + &words;
        }
        widgets::right_aligned(ui, "bib-summary", |ui| {
            let said = ui.label(RichText::new(&words).font(t.small()).color(t.text_muted));
            crate::status::announce(ui, &said, &words);
            ui.add_space(3.0 * t.unit);
        });
    });
}

/// The columns that fit `width`, least needed left out first (Type, then Cited, Authors and Year):
/// Key and Title always show.
fn columns(width: f32) -> Vec<Column> {
    let mut shown = COLUMNS.to_vec();
    for drop in [Column::Type, Column::Cited, Column::Authors, Column::Year] {
        let fixed: f32 = shown.iter().map(|c| c.width() + GAP).sum::<f32>() + GAP;
        if width - fixed >= MIN_TITLE {
            break;
        }
        shown.retain(|c| *c != drop);
    }
    shown
}

const GAP: f32 = 12.0;
const MIN_TITLE: f32 = 160.0;

/// The cells' places in a row `width` wide, in the columns' order.
fn cells(left: f32, width: f32) -> Vec<(Column, f32, f32)> {
    let shown = columns(width);
    let fixed: f32 = shown.iter().map(|c| c.width() + GAP).sum::<f32>() + GAP;
    let title = (width - fixed).max(MIN_TITLE);
    let mut x = left + GAP;
    shown
        .iter()
        .map(|&c| {
            let w = if c == Column::Title { title } else { c.width() };
            let cell = (c, x, w);
            x += w + GAP;
            cell
        })
        .collect()
}

/// One line of text in `w`, cut with an ellipsis.
fn cell_text(ui: &Ui, text: &str, font: egui::FontId, color: egui::Color32, w: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::single_section(text.to_owned(), egui::TextFormat::simple(font, color));
    job.wrap = egui::text::TextWrapping::truncate_at_width(w);
    ui.fonts_mut(|f| f.layout_job(job))
}

fn table(app: &mut App, ui: &mut Ui, t: &Tokens, list: &[Row], missing: &[(String, Vec<(String, u64)>)], width: f32, act: &mut Option<Act>) {
    // The header: each column's name sorts by it.
    let (header, _) = ui.allocate_exact_size(vec2(width, t.row_height + t.unit), Sense::hover());
    for (c, x, w) in cells(header.left(), width) {
        let rect = egui::Rect::from_min_size(egui::pos2(x - 4.0, header.top()), vec2(w + 8.0, header.height()));
        let r = ui.interact(rect, ui.scope_id().with(("bib-sort", c.name())), Sense::click());
        let sorted = app.bib.sort.filter(|(s, _)| *s == c).map(|(_, up)| up);
        let state = match sorted {
            Some(true) => tl!("sorted ascending"),
            Some(false) => tl!("sorted descending"),
            None => "",
        };
        let name = if state.is_empty() {
            tl!("Sort by {column}").replace("{column}", c.name())
        } else {
            format!("{} ({state})", tl!("Sort by {column}").replace("{column}", c.name()))
        };
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
        if r.hovered() {
            ui.painter().rect_filled(rect, t.corner(), t.hover);
        }
        let g = cell_text(ui, c.name(), t.small(), if sorted.is_some() { t.text } else { t.text_muted }, w - 14.0);
        let y = header.center().y - g.size().y / 2.0;
        let gw = g.size().x;
        ui.painter().galley(egui::pos2(x, y), g, t.text);
        if let Some(up) = sorted {
            let icon = egui::Rect::from_center_size(egui::pos2(x + gw + 8.0, header.center().y), vec2(12.0, 12.0));
            crate::icons::paint(ui, icon, if up { "chevron-up" } else { "chevron-down" }, 12.0, t.text_muted);
        }
        widgets::focus_ring(ui, t, &r, rect, t.corner());
        if r.clicked() {
            *act = Some(Act::Sort(c));
        }
    }
    ui.painter().hline(header.x_range(), header.bottom(), egui::Stroke::new(1.0, t.separator));
    if list.is_empty() && missing.is_empty() {
        ui.add_space(4.0 * t.unit);
        if app.bib.query.trim().is_empty() {
            widgets::panel_empty(ui, t, tl!("No references"), Some(tl!("This file has no entries yet. Write one in Source.")));
        } else {
            widgets::panel_empty(ui, t, tl!("No reference matches"), None);
        }
        return;
    }
    let focus = app.bib.focus.take();
    let row_height = t.row_height + t.unit;
    egui::ScrollArea::vertical().id_salt("bib-table").auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (i, row) in list.iter().enumerate() {
            let (rect, r) = ui.allocate_exact_size(vec2(width, row_height), Sense::click());
            let selected = app.bib.selected.as_ref().is_some_and(|(k, l)| *k == row.key && *l == row.line);
            let mut name = format!("{}, {}, {}, {}, {}", row.key, row.authors, row.title, row.year, kind_name(&row.kind));
            name.push_str(", ");
            name.push_str(&crate::i18n::trn(row.cited as usize, "cited {n} time", "cited {n} times"));
            for problem in &row.problems {
                name.push_str(", ");
                name.push_str(problem);
            }
            r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Row, true, selected, &name));
            if focus.as_ref().is_some_and(|(k, l)| *k == row.key && *l == row.line) {
                r.request_focus();
                r.scroll_to_me(None);
            }
            let fill = if selected {
                Some(t.selection)
            } else if r.hovered() {
                Some(t.hover)
            } else {
                None
            };
            if let Some(fill) = fill {
                ui.painter().rect_filled(rect, 0.0, fill);
            }
            for (c, x, w) in cells(rect.left(), width) {
                let (text, color) = match c {
                    Column::Key => (row.key.clone(), if row.problems.is_empty() { t.text } else { t.warning }),
                    Column::Authors => (row.authors.clone(), t.text),
                    Column::Title => (row.title.clone(), t.text),
                    Column::Year => (row.year.clone(), t.text),
                    Column::Type => (kind_name(&row.kind), t.text_muted),
                    Column::Cited => (row.cited.to_string(), if row.cited == 0 { t.text_muted } else { t.text }),
                };
                let mut x = x;
                let mut w = w;
                if c == Column::Key && !row.problems.is_empty() {
                    let icon = egui::Rect::from_min_size(egui::pos2(x, rect.center().y - 7.0), vec2(14.0, 14.0));
                    crate::icons::paint(ui, icon, "triangle-exclamation-point", 14.0, t.warning);
                    x += 18.0;
                    w -= 18.0;
                }
                let font = if c == Column::Key { t.code_font() } else { t.body() };
                let g = cell_text(ui, &text, font, color, w);
                let y = rect.center().y - g.size().y / 2.0;
                ui.painter().galley(egui::pos2(x, y), g, color);
            }
            widgets::focus_ring(ui, t, &r, rect.shrink(1.0), 0.0);
            if r.clicked() {
                *act = Some(Act::Select(row.key.clone(), row.line));
                app.bib.details = false;
            }
            // Up and Down move through the rows; Enter opens its details.
            if r.has_focus() {
                let (up, down, enter) = ui.input_mut(|inp| {
                    (
                        inp.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
                        inp.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
                        inp.consume_key(egui::Modifiers::NONE, egui::Key::Enter),
                    )
                });
                let to = if up {
                    i.checked_sub(1)
                } else if down {
                    Some(i + 1).filter(|j| *j < list.len())
                } else {
                    None
                };
                if let Some(j) = to {
                    let next = &list[j];
                    app.bib.focus = Some((next.key.clone(), next.line));
                    *act = Some(Act::Select(next.key.clone(), next.line));
                    app.bib.details = false;
                } else if enter {
                    *act = Some(Act::Select(row.key.clone(), row.line));
                }
            }
        }
        // The keys cited that no .bib file of the project has.
        for (key, at) in missing {
            let (rect, r) = ui.allocate_exact_size(vec2(width, row_height), Sense::click());
            let first = at.first().cloned();
            let place = first.as_ref().map(|(p, l)| format!("{p}:{l}")).unwrap_or_default();
            let words = tl!("cited in {place}, in no .bib file of the project").replace("{place}", &place);
            let name = format!("{key}, {words}");
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
            if r.hovered() {
                ui.painter().rect_filled(rect, 0.0, t.hover);
            }
            let left = rect.left() + 12.0;
            let icon = egui::Rect::from_min_size(egui::pos2(left, rect.center().y - 7.0), vec2(14.0, 14.0));
            crate::icons::paint(ui, icon, "triangle-exclamation-point", 14.0, t.warning);
            let g = cell_text(ui, key, t.code_font(), t.warning, Column::Key.width() - 18.0);
            let gy = rect.center().y - g.size().y / 2.0;
            ui.painter().galley(egui::pos2(left + 18.0, gy), g, t.warning);
            let g = cell_text(ui, &words, t.body(), t.text_muted, width - Column::Key.width() - 36.0);
            ui.painter().galley(egui::pos2(left + Column::Key.width() + 12.0, gy), g, t.text_muted);
            widgets::focus_ring(ui, t, &r, rect.shrink(1.0), 0.0);
            if r.clicked()
                && let Some((p, l)) = first
            {
                *act = Some(Act::Open(p, l));
            }
        }
    });
}

fn details(app: &mut App, ui: &mut Ui, t: &Tokens, _path: &ProjectPath, row: &Row, narrow: bool, act: &mut Option<Act>) {
    egui::ScrollArea::vertical().id_salt("bib-details").auto_shrink([false, false]).show(ui, |ui| {
        egui::Frame::new().inner_margin(egui::Margin::same((3.0 * t.unit) as i8)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            if narrow && widgets::framed_button(ui, t, Some("arrow-left"), tl!("Back"), tl!("Back to the references"), true).clicked() {
                *act = Some(Act::Back);
            }
            ui.label(RichText::new(kind_name(&row.kind)).font(t.small()).color(t.text_muted));
            let title = if row.title.is_empty() { row.key.clone() } else { row.title.clone() };
            ui.add(egui::Label::new(RichText::new(title).font(t.title())).wrap());
            ui.add_space(t.unit);
            egui::Grid::new("bib-fields").num_columns(2).spacing(vec2(3.0 * t.unit, t.unit)).show(ui, |ui| {
                for (name, value) in [(tl!("Key"), &row.key), (tl!("Author"), &row.author), (tl!("Year"), &row.year)] {
                    if value.is_empty() {
                        continue;
                    }
                    ui.label(RichText::new(name).color(t.text_muted));
                    ui.add(egui::Label::new(value.as_str()).wrap().selectable(true));
                    ui.end_row();
                }
            });
            ui.add_space(2.0 * t.unit);
            ui.horizontal_wrapped(|ui| {
                if widgets::framed_button(ui, t, Some("code"), tl!("Show in Source"), tl!("Show in Source"), true).clicked() {
                    *act = Some(Act::ToSource(row.line));
                }
                if widgets::framed_button(ui, t, Some("copy"), tl!("Copy Citation"), tl!("Copy Citation"), true).clicked() {
                    *act = Some(Act::Copy(row.key.clone()));
                }
            });
            ui.label(
                RichText::new(tl!("Its other fields, and editing it, are in Source for now: this view will edit them in a later version."))
                    .font(t.small())
                    .color(t.text_muted),
            );
            ui.add_space(3.0 * t.unit);
            ui.label(RichText::new(tl!("Cited in")).font(t.strong()));
            if row.places.is_empty() {
                ui.label(RichText::new(tl!("Nothing in the project cites it.")).color(t.text_muted));
            }
            for (file, line) in &row.places {
                let shown = format!("{file}:{line}");
                if ui.link(&shown).on_hover_text(tl!("Open there")).clicked() {
                    *act = Some(Act::Open(file.clone(), *line));
                }
            }
        });
    });
    let _ = app;
}
