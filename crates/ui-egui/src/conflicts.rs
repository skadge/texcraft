//! Files in conflict, settled passage by passage (docs/design/conflicts.md): a bar above the
//! editor for each file in conflict, and the conflict view, which takes the editor's place for
//! the file while it is open. Each passage shows yours beside theirs (stacked when narrow), the
//! lines around it, and its words as they differ, underlined or struck through; Keep Yours, Take
//! Theirs, Keep Both and Edit settle it (`conflict.resolve`). F9 and Shift+F9 go to the next and
//! previous conflict, and every move and choice is said in the status line's live region.

use egui::text::{LayoutJob, TextFormat};
use egui::{RichText, Sense, Stroke, vec2};
use serde_json::{Value, json};
use texcraft_engine::conflicts::{Change, FileConflict, Settled, Source, word_changes};
use texcraft_engine::project::ProjectPath;

use crate::App;
use crate::theme::Tokens;

/// Narrower than this, yours and theirs are stacked.
const SIDE_BY_SIDE: f32 = 640.0;

/// The conflict view's state.
#[derive(Default)]
pub(crate) struct ConflictView {
    /// The file whose view is open.
    pub open: Option<ProjectPath>,
    /// The current passage (from 0).
    pub at: usize,
    /// The passage whose first button takes the keyboard, for the frames left (a click that
    /// opened the view gives the keyboard to its button in the same frame).
    focus: Option<(usize, u8)>,
    /// The passage being edited, its text, and whether its field takes the keyboard next frame.
    editing: Option<(usize, String, bool)>,
    /// Ctrl+Enter pressed in the edit's field, taken before the window's shortcuts.
    confirm: bool,
}

/// Before the window's shortcuts: while the view is open, Ctrl+Enter in its edit's field
/// confirms the edit (not Compile), and Undo and Redo take back and make again its choices.
pub(crate) fn claim_keys(app: &mut App, ctx: &egui::Context) {
    let Some(path) = app.conflict_view.open.clone() else { return };
    if app.session.current() != Some(&path) || app.view.dialog.is_some() {
        return;
    }
    // A text field has the keyboard (any focused widget makes egui want the keyboard).
    let in_field = ctx.memory(egui::Memory::focused).is_some_and(|id| egui::text_edit::TextEditState::load(ctx, id).is_some());
    if app.conflict_view.editing.is_some() {
        if in_field && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter)) {
            app.conflict_view.confirm = true;
        }
        return;
    }
    if in_field {
        return;
    }
    let (undo, redo) = ctx.input_mut(|i| {
        let redo =
            i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, egui::Key::Z) || i.consume_key(egui::Modifiers::COMMAND, egui::Key::Y);
        (i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z), redo)
    });
    if undo || redo {
        self::undo(app, redo);
    }
}

/// Theirs in the user's words.
pub(crate) fn theirs(source: &Source) -> String {
    match source {
        Source::Outside => tl!("changed outside TeXCraft").to_owned(),
        Source::Live => tl!("a commit made outside TeXCraft").to_owned(),
        Source::Remote { service: Some("overleaf"), .. } => "Overleaf".to_owned(),
        Source::Remote { service: Some(s), place } => {
            let name = match *s {
                "github" => "GitHub",
                "gitea" => tl!("the server"),
                _ => "GitLab",
            };
            tl!("{service} ({branch})").replace("{service}", name).replace("{branch}", place)
        }
        Source::Remote { service: None, place } => place.clone(),
    }
}

/// "Conflict 2 of 5 in main.tex".
fn where_said(k: usize, n: usize, path: &ProjectPath) -> String {
    tl!("Conflict {k} of {n} in {file}").replace("{k}", &k.to_string()).replace("{n}", &n.to_string()).replace("{file}", path.as_str())
}

/// Whether the view shows `path` now.
pub(crate) fn shows(app: &App, path: &ProjectPath) -> bool {
    app.conflict_view.open.as_ref() == Some(path) && app.session.conflict(path).is_some_and(FileConflict::is_text)
}

/// Opens the view of `path` at its first passage not settled, and takes the keyboard there.
pub(crate) fn open(app: &mut App, path: &ProjectPath) {
    app.session.refresh_conflicts();
    let Some(c) = app.session.conflict(path) else { return };
    if !c.is_text() {
        app.run("file.open", json!({"path": path.as_str()}));
        app.view.status =
            Some((tl!("{file} cannot be compared passage by passage: keep yours or take theirs.").replace("{file}", path.as_str()), true));
        return;
    }
    let at = (0..c.count()).find(|i| c.settled(*i).is_none()).unwrap_or(0);
    let n = c.count();
    if app.session.current() != Some(path) {
        app.run("file.open", json!({"path": path.as_str()}));
    }
    let view = &mut app.conflict_view;
    view.open = Some(path.clone());
    view.at = at;
    view.focus = Some((at, 2));
    view.editing = None;
    app.view.status = Some((where_said(at + 1, n, path), false));
}

/// Closes the view: the editor shows the file's text again.
pub(crate) fn close(app: &mut App) {
    app.conflict_view.open = None;
    app.conflict_view.editing = None;
    app.editor.focus = true;
}

/// Opens the view of the first file in conflict that can be compared passage by passage (after a
/// Sync or an update refused over conflicts).
pub(crate) fn open_first(app: &mut App) -> bool {
    app.session.refresh_conflicts();
    let first = app.session.conflict_files().iter().find(|(_, c)| c.is_text()).map(|(p, _)| p.clone());
    match first {
        Some(path) => {
            open(app, &path);
            true
        }
        None => false,
    }
}

/// The next (`forward`) or previous passage in conflict: one not settled yet first, in this file
/// then the next ones; said in the status line.
pub(crate) fn navigate(app: &mut App, forward: bool) {
    app.session.refresh_conflicts();
    let all: Vec<(ProjectPath, usize, bool)> = app
        .session
        .conflict_files()
        .iter()
        .filter(|(_, c)| c.is_text())
        .flat_map(|(p, c)| (0..c.count()).map(move |i| (p.clone(), i, c.settled(i).is_some())))
        .collect();
    if all.is_empty() {
        app.view.status = Some((tl!("No file is in conflict.").to_owned(), false));
        return;
    }
    let here = match &app.conflict_view.open {
        Some(p) => all.iter().position(|(q, i, _)| q == p && *i == app.conflict_view.at),
        None => None,
    };
    let len = all.len();
    let step = |k: usize| if forward { (k + 1) % len } else { (k + len - 1) % len };
    let start = here.unwrap_or(if forward { len - 1 } else { 0 });
    let mut k = step(start);
    // Not settled first; else simply the next one.
    let unsettled = (0..len).map(|n| if forward { (start + 1 + n) % len } else { (start + len - 1 - n % len) % len }).find(|&j| !all[j].2);
    if let Some(j) = unsettled {
        k = j;
    }
    let (path, index, _) = all[k].clone();
    if app.session.current() != Some(&path) {
        app.run("file.open", json!({"path": path.as_str()}));
    }
    let n = app.session.conflict(&path).map_or(0, FileConflict::count);
    let view = &mut app.conflict_view;
    view.open = Some(path.clone());
    view.at = index;
    view.focus = Some((index, 2));
    view.editing = None;
    app.view.status = Some((where_said(index + 1, n, &path), false));
}

/// What a choice did, in words.
fn done_said(how: &Settled) -> &'static str {
    match how {
        Settled::Mine => tl!("kept yours"),
        Settled::Theirs => tl!("took theirs"),
        Settled::Both => tl!("kept both"),
        Settled::Text(_) => tl!("edited"),
    }
}

/// Settles passage `index` of `path`, says so, and goes on to the next one not settled.
pub(crate) fn choose(app: &mut App, path: &ProjectPath, index: usize, how: Settled) {
    let mut params = json!({"path": path.as_str(), "passage": index + 1, "choice": how.name()});
    if let Settled::Text(text) = &how {
        params["text"] = json!(text);
    }
    let n = app.session.conflict(path).map_or(0, FileConflict::count);
    let Some(done) = app.run("conflict.resolve", params) else { return };
    app.conflict_view.editing = None;
    let said =
        tl!("Conflict {k} of {n}: {done}").replace("{k}", &(index + 1).to_string()).replace("{n}", &n.to_string()).replace("{done}", done_said(&how));
    if done["resolved"] == true {
        resolved(app, path, &said);
        return;
    }
    if let Some(c) = app.session.conflict(path) {
        let next = (index + 1..c.count()).chain(0..index).find(|i| c.settled(*i).is_none()).unwrap_or(index);
        app.conflict_view.at = next;
        app.conflict_view.focus = Some((next, 2));
    }
    app.view.status = Some((said, false));
}

/// `path` is resolved: the view closes, and what is left is said.
fn resolved(app: &mut App, path: &ProjectPath, said: &str) {
    close(app);
    let left = app.session.conflict_files().len();
    let next = if left > 0 {
        crate::i18n::trn(left, "{n} file is still in conflict.", "{n} files are still in conflict.")
    } else if app.session.has_settled_for_sync() {
        tl!("Sync to send it.").to_owned()
    } else {
        tl!("Save to keep it.").to_owned()
    };
    let all = tl!("every conflict in {file} is settled.").replace("{file}", path.as_str());
    app.view.status = Some((format!("{said}; {all} {next}"), false));
    app.view.last_edit = Some(app.ctx.input(|i| i.time));
}

/// Keeps all of yours or takes all of theirs in `path`.
pub(crate) fn whole(app: &mut App, path: &ProjectPath, mine: bool) {
    let Some(_) = app.run("conflict.resolve_file", json!({"path": path.as_str(), "choice": if mine { "mine" } else { "theirs" }})) else { return };
    let said = if mine {
        tl!("Kept all of your {file}; theirs is in the history").replace("{file}", path.as_str())
    } else {
        tl!("Took all of their {file}; yours is in the history").replace("{file}", path.as_str())
    };
    resolved(app, path, &said);
}

/// Undo (`redo`: Redo) inside the view: the last choice in the file shown.
pub(crate) fn undo(app: &mut App, redo: bool) {
    let Some(path) = app.conflict_view.open.clone() else { return };
    let Some(done) = app.run(if redo { "conflict.redo" } else { "conflict.undo" }, json!({"path": path.as_str()})) else { return };
    let index = done["passage"].as_u64().and_then(|p| usize::try_from(p).ok()).unwrap_or(1).saturating_sub(1);
    let n = done["passages"].as_u64().unwrap_or(0) as usize;
    if done["resolved"] == true {
        resolved(app, &path, &where_said(index + 1, n, &path));
        return;
    }
    app.conflict_view.at = index;
    app.conflict_view.focus = Some((index, 2));
    let said = if redo { tl!("Redone: {where}") } else { tl!("Undone: {where}") };
    app.view.status = Some((said.replace("{where}", &where_said(index + 1, n, &path).to_lowercase_first()), false));
}

/// Runs the view's command `id` (shortcuts, menus, the control protocol); whether it was one.
pub(crate) fn run(app: &mut App, id: &str) -> bool {
    let current = app.conflict_view.open.clone().or_else(|| app.session.current().filter(|p| app.session.conflict(p).is_some()).cloned());
    match id {
        "conflict.next" => navigate(app, true),
        "conflict.previous" => navigate(app, false),
        "conflict.open" => match current {
            Some(path) => open(app, &path),
            None => {
                if !open_first(app) {
                    app.view.status = Some((tl!("No file is in conflict.").to_owned(), false));
                }
            }
        },
        "conflict.close" => close(app),
        "conflict.keep_all_mine" | "conflict.take_all_theirs" => match current {
            Some(path) => whole(app, &path, id == "conflict.keep_all_mine"),
            None => app.view.status = Some((tl!("The file shown is not in conflict.").to_owned(), true)),
        },
        _ => return false,
    }
    true
}

/// Why the view's command `id` cannot run now.
pub(crate) fn enabled(app: &App, id: &str) -> Result<(), String> {
    let none = app.session.conflict_files().is_empty();
    match id {
        "conflict.next" | "conflict.previous" | "conflict.open" if none => Err(tl!("No file is in conflict.").to_owned()),
        "conflict.close" if app.conflict_view.open.is_none() => Err(tl!("The conflict view is not open.").to_owned()),
        "conflict.keep_all_mine" | "conflict.take_all_theirs" if none => Err(tl!("No file is in conflict.").to_owned()),
        _ => Ok(()),
    }
}

/// A bar above the editor for each file in conflict (not the one whose view is open), and one
/// saying when every file of a remote is settled and a Sync sends them.
pub(crate) fn bars(app: &mut App, ui: &mut egui::Ui) {
    app.session.refresh_conflicts();
    if app.conflict_view.open.as_ref().is_some_and(|p| app.session.conflict(p).is_none()) {
        app.conflict_view.open = None;
    }
    let t = app.tokens;
    let files: Vec<(ProjectPath, Source, bool, usize, &'static str)> =
        app.session.conflict_files().iter().map(|(p, c)| (p.clone(), c.source.clone(), c.is_text(), c.count(), c.why)).collect();
    let mut act: Option<(ProjectPath, &'static str)> = None;
    let mut sync = false;
    for (path, source, text, count, why) in &files {
        if app.conflict_view.open.as_ref() == Some(path) && *text {
            continue;
        }
        let deleted = why.starts_with("deleted");
        bar(
            ui,
            &t,
            |ui| {
                let note = match source {
                    Source::Outside if deleted => tl!("{file} was deleted outside TeXCraft and has changes here: it is not saved until you choose.")
                        .replace("{file}", path.as_str()),
                    Source::Outside => tl!("{file} changed here and outside TeXCraft: your text is kept, and not saved until you choose.")
                        .replace("{file}", path.as_str()),
                    Source::Live => tl!("{file} changed here and in a commit made outside TeXCraft: the text here is kept until you choose.")
                        .replace("{file}", path.as_str()),
                    Source::Remote { .. } if *text => crate::i18n::trn(
                        *count,
                        "{n} passage of {file} changed here and on {theirs}: it is not sent until you choose.",
                        "{n} passages of {file} changed here and on {theirs}: it is not sent until you choose.",
                    )
                    .replace("{file}", path.as_str())
                    .replace("{theirs}", &theirs(source)),
                    Source::Remote { .. } => tl!("{file} changed here and on {theirs} ({why}): it is not sent until you choose.")
                        .replace("{file}", path.as_str())
                        .replace("{theirs}", &theirs(source))
                        .replace("{why}", &why_said(why)),
                };
                ui.add(egui::Label::new(RichText::new(note).font(t.small()).color(t.text)).wrap());
            },
            |ui| {
                let mut button = |ui: &mut egui::Ui, label: &str, tip: &str, what: &'static str| {
                    let r = ui.add(egui::Button::new(RichText::new(label).font(t.small())));
                    let name = format!("{label}: {path}");
                    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
                    if r.on_hover_text(tip).clicked() {
                        act = Some((path.clone(), what));
                    }
                };
                if *text {
                    button(
                        ui,
                        tl!("Choose Passage by Passage"),
                        tl!("Compare yours and theirs passage by passage, and keep one, both or an edit of them"),
                        "open",
                    );
                }
                button(ui, tl!("Keep Mine"), tl!("Keep your text; theirs stays in a version"), "mine");
                let take = if deleted {
                    tl!("Delete the file, as it was deleted there; yours stays in a version")
                } else {
                    tl!("Take the file as theirs; yours stays in a version")
                };
                button(ui, tl!("Take Theirs"), take, "theirs");
                if *source == Source::Outside && *text {
                    button(ui, tl!("Show Both"), tl!("Put both texts of each passage in the file, between markers, to edit"), "both");
                }
            },
        );
    }
    if files.iter().all(|(_, s, ..)| *s == Source::Outside) && app.session.has_settled_for_sync() && !app.sync.running {
        bar(
            ui,
            &t,
            |ui| {
                let note = tl!("Every conflict is settled: Sync sends your text with theirs merged in.");
                ui.add(egui::Label::new(RichText::new(note).font(t.small()).color(t.text)).wrap());
            },
            |ui| {
                let r = ui.add(egui::Button::new(RichText::new(tl!("Sync Now")).font(t.small())));
                if r.clicked() {
                    sync = true;
                }
            },
        );
    }
    if sync {
        crate::sync::start(app, json!({}));
    }
    match act {
        Some((path, "open")) => open(app, &path),
        Some((path, what)) if app.session.conflict(&path).is_some_and(|c| c.source == Source::Outside) => crate::outside::resolve(app, &path, what),
        Some((path, what)) => whole(app, &path, what == "mine"),
        None => {}
    }
}

/// Why a file cannot be compared passage by passage, in words (the engine's reason, in English).
fn why_said(why: &str) -> String {
    use texcraft_engine::forge::ConflictKind;
    let kind = match why {
        "binary" => ConflictKind::Binary,
        "deleted on the branch" => ConflictKind::DeletedThere,
        "deleted here" => ConflictKind::DeletedHere,
        "added on both sides" => ConflictKind::AddedBoth,
        "too large to merge" => ConflictKind::TooLarge,
        _ => ConflictKind::Overlap,
    };
    crate::forge::why(kind).to_owned()
}

/// A warning bar: its words, then its buttons.
fn bar(ui: &mut egui::Ui, t: &Tokens, words: impl FnOnce(&mut egui::Ui), buttons: impl FnOnce(&mut egui::Ui)) {
    let fill = crate::theme::blend(t.surface, t.warning.gamma_multiply(0.14));
    egui::Frame::new().fill(fill).inner_margin(egui::Margin::symmetric(12, 6)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing = vec2(t.unit * 2.0, t.unit * 1.5);
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(t.icon_size, t.icon_size), Sense::hover());
            crate::icons::paint(ui, rect, "triangle-exclamation-point", t.icon_size - 2.0, t.warning);
            words(ui);
        });
        ui.horizontal_wrapped(buttons);
    });
    crate::widgets::hairline(ui, t);
}

/// What the user did in the view this frame.
enum Act {
    Choose(usize, Settled),
    Edit(usize),
    CancelEdit,
    Whole(bool),
    Navigate(bool),
    Undo(bool),
    Close,
}

/// The conflict view of `path`, in the editor's place.
pub(crate) fn show(app: &mut App, ui: &mut egui::Ui, path: &ProjectPath) {
    let t = app.tokens;
    let Some(c) = app.session.conflict(path).cloned() else { return };
    let n = c.count();
    let at = app.conflict_view.at.min(n.saturating_sub(1));
    let who = theirs(&c.source);
    let narrow = app.view.narrow || ui.available_width() < SIDE_BY_SIDE;
    let mut act = None;
    let key = |id: &str| app.keys.shortcut_text(id);
    let (k_prev, k_next, k_mine, k_theirs, k_done) =
        (key("conflict.previous"), key("conflict.next"), key("conflict.keep_all_mine"), key("conflict.take_all_theirs"), Some(craft_done(app)));
    // The header: where, who theirs is, and the file's actions.
    egui::Frame::new().fill(t.raised).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing = vec2(t.unit * 2.0, t.unit * 1.5);
        ui.horizontal_wrapped(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(t.icon_size, t.icon_size), Sense::hover());
            crate::icons::paint(ui, rect, "triangle-exclamation-point", t.icon_size - 2.0, t.warning);
            let heading = ui.label(RichText::new(where_said(at + 1, n, path)).font(t.strong()).color(t.text));
            heading.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Heading, true, where_said(at + 1, n, path)));
            ui.label(RichText::new(tl!("Theirs: {theirs}").replace("{theirs}", &who)).font(t.small()).color(t.text_muted));
            let count = crate::i18n::trn(c.settled_count(), "{n} settled", "{n} settled");
            crate::widgets::state_badge(ui, &t, Some("check"), &format!("{count} / {n}"), t.success);
        });
        ui.label(
            RichText::new(tl!("The file is not saved or sent until every passage is settled. Undo takes back a choice."))
                .font(t.small())
                .color(t.text_muted),
        );
        ui.horizontal_wrapped(|ui| {
            let button = |ui: &mut egui::Ui, icon: Option<&str>, label: &str, shortcut: Option<&str>, enabled: bool| {
                let name = match shortcut {
                    Some(k) => format!("{label} ({k})"),
                    None => label.to_owned(),
                };
                let r = crate::widgets::framed_button(ui, &t, icon, label, &name, enabled);
                enabled && r.clicked()
            };
            if button(ui, Some("chevron-up"), tl!("Previous Conflict"), k_prev.as_deref(), true) {
                act = Some(Act::Navigate(false));
            }
            if button(ui, Some("chevron-down"), tl!("Next Conflict"), k_next.as_deref(), true) {
                act = Some(Act::Navigate(true));
            }
            if button(ui, Some("undo-2"), tl!("Undo"), None, c.can_undo()) {
                act = Some(Act::Undo(false));
            }
            if button(ui, Some("redo-2"), tl!("Redo"), None, c.can_redo()) {
                act = Some(Act::Undo(true));
            }
            if button(ui, None, tl!("Keep All Mine"), k_mine.as_deref(), true) {
                act = Some(Act::Whole(true));
            }
            if button(ui, None, tl!("Take All Theirs"), k_theirs.as_deref(), true) {
                act = Some(Act::Whole(false));
            }
            if button(ui, Some("arrow-left"), tl!("Back to the Text"), None, true) {
                act = Some(Act::Close);
            }
        });
    });
    crate::widgets::hairline(ui, &t);
    let request = app.conflict_view.focus.take();
    let focus = request.map(|(i, _)| i);
    app.conflict_view.focus = request.and_then(|(i, n)| (n > 1).then_some((i, n - 1)));
    let mut editing = app.conflict_view.editing.take();
    let mut confirm = std::mem::take(&mut app.conflict_view.confirm);
    egui::ScrollArea::vertical().id_salt(("conflict-view", path.as_str())).auto_shrink([false, false]).show(ui, |ui| {
        ui.add_space(t.unit * 2.0);
        for v in c.views() {
            let current = v.index == at;
            let stroke = if current { Stroke::new(2.0, t.accent) } else { Stroke::new(1.0, t.control_border) };
            egui::Frame::new()
                .fill(t.surface)
                .stroke(stroke)
                .corner_radius(t.corner())
                .inner_margin(egui::Margin::same(10))
                .outer_margin(egui::Margin::symmetric(10, 4))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing = vec2(t.unit * 2.0, t.unit * 1.5);
                    let place = where_said(v.index + 1, n, path);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(tl!("Conflict {k} of {n}").replace("{k}", &(v.index + 1).to_string()).replace("{n}", &n.to_string()))
                                .font(t.strong())
                                .color(t.text),
                        );
                        match v.settled {
                            Some(how) => crate::widgets::state_badge(ui, &t, Some("check"), &settled_said(how), t.success),
                            None => crate::widgets::state_badge(ui, &t, Some("circle-exclamation-point"), tl!("Not settled"), t.warning),
                        }
                    });
                    // Whole lines around the passage muted; the rest of its own line with each side.
                    let (lines_before, tail) = v.before.rsplit_once('\n').map_or(("", v.before.as_str()), |(l, t)| (l, t));
                    let whole_lines = v.passage.ours_text.ends_with('\n') && v.passage.theirs_text.ends_with('\n');
                    let (head, lines_after) = match v.after.split_once('\n') {
                        _ if whole_lines => ("", v.after.as_str()),
                        Some((h, l)) => (h, l),
                        None => (v.after.as_str(), ""),
                    };
                    let line = (tail, head);
                    context(ui, &t, lines_before);
                    let base_or_other = |other: &str| if c.has_base() { v.passage.base_text.clone() } else { other.to_owned() };
                    let yours = (tl!("Yours"), &v.passage.ours_text, base_or_other(&v.passage.theirs_text));
                    let label_theirs = tl!("Theirs: {theirs}").replace("{theirs}", &who);
                    let theirs_side = (label_theirs.as_str(), &v.passage.theirs_text, base_or_other(&v.passage.ours_text));
                    if narrow {
                        side(ui, &t, yours.0, yours.1, &yours.2, line);
                        side(ui, &t, theirs_side.0, theirs_side.1, &theirs_side.2, line);
                    } else {
                        ui.columns(2, |cols| {
                            side(&mut cols[0], &t, yours.0, yours.1, &yours.2, line);
                            side(&mut cols[1], &t, theirs_side.0, theirs_side.1, &theirs_side.2, line);
                        });
                    }
                    match &mut editing {
                        Some((i, text, take)) if *i == v.index => {
                            let field_name = tl!("Your edit of {where}").replace("{where}", &place.to_lowercase_first());
                            let label = ui.label(RichText::new(&field_name).font(t.small()).color(t.text_muted));
                            let field = egui::TextEdit::multiline(text).font(t.code_font()).desired_rows(3).desired_width(f32::INFINITY);
                            let r = ui.add(field).labelled_by(label.id);
                            if std::mem::take(take) {
                                r.request_focus();
                                r.scroll_to_me(Some(egui::Align::Center));
                            }
                            let focused = r.has_focus();
                            let (enter, escape) = ui.input_mut(|i| {
                                (
                                    focused && i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter) || std::mem::take(&mut confirm),
                                    focused && i.consume_key(egui::Modifiers::NONE, egui::Key::Escape),
                                )
                            });
                            ui.horizontal(|ui| {
                                let done = ui.add(egui::Button::new(tl!("Done"))).on_hover_text(k_done.clone().unwrap_or_default());
                                done.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{}: {place}", tl!("Done"))));
                                let cancel = ui.add(egui::Button::new(tl!("Cancel")));
                                cancel.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{}: {place}", tl!("Cancel"))));
                                if done.clicked() || enter {
                                    act = Some(Act::Choose(v.index, Settled::Text(text.clone())));
                                } else if cancel.clicked() || escape {
                                    act = Some(Act::CancelEdit);
                                }
                            });
                        }
                        _ => {
                            if matches!(v.settled, Some(Settled::Both | Settled::Text(_))) {
                                ui.label(RichText::new(tl!("Becomes")).font(t.small()).color(t.text_muted));
                                ui.add(
                                    egui::Label::new(RichText::new(format!("{}{}{}", line.0, v.text, line.1)).font(t.code_font()).color(t.text))
                                        .wrap(),
                                );
                            }
                            ui.horizontal_wrapped(|ui| {
                                let choices: [(&str, Option<Settled>); 4] = [
                                    (tl!("Keep Yours"), Some(Settled::Mine)),
                                    (tl!("Take Theirs"), Some(Settled::Theirs)),
                                    (tl!("Keep Both"), Some(Settled::Both)),
                                    (tl!("Edit…"), None),
                                ];
                                for (k, (label, how)) in choices.into_iter().enumerate() {
                                    let on = how.as_ref().is_some_and(|h| v.settled == Some(h))
                                        || (how.is_none() && matches!(v.settled, Some(Settled::Text(_))));
                                    let name = format!("{label}: {}", place.to_lowercase_first());
                                    let r = ui.add(egui::Button::selectable(on, label));
                                    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, &name));
                                    if k == 0 && focus == Some(v.index) {
                                        r.request_focus();
                                        r.scroll_to_me(Some(egui::Align::Center));
                                    }
                                    if r.clicked() {
                                        act = Some(match how {
                                            Some(how) => Act::Choose(v.index, how),
                                            None => Act::Edit(v.index),
                                        });
                                    }
                                }
                            });
                        }
                    }
                    context(ui, &t, lines_after);
                });
        }
        ui.add_space(t.unit * 4.0);
    });
    app.conflict_view.editing = editing;
    match act {
        Some(Act::Choose(i, how)) => choose(app, path, i, how),
        Some(Act::Edit(i)) => {
            let text = c.text_of(i).unwrap_or_default();
            app.conflict_view.at = i;
            app.conflict_view.editing = Some((i, text, true));
            app.view.status = Some((
                tl!("Editing {where}: {keys} when done, Escape to cancel")
                    .replace("{where}", &where_said(i + 1, n, path))
                    .replace("{keys}", &craft_done(app)),
                false,
            ));
        }
        Some(Act::CancelEdit) => {
            let i = app.conflict_view.editing.take().map_or(at, |(i, ..)| i);
            app.conflict_view.focus = Some((i, 2));
        }
        Some(Act::Whole(mine)) => whole(app, path, mine),
        Some(Act::Navigate(forward)) => navigate(app, forward),
        Some(Act::Undo(redo)) => undo(app, redo),
        Some(Act::Close) => close(app),
        None => {}
    }
}

/// Ctrl+Enter (Cmd+Enter on a Mac), as the platform writes it.
fn craft_done(_: &App) -> String {
    if cfg!(target_os = "macos") { "⌘↩".to_owned() } else { tl!("Ctrl+Enter").to_owned() }
}

/// How a passage was settled, as its badge says it.
fn settled_said(how: &Settled) -> String {
    match how {
        Settled::Mine => tl!("Kept yours"),
        Settled::Theirs => tl!("Took theirs"),
        Settled::Both => tl!("Kept both"),
        Settled::Text(_) => tl!("Edited"),
    }
    .to_owned()
}

/// The merged text's lines around a passage, muted.
fn context(ui: &mut egui::Ui, t: &Tokens, text: &str) {
    let text = text.trim_end_matches('\n');
    if text.trim().is_empty() {
        return;
    }
    ui.add(egui::Label::new(RichText::new(text).font(t.code_font()).color(t.text_muted)).wrap());
}

/// One side of a passage: its label, then its words as they differ from `from`: what it added
/// underlined on a tint, what it removed struck through; within the rest of its line (`line`:
/// before and after it).
fn side(ui: &mut egui::Ui, t: &Tokens, label: &str, text: &str, from: &str, line: (&str, &str)) {
    ui.label(RichText::new(label).font(t.strong()).color(t.text));
    let mut job = LayoutJob::default();
    let font = t.code_font();
    let plain = TextFormat { font_id: font.clone(), color: t.text, ..Default::default() };
    job.append(line.0, 0.0, plain.clone());
    let (mut added, mut removed) = (Vec::new(), Vec::new());
    for (change, words) in word_changes(from, text) {
        let format = match change {
            Change::Same => TextFormat { font_id: font.clone(), color: t.text, ..Default::default() },
            Change::Added => {
                added.push(words.trim().to_owned());
                TextFormat {
                    font_id: font.clone(),
                    color: t.text,
                    background: t.tint(t.diff_added),
                    underline: Stroke::new(1.5, t.text),
                    ..Default::default()
                }
            }
            Change::Removed => {
                removed.push(words.trim().to_owned());
                TextFormat { font_id: font.clone(), color: t.text_muted, strikethrough: Stroke::new(1.5, t.text_muted), ..Default::default() }
            }
        };
        job.append(&words, 0.0, format);
    }
    if text.is_empty() && from.is_empty() {
        job.append(tl!("(nothing)"), 0.0, TextFormat { font_id: font, color: t.text_muted, italics: true, ..Default::default() });
    }
    job.append(line.1, 0.0, plain);
    job.wrap.max_width = ui.available_width();
    let r = ui.add(egui::Label::new(job).wrap());
    let mut name = format!("{label}: {}{text}{}", line.0, line.1);
    let words = |list: &[String]| list.iter().filter(|w| !w.is_empty()).cloned().collect::<Vec<_>>().join(", ");
    let (added, removed) = (words(&added), words(&removed));
    if !added.is_empty() {
        name.push_str(&format!(" — {}: {added}", tl!("added")));
    }
    if !removed.is_empty() {
        name.push_str(&format!(" — {}: {removed}", tl!("removed")));
    }
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &name));
}

/// The first letter lower case, for a name that goes after a label ("Keep Yours: conflict 2…").
trait LowerFirst {
    fn to_lowercase_first(&self) -> String;
}

impl LowerFirst for String {
    fn to_lowercase_first(&self) -> String {
        let mut chars = self.chars();
        match chars.next() {
            Some(c) => c.to_lowercase().chain(chars).collect(),
            None => String::new(),
        }
    }
}

/// The view's state for the control protocol: the file shown and the current passage.
pub(crate) fn state(app: &App) -> Value {
    json!({"open": app.conflict_view.open.as_ref().map(|p| p.as_str()), "passage": app.conflict_view.at + 1})
}
