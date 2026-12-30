//! The editor pane (docs/design.md, Regions): tabs of the open files, the editor toolbar, and the
//! source with a gutter of line numbers and error markers and a band on the caret's line.
//!
//! The text is TeXCraft's own editor widget ([`crate::source`]). Each open file keeps its text,
//! caret and undo history while another is shown. Edits go to the session as edits (`file.edit`,
//! with their origin), and the session's edits come back from its edit log: an agent's as an
//! undoable edit, a peer's or one made outside TeXCraft without entering the undo history.

use std::collections::HashMap;

use egui::{Align, Layout, Rect, Sense, vec2};
use serde_json::json;
use texcraft_buffer::{EditKind, Selection, Transaction};
use texcraft_engine::Severity;
use texcraft_engine::project::{Contents, ProjectPath};
use texcraft_vim::Effect;

use crate::source::{Doc, Markers, SourceEditor, Syntax};
use crate::theme::{Tokens, blend};
use crate::toolbar::{self, Bar};
use crate::{App, icons, widgets};

/// The text being edited and where it came from.
#[derive(Default)]
pub(crate) struct Editor {
    pub(crate) path: Option<ProjectPath>,
    /// The session revision the shown text matches.
    revision: u64,
    pub source: SourceEditor,
    /// The session revisions of the edits this editor sent since it last caught up.
    mine: Vec<u64>,
    /// The other open files' text, caret and undo history, with the revision each matches.
    parked: HashMap<ProjectPath, (Doc, u64)>,
    /// The find and replace bar, when open.
    pub find: Option<crate::find_bar::FindBar>,
    /// Give the editor the keyboard next frame.
    pub focus: bool,
    /// The path the shown file had before it was renamed, until the editor is drawn under its new
    /// one and takes the keyboard over.
    renamed_from: Option<ProjectPath>,
    /// The tab the pointer drags along the tab strip (#228).
    tab_drag: Option<ProjectPath>,
    /// Vim's last message (an error when true) and when it came, for the Vim line.
    vim_message: Option<(String, bool, f64)>,
    /// Which files are shown formatted, and that view's state.
    pub formatted: crate::formatted::Formatted,
    /// Suggest mode: edits become suggestions instead of changing the file.
    pub suggest: bool,
    /// In Suggest mode, the text shown: the file with its suggestions in it.
    pub shown: Option<crate::suggest::Shown>,
    /// Where the caret goes once the suggestions are shown again.
    pub caret_hint: Option<crate::suggest::CaretHint>,
    /// The caret before the editor's last frame, to tell a deletion forwards from one backwards.
    pub caret_before: usize,
    /// The spellings offered for the last word asked about (the context menu asks every frame).
    pub spelling_suggestions: Option<(String, Vec<String>)>,
}

fn session_text(project: &texcraft_engine::project::Project, path: Option<&ProjectPath>) -> Option<String> {
    match path.and_then(|p| project.get(p)) {
        Some(Contents::Text(t)) => Some(t.clone()),
        _ => None,
    }
}

impl Editor {
    /// Shows another file's text, or takes the changes the session made to the shown one. The
    /// shown file's own edits must have gone to the session first ([`send_edits`]).
    pub(crate) fn sync(&mut self, path: Option<&ProjectPath>, session: &texcraft_engine::Session) {
        let project = session.project();
        // Files renamed (perhaps by someone else, live) keep their text, caret and undo history.
        for (from, to) in session.renames_since(self.revision) {
            if let Some(shown) = &mut self.path
                && shown == from
            {
                shown.clone_from(to);
                self.renamed_from.get_or_insert_with(|| from.clone());
                self.source.reveal = true;
                self.formatted.editing.reveal = true;
            }
            if let Some(shown) = self.shown.as_mut().filter(|s| &s.path == from) {
                shown.path.clone_from(to);
            }
            if let Some(parked) = self.parked.remove(from) {
                self.parked.insert(to.clone(), parked);
            }
            self.formatted.renamed(from, to);
        }
        // The text shown in Suggest mode is not the file's: it is made again from the session
        // (`suggest::refresh`) while suggesting, and gives way to the file's otherwise.
        if let Some(shown) = &self.shown {
            let still = self.suggest && path == Some(&shown.path) && self.path.as_ref() == path && !self.formatted.shows(&shown.path);
            if still {
                self.revision = session.revision();
                self.mine.clear();
                return;
            }
            let fresh = session_text(project, Some(&shown.path)).unwrap_or_default();
            crate::suggest::show_text(&mut self.source.doc, &fresh);
            self.shown = None;
            self.revision = session.revision();
            self.mine.clear();
        }
        if self.revision != session.revision() {
            if let Some(shown) = self.path.as_ref().filter(|p| project.get(p).is_some()) {
                // Edits made elsewhere (an agent, a change outside TeXCraft) do not move the view.
                let (since, mine) = (self.revision, &self.mine);
                self.source.keep_view(|doc| catch_up(doc, shown, since, mine, session));
            }
            self.mine.clear();
            self.revision = session.revision();
        }
        if self.path.as_ref() == path {
            return;
        }
        if let Some(old) = self.path.take() {
            let doc = self.source.take_doc();
            self.parked.insert(old, (doc, self.revision));
        }
        self.parked.retain(|p, _| project.get(p).is_some());
        let mut doc = match path.and_then(|p| self.parked.remove(p)) {
            Some((mut doc, since)) => {
                if let Some(path) = path {
                    catch_up(&mut doc, path, since, &[], session);
                }
                doc
            }
            None => Doc::new(&session_text(project, path).unwrap_or_default()),
        };
        doc.buffer.take_edits();
        doc.syntax = if path.is_some_and(|p| p.extension() == "bib") { Syntax::Bib } else { Syntax::Latex };
        self.source.set_doc(doc);
        self.path = path.cloned();
    }
}

/// Makes the session's edits of `path` after `since` in `doc` (except the editor's own), then
/// anything else that changed the file (a reload) as one edit.
fn catch_up(doc: &mut Doc, path: &ProjectPath, since: u64, mine: &[u64], session: &texcraft_engine::Session) {
    for e in session.edits_since(path, since).unwrap_or_default().into_iter().filter(|e| !mine.contains(&e.revision)) {
        let after = doc.selection.map(&e.changes);
        let made = if e.origin.is_foreign() {
            doc.buffer.receive(e.changes.clone(), e.origin)
        } else {
            doc.buffer.edit(e.changes.clone(), &doc.selection, &after, EditKind::Other)
        };
        if made.is_err() {
            break;
        }
        doc.selection = after;
    }
    let fresh = session_text(session.project(), Some(path)).unwrap_or_default();
    if doc.buffer.text() != fresh {
        let tx = Transaction::diff(&doc.buffer.text(), &fresh);
        let after = doc.selection.map(&tx);
        let _ = doc.buffer.edit(tx, &doc.selection, &after, EditKind::Other);
        doc.selection = after.clamp(doc.buffer.len_chars());
    }
    // What came from the session does not go back to it.
    doc.buffer.take_edits();
}

/// Sends the shown file's new edits to the session (`file.edit`); true when there were some.
pub(crate) fn send_edits(app: &mut App) -> bool {
    if let Some(sent) = crate::suggest::send(app) {
        return sent;
    }
    let Some(path) = app.editor.path.clone() else { return false };
    let edits = app.editor.source.doc.buffer.take_edits();
    // Watching a live project: what was typed is taken back, and why said.
    if app.session.live_watching() {
        if edits.iter().any(|(_, o)| !o.is_foreign()) {
            catch_up_now(app);
            app.view.status = Some((tl!("You may watch this project, not edit it: ask its owner for write access.").to_owned(), true));
        }
        return false;
    }
    let mut sent = false;
    for (tx, origin) in edits.into_iter().filter(|(_, o)| !o.is_foreign()) {
        let list: Vec<serde_json::Value> = tx.changes().iter().map(|c| json!({"start": c.start, "end": c.end, "text": c.text})).collect();
        let params = json!({"path": path.as_str(), "edits": list, "origin": origin.name()});
        if let Some(r) = app.run("file.edit", params).and_then(|r| r.get("revision").and_then(serde_json::Value::as_u64)) {
            app.editor.mine.push(r);
        }
        sent = true;
    }
    sent
}

/// The editor takes the session's edits of the shown file now (not on its next frame).
pub(crate) fn catch_up_now(app: &mut App) {
    let current = app.session.current().cloned();
    app.editor.sync(current.as_ref(), &app.session);
}

/// After the session edited `path` (an edit the user asked for, such as made LaTeX inserted):
/// the editor takes the edit now, undoable, and selects characters `start..end` of the file.
pub(crate) fn select_after_edit(app: &mut App, path: &ProjectPath, start: usize, end: usize) {
    if app.editor.path.as_ref() != Some(path) {
        return;
    }
    let current = app.session.current().cloned();
    app.editor.sync(current.as_ref(), &app.session);
    let (from, to) = (crate::suggest::to_view(app, path, start), crate::suggest::to_view_end(app, path, end));
    let len = app.editor.source.doc.buffer.len_chars();
    app.editor.source.select(from.min(len), to.min(len));
    app.editor.source.reveal = true;
    app.editor.focus = true;
}

/// Whether an image can go into the shown file now ([`insert_image`]), or why not.
pub(crate) fn can_insert(app: &App) -> Result<(), String> {
    if app.editor.suggest {
        return Err(tl!("Images go into the file itself: stop suggesting to insert one.").to_owned());
    }
    match app.editor.path.as_ref().filter(|p| app.session.current() == Some(*p)) {
        Some(p) if app.session.project().text(p).is_ok() => Ok(()),
        _ => Err(tl!("Open a text file in the editor to insert the image into.").to_owned()),
    }
}

/// Puts `image` into the shown file at `at` (characters), or at the caret, with
/// `file.insert_image`; says on the status line when the main document does not load graphicx.
pub(crate) fn insert_image(app: &mut App, image: &ProjectPath, at: Option<usize>) {
    if let Err(reason) = can_insert(app) {
        app.view.status = Some((reason, true));
        return;
    }
    let Some(path) = app.editor.path.clone() else { return };
    // The text the position is in must be the session's.
    send_edits(app);
    let at = at.unwrap_or_else(|| app.editor.source.caret()).min(app.editor.source.doc.buffer.len_chars());
    let params = json!({"path": path.as_str(), "image": image.as_str(), "at": at});
    let Some(r) = app.run("file.insert_image", params) else { return };
    let main = r.get("main").and_then(serde_json::Value::as_str).unwrap_or_default();
    let (message, warn) = if r.get("graphicx").and_then(serde_json::Value::as_bool) == Some(false) {
        (tl!("Inserted {image}, but {main} does not load graphicx: add \\usepackage{graphicx} to its preamble.").replace("{main}", main), true)
    } else {
        (tl!("Inserted {image} in {file}.").replace("{file}", path.file_name()), false)
    };
    app.view.status = Some((message.replace("{image}", image.file_name()), warn));
}

/// How long Vim's messages stay on its line, in seconds.
const MESSAGE_SECONDS: f64 = 8.0;

/// Vim's line, at the bottom of the editor as in Vim: the command line being typed (`:`, `/`, `?`)
/// or Vim's last message on the left; the mode, the keys of a command in progress and the
/// register being recorded on the right. Both are announced when they change.
fn vim_line(app: &mut App, ui: &mut egui::Ui) {
    let Some(vim) = app.editor.source.vim.as_ref() else { return };
    let t = app.tokens;
    let now = ui.ctx().input(|i| i.time);
    if vim.command_line().is_some() || app.editor.vim_message.as_ref().is_some_and(|(_, _, at)| now - at > MESSAGE_SECONDS) {
        app.editor.vim_message = None;
    }
    let mut mode = vim.mode().label().to_owned();
    let pending = vim.pending();
    if !pending.is_empty() {
        mode.push(' ');
        mode.push_str(&pending);
    }
    if let Some(r) = vim.recording() {
        mode.push_str(&tl!(" · recording @{r}").replace("{r}", &r.to_string()));
    }
    let (left, color) = match (vim.command_line(), &app.editor.vim_message) {
        (Some(line), _) => (format!("{line}\u{258F}"), t.text),
        (None, Some((m, error, _))) => (crate::i18n::msg(m), if *error { t.error } else { t.text }),
        (None, None) => (String::new(), t.text),
    };
    let font = t.code_font();
    let frame = egui::Frame::new().fill(t.raised).inner_margin(egui::Margin::symmetric(10, 3));
    egui::Panel::bottom(egui::Id::unique("texcraft-vim-line")).exact_size(t.code_line_height + 8.0).frame(frame).show(ui, |ui| {
        ui.horizontal_centered(|ui| {
            let line = ui.add(egui::Label::new(egui::RichText::new(&left).font(font.clone()).color(color)).truncate());
            crate::status::announce(ui, &line, &left);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let label = ui.label(egui::RichText::new(&mode).font(font.clone()).color(t.text_muted));
                crate::status::announce(ui, &label, &mode);
            });
        });
    });
    if !left.is_empty() {
        ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(MESSAGE_SECONDS));
    }
}

/// Before the window's shortcuts: Escape cancels a tab's drag, and nothing else; Vim's Ctrl keys
/// go to the shown file's editor.
pub(crate) fn claim_keys(app: &mut App, ctx: &egui::Context) {
    if app.editor.tab_drag.is_some() && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        app.editor.tab_drag = None;
    }
    if let Some(path) = app.editor.path.clone() {
        app.editor.source.claim_keys(ctx, editor_id(&path));
    }
}

pub(crate) fn show(app: &mut App, ui: &mut egui::Ui) {
    let t = app.tokens;
    let frame = egui::Frame::new().fill(t.surface);
    egui::CentralPanel::default().frame(frame).show(ui, |ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        tabs(app, ui);
        widgets::hairline(ui, &t);
        crate::conflicts::bars(app, ui);
        let current = app.session.current().cloned();
        let in_view = current.as_ref().is_some_and(|p| crate::conflicts::shows(app, p));
        if send_edits(app) {
            app.view.last_edit = Some(ui.ctx().input(|i| i.time));
        }
        app.editor.sync(current.as_ref(), &app.session);
        if let Some(path) = &current {
            crate::suggest::refresh(app, path);
        }
        app.editor.source.peers = crate::live::marks(app, current.as_ref());
        let is_text = current.as_ref().is_some_and(|p| matches!(app.session.project().get(p), Some(Contents::Text(_))));
        let as_image = current.as_ref().is_some_and(|p| crate::figure_view::is_svg(p) && !app.figure.as_text.contains(p));
        let formatted = current.as_ref().is_some_and(|p| app.editor.formatted.shows(p));
        if is_text && !as_image && !in_view {
            toolbar(app, ui);
            widgets::hairline(ui, &t);
            if app.editor.suggest && !formatted {
                crate::suggest::banner(app, ui);
                widgets::hairline(ui, &t);
            }
            crate::find_bar::show(app, ui);
            // The headings at the caret, over a LaTeX file's source (#142).
            if let Some(path) = current.as_ref().filter(|p| !formatted && app.prefs.breadcrumbs && p.as_str().ends_with(".tex")) {
                crate::breadcrumbs::show(app, ui, path);
            }
        }
        // The toolbar's switch counts this frame: the view switched to draws it, and takes what
        // the switch asked of it (where to show).
        let formatted = current.as_ref().is_some_and(|p| app.editor.formatted.shows(p));
        match current {
            // The file in conflict, passage by passage, whatever the editor's mode.
            Some(path) if in_view => crate::conflicts::show(app, ui, &path),
            None => empty(ui, &t, "file-text", tl!("No file is open"), tl!("Choose a file in the project files to edit it.")),
            Some(path) if crate::figure_view::is_svg(&path) && !app.figure.as_text.contains(&path) => crate::figure_view::show(app, ui, &path),
            Some(path) if !is_text && crate::figure_view::is_figure(&path) => crate::figure_view::show(app, ui, &path),
            Some(path) if !is_text => {
                let bytes = app.session.project().get(&path).map_or(0, Contents::len);
                let detail = tl!("{name} is not a text file ({size}); it cannot be edited here.")
                    .replace("{name}", path.file_name())
                    .replace("{size}", &crate::i18n::file_size(bytes as u64));
                empty(ui, &t, "image", tl!("Binary file"), &detail);
            }
            Some(path) => {
                if crate::figure_view::is_svg(&path) {
                    crate::figure_view::svg_bar(app, ui, &path);
                }
                let area = ui.available_rect_before_wrap();
                if app.bib.shows(&path) && crate::bib_view::available(&path) {
                    crate::bib_view::show(app, ui, &path);
                } else if formatted {
                    // The comments beside the text, as in the source (#157).
                    crate::review::with_margin(app, ui, &path, |app, ui| crate::formatted::show(app, ui, &path));
                    // The caret in a commented passage selects its thread and says its comment,
                    // as in the source (#135).
                    crate::review::follow_caret(app, &path);
                } else if !crate::formatted::show_overview(app, ui, &path) {
                    source(app, ui, &path);
                }
                text_zoom(app, ui, area);
            }
        }
    });
}

/// Ctrl with the mouse wheel (Cmd on a Mac), or a pinch, over the text in `area` makes it larger
/// or smaller (issue #33), as over the PDF it zooms the pages. The text under the pointer stays
/// there (#233).
fn text_zoom(app: &mut App, ui: &egui::Ui, area: egui::Rect) {
    let Some(at) = ui.input(|i| i.pointer.hover_pos()).filter(|p| area.contains(*p) && ui.ctx().layer_id_at(*p) == Some(ui.layer_id())) else {
        return;
    };
    let (zoom, pinch) = ui.input(|i| (i.zoom_delta(), i.multi_touch().is_some() || i.events.iter().any(|e| matches!(e, egui::Event::Zoom(_)))));
    // A pinch is followed as it is; a notch of the wheel, a fifth of the size in egui, is too
    // much for text.
    let zoom = if pinch { zoom } else { zoom.powf(WHEEL_ZOOM) };
    if (zoom - 1.0).abs() > 1e-5 {
        app.set_text_size_at(app.prefs.editor_font_size * zoom, Some(at.y));
    }
}

/// How much of egui's wheel zoom the text's size takes: a notch changes it by some 7 %, about a
/// point at the usual size.
const WHEEL_ZOOM: f32 = 0.35;

fn empty(ui: &mut egui::Ui, t: &Tokens, icon: &str, title: &str, detail: &str) {
    widgets::pane_empty(ui, t, icon, title, detail);
}

/// How the tab strip is scrolled when its tabs do not fit (#213): by how much, and the tab shown,
/// its place, the number of tabs and the control with the keyboard when it was last drawn, so that
/// a tab newly shown, moved or reached from the keyboard is scrolled into view.
#[derive(Clone, Default)]
struct TabScroll {
    offset: f32,
    shown: Option<ProjectPath>,
    shown_at: Option<usize>,
    /// The tab moved from the strip itself, to bring into view rather than the one shown.
    moved: Option<ProjectPath>,
    count: usize,
    focused: Option<egui::Id>,
}

fn tabs(app: &mut App, ui: &mut egui::Ui) {
    let t = app.tokens;
    let open: Vec<ProjectPath> = app.session.open_files().to_vec();
    let current = app.session.current().cloned();
    let (strip, _) = ui.allocate_exact_size(vec2(ui.available_width(), t.tab_height), Sense::hover());
    ui.painter().rect_filled(strip, 0.0, t.frame);
    let mut action = None;
    let count = open.len();
    let main = app.session.project().chosen_main().cloned();
    const STAR: f32 = 12.0;
    let scope = ui.scope_id();
    let shown_at = current.as_ref().and_then(|c| open.iter().position(|p| p == c));
    // Each tab's name width and the width around it: icon, star, close button and gaps.
    let sizes: Vec<(f32, f32)> = open
        .iter()
        .enumerate()
        .map(|(i, path)| {
            let font = if Some(i) == shown_at { t.strong() } else { t.body() };
            let text_w = ui.painter().layout_no_wrap(path.file_name().to_owned(), font, t.text).size().x;
            let star_w = if main.as_ref() == Some(path) { t.unit + STAR } else { 0.0 };
            (text_w, 3.0 * t.unit + t.icon_size + 2.0 * t.unit + star_w + 2.0 * t.unit + 20.0 + 2.0 * t.unit)
        })
        .collect();
    // Too many tabs for the strip: the names of the tabs not shown are shortened; past their
    // narrowest, the strip scrolls between two arrow buttons.
    let (cap, overflow) = fit_tabs(&sizes, shown_at, strip.width(), t.tab_name_min);
    let arrow = t.tab_height;
    let view = if overflow { Rect::from_min_max(strip.min + vec2(arrow, 0.0), strip.max - vec2(arrow, 0.0)) } else { strip };
    let names: Vec<f32> = sizes
        .iter()
        .enumerate()
        .map(|(i, (name, around))| if Some(i) == shown_at { name.min((view.width() - around).max(t.tab_name_min)) } else { name.min(cap) })
        .collect();
    let widths: Vec<f32> = sizes.iter().zip(&names).map(|((_, around), name)| around + name).collect();
    let starts: Vec<f32> = widths
        .iter()
        .scan(0.0, |x, w| {
            let start = *x;
            *x += w;
            Some(start)
        })
        .collect();
    let max_offset = (widths.iter().sum::<f32>() - view.width()).max(0.0);
    let state_id = scope.with("tab-scroll");
    let mut state: TabScroll = ui.data(|d| d.get_temp(state_id)).unwrap_or_default();
    // Into view: a tab newly shown (chosen, opened, closed beside), or reached from the keyboard.
    let focused = ui.memory(|m| m.focused());
    let keyed = open.iter().position(|p| [("tab", p.as_str()), ("tab-close", p.as_str())].into_iter().any(|k| Some(scope.with(k)) == focused));
    let reveal = if let Some(moved) = state.moved.take() {
        open.iter().position(|p| *p == moved)
    } else if state.shown != current || state.shown_at != shown_at || state.count != count {
        shown_at
    } else if focused != state.focused {
        keyed
    } else {
        None
    };
    if let Some(i) = reveal {
        let (start, end) = (starts[i], starts[i] + widths[i]);
        if start < state.offset {
            state.offset = start;
        } else if end > state.offset + view.width() {
            state.offset = end - view.width();
        }
    }
    (state.shown, state.shown_at, state.count, state.focused) = (current.clone(), shown_at, count, focused);
    // The tab dragged (#228) and where the pointer is, while it is along the strip.
    let dragged = app.editor.tab_drag.as_ref().and_then(|d| open.iter().position(|p| p == d));
    let along = ui.ctx().pointer_latest_pos().filter(|p| dragged.is_some() && strip.y_range().expand(t.tab_height).contains(p.y)).map(|p| p.x);
    if overflow {
        state.offset += wheel_scroll(ui, &t, strip) + along.map_or(0.0, |x| edge_scroll(ui, &t, view, x));
        state.offset = state.offset.clamp(0.0, max_offset);
        scroll_arrows(ui, &t, (strip, view), (&starts, &widths), &mut state.offset);
        state.offset = state.offset.clamp(0.0, max_offset);
        ui.painter().line_segment([view.left_top(), view.left_bottom()], t.hairline());
        ui.painter().line_segment([view.right_top(), view.right_bottom()], t.hairline());
    } else {
        state.offset = 0.0;
    }
    let offset = state.offset;
    ui.data_mut(|d| d.insert_temp(state_id, state));
    if let Some(from) = dragged {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        crate::side::drag_label(ui, &t, "file-code", open[from].file_name());
    }
    let landing = dragged.zip(along).and_then(|(from, x)| landing(&starts, &widths, from, x.clamp(view.left(), view.right()) - view.left() + offset));
    let dropped = dropped_tab(app, ui, landing);
    // The tabs, cut at the strip's view: one partly hidden is drawn and clicked only where it shows.
    let mut strip_ui = ui.new_child(egui::UiBuilder::new().max_rect(view));
    strip_ui.set_clip_rect(view.intersect(ui.clip_rect()));
    let ui = &mut strip_ui;
    for (i, path) in open.into_iter().enumerate() {
        let selected = current.as_ref() == Some(&path);
        let name = path.file_name();
        // The main document's tab has a star after its name, as the files list marks it "main".
        let is_main = main.as_ref() == Some(&path);
        let font = if selected { t.strong() } else { t.body() };
        let rect = Rect::from_min_size(egui::pos2(view.left() + starts[i] - offset, strip.top()), vec2(widths[i], t.tab_height));
        let r = ui.interact(rect, scope.with(("tab", path.as_str())), Sense::click_and_drag());
        // A mouse's drag moves the tab (#228); a finger's does not, as in the file list.
        if r.drag_started_by(egui::PointerButton::Primary) && !crate::touch::is_touch(ui.ctx()) {
            app.editor.tab_drag = Some(path.clone());
        }
        // The whole name, however short the tab shows it.
        crate::widgets::item_info(&r, egui::Role::Tab, true, selected, name);
        if is_main {
            // Said to screen readers too, not shown by the star alone.
            ui.ctx().accesskit_node_builder(r.id, |node| node.set_description(tl!("Main document")));
        }
        let fill = if selected {
            t.surface
        } else if r.hovered() {
            blend(t.frame, t.hover)
        } else {
            t.frame
        };
        ui.painter().rect_filled(rect, 0.0, fill);
        if selected {
            ui.painter().rect_filled(Rect::from_min_size(rect.min, vec2(rect.width(), 2.0)), 0.0, t.accent);
        }
        if r.has_focus() {
            ui.painter().rect_stroke(rect.shrink(1.0), 0.0, egui::Stroke::new(2.0, t.accent), egui::StrokeKind::Inside);
        }
        ui.painter().line_segment([rect.right_top(), rect.right_bottom()], t.hairline());
        let icon_rect = Rect::from_min_size(rect.min + vec2(3.0 * t.unit, 0.0), vec2(t.icon_size, t.tab_height));
        icons::paint(ui, icon_rect, "file-code", t.icon_size - 2.0, if selected { t.accent } else { t.text_muted });
        let color = if selected { t.text } else { t.text_muted };
        // A name too long for its tab ends in "…".
        let mut job = egui::text::LayoutJob::simple_singleline(name.to_owned(), font, color);
        job.wrap = egui::text::TextWrapping::truncate_at_width(names[i] + 0.5);
        let galley = ui.painter().layout_job(job);
        let text = Rect::from_min_size(egui::pos2(icon_rect.right() + 2.0 * t.unit, rect.center().y - galley.size().y / 2.0), galley.size());
        ui.painter().galley(text.min, galley, color);
        if is_main {
            let star = Rect::from_center_size(egui::pos2(text.right() + t.unit + STAR / 2.0, rect.center().y), vec2(STAR, STAR));
            icons::paint(ui, star, "star", STAR, t.accent);
        }
        let close = Rect::from_center_size(egui::pos2(rect.right() - 2.0 * t.unit - 10.0, rect.center().y), vec2(20.0, 20.0));
        // It senses drags too, so that one from it is not the tab's.
        let c = ui.interact(close, scope.with(("tab-close", path.as_str())), Sense::click_and_drag());
        c.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{} {name}", tl!("Close"))));
        if selected || r.hovered() || c.hovered() || c.has_focus() {
            if c.hovered() || c.has_focus() {
                ui.painter().rect_filled(close, 4, blend(fill, t.hover));
            }
            icons::paint(ui, close, "x", 14.0, if c.hovered() { t.text } else { t.text_muted });
        }
        // A middle click anywhere on a tab closes it, as its × does (#132).
        if c.clicked() || r.middle_clicked() {
            action = Some(("file.close", Some(path.clone())));
        } else if r.clicked() {
            action = Some(("file.open", Some(path.clone())));
        }
        tab_menu(app, ui, &r, &path, (i, count), &mut action);
        let _ = r.on_hover_text(path.as_str());
        if dragged == Some(i) {
            ui.painter().rect_filled(rect, 0.0, t.frame.gamma_multiply(0.6));
        }
    }
    drop_marker(ui, &t, view, landing.map(|(_, edge)| view.left() + edge - offset));
    // The wheel goes from tab to tab when they all fit (#130); it scrolls them when they do not.
    if action.is_none() && !overflow {
        action = wheel_step(app, ui, strip).map(|path| ("file.open", Some(path)));
    }
    if let Some((path, to)) = dropped {
        app.run("file.move_tab", json!({"path": path.as_str(), "to": to}));
        keep_moved_in_view(app, ui, state_id, path);
    }
    match action {
        Some((id, Some(path))) => run_on_tab(app, ui, state_id, id, path),
        Some((id, None)) => {
            app.run(id, json!({}));
        }
        None => {}
    }
}

/// Runs engine command `id` on `path`'s tab, from the strip (its scroll state is at `state_id`).
fn run_on_tab(app: &mut App, ui: &egui::Ui, state_id: egui::Id, id: &str, path: ProjectPath) {
    // Choosing another tab shows the PDF again, when the build log was shown in its place (#209).
    if id == "file.open" && app.session.current() != Some(&path) {
        app.view.logs = false;
    }
    app.run(id, json!({"path": path.as_str()}));
    if id.starts_with("file.move_tab") {
        keep_moved_in_view(app, ui, state_id, path);
    }
}

/// Where the tab at `from`, dragged to `x`, would land: its new place and the boundary between two
/// tabs it goes to, the nearest; none when it would stay where it is. `x`, `starts` and `widths`
/// are from the first tab's left edge.
fn landing(starts: &[f32], widths: &[f32], from: usize, x: f32) -> Option<(usize, f32)> {
    let before = starts.iter().zip(widths).filter(|(start, width)| *start + *width / 2.0 < x).count();
    let to = if before > from { before - 1 } else { before };
    let edge = starts.get(before).copied().unwrap_or(widths.iter().sum());
    (to != from).then_some((to, edge))
}

/// The line at `x` that shows where the dragged tab would land, kept within the strip's `view`.
fn drop_marker(ui: &egui::Ui, t: &Tokens, view: Rect, x: Option<f32>) {
    let Some(x) = x else { return };
    let width = t.unit;
    let x = x.clamp(view.left() + width / 2.0, view.right() - width / 2.0);
    ui.painter().rect_filled(Rect::from_center_size(egui::pos2(x, view.center().y), vec2(width, t.tab_height)), 0.0, t.accent);
}

/// Ends the tab's drag when the button is up: the tab let go this frame and its new place.
fn dropped_tab(app: &mut App, ui: &egui::Ui, landing: Option<(usize, f32)>) -> Option<(ProjectPath, usize)> {
    let (down, released) = ui.input(|i| (i.pointer.primary_down(), i.pointer.primary_released()));
    if down {
        return None;
    }
    let path = app.editor.tab_drag.take()?;
    landing.filter(|_| released).map(|(to, _)| (path, to))
}

/// After `path`'s tab was moved from the strip: the strip keeps it in view next frame, rather than
/// the tab shown, whose place may have changed too.
fn keep_moved_in_view(app: &App, ui: &egui::Ui, state_id: egui::Id, path: ProjectPath) {
    let shown_at = app.session.current().and_then(|c| app.session.open_files().iter().position(|p| p == c));
    ui.data_mut(|d| {
        let state = d.get_temp_mut_or_default::<TabScroll>(state_id);
        (state.moved, state.shown_at) = (Some(path), shown_at);
    });
    ui.ctx().request_repaint();
}

/// While a tab is dragged with the pointer at `x`: by how much the strip scrolls this frame, near
/// an end of its `view` or past it, faster further out.
fn edge_scroll(ui: &egui::Ui, t: &Tokens, view: Rect, x: f32) -> f32 {
    let band = t.tab_height;
    let depth = (x - (view.right() - band)).max(0.0) - (view.left() + band - x).max(0.0);
    if depth == 0.0 {
        return 0.0;
    }
    ui.ctx().request_repaint();
    let bands_a_second = 10.0 * (depth / band).clamp(-2.0, 2.0);
    bands_a_second * band * ui.input(|i| i.stable_dt.min(0.1))
}

/// Says where a tab went, in the status bar's live region, after a `file.move_tab…` command `id`
/// that gave `result`.
pub(crate) fn say_tab_moved(app: &mut App, id: &str, result: &serde_json::Value) {
    if !id.starts_with("file.move_tab") {
        return;
    }
    let (Some(path), Some(at)) = (result["path"].as_str(), result["at"].as_u64()) else { return };
    let name = path.rsplit('/').next().unwrap_or(path);
    let said = tl!("{name} moved: tab {n} of {total}.")
        .replace("{n}", &(at + 1).to_string())
        .replace("{total}", &result["count"].to_string())
        .replace("{name}", name);
    app.view.status = Some((said, false));
}

/// Whether Move Tab Left or Move Tab Right (`id`) can move the tab at `at` of `count`, or why not.
pub(crate) fn can_move_tab(id: &str, at: usize, count: usize) -> Result<(), String> {
    if id == "file.move_tab_left" && at == 0 {
        Err(tl!("This tab is already the first.").to_owned())
    } else if id == "file.move_tab_right" && at + 1 >= count {
        Err(tl!("This tab is already the last.").to_owned())
    } else {
        Ok(())
    }
}

/// The widest the names of the tabs not shown may be for all the tabs to fit in `width` (#213),
/// and whether they still overflow with those names `min` wide (then the names are `min` wide).
/// `sizes` are the tabs' name widths and the widths around them; the shown tab's name is whole.
fn fit_tabs(sizes: &[(f32, f32)], shown: Option<usize>, width: f32, min: f32) -> (f32, bool) {
    if sizes.iter().map(|(name, around)| name + around).sum::<f32>() <= width {
        return (f32::INFINITY, false);
    }
    let fixed: f32 = sizes.iter().enumerate().map(|(i, (name, around))| if Some(i) == shown { name + around } else { *around }).sum();
    let mut names: Vec<f32> = sizes.iter().enumerate().filter(|(i, _)| Some(*i) != shown).map(|(_, (name, _))| *name).collect();
    names.sort_by(f32::total_cmp);
    // The shortest names stay whole while the room left, shared by the others, is wider.
    let mut room = width - fixed;
    for (k, name) in names.iter().enumerate() {
        let left = (names.len() - k) as f32;
        if name * left >= room {
            let cap = room / left;
            return if cap < min { (min, true) } else { (cap, false) };
        }
        room -= name;
    }
    (min, false)
}

/// The mouse wheel over the tab strip, when its tabs do not fit: by how much it scrolls them
/// (#213), a vertical wheel as a horizontal one, down or right to the tabs after.
fn wheel_scroll(ui: &egui::Ui, t: &Tokens, strip: Rect) -> f32 {
    let over = ui.input(|i| i.pointer.hover_pos()).is_some_and(|p| strip.contains(p) && ui.ctx().layer_id_at(p) == Some(ui.layer_id()));
    if !over {
        return 0.0;
    }
    ui.input(|i| {
        i.events
            .iter()
            .filter_map(|e| match e {
                egui::Event::MouseWheel { unit, delta, modifiers, .. } if !(modifiers.command || modifiers.ctrl) => {
                    let along = if delta.y.abs() >= delta.x.abs() { -delta.y } else { -delta.x };
                    Some(match unit {
                        egui::MouseWheelUnit::Point => along,
                        egui::MouseWheelUnit::Line | egui::MouseWheelUnit::Page => along * 2.0 * t.tab_height,
                    })
                }
                _ => None,
            })
            .sum()
    })
}

/// The arrow buttons at the ends of the `strip`, beside its `view`, while there are tabs that way.
/// `starts` and `widths` are the tabs', from the first one's left edge.
fn scroll_arrows(ui: &mut egui::Ui, t: &Tokens, (strip, view): (Rect, Rect), (starts, widths): (&[f32], &[f32]), offset: &mut f32) {
    let (arrow, count) = (view.left() - strip.left(), starts.len());
    let max_offset = (widths.iter().sum::<f32>() - view.width()).max(0.0);
    let left = Rect::from_min_size(strip.min, vec2(arrow, t.tab_height));
    let right = Rect::from_min_size(egui::pos2(strip.right() - arrow, strip.top()), vec2(arrow, t.tab_height));
    // Each arrow brings the next tab hidden that way, or the hidden part of one, into view.
    if *offset > 0.5
        && scroll_button(ui, t, left, "chevron-left", tl!("Scroll tabs left"), ui.scope_id().with("tab-scroll-left"))
        && let Some(i) = (0..count).rev().find(|&i| starts[i] < *offset - 0.5)
    {
        *offset = starts[i];
    }
    if *offset < max_offset - 0.5
        && scroll_button(ui, t, right, "chevron-right", tl!("Scroll tabs right"), ui.scope_id().with("tab-scroll-right"))
        && let Some(i) = (0..count).find(|&i| starts[i] + widths[i] > *offset + view.width() + 0.5)
    {
        *offset = starts[i] + widths[i] - view.width();
    }
}

/// An arrow button at an end of the tab strip that scrolls its tabs (#213).
fn scroll_button(ui: &mut egui::Ui, t: &Tokens, rect: Rect, icon: &str, name: &str, id: egui::Id) -> bool {
    let r = ui.interact(rect, id, Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    ui.painter().rect_filled(rect, 0.0, widgets::state_fill(t, &r, t.frame));
    if r.has_focus() {
        ui.painter().rect_stroke(rect.shrink(1.0), 0.0, egui::Stroke::new(2.0, t.accent), egui::StrokeKind::Inside);
    }
    icons::paint(ui, rect, icon, t.icon_size, if r.hovered() || r.has_focus() { t.text } else { t.text_muted });
    let clicked = r.clicked();
    let _ = r.on_hover_text(name);
    clicked
}

/// The context menu (#120) of the tab at `at` of `count`: closing it, the others, those to its
/// right or all, reopening closed ones, and moving it (#228). Each is an engine command, so a
/// script or an agent can do the same.
fn tab_menu(
    app: &App,
    ui: &mut egui::Ui,
    r: &egui::Response,
    path: &ProjectPath,
    (at, count): (usize, usize),
    action: &mut Option<(&'static str, Option<ProjectPath>)>,
) {
    let t = app.tokens;
    crate::side::context_menu(ui, r, |ui| {
        let entries: [(&'static str, &str, Option<&str>, bool); 8] = [
            ("file.close", tl!("Close Tab"), Some("x"), true),
            ("file.close_others", tl!("Close Other Tabs"), None, true),
            ("file.close_to_right", tl!("Close Tabs to the Right"), None, true),
            ("file.close_all", tl!("Close All Tabs"), None, false),
            ("file.reopen_closed", tl!("Reopen Closed Tab"), None, false),
            ("file.reopen_all_closed", tl!("Reopen All Closed Tabs"), None, false),
            ("file.move_tab_left", tl!("Move Tab Left"), None, true),
            ("file.move_tab_right", tl!("Move Tab Right"), None, true),
        ];
        for (n, (id, label, icon, of_tab)) in entries.into_iter().enumerate() {
            if matches!(n, 4 | 6) {
                ui.separator();
            }
            let enabled = match id {
                "file.close" => Ok(()),
                "file.move_tab_left" | "file.move_tab_right" => can_move_tab(id, at, count),
                "file.close_to_right" if at + 1 >= count => Err(tl!("No tab is to the right of this one.").to_owned()),
                _ => crate::ui_cmd::command_enabled(app, id),
            };
            if crate::top_bar::item(ui, &t, icon, label, app.keys.shortcut_text(id), enabled) {
                *action = Some((id, of_tab.then(|| path.clone())));
            }
        }
    });
}

/// The mouse wheel over the tab strip shows the tab before or after the one shown (#130): one tab
/// a notch, or every 50 points of a touchpad's scrolling.
fn wheel_step(app: &App, ui: &egui::Ui, strip: Rect) -> Option<ProjectPath> {
    let over = ui.input(|i| i.pointer.hover_pos()).is_some_and(|p| strip.contains(p) && ui.ctx().layer_id_at(p) == Some(ui.layer_id()));
    if !over {
        return None;
    }
    let id = ui.scope_id().with("tab-wheel");
    let mut moved = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(0.0);
    let mut steps = 0i32;
    ui.input(|i| {
        for e in &i.events {
            if let egui::Event::MouseWheel { unit, delta, modifiers, .. } = e {
                if modifiers.command || modifiers.ctrl {
                    continue;
                }
                // Down or right goes to the next tab.
                let along = if delta.y.abs() >= delta.x.abs() { -delta.y } else { -delta.x };
                match unit {
                    egui::MouseWheelUnit::Line | egui::MouseWheelUnit::Page => steps += along.signum() as i32,
                    egui::MouseWheelUnit::Point => moved += along,
                }
            }
        }
    });
    while moved.abs() >= 50.0 {
        steps += moved.signum() as i32;
        moved -= 50.0 * moved.signum();
    }
    ui.data_mut(|d| d.insert_temp(id, moved));
    if steps == 0 {
        return None;
    }
    let open = app.session.open_files();
    let at = app.session.current().and_then(|c| open.iter().position(|o| o == c))?;
    let to = (at as i64 + i64::from(steps)).clamp(0, open.len() as i64 - 1) as usize;
    open.get(to).filter(|_| to != at).cloned()
}

/// A toolbar edit: wrap the selection in `before`…`after`, or insert `before` + `placeholder` +
/// `after` and select the placeholder.
struct Wrap {
    before: &'static str,
    after: &'static str,
    placeholder: &'static str,
}

const fn wrap(before: &'static str, after: &'static str, placeholder: &'static str) -> Wrap {
    Wrap { before, after, placeholder }
}

/// The source edit of each `edit.*` command (Insert and Format menus, toolbar, shortcuts).
fn wrap_for(id: &str) -> Option<Wrap> {
    Some(match id {
        "edit.part" => wrap("\\part{", "}", "Title"),
        "edit.chapter" => wrap("\\chapter{", "}", "Title"),
        "edit.section" => wrap("\\section{", "}", "Title"),
        "edit.subsection" => wrap("\\subsection{", "}", "Title"),
        "edit.subsubsection" => wrap("\\subsubsection{", "}", "Title"),
        "edit.paragraph" => wrap("\\paragraph{", "}", "Title"),
        "edit.subparagraph" => wrap("\\subparagraph{", "}", "Title"),
        "edit.bold" => wrap("\\textbf{", "}", "text"),
        "edit.italic" => wrap("\\textit{", "}", "text"),
        "edit.code" => wrap("\\texttt{", "}", "code"),
        "edit.small_caps" => wrap("\\textsc{", "}", "text"),
        "edit.slanted" => wrap("\\textsl{", "}", "text"),
        "edit.superscript" => wrap("\\textsuperscript{", "}", "text"),
        "edit.subscript" => wrap("\\textsubscript{", "}", "text"),
        "edit.footnote" => wrap("\\footnote{", "}", "text"),
        "edit.math_inline" => wrap("\\(", "\\)", "x"),
        "edit.math_display" => wrap("\\[\n  ", "\n\\]", "x"),
        "edit.equation" => wrap("\\begin{equation}\n  ", "\n  \\label{eq:label}\n\\end{equation}", "x"),
        "edit.link" => wrap("\\href{https://}{", "}", "text"),
        "edit.figure" => FIGURE,
        "edit.table" => TABLE,
        "edit.itemize" => wrap("\\begin{itemize}\n  \\item ", "\n\\end{itemize}", "Item"),
        "edit.enumerate" => wrap("\\begin{enumerate}\n  \\item ", "\n\\end{enumerate}", "Item"),
        // Insert › Environments (#127).
        "edit.env.flushleft" => wrap("\\begin{flushleft}\n", "\n\\end{flushleft}", "Text"),
        "edit.env.flushright" => wrap("\\begin{flushright}\n", "\n\\end{flushright}", "Text"),
        "edit.env.center" => wrap("\\begin{center}\n", "\n\\end{center}", "Text"),
        "edit.env.quote" => wrap("\\begin{quote}\n", "\n\\end{quote}", "Quoted text"),
        "edit.env.quotation" => wrap("\\begin{quotation}\n", "\n\\end{quotation}", "Quoted text"),
        "edit.env.figure" => wrap("\\begin{figure}\n  \\centering\n  ", "\n  \\caption{Caption}\n  \\label{fig:label}\n\\end{figure}", "Content"),
        "edit.env.table" => wrap("\\begin{table}\n  \\centering\n  \\caption{Caption}\n  \\label{tab:label}\n  ", "\n\\end{table}", "Content"),
        "edit.env.description" => wrap("\\begin{description}\n  \\item[Term] ", "\n\\end{description}", "Description"),
        "edit.env.verse" => wrap("\\begin{verse}\n", "\n\\end{verse}", "Verse"),
        "edit.env.tabular" => wrap("\\begin{tabular}{ll}\n  ", "\n\\end{tabular}", "Cell & Cell \\\\"),
        "edit.env.verbatim" => wrap("\\begin{verbatim}\n", "\n\\end{verbatim}", "Text"),
        _ => return None,
    })
}

/// Runs an `edit.*` command with its parameters: `{key}` for a citation or a cross-reference, `{url,
/// text?}` for a link, `{text}` for a footnote, `{latex}` for a formula, `{image}` for a figure.
pub(crate) fn edit_with(app: &mut App, id: &str, params: &serde_json::Value) -> bool {
    // Undo and Redo in the conflict view take back and make again its choices.
    if let Some(path) = app.session.current().cloned()
        && crate::conflicts::shows(app, &path)
    {
        match id {
            "edit.undo" | "edit.redo" => crate::conflicts::undo(app, id == "edit.redo"),
            _ => app.view.status = Some((tl!("Settle the conflicts first, or go back to the text.").to_owned(), true)),
        }
        return true;
    }
    let shown_text = app.session.current().is_some_and(|p| matches!(app.session.project().get(p), Some(Contents::Text(_))));
    if !shown_text {
        return false;
    }
    // A .bib file shown as a table: Undo and Paste are the table's.
    if let Some(path) = app.session.current()
        && app.bib.shows(path)
        && crate::bib_view::available(path)
    {
        return crate::bib_view::command(app, id);
    }
    if let Some(case) = case_of(id) {
        change_case(app, case);
        return true;
    }
    // The formatted view makes its own edits; the others show the source they change.
    if let Some(done) = crate::formatted_edit::command(app, id, params) {
        return done;
    }
    if let Some(path) = app.session.current().cloned() {
        app.editor.formatted.set(&path, false);
    }
    // The paragraph styles are the document's sectioning levels.
    let heading = match id {
        "edit.heading_1" => Some(0),
        "edit.heading_2" => Some(1),
        "edit.heading_3" => Some(2),
        _ => None,
    };
    let resolved;
    let id = match heading {
        Some(level) => {
            resolved = format!("edit.{}", crate::formatted_bar::heading_commands(app)[level]);
            resolved.as_str()
        }
        None => id,
    };
    // A citation or a cross-reference from the project's entries, as in the formatted view.
    if matches!(id, "edit.cite" | "edit.ref") && params.get("key").and_then(serde_json::Value::as_str).is_none() {
        crate::insert_pick::open(app, if id == "edit.cite" { crate::insert_pick::Kind::Citation } else { crate::insert_pick::Kind::Reference });
        return true;
    }
    if let Some(done) = structure_in_source(app, id, params) {
        return done;
    }
    let reflow_width = crate::project_settings::reflow_width(app);
    let source = &mut app.editor.source;
    match id {
        "edit.find" | "edit.replace" => {
            let old = app.editor.find.take();
            app.editor.find = Some(crate::find_bar::FindBar::open(source, id == "edit.replace", old));
            return true;
        }
        "edit.undo" | "edit.redo" => {
            let sel = if id == "edit.undo" { source.doc.buffer.undo() } else { source.doc.buffer.redo() };
            if let Some(sel) = sel {
                let len = source.doc.buffer.len_chars();
                source.doc.selection = sel.clamp(len);
                source.reveal = true;
            }
            app.editor.focus = true;
            return true;
        }
        "edit.reflow" => {
            source.reflow_width = reflow_width;
            if !source.reflow() {
                app.view.status = Some((tl!("Nothing to reflow: these lines already fit Settings › Editor › Reflow width.").to_owned(), false));
            }
            app.editor.focus = true;
            return true;
        }
        "edit.indent_lines" | "edit.unindent_lines" => {
            let indent = unit_with(app, || texcraft_latex::indent::detect(&app.editor.source.doc.buffer.text()));
            app.editor.source.shift_selected_lines(id == "edit.indent_lines", &indent);
            app.editor.focus = true;
            return true;
        }
        "edit.delete_line" => {
            source.delete_lines();
            app.editor.focus = true;
            return true;
        }
        "edit.quick_fix" => {
            if !source.quick_fix() {
                app.view.status = Some((tl!("There is no problem on this line.").to_owned(), false));
            }
            app.editor.focus = true;
            return true;
        }
        "edit.comment" => {
            crate::review::start(app);
            // As after a Vim operator: the selection was used, Visual mode ends.
            app.editor.source.end_visual();
            return true;
        }
        "edit.cut" | "edit.copy" => {
            let ctx = app.ctx.clone();
            if !source.copy(&ctx, id == "edit.cut") {
                app.view.status = Some((tl!("Select some text first.").to_owned(), false));
            }
            app.editor.focus = true;
            return true;
        }
        "edit.paste" => {
            if let Err(reason) = crate::ui_cmd::enabled(app, id) {
                app.view.status = Some((reason, false));
                return true;
            }
            // The window reads the clipboard and sends its text to the editor, which has the
            // keyboard again by then.
            let now = app.ctx.input(|i| i.time);
            app.editor.source.ask_paste(now);
            app.ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
            app.editor.focus = true;
            return true;
        }
        "edit.suggest_mode" => {
            crate::suggest::toggle(app);
            return true;
        }
        "edit.accept_all" | "edit.reject_all" => {
            let command = if id == "edit.accept_all" { "review.accept_all" } else { "review.reject_all" };
            let Some(path) = app.session.current().cloned() else { return false };
            // The text as it was is kept in a version first: accepting all rewrites the file.
            if id == "edit.accept_all" {
                crate::autosave::keep_a_version(app);
            }
            if let Some(r) = app.run(command, json!({"path": path.as_str()})) {
                let (n, outdated) = (r["accepted"].as_u64().or(r["rejected"].as_u64()).unwrap_or(0), r["outdated"].as_array().map_or(0, Vec::len));
                let mut said = if id == "edit.accept_all" {
                    crate::i18n::trn(n as usize, "{n} suggestion accepted", "{n} suggestions accepted")
                } else {
                    crate::i18n::trn(n as usize, "{n} suggestion rejected", "{n} suggestions rejected")
                };
                if outdated > 0 {
                    said.push_str(&crate::i18n::trn(
                        outdated,
                        "; {n} overlapped another and is outdated",
                        "; {n} overlapped others and are outdated",
                    ));
                }
                app.view.status = Some((said, outdated > 0));
            }
            return true;
        }
        "edit.next_comment" | "edit.previous_comment" => {
            crate::review::step(app, id == "edit.next_comment");
            return true;
        }
        "edit.fold" | "edit.unfold" | "edit.fold_all" | "edit.unfold_all" => {
            let action = match id {
                "edit.fold" => texcraft_vim::Fold::Close,
                "edit.unfold" => texcraft_vim::Fold::Open,
                "edit.fold_all" => texcraft_vim::Fold::CloseAll,
                _ => texcraft_vim::Fold::OpenAll,
            };
            let said = source.fold(action);
            app.view.status = Some((said, false));
            app.editor.focus = true;
            return true;
        }
        "edit.comment_lines" | "edit.uncomment_lines" | "edit.toggle_line_comment" => {
            let how = match id {
                "edit.comment_lines" => crate::source::LineComment::Out,
                "edit.uncomment_lines" => crate::source::LineComment::In,
                _ => crate::source::LineComment::Toggle,
            };
            let none = if how == crate::source::LineComment::Out { tl!("No line to comment out.") } else { tl!("No commented line to uncomment.") };
            let said = source.comment_lines(how).unwrap_or_else(|| none.to_owned());
            app.view.status = Some((said, false));
            app.editor.focus = true;
            return true;
        }
        "edit.select_all" => {
            let len = source.doc.buffer.len_chars();
            source.select(0, len);
            app.editor.focus = true;
            return true;
        }
        "edit.goto_line" => {
            let prompt = crate::dialogs::Prompt {
                title: tl!("Go to Line"),
                label: tl!("Line number"),
                value: String::new(),
                action: tl!("Go"),
                command: "view.goto_line",
                params: Box::new(|_| json!({})),
                focus: true,
            };
            app.view.dialog = Some(crate::dialogs::Dialog::Prompt(prompt));
            return true;
        }
        _ => {}
    }
    match wrap_for(id) {
        Some(w) if shown_text => {
            let ctx = app.ctx.clone();
            apply_wrap(app, &ctx, &w);
            true
        }
        _ => false,
    }
}

fn case_of(id: &str) -> Option<texcraft_latex::case::Case> {
    use texcraft_latex::case::Case;
    Some(match id {
        "edit.case.upper" => Case::Upper,
        "edit.case.lower" => Case::Lower,
        "edit.case.title" => Case::Title,
        "edit.case.sentence" => Case::Sentence,
        _ => return None,
    })
}

/// Change Case (#124) on the selection, in either view: its letters, not its markup. The source
/// keeps the selection, so the formatted view shows the change where it was selected.
fn change_case(app: &mut App, case: texcraft_latex::case::Case) {
    let source = &mut app.editor.source;
    let r = source.doc.selection.primary();
    if r.is_empty() {
        app.view.status = Some((tl!("Select some text first.").to_owned(), false));
        return;
    }
    let (start, end) = (r.start(), r.end());
    let before = source.doc.buffer.slice(start, end);
    let after = texcraft_latex::case::change(&before, case);
    if after == before {
        app.view.status = Some((tl!("The selection's case is already that.").to_owned(), false));
        return;
    }
    let length = after.chars().count();
    let Ok(tx) = Transaction::new(vec![texcraft_buffer::Change { start, end, text: after }]) else { return };
    let selected = source.doc.selection.clone();
    let then = Selection::single(start, start + length);
    if source.doc.buffer.edit(tx, &selected, &then, EditKind::Other).is_ok() {
        source.doc.selection = then;
    }
    app.editor.focus = true;
}

/// The structural commands and those with parameters, on the source at the caret: what the
/// formatted view does, made in the source. `None` for the other commands.
fn structure_in_source(app: &mut App, id: &str, params: &serde_json::Value) -> Option<bool> {
    use texcraft_latex::edit;
    let text = app.editor.source.doc.buffer.text();
    let at = crate::formatted_edit::caret_byte(app);
    let param = |k: &str| params.get(k).and_then(serde_json::Value::as_str).map(str::to_owned);
    let made = match id {
        "edit.body" => match edit::set_body(&text, at) {
            Some(changes) => Ok((edit::map_offset(&changes, at), changes)),
            None => Err(tl!("The caret is in body text already.")),
        },
        "edit.indent" | "edit.outdent" => {
            let e = if id == "edit.indent" { edit::indent(&text, at) } else { edit::outdent(&text, at) };
            match e {
                Some(e) => Ok((e.caret, e.changes)),
                None if id == "edit.indent" => Err(tl!("Put the caret in a list item after the first to indent it.")),
                None => Err(tl!("Put the caret in a list item to outdent it.")),
            }
        }
        _ => {
            let inserted = match (id, param("key"), param("url"), param("text"), param("latex")) {
                ("edit.cite", Some(key), ..) => return Some(insert_atom(app, &text, &format!("\\cite{{{key}}}"))),
                ("edit.ref", Some(key), ..) => {
                    let command = crate::formatted_edit::ref_command(app);
                    return Some(insert_atom(app, &text, &format!("\\{command}{{{key}}}")));
                }
                ("edit.link", _, Some(url), text, _) => match text.filter(|t| !t.is_empty()) {
                    Some(t) => format!("\\href{{{url}}}{{{}}}", edit::escape(&t)),
                    None => format!("\\url{{{url}}}"),
                },
                ("edit.footnote", _, _, Some(t), _) => format!("\\footnote{{{}}}", edit::escape(&t)),
                ("edit.math_inline", .., Some(m)) => format!("\\({m}\\)"),
                // A table of the size asked (#138), on lines of its own.
                ("edit.table", ..) if params.get("rows").is_some() || params.get("columns").is_some() => {
                    let size =
                        |k: &str| params.get(k).and_then(serde_json::Value::as_u64).map_or(2, |n| usize::try_from(n).unwrap_or(edit::TABLE_MAX));
                    let at = app.editor.source.doc.buffer.char_to_byte(app.editor.source.doc.selection.primary().start());
                    let lead = if text.get(..at).is_none_or(|b| b.is_empty() || b.ends_with('\n')) { "" } else { "\n" };
                    format!("{lead}{}\n", edit::new_table(size("rows"), size("columns")))
                }
                ("edit.math_display", .., Some(m)) => format!("\\[\n  {m}\n\\]"),
                ("edit.equation", .., Some(m)) => format!("\\begin{{equation}}\n  {m}\n\\end{{equation}}"),
                _ => return None,
            };
            let sel = app.editor.source.doc.selection.primary();
            let (a, b) = (sel.start(), sel.end());
            let b0 = app.editor.source.doc.buffer.char_to_byte(a);
            let b1 = app.editor.source.doc.buffer.char_to_byte(b);
            Ok((b0 + inserted.len(), vec![edit::Change { range: b0..b1, text: inserted }]))
        }
    };
    commit_in_source(app, &text, made);
    Some(true)
}

/// A citation or a cross-reference after the selection (or at the caret), tied to the word before
/// it with `~` as in the formatted view; the caret after it.
fn insert_atom(app: &mut App, text: &str, source: &str) -> bool {
    let doc = &app.editor.source.doc;
    let end = doc.buffer.char_to_byte(doc.selection.primary().end());
    let after_word = text.get(..end).and_then(|s| s.chars().next_back()).is_some_and(char::is_alphanumeric);
    let inserted = if after_word { format!("~{source}") } else { source.to_owned() };
    let caret = end + inserted.len();
    commit_in_source(app, text, Ok((caret, vec![texcraft_latex::edit::Change { range: end..end, text: inserted }])));
    true
}

/// Makes `made` (the changes of `text`, the caret's byte after them) one undoable edit of the
/// source, or says why there are none.
fn commit_in_source(app: &mut App, text: &str, made: Result<(usize, Vec<texcraft_latex::edit::Change>), &str>) {
    use texcraft_latex::edit;
    match made {
        Ok((caret, changes)) => {
            let source = &mut app.editor.source;
            let doc = &mut source.doc;
            let list = changes
                .iter()
                .map(|c| texcraft_buffer::Change {
                    start: doc.buffer.byte_to_char(c.range.start),
                    end: doc.buffer.byte_to_char(c.range.end),
                    text: c.text.clone(),
                })
                .collect();
            let new = edit::apply(text, &changes);
            let caret = new.get(..caret).map_or(0, |s| s.chars().count());
            let before = doc.selection.clone();
            if let Ok(tx) = Transaction::new(list)
                && doc.buffer.edit(tx, &before, &Selection::single(caret, caret), EditKind::Other).is_ok()
            {
                doc.buffer.seal();
                source.select(caret, caret);
                source.reveal = true;
            }
        }
        Err(why) => app.view.status = Some((why.to_owned(), false)),
    }
    app.editor.focus = true;
}

const FIGURE: Wrap = wrap(
    "\\begin{figure}[htbp]\n  \\centering\n  \\includegraphics[width=0.8\\linewidth]{",
    "}\n  \\caption{Caption}\n  \\label{fig:label}\n\\end{figure}\n",
    "image",
);
const TABLE: Wrap = wrap(
    "\\begin{table}[htbp]\n  \\centering\n  \\begin{tabular}{ll}\n    ",
    " & \\\\\n     & \\\\\n  \\end{tabular}\n  \\caption{Caption}\n  \\label{tab:label}\n\\end{table}\n",
    "Cell",
);

/// An entry of a toolbar drop-down; returns whether it was chosen.
fn menu_entry(ui: &mut egui::Ui, text: impl Into<egui::WidgetText>) -> bool {
    let chosen = ui.add(egui::Button::new(text).frame_when_inactive(false)).clicked();
    if chosen {
        ui.close();
    }
    chosen
}

/// How many of the toolbar's first buttons the mode switch keeps its labels for, and the Suggest
/// switch.
const WITH_MODE_LABELS: usize = 5;
const WITH_SUGGEST_LABEL: usize = 6;

/// The label of command `id` (`label`, its English), translated: a toolbar entry is named as the
/// command is in the menus and the shortcuts list.
fn cmd(id: &str, label: &'static str) -> &'static str {
    crate::i18n::tid(id, label)
}

/// A toolbar button that opens a menu of commands, each named as in the menus.
fn drop_down(app: &App, ui: &mut egui::Ui, (icon, label): (&str, &str), entries: &[&'static str], chosen: &mut Option<&'static str>) {
    let t = app.tokens;
    let button = widgets::icon_button(ui, &t, icon, label, true);
    crate::widgets::keyboard_menu(ui, &button);
    egui::Popup::menu(&button).show(|ui| {
        ui.set_min_width(180.0);
        for id in entries {
            if *id == "edit.symbols" {
                ui.separator();
            }
            if menu_entry(ui, toolbar::name(app, id)) {
                *chosen = Some(id);
            }
        }
    });
}

/// The source's Heading menu: Body Text and the sectioning levels, each in its heading's size.
fn heading_menu(ui: &mut egui::Ui, t: &Tokens, chosen: &mut Option<&'static str>) {
    let heading = widgets::icon_button(ui, t, "heading-1", tl!("Heading"), true);
    crate::widgets::keyboard_menu(ui, &heading);
    egui::Popup::menu(&heading).show(|ui| {
        ui.set_min_width(180.0);
        // Overleaf's levels, from body text down (docs/ui-parity.md).
        for (label, id, size) in [
            (cmd("edit.body", tn!("Body Text")), "edit.body", 13.0),
            (cmd("edit.section", tn!("Section")), "edit.section", 16.0),
            (cmd("edit.subsection", tn!("Subsection")), "edit.subsection", 14.5),
            (cmd("edit.subsubsection", tn!("Subsubsection")), "edit.subsubsection", 13.5),
            (cmd("edit.paragraph", tn!("Paragraph Heading")), "edit.paragraph", 13.0),
            (cmd("edit.subparagraph", tn!("Subparagraph Heading")), "edit.subparagraph", 12.5),
        ] {
            let face = if id == "edit.body" { egui::FontFamily::Proportional } else { crate::fonts::semibold() };
            if menu_entry(ui, egui::RichText::new(label).font(egui::FontId::new(size, face))) {
                *chosen = Some(id);
            }
        }
    });
}

/// Item `id` of the source's toolbar ([`toolbar::SEPARATOR`] aside).
fn source_item(app: &App, ui: &mut egui::Ui, id: &'static str, chosen: &mut Option<&'static str>) {
    let t = app.tokens;
    match id {
        toolbar::HEADING => heading_menu(ui, &t, chosen),
        toolbar::FORMULA | toolbar::REFERENCES => {
            let (icon, label) = if id == toolbar::FORMULA { ("sigma", tl!("Formula")) } else { ("tag", tl!("References")) };
            drop_down(app, ui, (icon, label), &toolbar::entries(Bar::Source, id), chosen);
        }
        // The table's size from a grid (#138).
        "edit.table" => {
            let _ = crate::table_pick::button(ui, &t, &toolbar::name(app, id));
        }
        _ => {
            if toolbar::command_button(app, ui, id, false).clicked() {
                *chosen = Some(id);
            }
        }
    }
}

/// The width [`history`] takes: two buttons and the space after them.
fn history_width(t: &Tokens) -> f32 {
    2.0 * (t.toolbar_height - 2.0 * t.unit + 2.0) + t.unit
}

/// Whether Undo and Redo fit with all of `tools` and the row's end (`right_end`): in a narrow pane
/// they give way first, being in the Edit menu and a shortcut away.
fn fits_history(ui: &egui::Ui, t: &Tokens, right_end: f32, tools: f32) -> bool {
    ui.max_rect().right() - ui.cursor().left() - right_end >= history_width(t) + tools
}

/// Undo and Redo, first among the tools as in the Edit menu, each greyed out with nothing to take
/// back or make again (#121).
fn history(app: &App, ui: &mut egui::Ui, t: &Tokens, chosen: &mut Option<&'static str>) {
    ui.add_space(t.unit);
    for (icon, id, english) in [("undo-2", "edit.undo", tn!("Undo")), ("redo-2", "edit.redo", tn!("Redo"))] {
        let label = cmd(id, english);
        let tip = match app.keys.shortcut_text(id) {
            Some(keys) => format!("{label} ({keys})"),
            None => label.to_owned(),
        };
        let enabled = crate::ui_cmd::enabled(app, id).is_ok();
        if widgets::icon_button_tip(ui, t, icon, (label, &tip), enabled).clicked() {
            *chosen = Some(id);
        }
    }
}

fn toolbar(app: &mut App, ui: &mut egui::Ui) {
    let t = app.tokens;
    let mut chosen: Option<&'static str> = None;
    // The pane may be wider than what is shown of it: lay out for what is visible.
    let visible = ui.available_width().min(ui.clip_rect().right() - ui.cursor().left());
    // A .bib file's toolbar has its own tools, none to choose.
    let bib_file = app.session.current().is_some_and(crate::bib_view::available);
    let row = ui.allocate_ui_with_layout(vec2(visible, t.toolbar_height), Layout::left_to_right(Align::Center), |ui| {
        ui.set_max_width(visible);
        ui.painter().rect_filled(ui.max_rect(), 0.0, t.surface);
        ui.spacing_mut().item_spacing.x = 2.0;
        ui.add_space(t.unit * 2.0);
        let path = app.session.current().cloned();
        // A .bib file's other view is its table (#98).
        let bib = path.as_ref().is_some_and(crate::bib_view::available);
        let can = bib || path.as_ref().is_some_and(crate::formatted::available);
        let on = path.as_ref().is_some_and(|p| if bib { app.bib.shows(p) } else { app.editor.formatted.shows(p) });
        let items = toolbar::items(app, if on { Bar::Formatted } else { Bar::Source });
        let only_tex = tl!("Only LaTeX files (.tex) have a formatted view.");
        let other = if bib { tl!("Tabular") } else { tl!("Formatted") };
        let options = [(tl!("Source"), None), (other, if can { None } else { Some(only_tex) })];
        // What the right end needs: Find and the More menu, and the margin after them.
        let right_end = 2.0 * (t.toolbar_height - 2.0 * t.unit + 2.0) + 3.0 * t.unit;
        // What the labels give way to: the first groups keep the mode switch's labels, and the
        // Suggest switch's, from going icon-only (each still named and explained on hover).
        let room = ui.max_rect().right() - ui.cursor().left() - right_end - t.unit;
        let labels = [options[0].0, options[1].0];
        let suggest_small = crate::suggest::switch_width(ui, &t, true);
        // A .bib file's tools (#113) keep the labels when there is room for them and a search.
        let (for_mode, for_suggest) = if bib {
            let tools = crate::bib_view::tools_width(&t);
            (tools, tools)
        } else {
            // The source's first buttons in both views, so that the switches do not change as
            // the view does.
            let source = toolbar::items(app, Bar::Source);
            (toolbar::leading_width(ui, &t, &source, WITH_MODE_LABELS), toolbar::leading_width(ui, &t, &source, WITH_SUGGEST_LABEL))
        };
        let mode_compact = room - widgets::segmented_width(ui, &t, &labels, false) - suggest_small < for_mode;
        let mode_width = widgets::segmented_width(ui, &t, &labels, mode_compact);
        let suggest_compact = room - mode_width - crate::suggest::switch_width(ui, &t, false) < for_suggest;
        let mode_icons = match (mode_compact, bib) {
            (false, _) => widgets::SegmentIcons::None,
            (true, true) => widgets::SegmentIcons::Only(&["code", "table"]),
            (true, false) => widgets::SegmentIcons::Only(&["code", "type"]),
        };
        if let (Some(choice), Some(path)) = (widgets::segmented_with(ui, &t, "mode", &options, usize::from(on), mode_icons), path.as_ref()) {
            if bib {
                crate::bib_view::switch(app, path, choice == 1);
            } else if overview_shown(app) {
                // Out of the slide overview, into the view chosen at the slide chosen (#114).
                app.editor.formatted.overview = false;
                app.editor.formatted.set(path, choice == 1);
                if choice == 1 {
                    app.editor.formatted.editing.focus = true;
                    app.editor.formatted.editing.reveal = true;
                } else {
                    app.editor.source.reveal = true;
                }
            } else {
                crate::formatted::switch(app, path, choice == 1);
            }
            if choice == 0 {
                app.editor.focus = true;
            }
        }
        // A .bib file has its own tools, in Source as in Tabular (#113): nothing to format.
        if bib && let Some(path) = path.as_ref() {
            let tabular = app.bib.shows(path);
            if fits_history(ui, &t, right_end, crate::bib_view::tools_width(&t)) {
                history(app, ui, &t, &mut chosen);
            }
            if !tabular {
                ui.add_space(t.unit);
                if crate::suggest::switch(app, ui, suggest_compact) {
                    chosen = Some("edit.suggest_mode");
                }
            }
            if let Some(id) = crate::bib_view::tools(app, ui, path, tabular) {
                chosen = Some(id);
            }
            return;
        }
        if !on {
            ui.add_space(t.unit);
            if crate::suggest::switch(app, ui, suggest_compact) {
                chosen = Some("edit.suggest_mode");
            }
        }
        // A presentation's slide overview, and back, in either view (#114).
        if crate::formatted::slides_shown(app) {
            ui.add_space(t.unit);
            let label = tl!("Slide Overview");
            let tip = match app.keys.shortcut_text("view.slide_overview") {
                Some(keys) => format!("{label} ({keys})"),
                None => label.to_owned(),
            };
            if widgets::icon_toggle_tip(ui, &t, "layout-grid", (label, &tip), app.editor.formatted.overview).clicked() {
                chosen = Some("view.slide_overview");
            }
        }
        // The overview has no text to format nor to find.
        if overview_shown(app) {
            return;
        }
        let tools = toolbar::full_width(ui, &t, &items);
        if fits_history(ui, &t, right_end, tools) {
            history(app, ui, &t, &mut chosen);
        }
        if on {
            crate::formatted_bar::show(app, ui, &items, &mut chosen);
            return;
        }
        // Room for Find and the More menu on the right.
        let room = ui.max_rect().right() - ui.cursor().left() - right_end;
        let overflow = toolbar::lay_out(ui, &t, &items, room, |ui, id| source_item(app, ui, id, &mut chosen));
        // At the row's end, in reading order: More formatting, then Find.
        widgets::right_aligned(ui, "editor-tools-end", |ui| {
            if overflow.any() {
                toolbar::more_menu(app, ui, Bar::Source, &overflow, &mut chosen);
            }
            if widgets::icon_button(ui, &t, "search", tl!("Find and replace"), true).clicked() {
                chosen = Some("edit.replace");
            }
            ui.add_space(t.unit * 2.0);
        });
    });
    // Customize Toolbar…, on a right click on the toolbar.
    if !bib_file {
        toolbar::context_menu(app, ui, row.response.rect, &mut chosen);
    }
    if let Some(id) = chosen {
        crate::ui_cmd::run(app, id);
    }
    if let Some((rows, columns)) = crate::table_pick::take(ui.ctx()) {
        crate::ui_cmd::run_with(app, "edit.table", &json!({"rows": rows, "columns": columns}));
    }
}

/// Whether the slide overview is shown in place of the file's view.
fn overview_shown(app: &App) -> bool {
    app.editor.formatted.overview && crate::formatted::slides_shown(app)
}

pub(crate) fn divider(ui: &mut egui::Ui, t: &Tokens) {
    ui.add_space(t.unit);
    let (rect, _) = ui.allocate_exact_size(vec2(1.0, t.toolbar_height - 4.0 * t.unit), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, t.separator);
    ui.add_space(t.unit);
}

fn editor_id(path: &ProjectPath) -> egui::Id {
    egui::Id::unique(("editor", path.as_str()))
}

/// Applies a toolbar edit at the editor's selection, as one undoable edit. The text goes to the
/// session with the editor's next frame.
fn apply_wrap(app: &mut App, _ctx: &egui::Context, w: &Wrap) {
    let source = &mut app.editor.source;
    let doc = &mut source.doc;
    let r = doc.selection.primary();
    let (a, mut b) = (r.start(), r.end());
    let mut selected = doc.buffer.slice(a, b);
    // Whole lines selected for an environment: their last line break stays after `\end`, so no
    // blank line is made inside it (#127).
    if w.after.starts_with('\n') && selected.len() > 1 && selected.ends_with('\n') {
        selected.pop();
        b -= 1;
    }
    let inner = if selected.is_empty() { w.placeholder.to_owned() } else { selected };
    let replacement = format!("{}{inner}{}", w.before, w.after);
    let select_from = a + w.before.chars().count();
    let after = Selection::single(select_from, select_from + inner.chars().count());
    let before = doc.selection.clone();
    if doc.buffer.edit(Transaction::replace(a, b, &replacement), &before, &after, EditKind::Other).is_ok() {
        doc.buffer.seal();
        source.select(select_from, select_from + inner.chars().count());
        source.reveal = true;
    }
}

/// The completion list at `at`, when asked for: the user's snippets by their abbreviation first,
/// then the language server's. A snippet chosen in it is inserted.
fn complete(app: &mut App, ui: &egui::Ui, path: &ProjectPath, at: Option<(usize, usize)>) {
    if let Some(id) = app.editor.source.wants_snippet.take() {
        crate::snippets::insert(app, &serde_json::json!({ "id": id }));
    }
    let Some((line, column)) = at else { return };
    let before: String = app.editor.source.doc.buffer.line(line).chars().take(column).collect();
    let mut items = crate::snippets::completions(app, &before);
    items.extend(app.session.complete(path, line, column));
    app.editor.source.offer(items);
    ui.ctx().request_repaint();
}

/// Lines (from 0) of `path` with warnings or errors.
/// The problem popup's AI part: for a build message, when a model is connected, its explanation.
fn explanation_in_popup(app: &mut App, path: &ProjectPath) {
    let offered = crate::ai::offered(app);
    let blocked = crate::ai::explain_blocked(app);
    let Some(popup) = app.editor.source.popup.as_mut() else { return };
    for item in &mut popup.items {
        item.ai = None;
    }
    // The first build message's: Explain asks about the message's line.
    let Some(item) = popup.items.iter_mut().find(|i| i.problem.build).filter(|_| offered) else { return };
    let line = u32::try_from(item.problem.line + 1).ok();
    let message = app.session.last_outcome().and_then(|o| {
        o.diagnostics.iter().find(|d| d.file.as_deref() == Some(path.as_str()) && d.line == line && d.message == item.problem.message).cloned()
    });
    if let Some(d) = message {
        item.ai = Some((app.session.ai_explanation(&d).cloned(), blocked));
    }
}

/// Fills in the fixes of the open popup's problems on `line` (from 0) that have none yet: a
/// grammar problem's replacements, a misspelled word's spellings, the language server's fixes of
/// the others. Each of the server's fixes goes to the problem it was made for: the one with its
/// message whose text it edits, or else the first with its message. One made for another problem
/// of the line with the same message, which the popup does not show, is left out (#278).
fn popup_fixes(app: &mut App, path: &ProjectPath, line: usize) {
    let Some(popup) = app.editor.source.popup.as_ref() else { return };
    let wanted: Vec<crate::source::Problem> =
        popup.items.iter().filter(|i| i.fixes.is_none() && i.problem.line == line).map(|i| i.problem.clone()).collect();
    let mut found: Vec<Vec<texcraft_engine::Fix>> = vec![Vec::new(); wanted.len()];
    if wanted.iter().any(|p| !p.spelling && p.grammar.is_none()) {
        let b = &app.editor.source.doc.buffer;
        let last = b.len_lines().saturating_sub(1);
        let at = |e: &texcraft_engine::TextEdit| {
            let l = e.line.min(last);
            (b.line_to_char(l) + e.column).min(b.line_end(l))
        };
        // The problems' own fixes, and each fix applied to every hint of its kind in the file.
        for fix in app.session.fixes(path, line) {
            let same = |p: &crate::source::Problem| fix.problem.as_deref() == Some(p.message.as_str()) && !p.spelling && p.grammar.is_none();
            let place = fix.edits.first().map(at);
            let own = wanted.iter().position(|p| same(p) && place.is_some_and(|c| p.start <= c && c <= p.end));
            let others =
                || fix.everywhere == 0 && app.editor.source.problems.iter().any(|p| same(p) && place.is_some_and(|c| p.start <= c && c <= p.end));
            if let Some(i) = own.or_else(|| if others() { None } else { wanted.iter().position(same) }) {
                found[i].push(fix);
            }
        }
    }
    for (problem, fixes) in wanted.iter().zip(found.iter_mut()) {
        if problem.grammar.is_some() {
            *fixes = problem.fixes.clone();
        } else if problem.spelling {
            *fixes = crate::spell::fixes(app, problem);
        }
    }
    let Some(popup) = app.editor.source.popup.as_mut() else { return };
    for (problem, fixes) in wanted.into_iter().zip(found) {
        if let Some(item) = popup.items.iter_mut().find(|i| i.fixes.is_none() && i.problem == problem) {
            item.fixes = Some(fixes);
        }
    }
}

/// The problems in the shown file's text: the language server's hints, and the last build's
/// errors and warnings, placed on the word at their column (or the line's text).
fn problems(app: &mut App, path: &ProjectPath, ctx: &egui::Context) -> Vec<crate::source::Problem> {
    let b = &app.editor.source.doc.buffer;
    let last = b.len_lines().saturating_sub(1);
    let at = |line: usize, col: usize| {
        let line = line.min(last);
        (b.line_to_char(line) + col).min(b.line_end(line))
    };
    let mut out: Vec<crate::source::Problem> = app
        .session
        .lint(path)
        .iter()
        .map(|h| crate::source::Problem {
            start: at(h.line, h.column),
            end: at(h.end_line, h.end_column),
            line: h.line,
            severity: h.severity,
            message: h.message.clone(),
            help: Vec::new(),
            fixes: Vec::new(),
            build: false,
            spelling: false,
            grammar: None,
        })
        .collect();
    let b = &app.editor.source.doc.buffer;
    if let Some(outcome) = app.session.last_outcome() {
        for d in outcome
            .diagnostics
            .iter()
            .filter(|d| d.file.as_deref() == Some(path.as_str()) && d.severity >= Severity::Warning && !app.session.is_hidden(d))
        {
            let Some(line) = d.line.map(|l| (l.saturating_sub(1) as usize).min(last)) else { continue };
            let text: Vec<char> = b.line(line).chars().collect();
            let span = d
                .column
                .zip(d.end_column)
                .map(|(c, e)| ((c.saturating_sub(1) as usize).min(text.len()), (e.saturating_sub(1) as usize).min(text.len())));
            let (start, end) = match (span, d.column.map(|c| (c.saturating_sub(1) as usize).min(text.len()))) {
                (Some((c, e)), _) if e > c => (c, e),
                (_, Some(c)) => {
                    let end = (c + 1..=text.len()).find(|i| *i == text.len() || text[*i].is_whitespace()).unwrap_or(text.len());
                    (c, end.max(c + 1).min(text.len().max(c)))
                }
                _ => (text.iter().take_while(|c| c.is_whitespace()).count(), text.len()),
            };
            let base = b.line_to_char(line);
            // The build's fixes: columns from 1 on the message's line.
            let fixes = d
                .fixes
                .iter()
                .enumerate()
                .map(|(i, f)| texcraft_engine::Fix {
                    title: if let Some(title) = &f.title {
                        title.clone()
                    } else if f.replacement.is_empty() {
                        tl!("Remove it").to_owned()
                    } else {
                        tl!("Change to “{text}”").replace("{text}", &f.replacement)
                    },
                    edits: vec![texcraft_engine::TextEdit {
                        line,
                        column: f.column.saturating_sub(1) as usize,
                        end_line: line,
                        end_column: f.end_column.saturating_sub(1) as usize,
                        text: f.replacement.clone(),
                    }],
                    preferred: i == 0,
                    problem: Some(d.message.clone()),
                    everywhere: 0,
                })
                .collect();
            out.push(crate::source::Problem {
                start: base + start,
                end: base + end,
                line,
                severity: d.severity,
                message: d.message.clone(),
                help: d.help.clone(),
                fixes,
                build: true,
                spelling: false,
                grammar: None,
            });
        }
    }
    out.extend(crate::spell::problems(app, path));
    out.extend(crate::grammar::problems(app, path, ctx));
    out.sort_by_key(|p| p.start);
    out
}

/// The gutter's markers: the last build's errors and warnings, and the language server's hints
/// on the text as it is now.
fn markers(app: &mut App, path: &ProjectPath) -> Markers {
    let mut out = Markers::new();
    for hint in app.session.lint(path) {
        let line = hint.line as u32;
        if out.get(&line).is_none_or(|(s, _)| *s < hint.severity) {
            out.insert(line, (hint.severity, hint.message.clone()));
        }
    }
    let Some(outcome) = app.session.last_outcome() else { return out };
    for d in outcome
        .diagnostics
        .iter()
        .filter(|d| d.file.as_deref() == Some(path.as_str()) && d.severity >= Severity::Warning && !app.session.is_hidden(d))
    {
        let Some(line) = d.line.map(|l| l.saturating_sub(1)) else { continue };
        match out.get(&line) {
            Some((s, _)) if *s >= d.severity => {}
            _ => {
                out.insert(line, (d.severity, d.message.clone()));
            }
        }
    }
    // Where TeX noticed a problem that starts elsewhere: marked too, saying where it starts.
    for d in outcome.diagnostics.iter().filter(|d| d.severity >= Severity::Warning && !app.session.is_hidden(d)) {
        let (Some(noticed), Some(file)) = (&d.noticed, &d.file) else { continue };
        let Some(line) = noticed.line.filter(|_| noticed.file == path.as_str()).map(|l| l.saturating_sub(1)) else { continue };
        if out.get(&line).is_none_or(|(s, _)| *s < d.severity) {
            let start = d.line.map_or_else(|| file.clone(), |l| format!("{file}:{l}"));
            out.insert(line, (d.severity, tf!("{message} (it starts at {place})", message = d.message, place = start)));
        }
    }
    out
}

/// The text's context menu, opened by a right-click or from the keyboard (Shift+F10, the Menu
/// key, which give the menu's first entry the keyboard): the clipboard, Select All, and the
/// commands on the selection or the caret's place. Each entry runs its Edit menu command and
/// shows that command's shortcut.
fn context_menu(app: &mut App, ui: &mut egui::Ui, r: &egui::Response) {
    let t = app.tokens;
    // Opened from the keyboard: whether its first entry is still to get the keyboard.
    let by_key = r.id.with("menu-by-key");
    let mut menu = egui::Popup::context_menu(r);
    if r.has_focus()
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, egui::Key::F10) || i.consume_key(egui::Modifiers::NONE, egui::Key::Menu))
    {
        ui.data_mut(|d| d.insert_temp(by_key, true));
        menu = menu.open_memory(egui::SetOpenCommand::Bool(true));
    }
    let keyed = ui.data(|d| d.get_temp::<bool>(by_key));
    // The selection as the menu opened: Add a Comment is on it, whatever the frames until an entry
    // is chosen do to the editor's selection (the Review panel opening, the pointer's press).
    let kept_id = r.id.with("menu-selection");
    if r.secondary_clicked() || keyed == Some(true) {
        let p = app.editor.source.doc.selection.primary();
        ui.data_mut(|d| d.insert_temp(kept_id, (p.start(), p.end())));
    }
    let kept = ui.data(|d| d.get_temp::<(usize, usize)>(kept_id)).filter(|(start, end)| start < end);
    if keyed.is_some() {
        let source = &app.editor.source;
        let at = source.screen_rect(source.caret()).map_or(r.rect.left_top(), |c| c.left_bottom());
        menu = menu.at_position(at);
    }
    let mut entries = vec![
        Some(("edit.cut", tl!("Cut"))),
        Some(("edit.copy", tl!("Copy"))),
        Some(("edit.paste", tl!("Paste"))),
        Some(("edit.select_all", tl!("Select All"))),
        None,
    ];
    if app.editor.source.selected().is_some() || kept.is_some() {
        entries.push(Some(("edit.comment", tl!("Add a Comment"))));
        // `%` at the start of the selected lines, or taken away (#172).
        entries.push(Some(("edit.toggle_line_comment", tl!("Toggle Line Comment"))));
    }
    if app.editor.source.on_problem() {
        entries.push(Some(("edit.quick_fix", tl!("Quick Fix"))));
    }
    entries.push(Some(("view.show_in_pdf", tl!("Show in PDF"))));
    // AI (issue #60): on a selection, Edit with AI… opens the AI Chat panel with it, no submenu
    // (the rewrites are in the Edit menu and the panel's quick actions); elsewhere, Make with AI….
    if crate::ai::offered(app) {
        entries.push(None);
        if app.editor.source.selected().is_some() || kept.is_some() {
            entries.push(Some(("edit.ai_edit", tl!("Edit with AI…"))));
        } else {
            entries.push(Some(("edit.ai_make", tl!("Make with AI…"))));
        }
        entries.push(Some(("edit.ai_grammar", tl!("Check Grammar with AI"))));
    }
    // On a grammar problem: its message, its replacements, Ignore and Turn Off This Rule.
    let grammar = app.editor.source.grammar_at_caret().cloned();
    // On a misspelled word: its spellings, Add to Dictionary and Ignore come first.
    let misspelled = app.editor.source.misspelling_at_caret().map(|p| app.editor.source.doc.buffer.slice(p.start, p.end));
    let spelling = misspelled.map(|w| crate::spell::suggestions(app, &w));
    let mut chosen = None;
    let mut spell_choice: Option<(&'static str, serde_json::Value)> = None;
    let shown = menu.show(|ui| {
        ui.set_min_width(220.0);
        let mut focus = keyed == Some(true);
        if let Some(offered) = &spelling {
            if offered.is_empty() {
                ui.label(egui::RichText::new(tl!("No spellings to offer")).font(t.small()).color(t.text_muted));
            }
            let changes = offered.iter().map(|s| ("edit.spelling.replace", tl!("Change to “{text}”").replace("{text}", s), json!({"text": s})));
            let others = [
                ("edit.spelling.add", tl!("Add to Dictionary").to_owned(), json!({})),
                ("edit.spelling.ignore", tl!("Ignore").to_owned(), json!({})),
            ];
            for (id, label, params) in changes.chain(others) {
                let icon = if id == "edit.spelling.replace" { Some("pencil") } else { crate::top_bar::icon_for(id) };
                let item = crate::top_bar::item_response(ui, &t, icon, &label, None, Ok(()));
                if std::mem::take(&mut focus) {
                    item.request_focus();
                }
                if item.clicked() {
                    spell_choice = Some((id, params));
                }
            }
            ui.separator();
        }
        if let Some(problem) = &grammar {
            ui.label(egui::RichText::new(&problem.message).font(t.small()).color(t.text_muted));
            let changes = problem.fixes.iter().map(|f| {
                let text = f.edits.first().map(|e| e.text.clone()).unwrap_or_default();
                ("edit.grammar.replace", f.title.clone(), json!({"text": text}))
            });
            let mut others = vec![("edit.grammar.ignore", tl!("Ignore").to_owned(), json!({}))];
            if problem.grammar.as_ref().is_some_and(|g| g.rule.is_some()) {
                others.push(("edit.grammar.rule_off", tl!("Turn Off This Rule").to_owned(), json!({})));
            }
            for (id, label, params) in changes.chain(others) {
                let icon = if id == "edit.grammar.replace" { Some("pencil") } else { crate::top_bar::icon_for(id) };
                let item = crate::top_bar::item_response(ui, &t, icon, &label, None, Ok(()));
                if std::mem::take(&mut focus) {
                    item.request_focus();
                }
                if item.clicked() {
                    spell_choice = Some((id, params));
                }
            }
            ui.separator();
        }
        for entry in &entries {
            let Some((id, label)) = *entry else {
                ui.separator();
                continue;
            };
            let enabled = crate::ui_cmd::enabled(app, id);
            let can = enabled.is_ok();
            let item = crate::top_bar::item_response(ui, &t, crate::top_bar::icon_for(id), label, app.keys.shortcut_text(id), enabled);
            if focus && can {
                item.request_focus();
                focus = false;
            }
            if item.clicked() {
                chosen = Some(id);
            }
        }
        if chosen.is_some() || spell_choice.is_some() {
            ui.close();
        }
    });
    if keyed == Some(true) {
        ui.data_mut(|d| d.insert_temp(by_key, false));
    }
    if shown.is_none() || chosen.is_some() || spell_choice.is_some() {
        ui.data_mut(|d| d.remove::<(usize, usize)>(kept_id));
    }
    if shown.is_none() || chosen.is_some() || spell_choice.is_some() {
        ui.data_mut(|d| d.remove::<bool>(by_key));
        // Closed from the keyboard without a choice: the keyboard goes back to the text.
        if keyed.is_some() && shown.is_none() {
            app.editor.focus = true;
        }
    }
    if let Some((id, params)) = spell_choice {
        app.editor.focus = true;
        crate::ui_cmd::run_with(app, id, &params);
    }
    if let Some(id) = chosen {
        // The selection as the menu opened, for the entries that act on it.
        if matches!(id, "edit.comment" | "edit.ai_edit" | "edit.toggle_line_comment")
            && let Some((start, end)) = kept
            && app.editor.source.selected().is_none()
        {
            app.editor.source.select(start, end);
        }
        if !matches!(id, "edit.comment" | "edit.ai_edit") {
            app.editor.focus = true;
        }
        crate::ui_cmd::run(app, id);
    }
}

/// Vim's `:w` (and `:wq`, `:x`, `ZZ`): saves the project as File › Save does, then compiles, as
/// Compile does, so what was written is typeset at once. A save that failed builds nothing: its
/// error stays on the status line. Without a folder yet, Save As asks for one and the build runs.
fn write_and_compile(app: &mut App) {
    let saved = if app.session.dir().is_some() {
        app.run("project.save", json!({})).is_some()
    } else {
        crate::ui_cmd::run(app, "project.save");
        true
    };
    if saved {
        app.run("build.compile", json!({}));
    }
}

fn source(app: &mut App, ui: &mut egui::Ui, path: &ProjectPath) {
    let t = app.tokens;
    let markers = markers(app, path);
    let id = editor_id(path);
    app.region(crate::Region::Editor, id);
    if let Some(from) = app.editor.renamed_from.take()
        && ui.memory(|m| m.has_focus(editor_id(&from)))
    {
        ui.memory_mut(|m| m.request_focus(id));
    }
    if let Some((goto_path, line)) = app.view.goto.take() {
        if &goto_path == path {
            let b = &app.editor.source.doc.buffer;
            let at = b.line_to_char(line.saturating_sub(1) as usize);
            app.editor.source.select(at, at);
            app.editor.source.flash_line(line.saturating_sub(1) as usize, ui.input(|i| i.time));
            app.editor.focus = true;
        } else {
            app.view.goto = Some((goto_path, line));
        }
    }
    // While a dialog is open, and the frame after it closes, egui keeps the keyboard in the
    // dialog's layer and would take it back from the editor: the request waits for the frame the
    // editor can have it (closing a dialog draws that frame).
    if app.editor.focus && ui.memory(|m| m.allows_interaction(ui.layer_id())) {
        app.editor.focus = false;
        ui.memory_mut(|m| m.request_focus(id));
    }
    app.editor.source.problems = problems(app, path, ui.ctx());
    explanation_in_popup(app, path);
    app.editor.source.set_vim(app.prefs.vim);
    app.editor.source.auto_close = app.prefs.auto_close;
    vim_line(app, ui);
    let name = format!("{} {}", path.file_name(), tl!("source"));
    app.editor.source.accept_drop = egui::DragAndDrop::has_payload_of_type::<crate::side::ImageDrag>(ui.ctx());
    app.editor.caret_before = app.editor.source.caret();
    let indent = indent_unit(app, ui);
    app.editor.source.reflow_width = crate::project_settings::reflow_width(app);
    app.editor.source.file_map = app.prefs.file_map.then(|| path.file_name().to_owned());
    let out = crate::review::with_margin(app, ui, path, |app, ui| app.editor.source.show(ui, &t, id, &markers, &name, &indent));
    crate::review::follow_caret(app, path);
    if let Some(response) = &out.response {
        context_menu(app, ui, response);
    }
    app.view.cursor = Some((out.caret.0 as u32 + 1, out.caret.1 as u32 + 1));
    // Typing, and edits made outside the widget (the toolbar, the Insert menu).
    let edited = send_edits(app);
    if edited {
        app.view.last_edit = Some(ui.ctx().input(|i| i.time));
    }
    crate::suggest::refresh(app, path);
    let focused = ui.memory(|m| m.has_focus(id));
    crate::formatted::caret_preview(app, ui, path, focused && crate::suggest::view(app, path).is_none_or(|v| v.is_plain()));
    crate::ai::typing(app, ui.ctx(), path, edited, out.ghost == Some(false), focused);
    // Completion, hover and definitions are of the file's lines and columns: not of the text
    // shown with suggestions in it.
    let out = if crate::suggest::view(app, path).is_some_and(|v| !v.is_plain()) {
        crate::source::Output { complete_at: None, hover_at: None, definition_at: None, ..out }
    } else {
        out
    };
    // After the text went to the session, so the language server sees what was typed.
    complete(app, ui, path, out.complete_at);
    if let Some((line, column)) = out.hover_at {
        let text = app.session.hover(path, line, column).unwrap_or_default();
        if let Some((_, slot)) = app.editor.source.hover.as_mut() {
            *slot = text;
        }
    }
    if let Some((line, column)) = out.definition_at {
        match app.session.definition(path, line, column) {
            Some((file, l, c)) if &file == path => {
                let b = &app.editor.source.doc.buffer;
                let at = b.line_to_char(l) + c;
                app.editor.source.select(at, at);
                app.editor.source.doc.buffer.seal();
            }
            Some((file, l, _)) => {
                let _ = app.run("file.open", json!({"path": file.as_str()}));
                app.view.goto = Some((file, l as u32 + 1));
            }
            // Nothing to define here: Ctrl+click shows the line's place in the PDF.
            None => crate::preview::show_in_pdf(app, path, line as u32 + 1),
        }
    }
    if let Some(line) = out.fixes_for {
        popup_fixes(app, path, line);
    }
    if let Some(at) = out.dropped_at
        && let Some(image) = egui::DragAndDrop::take_payload::<crate::side::ImageDrag>(ui.ctx())
    {
        insert_image(app, &image.0, Some(at));
        ui.memory_mut(|m| m.request_focus(id));
    }
    if let Some(said) = out.announce {
        app.view.status = Some((said, false));
    }
    if let Some(fix) = out.apply_fix {
        app.editor.source.apply_fix(&fix);
    }
    if let Some((id, problem)) = out.popup_action {
        if problem.spelling {
            let word = crate::spell::word_of(app, &problem);
            crate::spell::keep(app, id, &word, &json!({}));
        } else if let Some(mark) = &problem.grammar {
            crate::grammar::act(app, mark, &problem, id, &json!({}));
        }
    }
    if let Some(line) = out.explain {
        crate::ai::explain(app, json!({"path": path.as_str(), "line": line + 1}));
    }
    if out.cancel_ai {
        app.run("ai.cancel", json!({}));
    }
    for effect in out.effects {
        match effect {
            Effect::Save | Effect::SaveAll => write_and_compile(app),
            Effect::Close { .. } => {
                let _ = app.run("file.close", json!({"path": path.as_str()}));
            }
            Effect::Open(name) => {
                let _ = app.run("file.open", json!({"path": name}));
            }
            // Vim's messages show on its line, at the bottom of the editor.
            Effect::Message(m) => app.editor.vim_message = Some((m, false, ui.ctx().input(|i| i.time))),
            Effect::Error(m) => app.editor.vim_message = Some((m, true, ui.ctx().input(|i| i.time))),
            Effect::Comment { start, end, text } => {
                let (start, end) = (crate::suggest::to_source(app, path, start), crate::suggest::to_source(app, path, end));
                crate::review::from_vim(app, path, start, end, &text)
            }
            Effect::Suggest(on) => {
                if app.editor.suggest != on {
                    crate::suggest::toggle(app);
                }
            }
            Effect::Copy(_) | Effect::Scroll(_) | Effect::Fold(_) => {}
        }
    }
}

/// One level of indentation in the source (#122): the setting's, or as the file already indents
/// (found again when its text changes), or the setting's number of spaces for a file that does not.
pub(crate) fn indent_unit(app: &App, ui: &egui::Ui) -> String {
    unit_with(app, || {
        let version = app.editor.source.doc.buffer.version();
        // By file: two files' buffers can have the same version.
        let key = egui::Id::unique("indent-detected").with(app.session.current());
        if let Some((v, found)) = ui.data(|d| d.get_temp::<(u64, Option<texcraft_latex::indent::Unit>)>(key))
            && v == version
        {
            return found;
        }
        let found = texcraft_latex::indent::detect(&app.editor.source.doc.buffer.text());
        ui.data_mut(|d| d.insert_temp(key, (version, found)));
        found
    })
}

/// [`indent_unit`], with `detected` giving how the file indents when the setting follows it.
fn unit_with(app: &App, detected: impl FnOnce() -> Option<texcraft_latex::indent::Unit>) -> String {
    use crate::prefs::Indent;
    use texcraft_latex::indent::Unit;
    let (indent, width) = crate::project_settings::indent(app);
    let spaces = Unit::Spaces(width);
    let unit = match indent {
        Indent::Tab => Unit::Tab,
        Indent::Spaces => spaces,
        Indent::Detect => detected().unwrap_or(spaces),
    };
    unit.text()
}
