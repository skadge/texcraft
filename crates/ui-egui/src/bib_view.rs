//! The Tabular view of a `.bib` file (docs/design/bibliography-view.md, #98): its references as a
//! table (Key, Authors, Title, Year, Type, Cited), sorted by a column's header and filtered by the
//! search, and the selected one's details below it, with where the project cites it (a divider
//! between them sets their heights). The keys the project cites that no `.bib` file has end the
//! table.
//!
//! The details are a form: the type, the key (renamed with its citations) and the fields, each as
//! written, a change written when its box loses the keyboard; New Reference, Duplicate, Delete and
//! pasted BibTeX text add and remove references. Every change is a `bib.*` command, one edit of the
//! file that Undo takes back.

use std::collections::HashSet;

use egui::{Align, Layout, RichText, Sense, Ui, vec2};
use serde_json::{Value, json};
use texcraft_engine::project::ProjectPath;

use crate::theme::Tokens;
use crate::{App, widgets};

/// The least height the table keeps above the form: its header and three rows.
fn min_table(t: &Tokens) -> f32 {
    4.0 * (t.row_height + t.unit)
}

/// The least height the form keeps below the table.
fn min_form(t: &Tokens) -> f32 {
    45.0 * t.unit
}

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
    /// When too short for both: the details shown instead of the table.
    details: bool,
    /// The table's height and selection last drawn: when either changes, the selected row is
    /// scrolled into view.
    table_seen: Option<(f32, Option<(String, u64)>)>,
    /// `bib.entries` for (file, revision, query).
    cache: Option<(ProjectPath, u64, String, Value)>,
    /// What is typed in the box that has the keyboard, until it is written.
    draft: Option<Draft>,
    /// The box to give the keyboard next frame.
    focus_box: Option<egui::Id>,
    /// The name typed in Add a Field.
    new_field: String,
    /// Give the search the keyboard next frame (Find in the table).
    focus_search: bool,
}

/// What a box of the form edits.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Target {
    Key,
    Field(String),
    /// An author or editor list, one name per line.
    Names(String),
}

/// A box's text while it has the keyboard.
#[derive(Clone, Debug)]
struct Draft {
    id: egui::Id,
    key: String,
    line: u64,
    target: Target,
    original: String,
    text: String,
    /// Drawn this frame; a draft whose box went (another reference chosen) is written.
    seen: bool,
}

/// The id of a box of the form.
fn box_id(key: &str, line: u64, target: &Target) -> egui::Id {
    egui::Id::unique(("texcraft-bib-box", key, line, format!("{target:?}")))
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
    authors: String,
    title: String,
    year: String,
    cited: u64,
    places: Vec<(String, u64)>,
    /// What is wrong with it, as the row's name says it; drawn as a warning.
    problems: Vec<String>,
    /// Its fields, as written.
    fields: Vec<FieldRow>,
    /// The fields its type needs, each a list of alternatives.
    required: Vec<Vec<String>>,
    /// Its type's other usual fields.
    optional: Vec<String>,
    /// It can be read to its end, so edited.
    editable: bool,
}

struct FieldRow {
    name: String,
    value: String,
    read: String,
}

impl Row {
    fn field(&self, name: &str) -> Option<&FieldRow> {
        self.fields.iter().rev().find(|f| f.name.eq_ignore_ascii_case(name))
    }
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
            authors: s(r, "authors"),
            title: s(r, "title"),
            year: s(r, "year"),
            cited: r["cited"].as_u64().unwrap_or(0),
            places: places(&r["places"]),
            problems: problems(r),
            fields: r["fields"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|f| FieldRow {
                    name: f["name"].as_str().unwrap_or_default().to_owned(),
                    value: f["value"].as_str().unwrap_or_default().to_owned(),
                    read: f["read"].as_str().unwrap_or_default().to_owned(),
                })
                .collect(),
            required: r["required"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|alts| alts.as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect())
                .collect(),
            optional: strings(&r["optional"]),
            editable: r["error"].is_null(),
        })
        .collect()
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect()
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
    let mut act = Vec::new();
    if let Some(d) = &mut app.bib.draft {
        d.seen = false;
    }
    // BibTeX text pasted while no box has the keyboard adds its entries.
    if !ui.ctx().egui_wants_keyboard_input() {
        let pasted = ui.input_mut(|i| {
            let at = i.events.iter().position(|e| matches!(e, egui::Event::Paste(s) if s.contains('@')))?;
            match i.events.remove(at) {
                egui::Event::Paste(text) => Some(text),
                _ => None,
            }
        });
        if let Some(text) = pasted {
            act.push(Act::Paste(text));
        }
    }
    // The table above the form (#102), a divider between them, when the pane has the height for
    // both; else one at a time, the form with Back.
    let height = ui.available_height();
    let stacked = height >= min_table(&t) + min_form(&t);
    let selected = app.bib.selected.clone().and_then(|(k, l)| list.iter().position(|r| r.key == k && r.line == l));
    if !stacked
        && app.bib.details
        && let Some(i) = selected
    {
        details(app, ui, &t, path, &list[i], true, &mut act);
    } else if stacked {
        // egui keeps the divider's place, as it does the other panes' (and across sessions).
        egui::Panel::top("bib-table")
            .resizable(true)
            .default_size(height * 0.45)
            .min_size(min_table(&t))
            .max_size(height - min_form(&t))
            .frame(egui::Frame::new())
            .show(ui, |ui| {
                let width = ui.available_width();
                table(app, ui, &t, &list, &missing, width, &mut act);
            });
        widgets::name_splitter(ui, "bib-table", tl!("Resize the references and the details"));
        egui::CentralPanel::default().frame(egui::Frame::new()).show(ui, |ui| {
            widgets::hairline(ui, &t);
            match selected {
                Some(i) => details(app, ui, &t, path, &list[i], false, &mut act),
                None => {
                    ui.add_space(4.0 * t.unit);
                    widgets::panel_empty(ui, &t, tl!("No reference selected"), Some(tl!("Choose a reference to see its details.")));
                }
            }
        });
    } else {
        let width = ui.available_width();
        table(app, ui, &t, &list, &missing, width, &mut act);
    }
    // The box being edited went (another reference chosen, the details closed): its text is kept.
    if app.bib.draft.as_ref().is_some_and(|d| !d.seen)
        && let Some(d) = app.bib.draft.take()
    {
        commit(d, &mut act);
    }
    for a in act {
        apply(app, path, a);
    }
}

/// Writes a draft that changed.
fn commit(d: Draft, act: &mut Vec<Act>) {
    if d.text != d.original {
        act.push(Act::Commit(d));
    }
}

/// What the view was asked to do this frame.
enum Act {
    Select(String, u64),
    Sort(Column),
    Open(String, u64),
    ToSource(u64),
    Back,
    Copy(String),
    /// A box's text, written.
    Commit(Draft),
    SetType(String, u64, String),
    AddField(String, u64, String),
    RemoveField(String, u64, String),
    New(String),
    Duplicate(String, u64),
    Delete(String, u64),
    Paste(String),
    /// The toolbar's Regenerate Keys.
    Regenerate,
    /// The toolbar's Add from DOI or arXiv, and New Reference's.
    AddFrom,
}

/// Runs a `bib.*` command on the file; its result, or `None` with its error on the status line.
fn run(app: &mut App, path: &ProjectPath, id: &str, mut params: Value) -> Option<Value> {
    params["path"] = json!(path.as_str());
    app.run(id, params)
}

/// Selects a reference a command added or renamed (`{key, line}`), its details shown.
fn select_result(app: &mut App, v: &Value) -> Option<(String, u64)> {
    let key = v["key"].as_str()?.to_owned();
    let line = v["line"].as_u64()?;
    app.bib.selected = Some((key.clone(), line));
    app.bib.details = true;
    Some((key, line))
}

/// Shows a reference a tool asked for: selected with its details in the table, the caret on it
/// in Source.
pub(crate) fn select(app: &mut App, path: &ProjectPath, key: String, line: u64) {
    if app.bib.shows(path) {
        app.bib.selected = Some((key, line));
        app.bib.details = true;
    } else {
        app.view.goto = Some((path.clone(), u32::try_from(line).unwrap_or(1)));
        app.editor.focus = true;
    }
}

/// In Source, the reference the caret is in (or after): its key and line. The tools act on it as
/// the table's on its selected one.
fn at_caret(app: &mut App, path: &ProjectPath) -> Option<(String, u64)> {
    let caret = crate::suggest::to_source(app, path, app.editor.source.caret());
    let text = app.session.project().text(path).ok()?;
    let line = text.chars().take(caret).filter(|c| *c == '\n').count() as u64 + 1;
    let v = app.session.execute("bib.entries", &json!({"path": path.as_str()})).ok()?;
    v["references"]
        .as_array()?
        .iter()
        .filter_map(|r| Some((r["key"].as_str()?.to_owned(), r["line"].as_u64()?)))
        .filter(|(_, l)| *l <= line)
        .max_by_key(|(_, l)| *l)
}

/// The reference a tool acts on, or adds after: the selected one in the table, the caret's in
/// Source.
fn current(app: &mut App, path: &ProjectPath) -> Option<(String, u64)> {
    if app.bib.shows(path) { app.bib.selected.clone() } else { at_caret(app, path) }
}

fn say(app: &mut App, text: String) {
    app.view.status = Some((text, false));
}

fn apply(app: &mut App, path: &ProjectPath, act: Act) {
    match act {
        Act::Commit(d) => {
            let value = match &d.target {
                Target::Names(_) => texcraft_latex::bib::join_names(&d.text),
                _ => d.text.clone(),
            };
            match &d.target {
                Target::Key => {
                    let to = value.trim().to_owned();
                    if let Some(v) = run(app, path, "bib.rename", json!({"key": d.key, "line": d.line, "to": to})) {
                        let n = v["citations"].as_u64().unwrap_or(0) as usize;
                        select_result(app, &v);
                        let words = crate::i18n::trn(n, "Renamed to {key}, with {n} citation.", "Renamed to {key}, with {n} citations.");
                        say(app, words.replace("{key}", &to));
                    }
                }
                Target::Field(name) | Target::Names(name) => {
                    run(app, path, "bib.set_field", json!({"key": d.key, "line": d.line, "field": name, "value": value}));
                }
            }
        }
        Act::SetType(key, line, ty) => {
            run(app, path, "bib.set_type", json!({"key": key, "line": line, "type": ty}));
        }
        Act::AddField(key, line, name) => {
            let name = name.trim().to_lowercase();
            if run(app, path, "bib.set_field", json!({"key": key, "line": line, "field": name, "value": ""})).is_some() {
                let target = if matches!(name.as_str(), "author" | "editor") { Target::Names(name) } else { Target::Field(name) };
                app.bib.focus_box = Some(box_id(&key, line, &target));
                app.bib.new_field.clear();
            }
        }
        Act::RemoveField(key, line, name) => {
            if run(app, path, "bib.set_field", json!({"key": key, "line": line, "field": name, "value": null})).is_some() {
                say(app, tl!("Removed the field {name}.").replace("{name}", &name));
            }
        }
        Act::New(ty) => {
            let after = current(app, path).map(|(k, l)| json!({"key": k, "line": l}));
            let Some(v) = run(app, path, "bib.add", json!({"type": ty, "after": after})) else { return };
            let (Some(key), Some(line)) = (v["key"].as_str().map(str::to_owned), v["line"].as_u64()) else { return };
            if app.bib.shows(path) {
                select_result(app, &v);
                app.bib.focus_box = Some(box_id(&key, line, &Target::Key));
            } else {
                select(app, path, key.clone(), line);
            }
            say(app, tl!("Added {key}: give it its key and fields.").replace("{key}", &key));
        }
        Act::Duplicate(key, line) => {
            if let Some(v) = run(app, path, "bib.duplicate", json!({"key": key, "line": line}))
                && let Some((new, line)) = select_result(app, &v)
            {
                app.bib.focus_box = Some(box_id(&new, line, &Target::Key));
                say(app, tl!("Duplicated as {key}.").replace("{key}", &new));
            }
        }
        Act::Delete(key, line) => {
            if run(app, path, "bib.remove", json!({"key": key, "line": line})).is_some() {
                app.bib.selected = None;
                app.bib.details = false;
                say(app, tl!("Deleted {key}. Undo brings it back.").replace("{key}", &key));
            }
        }
        Act::Paste(text) => {
            let after = app.bib.selected.clone().map(|(k, l)| json!({"key": k, "line": l}));
            if let Some(v) = run(app, path, "bib.paste", json!({"text": text, "after": after})) {
                let added = v["added"].as_array().cloned().unwrap_or_default();
                if let Some(first) = added.first()
                    && select_result(app, first).is_some()
                {
                    app.bib.details = false;
                    app.bib.focus = app.bib.selected.clone();
                }
                say(app, crate::i18n::trn(added.len(), "Added {n} reference.", "Added {n} references."));
            }
        }
        Act::Select(key, line) => {
            app.bib.selected = Some((key, line));
            app.bib.details = true;
        }
        Act::Sort(c) => {
            app.bib.sort = match app.bib.sort {
                Some((s, true)) if s == c => Some((c, false)),
                Some((s, false)) if s == c => None,
                _ => Some((c, true)),
            };
        }
        Act::Open(file, line) => {
            if let Ok(p) = ProjectPath::new(&file)
                && app.run("file.open", json!({"path": file})).is_some()
            {
                app.view.goto = Some((p, u32::try_from(line).unwrap_or(1)));
                app.editor.focus = true;
            }
        }
        Act::ToSource(line) => {
            switch(app, path, false);
            app.view.goto = Some((path.clone(), u32::try_from(line).unwrap_or(1)));
        }
        Act::Back => {
            app.bib.details = false;
            app.bib.focus = app.bib.selected.clone();
        }
        Act::Regenerate => {
            let selected = current(app, path).map(|(k, _)| k);
            crate::bib_tools::open_regenerate(app, path, selected);
        }
        Act::AddFrom => {
            let after = current(app, path);
            crate::bib_tools::open_add(app, path, after);
        }
        Act::Copy(key) => {
            app.ctx.copy_text(format!("\\cite{{{key}}}"));
            app.view.status = Some((tl!("Copied \\cite{{key}}.").replace("{key}", &key), false));
        }
    }
}

/// The width the tools take in the toolbar, with the narrowest search after them.
pub(crate) fn tools_width(t: &Tokens) -> f32 {
    let button = t.toolbar_height - 2.0 * t.unit + 2.0;
    2.0 * t.unit + 3.0 + 3.0 * button + MIN_SEARCH + 2.0 * t.unit
}

/// The search's narrowest and widest.
const MIN_SEARCH: f32 = 120.0;
const MAX_SEARCH: f32 = 260.0;

/// The toolbar of a `.bib` file after its views' switch (#113), in Source as in Tabular: New
/// Reference (a menu of types), Add from DOI or arXiv and Regenerate Keys, which act on the
/// selected reference in the table and on the caret's in Source; at the end, the table's search
/// and what the file holds, or in Source Find and Replace. Returns an editor command to run.
pub(crate) fn tools(app: &mut App, ui: &mut Ui, path: &ProjectPath, tabular: bool) -> Option<&'static str> {
    let t = app.tokens;
    let mut act = None;
    let mut chosen = None;
    crate::editor::divider(ui, &t);
    let r = widgets::icon_button(ui, &t, "plus", tl!("New Reference"), true);
    widgets::keyboard_menu(ui, &r);
    egui::Popup::menu(&r).show(|ui| {
        ui.set_min_width(180.0);
        let biblatex = entries(app, path)["dialect"] == "biblatex";
        for ty in new_types(biblatex) {
            if ui.button(kind_name(ty)).clicked() {
                act = Some(Act::New((*ty).to_owned()));
                ui.close();
            }
        }
        ui.separator();
        if ui.button(tl!("From DOI or arXiv…")).clicked() {
            act = Some(Act::AddFrom);
            ui.close();
        }
    });
    if widgets::icon_button(ui, &t, "download", tl!("Add from DOI or arXiv…"), true).clicked() {
        act = Some(Act::AddFrom);
    }
    if widgets::icon_button(ui, &t, "refresh-cw", tl!("Regenerate Keys…"), true).clicked() {
        act = Some(Act::Regenerate);
    }
    if tabular {
        search(app, ui, &t, path);
    } else {
        widgets::right_aligned(ui, "bib-tools-end", |ui| {
            if widgets::icon_button(ui, &t, "search", tl!("Find and replace"), true).clicked() {
                chosen = Some("edit.replace");
            }
            ui.add_space(2.0 * t.unit);
        });
    }
    if let Some(a) = act {
        apply(app, path, a);
    }
    chosen
}

/// At the toolbar's end in the table: what the file holds in words, and the search, as wide as
/// the row has room for. When it has not, the words go first, to the search's tooltip, and the
/// search narrows.
fn search(app: &mut App, ui: &mut Ui, t: &Tokens, path: &ProjectPath) {
    let v = entries(app, path);
    let list = rows(&v);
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
    // The field's frame is drawn around its text's width.
    let frame = 2.0 * ui.spacing().button_padding.x + 2.0 * t.unit;
    let room = ui.max_rect().right() - ui.cursor().left() - 4.0 * t.unit - frame;
    let words_width = ui.painter().layout_no_wrap(words.clone(), t.small(), t.text_muted).size().x + 3.0 * t.unit;
    let with_words = room - words_width >= MIN_SEARCH;
    let width = if with_words { room - words_width } else { room }.clamp(MIN_SEARCH.min(room).max(4.0 * t.unit), MAX_SEARCH);
    widgets::right_aligned(ui, "bib-search", |ui| {
        if with_words {
            let said = ui.label(RichText::new(&words).font(t.small()).color(t.text_muted));
            crate::status::announce(ui, &said, &words);
            ui.add_space(3.0 * t.unit);
        }
        let field = egui::TextEdit::singleline(&mut app.bib.query).id(egui::Id::unique("texcraft-bib-search")).hint_text(tl!("Search references"));
        let mut r = ui.add(field.desired_width(width));
        if !with_words {
            r = r.on_hover_text(&words);
        }
        if std::mem::take(&mut app.bib.focus_search) {
            r.request_focus();
        }
        let _ = r.accessible_name(tl!("Search references"));
        ui.add_space(2.0 * t.unit);
    });
}

/// The types most references have, most used first: the type picker lists those its dialect has
/// before the others (#104).
const COMMON_TYPES: [&str; 10] =
    ["article", "inproceedings", "book", "incollection", "phdthesis", "mastersthesis", "techreport", "misc", "online", "unpublished"];

/// An entry of the type picker: a type and its name as shown.
type TypeChoice = (&'static str, String);

/// The type picker's entries: the dialect's common types, then its other types by name. A name two types share (In Proceedings: `inproceedings` and
/// `conference`) says which type it is.
fn type_choices(dialect: texcraft_latex::bib::types::Dialect) -> (Vec<TypeChoice>, Vec<TypeChoice>) {
    let all = texcraft_latex::bib::types::entry_types(dialect);
    let shown = |name: &str| {
        let words = kind_name(name);
        if all.iter().filter(|t| kind_name(t.name) == words).count() > 1 { format!("{words} ({name})") } else { words }
    };
    let common = COMMON_TYPES.iter().filter(|c| all.iter().any(|t| t.name == **c)).map(|c| (*c, shown(c))).collect();
    let mut others: Vec<TypeChoice> = all.iter().filter(|t| !COMMON_TYPES.contains(&t.name)).map(|t| (t.name, shown(t.name))).collect();
    others.sort_by_key(|(_, words)| words.to_lowercase());
    (common, others)
}

/// The types New Reference offers; the form's type picker has them all.
fn new_types(biblatex: bool) -> &'static [&'static str] {
    if biblatex {
        &["article", "book", "inproceedings", "incollection", "thesis", "report", "online", "misc"]
    } else {
        &["article", "book", "inproceedings", "incollection", "phdthesis", "mastersthesis", "techreport", "misc"]
    }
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

fn table(app: &mut App, ui: &mut Ui, t: &Tokens, list: &[Row], missing: &[(String, Vec<(String, u64)>)], width: f32, act: &mut Vec<Act>) {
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
            act.push(Act::Sort(c));
        }
    }
    ui.painter().hline(header.x_range(), header.bottom(), egui::Stroke::new(1.0, t.separator));
    if list.is_empty() && missing.is_empty() {
        ui.add_space(4.0 * t.unit);
        if app.bib.query.trim().is_empty() {
            widgets::panel_empty(ui, t, tl!("No references"), Some(tl!("Add one with New Reference, or paste BibTeX text (Ctrl+V).")));
        } else {
            widgets::panel_empty(ui, t, tl!("No reference matches"), None);
        }
        return;
    }
    let focus = app.bib.focus.take();
    // A new selection, or a table made shorter or taller (the divider moved): the selected row is
    // brought into view, so the form never hides it.
    let seen = (ui.available_height(), app.bib.selected.clone());
    let reveal = app.bib.table_seen.as_ref().is_none_or(|(h, s)| (h - seen.0).abs() > 0.5 || *s != seen.1);
    app.bib.table_seen = Some(seen);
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
            } else if selected && reveal {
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
                act.push(Act::Select(row.key.clone(), row.line));
                app.bib.details = false;
            }
            // The reference's own actions, as its details have them (#145); from the keyboard
            // too, with Shift+F10 or the Menu key.
            crate::side::context_menu(ui, &r, |ui| {
                if crate::top_bar::item(ui, t, Some("code"), tl!("Show in Source"), None, Ok(())) {
                    act.push(Act::ToSource(row.line));
                }
                if crate::top_bar::item(ui, t, Some("copy"), tl!("Copy Citation"), None, Ok(())) {
                    act.push(Act::Copy(row.key.clone()));
                }
                let editable =
                    if row.editable { Ok(()) } else { Err(tl!("This reference cannot be read to its end: correct it in Source.").to_owned()) };
                if crate::top_bar::item(ui, t, Some("copy-plus"), tl!("Duplicate"), None, editable.clone()) {
                    act.push(Act::Duplicate(row.key.clone(), row.line));
                }
                ui.separator();
                if crate::top_bar::item(ui, t, Some("trash"), tl!("Delete Reference"), None, editable) {
                    act.push(Act::Delete(row.key.clone(), row.line));
                }
            });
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
                    act.push(Act::Select(next.key.clone(), next.line));
                    app.bib.details = false;
                } else if enter {
                    act.push(Act::Select(row.key.clone(), row.line));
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
                act.push(Act::Open(p, l));
            }
        }
    });
}

/// A box of the form holding `current`. While it has the keyboard what is typed is a draft, written
/// when it loses the keyboard (Enter, Tab, a click elsewhere); Escape drops it.
fn edit_box(
    app: &mut App,
    ui: &mut Ui,
    t: &Tokens,
    row: &Row,
    (target, current, label, hint): (Target, &str, egui::Id, Option<&str>),
    act: &mut Vec<Act>,
) -> egui::Response {
    let id = box_id(&row.key, row.line, &target);
    let mut text = match &app.bib.draft {
        Some(d) if d.id == id => d.text.clone(),
        _ => current.to_owned(),
    };
    let lines = match &target {
        Target::Names(_) => text.lines().count().clamp(1, 8),
        Target::Field(name) if matches!(name.to_lowercase().as_str(), "abstract" | "note" | "annote" | "annotation" | "addendum") => 4,
        Target::Field(name) if matches!(name.to_lowercase().as_str(), "title" | "booktitle" | "subtitle") => 2,
        _ => 1,
    };
    let font = if target == Target::Key { t.code_font() } else { t.body() };
    let edit = if lines > 1 || matches!(target, Target::Names(_)) {
        egui::TextEdit::multiline(&mut text).desired_rows(lines)
    } else {
        egui::TextEdit::singleline(&mut text)
    };
    let edit = match hint {
        Some(hint) => edit.hint_text(hint),
        None => edit,
    };
    let r = ui.add(edit.id(id).font(font).desired_width(f32::INFINITY).interactive(row.editable)).labelled_by(label);
    if app.bib.focus_box == Some(id) {
        app.bib.focus_box = None;
        r.request_focus();
        r.scroll_to_me(None);
    }
    let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
    if r.has_focus() && !escape {
        match &mut app.bib.draft {
            Some(d) if d.id == id => {
                d.text = text;
                d.seen = true;
            }
            other => {
                if let Some(d) = other.take() {
                    commit(d, act);
                }
                *other = Some(Draft { id, key: row.key.clone(), line: row.line, target, original: current.to_owned(), text, seen: true });
            }
        }
    } else if let Some(d) = app.bib.draft.take_if(|d| d.id == id)
        && !escape
    {
        commit(d, act);
    }
    r
}

/// The field names shown, in order: those its type needs (present, or the first of the alternatives,
/// missing), then its others as in the file.
fn shown_fields(row: &Row) -> Vec<(String, bool)> {
    let mut out: Vec<(String, bool)> = Vec::new();
    for alts in &row.required {
        let present: Vec<&String> = alts.iter().filter(|a| row.field(a).is_some()).collect();
        if present.is_empty() {
            if let Some(first) = alts.first() {
                out.push((first.clone(), true));
            }
        } else {
            out.extend(present.into_iter().map(|p| (p.clone(), true)));
        }
    }
    for f in &row.fields {
        if !out.iter().any(|(n, _)| n.eq_ignore_ascii_case(&f.name)) {
            out.push((f.name.clone(), false));
        }
    }
    out
}

/// From this width the form's labels make a column beside their boxes; narrower, each is above
/// its box.
fn wide_form(t: &Tokens) -> f32 {
    120.0 * t.unit
}

/// The widest the form gets.
fn max_form(t: &Tokens) -> f32 {
    200.0 * t.unit
}

/// The width of the form's column of labels.
fn label_column(t: &Tokens) -> f32 {
    32.0 * t.unit
}

/// The label of a row of the form: its text, its colour, and its accessible name when that says
/// more than the text (which it starts with).
struct FieldLabel<'a> {
    text: &'a str,
    color: egui::Color32,
    name: Option<&'a str>,
}

impl FieldLabel<'_> {
    fn show(&self, ui: &mut Ui) -> egui::Id {
        let r = ui.add(egui::Label::new(RichText::new(self.text).color(self.color)).wrap());
        if let Some(name) = self.name {
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, name));
        }
        r.id
    }
}

/// One row of the form: its label beside its control when `wide` (a column of labels), above it
/// when not. With `remove`, a button so named after the control (or at the label's end), which
/// returns whether it was clicked. `control` gets the label's id, to be named by it.
fn form_row(ui: &mut Ui, t: &Tokens, wide: bool, label: &FieldLabel<'_>, remove: Option<&str>, control: impl FnOnce(&mut Ui, egui::Id)) -> bool {
    // The side of `widgets::icon_button`, kept free when there is no button so the controls line up.
    let side = t.toolbar_height - 2.0 * t.unit;
    let mut removed = false;
    if wide {
        ui.horizontal_top(|ui| {
            let column = label_column(t);
            // The label on the line of the control's first line of text.
            let pad = ((ui.spacing().interact_size.y - ui.text_style_height(&egui::TextStyle::Body)) / 2.0).max(0.0);
            let id = ui
                .allocate_ui_with_layout(vec2(column, 0.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(column);
                    ui.add_space(pad);
                    label.show(ui)
                })
                .inner;
            let width = (ui.available_width() - side - ui.spacing().item_spacing.x).max(0.0);
            ui.allocate_ui_with_layout(vec2(width, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(width);
                control(ui, id);
            });
            if let Some(tip) = remove {
                removed = widgets::icon_button_tip(ui, t, "x", (tip, tip), true).clicked();
            }
        });
    } else {
        let id = ui
            .horizontal(|ui| {
                let id = label.show(ui);
                if let Some(tip) = remove {
                    widgets::right_aligned(ui, &format!("bib-remove-{}", label.text), |ui| {
                        removed = widgets::icon_button_tip(ui, t, "x", (tip, tip), true).clicked();
                    });
                }
                id
            })
            .inner;
        control(ui, id);
    }
    removed
}

/// A heading of the form's sections, said as one.
fn heading(ui: &mut Ui, t: &Tokens, title: &str) {
    ui.add_space(3.0 * t.unit);
    let r = widgets::section_title(ui, t, title);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Heading, true, title));
    ui.add_space(t.unit);
}

/// A picker drawn as a button with its arrow (the frame's fill), unlike a box to type in, which
/// is the surface's (#103).
fn picker_look(ui: &mut Ui, t: &Tokens) {
    let w = &mut ui.visuals_mut().widgets;
    w.inactive.weak_bg_fill = t.frame;
    w.hovered.weak_bg_fill = crate::theme::blend(t.frame, t.hover);
    w.active.weak_bg_fill = crate::theme::blend(t.frame, t.pressed);
    w.open.weak_bg_fill = w.active.weak_bg_fill;
}

fn details(app: &mut App, ui: &mut Ui, t: &Tokens, path: &ProjectPath, row: &Row, narrow: bool, act: &mut Vec<Act>) {
    let biblatex = app.bib.cache.as_ref().is_some_and(|(_, _, _, v)| v["dialect"] == "biblatex");
    // On the frame's fill, the boxes to type in (the surface's) stand out from it (#103).
    egui::Frame::new().fill(t.frame).show(ui, |ui| {
        egui::ScrollArea::vertical().id_salt("bib-details").auto_shrink([false, false]).show(ui, |ui| {
            egui::Frame::new().inner_margin(egui::Margin::same((3.0 * t.unit) as i8)).show(ui, |ui| {
                // Not wider than a line is read at ease, on a wide screen.
                ui.set_width(ui.available_width().min(max_form(t)));
                // The theme's spacing: the editor's pane lays its own parts out without any.
                ui.spacing_mut().item_spacing = vec2(2.0 * t.unit, 1.5 * t.unit);
                let wide = ui.available_width() >= wide_form(t);
                form(app, ui, t, row, (narrow, wide, biblatex), act);
            });
        });
    });
    let _ = path;
}

fn form(app: &mut App, ui: &mut Ui, t: &Tokens, row: &Row, (narrow, wide, biblatex): (bool, bool, bool), act: &mut Vec<Act>) {
    if narrow && widgets::framed_button(ui, t, Some("arrow-left"), tl!("Back"), tl!("Back to the references"), true).clicked() {
        act.push(Act::Back);
    }
    let title = row.field("title").map(|f| texcraft_latex::bib::readable(&f.value)).filter(|s| !s.is_empty()).unwrap_or_else(|| row.key.clone());
    ui.add(egui::Label::new(RichText::new(title).font(t.title())).wrap());
    if !row.editable {
        ui.label(
            RichText::new(tl!("This reference cannot be read to its end, so it is not edited here: correct it in Source."))
                .font(t.small())
                .color(t.warning),
        );
    }
    ui.add_space(t.unit);
    // What is done with the reference as a whole: buttons of their own, before its fields.
    ui.horizontal_wrapped(|ui| {
        if widgets::framed_button(ui, t, Some("code"), tl!("Show in Source"), tl!("Show in Source"), true).clicked() {
            act.push(Act::ToSource(row.line));
        }
        if widgets::framed_button(ui, t, Some("copy"), tl!("Copy Citation"), tl!("Copy Citation"), true).clicked() {
            act.push(Act::Copy(row.key.clone()));
        }
        if widgets::framed_button(ui, t, Some("copy-plus"), tl!("Duplicate"), tl!("Duplicate"), row.editable).clicked() {
            act.push(Act::Duplicate(row.key.clone(), row.line));
        }
        if widgets::framed_button(ui, t, Some("trash"), tl!("Delete Reference"), tl!("Delete Reference"), row.editable).clicked() {
            act.push(Act::Delete(row.key.clone(), row.line));
        }
    });
    ui.add_space(2.0 * t.unit);
    widgets::hairline(ui, t);
    ui.add_space(2.0 * t.unit);
    let muted = |text: &'static str| FieldLabel { text, color: t.text_muted, name: None };
    // The type.
    let mut chosen = None;
    form_row(ui, t, wide, &muted(tl!("Type")), None, |ui, label| {
        let dialect = if biblatex { texcraft_latex::bib::types::Dialect::Biblatex } else { texcraft_latex::bib::types::Dialect::Bibtex };
        ui.scope(|ui| {
            picker_look(ui, t);
            let combo = crate::combo::ComboBox::from_id_salt(("bib-type", &row.key, row.line))
                .width(ui.available_width())
                .selected_text(kind_name(&row.kind))
                .show_ui(ui, |ui| {
                    // The common types, then the others (#104); the separator is not an entry, so
                    // the keyboard and a screen reader pass over it.
                    let (common, others) = type_choices(dialect);
                    for (i, group) in [common, others].iter().enumerate() {
                        if i > 0 {
                            ui.separator();
                        }
                        for (ty, shown) in group {
                            if ui.selectable_label(ty.eq_ignore_ascii_case(&row.kind), shown).clicked() {
                                chosen = Some((*ty).to_owned());
                            }
                        }
                    }
                });
            let _ = combo.response.labelled_by(label);
        });
    });
    if let Some(ty) = chosen.filter(|ty| *ty != row.kind && row.editable) {
        act.push(Act::SetType(row.key.clone(), row.line, ty));
    }
    ui.add_space(t.unit);
    // The key.
    form_row(ui, t, wide, &muted(tl!("Key")), None, |ui, label| {
        edit_box(app, ui, t, row, (Target::Key, &row.key.clone(), label, None), act);
        ui.label(RichText::new(tl!("A new key changes the citations of the old one too.")).font(t.small()).color(t.text_muted));
    });
    // The fields: those its type needs under their heading, then the others.
    let fields = shown_fields(row);
    for (needed, title) in [(true, tl!("Needed fields")), (false, tl!("Other fields"))] {
        let group: Vec<&String> = fields.iter().filter(|(_, n)| *n == needed).map(|(name, _)| name).collect();
        if group.is_empty() && (needed || !row.editable) {
            continue;
        }
        heading(ui, t, title);
        for name in group {
            field_row(app, ui, t, row, (name, needed, wide), act);
            ui.add_space(t.unit);
        }
        if !needed && row.editable {
            form_row(ui, t, wide, &muted(tl!("Add a Field")), None, |ui, label| add_field(app, ui, t, row, label, act));
        }
    }
    heading(ui, t, tl!("Cited in"));
    if row.places.is_empty() {
        ui.label(RichText::new(tl!("Nothing in the project cites it.")).color(t.text_muted));
    }
    for (file, line) in &row.places {
        let shown = format!("{file}:{line}");
        if ui.link(&shown).on_hover_text(tl!("Open there")).clicked() {
            act.push(Act::Open(file.clone(), *line));
        }
    }
}

/// A field's row of the form: its name, its box (authors and editors one per line), how it reads
/// when that differs from how it is written, and a button that removes it.
fn field_row(app: &mut App, ui: &mut Ui, t: &Tokens, row: &Row, (name, needed, wide): (&str, bool, bool), act: &mut Vec<Act>) {
    let field = row.field(name);
    let lower = name.to_lowercase();
    let names = matches!(lower.as_str(), "author" | "editor");
    let missing = needed && field.is_none();
    // Under its heading a needed field is said as one too, its name first.
    let said = needed.then(|| tl!("{field} (needed)").replace("{field}", name));
    let label = FieldLabel { text: name, color: if missing { t.warning } else { t.text_muted }, name: said.as_deref() };
    let tip = tl!("Remove the field {field}").replace("{field}", name);
    let remove = (field.is_some() && row.editable).then_some(tip.as_str());
    let removed = form_row(ui, t, wide, &label, remove, |ui, label| {
        let written = field.map(|f| f.value.clone()).unwrap_or_default();
        let (target, current) = if names {
            (Target::Names(lower.clone()), texcraft_latex::bib::split_names(&written).join("\n"))
        } else {
            (Target::Field(lower.clone()), written.clone())
        };
        // A needed field not there says so in its empty box, not by its colour alone.
        let hint = missing.then_some(tl!("Its type needs this field."));
        edit_box(app, ui, t, row, (target, &current, label, hint), act);
        // How it reads, when that differs from how it is written.
        if let Some(f) = field {
            let reads = texcraft_latex::bib::readable(&f.read);
            let plain = written.split_whitespace().collect::<Vec<_>>().join(" ");
            if !names && !reads.is_empty() && reads != plain {
                ui.label(RichText::new(reads).font(t.small()).color(t.text_muted));
            }
        }
    });
    if removed {
        act.push(Act::RemoveField(row.key.clone(), row.line, name.to_owned()));
    }
}

/// Add a Field: the type's usual fields it lacks, or any name typed; named by `label`.
fn add_field(app: &mut App, ui: &mut Ui, t: &Tokens, row: &Row, label: egui::Id, act: &mut Vec<Act>) {
    let usual: Vec<&String> = row.optional.iter().filter(|f| row.field(f).is_none()).collect();
    if !usual.is_empty() {
        let mut chosen = None;
        ui.scope(|ui| {
            picker_look(ui, t);
            let combo = crate::combo::ComboBox::from_id_salt(("bib-add-field", &row.key, row.line))
                .width(ui.available_width())
                .selected_text(tl!("Usual fields"))
                .show_ui(ui, |ui| {
                    for f in &usual {
                        if ui.selectable_label(false, f.as_str()).clicked() {
                            chosen = Some((*f).clone());
                        }
                    }
                });
            let _ = combo.response.labelled_by(label);
        });
        if let Some(f) = chosen {
            act.push(Act::AddField(row.key.clone(), row.line, f));
        }
    }
    ui.horizontal(|ui| {
        let button = widgets::framed_button_width(t, ui.fonts_mut(|f| f.layout_no_wrap(tl!("Add").to_owned(), t.body(), t.text)).size().x, true);
        let width = (ui.available_width() - button - ui.spacing().item_spacing.x).max(80.0);
        let field = egui::TextEdit::singleline(&mut app.bib.new_field).hint_text(tl!("Other field")).desired_width(width);
        let r = ui.add(field).labelled_by(label);
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let name = app.bib.new_field.trim().to_owned();
        if (widgets::framed_button(ui, t, Some("plus"), tl!("Add"), tl!("Add the field"), !name.is_empty()).clicked() || enter) && !name.is_empty() {
            act.push(Act::AddField(row.key.clone(), row.line, name));
        }
    });
}

/// An Edit menu command while a `.bib` file is shown as a table: Undo and Redo are the file's, Paste
/// adds the clipboard's BibTeX text; the others edit text, which is in Source.
pub(crate) fn command(app: &mut App, id: &str) -> bool {
    match id {
        "edit.undo" | "edit.redo" => {
            let source = &mut app.editor.source;
            let sel = if id == "edit.undo" { source.doc.buffer.undo() } else { source.doc.buffer.redo() };
            if let Some(sel) = sel {
                source.doc.selection = sel.clamp(source.doc.buffer.len_chars());
            }
        }
        "edit.paste" => {
            if let Err(reason) = crate::ui_cmd::enabled(app, id) {
                app.view.status = Some((reason, false));
            } else {
                app.ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
            }
        }
        // The table's Find is its search.
        "edit.find" | "edit.replace" => app.bib.focus_search = true,
        "edit.copy" => {
            if let Some((key, _)) = app.bib.selected.clone() {
                app.ctx.copy_text(format!("\\cite{{{key}}}"));
                app.view.status = Some((tl!("Copied \\cite{{key}}.").replace("{key}", &key), false));
            }
        }
        _ => app.view.status = Some((tl!("The table edits references, not text: switch to Source to edit the text.").to_owned(), false)),
    }
    true
}
