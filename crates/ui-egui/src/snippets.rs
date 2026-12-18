//! The user's snippets in the window (docs/design/snippets.md, #83, #85): Insert › My Snippets,
//! their shortcuts and abbreviations, inserting one in either view, and Manage Snippets….
//!
//! The snippets are the engine's (`snippet.*`); the window keeps them in the preferences and binds
//! their shortcuts whenever they change ([`keep`]).

use egui::{RichText, Ui};
use serde_json::{Value, json};
use texcraft_engine::project::Contents;
use texcraft_engine::snippets::{self, Snippet};

use crate::App;
use crate::dialogs::Dialog;
use crate::theme::Tokens;

/// How long a snippet waits for the clipboard's text, in seconds.
const PASTE_SECONDS: f64 = 2.0;

/// The snippets changed (here, or by an agent): kept in the preferences, their shortcuts bound.
pub(crate) fn keep(app: &mut App) {
    let revision = app.session.snippets_revision();
    if revision == app.snippets_kept {
        return;
    }
    app.snippets_kept = revision;
    app.prefs.snippets = Some(app.session.snippets().to_vec());
    app.prefs_changed = true;
    let list = app.session.snippets().to_vec();
    app.keys.set_snippets(&list);
}

fn find(app: &App, id: &str) -> Option<Snippet> {
    app.session.snippets().iter().find(|s| s.id == id).cloned()
}

fn has_clipboard_mark(body: &str) -> bool {
    snippets::parse(body).iter().any(|p| matches!(p, snippets::Piece::Mark(snippets::Mark::Clipboard)))
}

/// The `snippet.*` commands as the window runs them: inserting in the open file, Manage Snippets,
/// New Snippet from Selection; the others (and `snippet.insert` given a `path`) are the engine's.
pub(crate) fn run(app: &mut App, id: &str, params: &Value) {
    match id {
        "snippet.insert" if params.get("path").is_none() => insert(app, params),
        "snippet.manage" => manage(app, None),
        "snippet.new_from_selection" => new_from_selection(app),
        _ => {
            if let Err(e) = app.session.execute(id, params) {
                app.view.status = Some((e, true));
            }
        }
    }
}

/// `snippet.insert` from the window (a menu, a shortcut, the completion list): `{"id"}`, with
/// `clipboard` once the clipboard's text came. In the open text file, at the caret or around the
/// selection, in the view it is shown in.
pub(crate) fn insert(app: &mut App, params: &Value) {
    let Some(id) = params.get("id").and_then(Value::as_str) else {
        app.view.status = Some((tl!("Choose a snippet to insert.").to_owned(), true));
        return;
    };
    let Some(snippet) = find(app, id) else {
        app.view.status = Some((tl!("That snippet no longer exists.").to_owned(), true));
        return;
    };
    let text = app.session.current().is_some_and(|p| matches!(app.session.project().get(p), Some(Contents::Text(_))));
    if !text {
        app.view.status = Some((tl!("Open a text file to insert a snippet.").to_owned(), true));
        return;
    }
    let clipboard = params.get("clipboard").and_then(Value::as_str);
    if clipboard.is_none() && has_clipboard_mark(&snippet.body) {
        // The window has the clipboard's text only when it asks: the snippet waits for it.
        let now = app.ctx.input(|i| i.time);
        app.snippet_paste = Some((snippet.id, now));
        app.ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
        return;
    }
    let clipboard = clipboard.unwrap_or_default();
    if crate::formatted::shown(app) {
        let e = &mut app.editor.formatted.editing;
        e.commands.push(("snippet.insert".to_owned(), json!({"id": snippet.id, "clipboard": clipboard})));
        e.focus = true;
        app.ctx.request_repaint();
        return;
    }
    let fields = app.editor.source.insert_snippet(&snippet.body, clipboard);
    app.editor.focus = true;
    if fields > 1 {
        app.view.status = Some((tl!("Tab goes to the snippet's next field, Shift+Tab back, Escape ends.").to_owned(), false));
    }
}

/// Before the views take the frame's input: the clipboard's text a snippet waits for.
pub(crate) fn take_paste(app: &mut App, ctx: &egui::Context) {
    let Some((id, since)) = app.snippet_paste.clone() else { return };
    let now = ctx.input(|i| i.time);
    let pasted = ctx.input_mut(|i| {
        let at = i.events.iter().position(|e| matches!(e, egui::Event::Paste(_)))?;
        match i.events.remove(at) {
            egui::Event::Paste(text) => Some(text),
            _ => None,
        }
    });
    match pasted {
        Some(text) => {
            app.snippet_paste = None;
            insert(app, &json!({"id": id, "clipboard": text}));
        }
        None if now - since > PASTE_SECONDS => {
            app.snippet_paste = None;
            app.view.status = Some((tl!("The clipboard's text could not be read, so the snippet was not inserted.").to_owned(), true));
        }
        None => ctx.request_repaint(),
    }
}

/// The snippets the word before the caret is the start of an abbreviation of, for the completion
/// list: `before` is the line up to the caret.
pub(crate) fn completions(app: &App, before: &str) -> Vec<texcraft_engine::Completion> {
    let word: String = before.chars().rev().take_while(|c| c.is_alphanumeric()).collect::<Vec<_>>().into_iter().rev().collect();
    let n = word.chars().count();
    let command = before.chars().rev().nth(n) == Some('\\');
    if word.is_empty() || command {
        return Vec::new();
    }
    let from = before.chars().count() - n;
    app.session
        .snippets()
        .iter()
        .filter(|s| !s.abbreviation.is_empty() && s.abbreviation.starts_with(&word))
        .map(|s| texcraft_engine::Completion {
            label: s.abbreviation.clone(),
            detail: tf!("Snippet: {name}", name = s.name),
            text: String::new(),
            from,
            snippet: Some(s.id.clone()),
        })
        .collect()
}

/// Insert › My Snippets in the window's menus: the snippets put there run at once; the command
/// chosen below them is returned.
pub(crate) fn menu(app: &mut App, ui: &mut Ui) -> Option<&'static str> {
    let t = app.tokens;
    let listed: Vec<Snippet> = app.session.snippets().iter().filter(|s| s.in_menu).cloned().collect();
    if listed.is_empty() {
        ui.add_enabled(false, egui::Button::new(tl!("Your snippets appear here.")));
    }
    let mut run = None;
    for s in &listed {
        let key = craft_keymap::CommandRef::with_params("snippet.insert", json!({ "id": s.id })).key();
        let mut button = egui::Button::new(&s.name).frame_when_inactive(false);
        if let Some(k) = app.keys.shortcut_text(&key) {
            button = button.shortcut_text(RichText::new(k).color(t.text_muted));
        }
        if ui.add(button).clicked() {
            run = Some(s.id.clone());
            ui.close();
        }
    }
    if let Some(id) = run {
        insert(app, &json!({ "id": id }));
    }
    ui.separator();
    let mut chosen = None;
    for id in ["snippet.new_from_selection", "snippet.manage"] {
        let (label, enabled) = crate::ui_cmd::menu_entry(app, id);
        let r = ui.add_enabled(enabled.is_ok(), egui::Button::new(label).frame_when_inactive(false));
        let r = match &enabled {
            Err(why) => r.on_disabled_hover_text(why.as_str()),
            Ok(()) => r,
        };
        if r.clicked() {
            chosen = Some(id);
        }
    }
    chosen
}

/// Whether New Snippet from Selection… can run: it needs selected text.
pub(crate) fn from_selection_enabled(app: &App) -> Result<(), String> {
    let r = app.editor.source.doc.selection.primary();
    if app.session.current().is_none() || r.is_empty() {
        return Err(tl!("Select the text to make a snippet of first.").to_owned());
    }
    Ok(())
}

/// New Snippet from Selection…: a snippet of the selected text, opened in Manage Snippets with
/// its name to type.
pub(crate) fn new_from_selection(app: &mut App) {
    if let Err(why) = from_selection_enabled(app) {
        app.view.status = Some((why, true));
        return;
    }
    let d = &app.editor.source.doc;
    let r = d.selection.primary();
    // The selected text is the body, its own `${` written so they stay text.
    let body = snippets::write(&[snippets::Piece::Text(d.buffer.slice(r.start(), r.end()))]);
    let name = tl!("New Snippet");
    if let Some(added) = app.run("snippet.add", json!({"name": name, "body": body})) {
        let id = added["id"].as_str().map(str::to_owned);
        manage(app, id);
        if let Some(Dialog::Snippets(form)) = app.view.dialog.as_mut() {
            form.focus = Focus::Name;
        }
    }
}

// ----- Manage Snippets -----

/// What gets the keyboard when the dialog draws next.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Focus {
    #[default]
    None,
    List,
    Name,
    Body,
}

/// Manage Snippets: the snippet shown, its fields as typed, and the last one deleted, for Undo.
pub(crate) struct Form {
    selected: Option<String>,
    name: String,
    abbreviation: String,
    body: String,
    /// What the last change did, for the live region.
    said: String,
    deleted: Option<(usize, Snippet)>,
    pub focus: Focus,
}

/// Opens Manage Snippets (`snippet.manage`) on snippet `id`, or the first.
pub(crate) fn manage(app: &mut App, id: Option<String>) {
    let mut form = Form {
        selected: None,
        name: String::new(),
        abbreviation: String::new(),
        body: String::new(),
        said: String::new(),
        deleted: None,
        focus: Focus::List,
    };
    let id = id.or_else(|| app.session.snippets().first().map(|s| s.id.clone()));
    select(app, &mut form, id);
    app.view.dialog = Some(Dialog::Snippets(Box::new(form)));
}

fn select(app: &App, form: &mut Form, id: Option<String>) {
    let s = id.as_deref().and_then(|id| find(app, id));
    form.name = s.as_ref().map(|s| s.name.clone()).unwrap_or_default();
    form.abbreviation = s.as_ref().map(|s| s.abbreviation.clone()).unwrap_or_default();
    form.body = s.as_ref().map(|s| s.body.clone()).unwrap_or_default();
    form.selected = s.map(|s| s.id);
}

/// What a pass of the dialog asks for.
enum Act {
    Select(String),
    New,
    Duplicate,
    Delete,
    Undo,
    Move(isize),
    Edit(Value),
    Shortcut,
    Done,
}

/// The marks the body's Add buttons insert: label, what is inserted.
const MARKS: &[(&str, &str)] =
    &[(tn!("Selection"), "${selection}"), (tn!("Caret"), "${caret}"), (tn!("Field"), "${1}"), (tn!("Clipboard"), "${clipboard}")];

pub(crate) fn dialog(app: &mut App, ctx: &egui::Context) {
    let t = app.tokens;
    let list: Vec<Snippet> = app.session.snippets().to_vec();
    let shortcut = |id: &str| app.keys.shortcut_text(&craft_keymap::CommandRef::with_params("snippet.insert", json!({ "id": id })).key());
    let shortcuts: Vec<Option<String>> = list.iter().map(|s| shortcut(&s.id)).collect();
    let mut act = None;
    let shown = crate::sheet::show(ctx, &t, "texcraft-snippets", 760.0, crate::sheet::Leave::Close, |ui| {
        if let Some(Dialog::Snippets(form)) = app.view.dialog.as_mut() {
            act = body(ui, &t, form, &list, &shortcuts);
        }
    });
    let escape = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    if shown.close || escape {
        act = Some(Act::Done);
    }
    let Some(act) = act else { return };
    let Some(Dialog::Snippets(mut form)) = app.view.dialog.take() else { return };
    let close = apply(app, &mut form, act, &list);
    if !close {
        app.view.dialog = Some(Dialog::Snippets(form));
    }
}

/// Does what the dialog asked; true when it closes.
fn apply(app: &mut App, form: &mut Form, act: Act, list: &[Snippet]) -> bool {
    let at = form.selected.as_ref().and_then(|id| list.iter().position(|s| &s.id == id));
    match act {
        Act::Done => return true,
        Act::Select(id) => select(app, form, Some(id)),
        Act::New | Act::Duplicate => {
            let (name, body) = match (&act, at.and_then(|i| list.get(i))) {
                (Act::Duplicate, Some(s)) => (tf!("{name} (copy)", name = s.name), s.body.clone()),
                _ => (tl!("New Snippet").to_owned(), String::new()),
            };
            if let Some(added) = app.run("snippet.add", json!({"name": name, "body": body})) {
                let id = added["id"].as_str().map(str::to_owned);
                select(app, form, id);
                form.focus = Focus::Name;
                form.said = tf!("{name} added", name = name);
            }
        }
        Act::Delete => {
            if let (Some(i), Some(id)) = (at, form.selected.clone())
                && let Some(gone) = app.run("snippet.remove", json!({ "id": id }))
            {
                let name = gone["name"].as_str().unwrap_or_default().to_owned();
                form.deleted = list.get(i).cloned().map(|s| (i, s));
                let next = app.session.snippets().get(i.min(app.session.snippets().len().saturating_sub(1))).map(|s| s.id.clone());
                select(app, form, next);
                form.focus = Focus::List;
                form.said = tf!("{name} deleted", name = name);
            }
        }
        Act::Undo => {
            if let Some((i, s)) = form.deleted.take()
                && let Some(added) =
                    app.run("snippet.add", json!({"name": s.name, "body": s.body, "abbreviation": s.abbreviation, "in_menu": s.in_menu}))
            {
                let id = added["id"].as_str().unwrap_or_default().to_owned();
                app.run("snippet.move", json!({"id": id, "to": i}));
                select(app, form, Some(id));
                form.said = tf!("{name} restored", name = s.name);
            }
        }
        Act::Move(by) => {
            if let (Some(i), Some(id)) = (at, form.selected.clone()) {
                let to = i.saturating_add_signed(by).min(list.len().saturating_sub(1));
                if to != i {
                    app.run("snippet.move", json!({"id": id, "to": to}));
                    form.said = tf!("Moved to place {n} of {total}", n = to + 1, total = list.len());
                }
                form.focus = Focus::List;
            }
        }
        Act::Edit(mut change) => {
            if let Some(id) = &form.selected {
                change["id"] = json!(id);
                if let Err(e) = app.session.execute("snippet.edit", &change) {
                    form.said = e;
                }
            }
        }
        Act::Shortcut => {
            if let Some(id) = &form.selected {
                // The shared Keyboard Shortcuts dialog, on this snippet: it finds conflicts.
                let command = craft_keymap::CommandRef::with_params("snippet.insert", json!({ "id": id }));
                crate::dialogs::open_shortcuts(app, Some(&command));
                app.view.dialog = Some(Dialog::Shortcuts);
                return true;
            }
        }
    }
    false
}

fn body(ui: &mut Ui, t: &Tokens, form: &mut Form, list: &[Snippet], shortcuts: &[Option<String>]) -> Option<Act> {
    let mut act = None;
    crate::sheet::title(ui, t, tl!("Snippets"));
    ui.label(
        RichText::new(tl!("Your own pieces of LaTeX, inserted from Insert › My Snippets, a shortcut or their abbreviation.")).color(t.text_muted),
    );
    ui.add_space(2.0 * t.unit);
    let focus = std::mem::take(&mut form.focus);
    let row = ui.horizontal_top(|ui| {
        // The list, in the menu's order.
        ui.vertical(|ui| {
            ui.set_width(220.0);
            egui::ScrollArea::vertical().id_salt("snippet-list").max_height(320.0).show(ui, |ui| {
                if list.is_empty() {
                    ui.label(RichText::new(tl!("No snippets yet. New makes one; New Snippet from Selection makes one of the selected text.")).color(t.text_muted));
                }
                for (s, key) in list.iter().zip(shortcuts) {
                    let selected = form.selected.as_deref() == Some(s.id.as_str());
                    let mut job = egui::text::LayoutJob::default();
                    job.append(&s.name, 0.0, egui::TextFormat { font_id: t.body(), color: t.text, ..Default::default() });
                    if let Some(k) = key {
                        job.append(&format!("   {k}"), 0.0, egui::TextFormat { font_id: t.small(), color: t.text_muted, ..Default::default() });
                    }
                    let r = ui.add(egui::Button::selectable(selected, job).min_size(egui::vec2(ui.available_width(), 0.0)));
                    if selected && focus == Focus::List {
                        r.request_focus();
                        r.scroll_to_me(None);
                    }
                    if r.clicked() && !selected {
                        act = Some(Act::Select(s.id.clone()));
                    }
                    // Alt+Up and Alt+Down move it in the list (and the menu).
                    if r.has_focus() {
                        let moved = ui.input_mut(|i| {
                            if i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowUp) {
                                Some(-1)
                            } else if i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowDown) {
                                Some(1)
                            } else {
                                None
                            }
                        });
                        if let Some(by) = moved {
                            act = Some(if selected { Act::Move(by) } else { Act::Select(s.id.clone()) });
                        }
                    }
                }
            });
            ui.add_space(t.unit);
            ui.horizontal_wrapped(|ui| {
                if crate::widgets::framed_button(ui, t, Some("plus"), tl!("New"), tl!("New snippet"), true).clicked() {
                    act = Some(Act::New);
                }
                let some = form.selected.is_some();
                if crate::widgets::framed_button(ui, t, None, tl!("Duplicate"), tl!("Duplicate snippet"), some).clicked() {
                    act = Some(Act::Duplicate);
                }
                let at = form.selected.as_ref().and_then(|id| list.iter().position(|s| &s.id == id));
                if crate::widgets::framed_button(ui, t, Some("arrow-up"), tl!("Up"), tl!("Move snippet up"), at.is_some_and(|i| i > 0)).clicked() {
                    act = Some(Act::Move(-1));
                }
                if crate::widgets::framed_button(ui, t, Some("arrow-down"), tl!("Down"), tl!("Move snippet down"), at.is_some_and(|i| i + 1 < list.len()))
                    .clicked()
                {
                    act = Some(Act::Move(1));
                }
            });
        });
        // The line between the columns is drawn once they are laid out, as tall as they are: a
        // separator here takes the height left, which grew the dialog every frame (#92).
        let line = ui.cursor().left() + t.unit;
        ui.add_space(2.0 * t.unit);
        // The snippet shown.
        ui.vertical(|ui| {
            let Some(id) = form.selected.clone() else {
                ui.label(RichText::new(tl!("Choose a snippet, or make a new one.")).color(t.text_muted));
                return;
            };
            let current = list.iter().find(|s| s.id == id);
            let in_menu = current.is_some_and(|s| s.in_menu);
            let key = list.iter().position(|s| s.id == id).and_then(|i| shortcuts.get(i).cloned().flatten());
            egui::Grid::new("snippet-fields").num_columns(2).spacing([2.0 * t.unit, t.unit]).show(ui, |ui| {
                let label = ui.label(tl!("Name"));
                let r = ui.add(egui::TextEdit::singleline(&mut form.name).desired_width(320.0)).labelled_by(label.id);
                if focus == Focus::Name {
                    r.request_focus();
                    select_all(ui, r.id, &form.name);
                }
                if r.changed() {
                    if form.name.trim().is_empty() {
                        form.said = tl!("A snippet needs a name.").to_owned();
                    } else {
                        act = Some(Act::Edit(json!({ "name": form.name })));
                    }
                }
                ui.end_row();
                ui.label(tl!("Shortcut"));
                ui.horizontal(|ui| {
                    ui.label(RichText::new(key.as_deref().unwrap_or(tl!("None"))).font(t.code_font()));
                    if crate::widgets::framed_button(ui, t, Some("keyboard"), tl!("Set Shortcut…"), tl!("Set the snippet's shortcut"), true).clicked() {
                        act = Some(Act::Shortcut);
                    }
                });
                ui.end_row();
                let label = ui.label(tl!("Abbreviation"));
                let r = ui
                    .add(egui::TextEdit::singleline(&mut form.abbreviation).desired_width(140.0).font(t.code_font()))
                    .labelled_by(label.id)
                    .on_hover_text(tl!("Typing it offers the snippet in the completion list."));
                if r.changed() {
                    act = Some(Act::Edit(json!({ "abbreviation": form.abbreviation })));
                }
                ui.end_row();
                ui.label("");
                let mut on = in_menu;
                if ui.checkbox(&mut on, tl!("In the Insert menu")).changed() {
                    act = Some(Act::Edit(json!({ "in_menu": on })));
                }
                ui.end_row();
            });
            ui.add_space(t.unit);
            let label = ui.label(RichText::new(tl!("LaTeX")).font(t.strong()));
            let body_id = ui.make_persistent_id("snippet-body");
            let r = ui
                .add(egui::TextEdit::multiline(&mut form.body).id(body_id).font(t.code_font()).desired_rows(6).desired_width(f32::INFINITY))
                .labelled_by(label.id);
            if focus == Focus::Body {
                r.request_focus();
            }
            if r.changed() {
                act = Some(Act::Edit(json!({ "body": form.body })));
            }
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(tl!("Add a mark:")).color(t.text_muted));
                for (name, mark) in MARKS {
                    let name = crate::i18n::t(name);
                    let r = crate::widgets::framed_button(ui, t, None, name, &tf!("Add a {mark} mark", mark = name), true);
                    if r.clicked() {
                        insert_at_cursor(ui.ctx(), body_id, &mut form.body, mark);
                        act = Some(Act::Edit(json!({ "body": form.body })));
                        form.focus = Focus::Body;
                    }
                }
            });
            ui.label(
                RichText::new(tl!("The selection goes at the Selection mark (or the caret, when nothing is selected); the caret ends at the Caret mark; Tab steps through the Fields, ${1:default} with a default; $${ writes ${."))
                    .font(t.small())
                    .color(t.text_muted),
            );
            ui.add_space(t.unit);
            preview(ui, t, &form.body);
            ui.add_space(t.unit);
            ui.horizontal(|ui| {
                if crate::widgets::framed_button(ui, t, Some("trash"), tl!("Delete Snippet"), tl!("Delete Snippet"), true).clicked() {
                    act = Some(Act::Delete);
                }
            });
        });
        line
    });
    ui.painter().vline(row.inner, row.response.rect.y_range(), egui::Stroke::new(1.0, t.separator));
    // What changed, said through a live region; Undo after a delete.
    ui.add_space(t.unit);
    ui.horizontal(|ui| {
        let r = ui.label(RichText::new(&form.said).color(t.text_muted));
        crate::status::announce(ui, &r, &form.said);
        if form.deleted.is_some() && crate::widgets::framed_button(ui, t, Some("undo"), tl!("Undo"), tl!("Undo the deletion"), true).clicked() {
            act = Some(Act::Undo);
        }
    });
    crate::sheet::actions(ui, |ui| {
        if crate::widgets::framed_button(ui, t, None, tl!("Done"), tl!("Done"), true).clicked() {
            act = Some(Act::Done);
        }
    });
    act
}

/// The body as inserted, with "some text" selected and with nothing selected: the caret drawn as a
/// bar, the fields' places underlined.
fn preview(ui: &mut Ui, t: &Tokens, body: &str) {
    let sample = tl!("some text");
    for (title, selection) in [(tf!("With “{text}” selected:", text = sample), sample), (tl!("With nothing selected:").to_owned(), "")] {
        ui.label(RichText::new(title).font(t.small()).color(t.text_muted));
        let x = snippets::expand(body, selection, tl!("(the clipboard)"), "");
        let mut job = egui::text::LayoutJob::default();
        let plain = egui::TextFormat { font_id: t.code_font(), color: t.text, ..Default::default() };
        let field = egui::TextFormat { underline: egui::Stroke::new(1.5, t.accent), background: t.search_match, ..plain.clone() };
        let caret = egui::TextFormat { color: t.accent, ..plain.clone() };
        let in_field = |i: usize| x.fields.iter().any(|(_, places)| places.iter().any(|p| p.contains(&i)));
        for (i, c) in x.text.chars().enumerate() {
            if i == x.caret {
                job.append("|", 0.0, caret.clone());
            }
            job.append(&c.to_string(), 0.0, if in_field(i) { field.clone() } else { plain.clone() });
        }
        if x.caret >= x.text.chars().count() {
            job.append("|", 0.0, caret);
        }
        egui::Frame::new().fill(t.frame).inner_margin(t.unit * 1.5).corner_radius(4).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(job);
        });
    }
}

/// Puts `text` at the caret of the text field `id` (its end when it has none), the caret after it.
fn insert_at_cursor(ctx: &egui::Context, id: egui::Id, body: &mut String, text: &str) {
    let mut state = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
    let n = body.chars().count();
    let at = state.cursor.char_range().map_or(n, |r| usize::from(r.primary.index).min(n));
    let byte = body.char_indices().nth(at).map_or(body.len(), |(b, _)| b);
    body.insert_str(byte, text);
    let after = egui::text::CCursor::new(at + text.chars().count());
    state.cursor.set_char_range(Some(egui::text::CCursorRange::one(after)));
    state.store(ctx, id);
}

/// Selects the whole of the text field `id`, as a name just made is replaced by typing.
fn select_all(ui: &Ui, id: egui::Id, text: &str) {
    let mut state = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
    let range = egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(text.chars().count()));
    state.cursor.set_char_range(Some(range));
    state.store(ui.ctx(), id);
}
