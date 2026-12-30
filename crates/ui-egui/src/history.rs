//! The side panel's History (docs/ROADMAP.md, C4): the project's saved versions, newest first,
//! from its git repository (C8), each with what it changed (C9). Choosing a version lists the files it changed; choosing a file
//! compares it with the version before, line by line, read-only. A file, or the whole project, can
//! be brought back as it was. Versions are made by themselves (docs/ROADMAP.md, C9: after a pause
//! in typing, on closing, before a Sync); Name This Version… makes one with a name. The folder's
//! remote, with Push and Pull and how many versions wait to go either way, is above the list
//! (issue #34), the hosting service it is on named (issue #35).
//!
//! Everything goes through the engine's `history.*` commands. The list is read again whenever the
//! repository's latest commit changes (a save, a commit).

use egui::{Align, Align2, Layout, RichText, Sense, vec2};
use serde_json::{Value, json};

use crate::dialogs::{Confirm, Dialog, Prompt};
use crate::i18n::trn;
use crate::sync::Counts;
use crate::theme::Tokens;
use crate::widgets::{self, Row};
use crate::{App, Region};

/// How many versions the panel lists.
const LIMIT: usize = 200;

/// The History section's state.
#[derive(Default)]
pub(crate) struct HistoryView {
    commits: Vec<Commit>,
    /// The repository and commit the list was read at.
    key: Option<String>,
    error: Option<String>,
    /// The chosen version, by id, and the chosen file in it.
    selected: Option<String>,
    file: Option<String>,
    diff: Option<Diff>,
    /// The repository's remote as `git.remotes` says it, and what it was read at.
    remote: Value,
    remote_key: Option<String>,
}

struct Commit {
    id: String,
    /// Its first parent; none for the first version.
    parent: Option<String>,
    time: Option<chrono::DateTime<chrono::Utc>>,
    /// Who made it: their name; their email where git has no name (some commits Overleaf makes).
    author: String,
    message: String,
    /// The files it changed: path and how ("added", "modified", "deleted").
    changes: Vec<(String, String)>,
}

/// A file of a version compared with the version before.
struct Diff {
    commit: String,
    path: String,
    change: String,
    binary: bool,
    lines: Vec<Line>,
    added: usize,
    removed: usize,
    truncated: bool,
    error: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Added,
    Removed,
    Same,
    /// Between two hunks: unchanged lines left out.
    Gap,
}

struct Line {
    kind: Kind,
    /// Its number in the version it is from (the new one, or the old one for a removed line).
    number: Option<u64>,
    text: String,
}

fn parse_commits(v: &Value) -> Vec<Commit> {
    let s = |v: &Value, k: &str| v[k].as_str().unwrap_or_default().to_owned();
    v["commits"]
        .as_array()
        .map(|all| {
            all.iter()
                .map(|c| Commit {
                    id: s(c, "id"),
                    parent: c["parent"].as_str().map(str::to_owned),
                    time: c["time"].as_str().and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok()).map(|t| t.to_utc()),
                    author: [s(c, "author"), s(c, "email")]
                        .into_iter()
                        .map(|who| who.trim().to_owned())
                        .find(|who| !who.is_empty())
                        .unwrap_or_else(|| tl!("Unknown author").to_owned()),
                    message: s(c, "message"),
                    changes: c["changes"].as_array().map(|ch| ch.iter().map(|x| (s(x, "path"), s(x, "change"))).collect()).unwrap_or_default(),
                })
                .collect()
        })
        .unwrap_or_default()
}

fn parse_diff(commit: &str, path: &str, v: &Value) -> Diff {
    let mut lines = Vec::new();
    for (i, hunk) in v["hunks"].as_array().into_iter().flatten().enumerate() {
        if i > 0 {
            lines.push(Line { kind: Kind::Gap, number: None, text: String::new() });
        }
        for l in hunk["lines"].as_array().into_iter().flatten() {
            let kind = match l["kind"].as_str() {
                Some("added") => Kind::Added,
                Some("removed") => Kind::Removed,
                _ => Kind::Same,
            };
            let number = if kind == Kind::Removed { l["old"].as_u64() } else { l["new"].as_u64() };
            lines.push(Line { kind, number, text: l["text"].as_str().unwrap_or_default().to_owned() });
        }
    }
    let n = |k: &str| v[k].as_u64().and_then(|n| usize::try_from(n).ok()).unwrap_or(0);
    Diff {
        commit: commit.to_owned(),
        path: path.to_owned(),
        change: v["change"].as_str().unwrap_or_default().to_owned(),
        binary: v["binary"].as_bool().unwrap_or(false),
        lines,
        added: n("added"),
        removed: n("removed"),
        truncated: v["truncated"].as_bool().unwrap_or(false),
        error: None,
    }
}

impl HistoryView {
    /// Reads the list again when the repository's latest commit changed. Returns the repository's
    /// owner ("ours", "theirs"), none when the project has none.
    fn refresh(&mut self, session: &mut texcraft_engine::Session) -> Option<String> {
        let status = session.execute("history.status", &json!({})).unwrap_or_default();
        let owner = status["repository"].as_str().map(str::to_owned);
        let key = owner.as_ref().map(|_| format!("{}\n{}\n{}", status["folder"], status["prefix"], status["head"]));
        if key == self.key {
            return owner;
        }
        self.key = key;
        self.commits.clear();
        self.error = None;
        if owner.is_some() {
            match session.execute("history.list", &json!({"limit": LIMIT})) {
                Ok(v) => self.commits = parse_commits(&v),
                Err(e) => self.error = Some(e),
            }
        }
        if !self.commits.iter().any(|c| Some(&c.id) == self.selected.as_ref()) {
            self.selected = None;
            self.file = None;
            self.diff = None;
        }
        owner
    }

    /// Compares the chosen file when it changed.
    fn load_diff(&mut self, session: &mut texcraft_engine::Session) {
        let (Some(commit), Some(path)) = (&self.selected, &self.file) else {
            self.diff = None;
            return;
        };
        if self.diff.as_ref().is_some_and(|d| &d.commit == commit && &d.path == path) {
            return;
        }
        self.diff = Some(match session.execute("history.diff", &json!({"commit": commit, "path": path})) {
            Ok(v) => parse_diff(commit, path, &v),
            Err(e) => Diff {
                commit: commit.clone(),
                path: path.clone(),
                change: String::new(),
                binary: false,
                lines: Vec::new(),
                added: 0,
                removed: 0,
                truncated: false,
                error: Some(e),
            },
        });
    }
}

/// The word for how a file changed, so the change is not told by colour or icon alone.
fn change_word(change: &str) -> &'static str {
    match change {
        "added" => crate::i18n::tc("file", "added"),
        "deleted" => crate::i18n::tc("file", "deleted"),
        _ => crate::i18n::tc("file", "modified"),
    }
}

fn change_icon(change: &str) -> &'static str {
    match change {
        "added" => "file-plus",
        "deleted" => "trash",
        _ => "file-text",
    }
}

/// Why the project has no history to show (AGENTS.md rule 15).
fn no_history(session: &texcraft_engine::Session) -> &'static str {
    if session.library().is_some() {
        // A project of the browser's library: its history starts at its first save.
        tl!("The project has no history yet: save it to start one.")
    } else if session.dir().is_none() {
        tl!("The project has no history yet: save it in a folder to start one.")
    } else {
        tl!("The project's history starts at its next save.")
    }
}

enum Action {
    Select(String),
    File(String),
    CloseDiff,
    RestoreFile,
    RestoreProject(String),
    NameVersion,
    /// A line of the comparison chosen, by its place in it (from 1): shown in the editor.
    ShowLine(usize),
}

/// The list of versions; the chosen one with its files and Restore. `first`: the first row.
fn versions(ui: &mut egui::Ui, t: &Tokens, view: &HistoryView, action: &mut Option<Action>, first: &mut Option<egui::Id>) {
    ui.scope_builder(egui::UiBuilder::new().scope_id(egui::Id::unique("texcraft-history-versions")), |ui| {
        let now = chrono::Utc::now();
        egui::ScrollArea::vertical().id_salt("history-list").auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            for c in &view.commits {
                let selected = view.selected.as_ref() == Some(&c.id);
                let r = commit_row(ui, t, c, selected, now);
                first.get_or_insert(r.id);
                if r.clicked() {
                    *action = Some(Action::Select(c.id.clone()));
                }
                if !selected {
                    continue;
                }
                for (path, change) in &c.changes {
                    let row = Row {
                        depth: 1,
                        icon: change_icon(change),
                        label: path,
                        selected: view.file.as_ref() == Some(path),
                        disclosure: None,
                        tag: Some(change_word(change)),
                        icon_color: None,
                        muted: false,
                        italic: false,
                    };
                    if widgets::row(ui, t, &row).clicked() {
                        *action = Some(Action::File(path.clone()));
                    }
                }
                ui.horizontal(|ui| {
                    ui.add_space(t.unit * 6.0);
                    if widgets::text_button(ui, t, tl!("Restore the Project at This Version…"), true).clicked() {
                        *action = Some(Action::RestoreProject(c.id.clone()));
                    }
                });
            }
        });
    });
}

pub(crate) fn panel(app: &mut App, ui: &mut egui::Ui) {
    let t = app.tokens;
    let mut view = std::mem::take(&mut app.history);
    let owner = view.refresh(&mut app.session);
    view.load_diff(&mut app.session);
    let mut action = None;
    ui.spacing_mut().item_spacing = vec2(1.5 * t.unit, t.unit);
    ui.allocate_ui_with_layout(vec2(ui.available_width(), t.toolbar_height), Layout::left_to_right(Align::Center), |ui| {
        ui.add_space(t.unit * 2.0);
        widgets::section_title(ui, &t, tl!("History"));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if app.session.dir().is_some() {
                let can = if app.session.unversioned() { Ok(()) } else { Err(tl!("Nothing changed since the latest version.")) };
                // Not the region's first stop: F6 goes to the versions.
                let r = widgets::icon_button(ui, &t, "tag", tl!("Name This Version…"), can.is_ok());
                match can {
                    Err(reason) => {
                        let _ = r.on_disabled_hover_text(reason);
                    }
                    Ok(()) if r.clicked() => action = Some(Action::NameVersion),
                    Ok(()) => {}
                }
            }
        });
    });
    // Why there is no list.
    // Nothing to list yet: said as every side panel's section says it.
    match (&owner, &view.error) {
        (None, None) => widgets::panel_empty(ui, &t, tl!("No history yet"), Some(no_history(&app.session))),
        (Some(_), None) if view.commits.is_empty() => widgets::panel_empty(ui, &t, tl!("No saved versions yet."), None),
        _ => {}
    }
    let note = view.error.as_ref().map(|e| (crate::i18n::msg(e), t.error));
    if let Some((text, color)) = note {
        ui.horizontal(|ui| {
            ui.add_space(t.unit * 2.0);
            ui.add(egui::Label::new(RichText::new(text).font(t.small()).color(color)).wrap());
        });
    }
    if owner.is_some() && app.session.library().is_none() {
        remote_section(app, ui, &t, &mut view);
    }
    widgets::hairline(ui, &t);
    // The versions, then a version's file's changes below them, in the order the keyboard visits
    // them too. The list keeps its own id, so its controls keep theirs (and the keyboard) when the
    // changes open.
    let mut first = None;
    let fill = egui::Frame::new().fill(t.frame);
    if let Some(diff) = &view.diff {
        egui::Panel::top("history-versions")
            .resizable(true)
            .default_size(ui.available_height() * 0.4)
            .min_size(120.0)
            .frame(fill)
            .show(ui, |ui| versions(ui, &t, &view, &mut action, &mut first));
        widgets::name_splitter(ui, "history-versions", tl!("Resize the versions and the changes"));
        egui::CentralPanel::default().frame(fill).show(ui, |ui| diff_view(ui, &t, diff, &mut action));
    } else {
        egui::CentralPanel::default().frame(fill).show(ui, |ui| versions(ui, &t, &view, &mut action, &mut first));
    }
    if let Some(id) = first {
        app.region(Region::Side, id);
    }
    match action {
        Some(Action::Select(id)) => {
            if view.selected.as_ref() == Some(&id) {
                view.selected = None;
            } else {
                view.selected = Some(id);
            }
            view.file = None;
        }
        Some(Action::File(path)) => view.file = Some(path),
        Some(Action::CloseDiff) => view.file = None,
        Some(Action::RestoreFile) => {
            if let Some(dialog) = restore_file(&view) {
                app.view.dialog = Some(dialog);
            }
        }
        Some(Action::RestoreProject(id)) => {
            let when = view.commits.iter().find(|c| c.id == id).and_then(|c| c.time).map(|t| crate::i18n::ago(t, chrono::Utc::now()));
            app.view.dialog = Some(Dialog::Confirm(Confirm {
                title: tl!("Restore the project as it was {when}?").replace("{when}", when.as_deref().unwrap_or_default()),
                message: tl!(
                    "Every file comes back as it was then, and files added since leave the project, as unsaved changes. The next save makes a new version: the history keeps every version."
                )
                .to_owned(),
                action: tl!("Restore"),
                command: "history.restore",
                params: json!({"commit": id}),
            }));
        }
        Some(Action::NameVersion) => {
            app.view.dialog = Some(Dialog::Prompt(Prompt {
                title: tl!("Name This Version"),
                label: tl!("A name for the project as it is now"),
                value: String::new(),
                action: tl!("Name"),
                command: "history.version",
                params: Box::new(|message| json!({"message": message})),
                focus: true,
            }));
        }
        Some(Action::ShowLine(row)) => {
            if let Some(diff) = &view.diff {
                show_row(app, diff, row);
            }
        }
        None => {}
    }
    app.history = view;
}

/// `history.show_line {"line", "commit"?, "path"?}` (#200): the comparison's line `line` (from 1,
/// in the order it lists them, each "unchanged lines left out" counted as one) shown in the editor,
/// at the same line of the project's file, which is opened if it is not. The comparison is the
/// one of `path` in version `commit`, or without them the one open in History. A removed line
/// goes to where it was, the next line kept; a line whose text has moved since, to the nearest
/// line with that text.
pub(crate) fn show_line(app: &mut App, params: &Value) {
    let row = params["line"].as_u64().and_then(|n| usize::try_from(n).ok()).unwrap_or(0);
    match (params["commit"].as_str(), params["path"].as_str()) {
        (Some(commit), Some(path)) => match app.session.execute("history.diff", &json!({"commit": commit, "path": path})) {
            Ok(v) => show_row(app, &parse_diff(commit, path, &v), row),
            Err(e) => app.view.status = Some((e, true)),
        },
        (None, None) => match app.history.diff.take() {
            Some(diff) => {
                show_row(app, &diff, row);
                app.history.diff = Some(diff);
            }
            None => {
                let said = tl!("Choose a file of a version in History first, or give the version and the file.");
                app.view.status = Some((said.to_owned(), true));
            }
        },
        _ => app.view.status = Some((tl!("Give both the version (commit) and the file (path), or neither.").to_owned(), true)),
    }
}

/// The comparison's line `row` (from 1) shown in the editor, or why it cannot be.
fn show_row(app: &mut App, diff: &Diff, row: usize) {
    let fail = |app: &mut App, said: String| app.view.status = Some((said, true));
    if diff.binary || diff.lines.is_empty() {
        return fail(app, tl!("This comparison has no lines to show.").to_owned());
    }
    if row == 0 || row > diff.lines.len() {
        let said = tl!("Give the line of the comparison, from 1 to {n}.").replace("{n}", &diff.lines.len().to_string());
        return fail(app, said);
    }
    let Some(line) = version_line(&diff.lines, row - 1) else {
        return fail(app, tl!("That place stands for unchanged lines left out: choose a line.").to_owned());
    };
    let Some(path) = texcraft_engine::project::ProjectPath::new(&diff.path).ok().filter(|p| app.session.project().text(p).is_ok()) else {
        return fail(app, tl!("{file} is no longer in the project.").replace("{file}", &diff.path));
    };
    let current = app.session.project().text(&path).unwrap_or_default();
    let same = &diff.lines[row - 1];
    let text = (same.kind != Kind::Removed).then_some(same.text.as_str());
    let line = line_now(current, line, text);
    if app.session.current() != Some(&path) && app.run("file.open", json!({"path": path.as_str()})).is_none() {
        return;
    }
    app.view.goto = Some((path, line));
    app.editor.focus = true;
}

/// The line (from 1) of the version that `lines[i]` stands for: its own, or for a removed line
/// the place it was, before the next line kept (after the last one kept when none follows in
/// its part). None for the unchanged lines left out.
fn version_line(lines: &[Line], i: usize) -> Option<u64> {
    let kept = |l: &Line| matches!(l.kind, Kind::Same | Kind::Added);
    match lines.get(i)?.kind {
        Kind::Gap => None,
        Kind::Same | Kind::Added => lines[i].number,
        Kind::Removed => {
            let part = |l: &&Line| l.kind != Kind::Gap;
            let after = lines[i..].iter().take_while(part).find(|l| kept(l)).and_then(|l| l.number);
            let before = || lines[..i].iter().rev().take_while(part).find(|l| kept(l)).and_then(|l| l.number).map(|n| n + 1);
            Some(after.or_else(before).unwrap_or(1))
        }
    }
}

/// Where `line` (from 1) of the version is in the file as it is now (`now`): the line itself when
/// it still reads `text` (or no text is known), else the nearest line that does, else the same
/// line number within the file.
fn line_now(now: &str, line: u64, text: Option<&str>) -> u32 {
    let count = now.lines().count().max(1) as u64;
    let line = line.clamp(1, count);
    let found = text.and_then(|text| {
        let at = |n: u64| now.lines().nth((n - 1) as usize) == Some(text);
        if at(line) {
            return Some(line);
        }
        now.lines().enumerate().filter(|(_, l)| *l == text).map(|(i, _)| i as u64 + 1).min_by_key(|n| n.abs_diff(line))
    });
    u32::try_from(found.unwrap_or(line)).unwrap_or(u32::MAX)
}

/// The folder's remote (docs/forges.md, step 5): its name and address, the hosting service it is
/// on, Push and Pull, and how many versions wait to go either way; or, with none, Save to GitHub
/// and Save to GitLab. Terse: the longer explanations are tooltips.
fn remote_section(app: &mut App, ui: &mut egui::Ui, t: &Tokens, view: &mut HistoryView) {
    let key = format!("{:?}\n{:?}", view.key, app.session.git_busy());
    if view.remote_key.as_ref() != Some(&key) {
        view.remote = app.session.execute("git.remotes", &json!({})).unwrap_or_default();
        view.remote_key = Some(key);
    }
    let remote = view.remote.clone();
    let counts = crate::sync::counts(app).filter(|_| remote["remote"].is_string());
    let muted = |text: String| RichText::new(text).font(t.small()).color(t.text_muted);
    // One line: the service the remote is on (or git's mark) and where it is; the full address on
    // hover.
    ui.horizontal(|ui| {
        ui.add_space(t.unit * 2.0);
        let Some(name) = remote["remote"].as_str() else {
            let r = ui.add(egui::Label::new(muted(tl!("No remote").to_owned())).sense(egui::Sense::hover()));
            r.on_hover_text(tl!(
                "Save the project to GitHub or GitLab, or link it to a repository that exists, to keep it there too and to sync it."
            ));
            return;
        };
        let place = remote["web_url"].as_str().or(remote["url"].as_str()).unwrap_or_default();
        let hint = tl!("Remote {name}: {url}").replace("{name}", name).replace("{url}", place);
        if let Some(service) = counts.as_ref().and_then(|c| c.hosting) {
            crate::sync::hosting_label(ui, t, service, place);
            ui.add(egui::Label::new(muted(format!("· {name}"))).sense(egui::Sense::hover())).on_hover_text(hint);
            return;
        }
        crate::icons::decorative(ui, "git-commit-horizontal", t.icon_size - 2.0, t.text_muted);
        let shown = place.trim_start_matches("https://").trim_start_matches("git@").to_owned();
        let r = match remote["web_url"].as_str() {
            Some(url) => ui.hyperlink_to(RichText::new(&shown).font(t.small()), url),
            None => ui.add(egui::Label::new(muted(shown.clone())).truncate().sense(egui::Sense::hover())),
        };
        r.on_hover_text(hint);
    });
    ui.horizontal_wrapped(|ui| {
        ui.add_space(t.unit * 2.0);
        let commands: &[(&str, &str, &str)] = if remote["remote"].is_string() {
            &[("git.push", "arrow-up", tl!("Push")), ("git.pull", "arrow-down", crate::i18n::tc("button", "Pull"))]
        } else {
            &[
                ("forge.save_to_github", "upload", tl!("Save to GitHub…")),
                ("forge.save_to_gitlab", "upload", tl!("Save to GitLab…")),
                ("forge.save_to_gitea", "upload", tl!("Save to a Gitea or Forgejo Server…")),
                ("git.add_remote", "link", tl!("Link to a Repository…")),
            ]
        };
        // Saving to a forge the site does not offer is not shown (`texcraft.toml`'s `[forges]`).
        let commands: Vec<&(&str, &str, &str)> = commands.iter().filter(|(id, ..)| crate::ui_cmd::in_menus(app, id)).collect();
        for (id, icon, label) in commands {
            let can = texcraft_engine::cmd::find(id).map_or(Ok(()), |c| (c.enabled)(&app.session));
            let name = match (*id, counts.as_ref()) {
                ("git.push", Some(c)) => format!("{label}: {}", push_words(c)),
                ("git.pull", Some(c)) if c.down > 0 => format!("{label}: {}", trn(c.down, "{n} version to receive", "{n} versions to receive")),
                _ => (*label).to_owned(),
            };
            let r = widgets::framed_button(ui, t, Some(icon), label, &name, can.is_ok());
            match &can {
                Err(reason) => {
                    let _ = r.on_disabled_hover_text(crate::i18n::msg(reason));
                }
                Ok(()) if r.clicked() => crate::ui_cmd::run(app, id),
                Ok(()) => {}
            }
        }
        // What waits to go either way, in words beside the arrows (not by colour).
        if let Some(c) = &counts {
            let arrows = crate::sync::arrows(c);
            let text = if arrows.is_empty() { tl!("Up to date").to_owned() } else { arrows.trim().to_owned() };
            let r = ui.add(egui::Label::new(muted(text)).sense(egui::Sense::hover()));
            let words = crate::sync::said(c);
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &words));
            r.on_hover_text(words.clone());
        }
        if let Some(op) = app.session.git_busy()
            && let Some(text) = crate::forge_save::busy_text(app, op)
        {
            let said = ui.label(muted(text.to_owned()));
            crate::status::announce(ui, &said, text);
        }
    });
}

/// What a push would send, in words.
fn push_words(c: &Counts) -> String {
    match c.up {
        None => tl!("nothing sent to the remote yet").to_owned(),
        Some(0) => tl!("nothing new to send").to_owned(),
        Some(n) => trn(n, "{n} version to send", "{n} versions to send"),
    }
}

/// Push: a version of the changes made, then the branch's commits sent to its remote, in the
/// background.
pub(crate) fn push(app: &mut App) {
    push_with(app, json!({}));
}

/// Push with `extra` parameters (a token asked for).
pub(crate) fn push_with(app: &mut App, extra: Value) {
    transfer(app, "git.push", extra, tl!("Pushing…"));
}

/// Pull: a version of the changes made, then the remote's new commits into the folder, in the
/// background.
pub(crate) fn pull(app: &mut App) {
    pull_with(app, json!({}));
}

pub(crate) fn pull_with(app: &mut App, extra: Value) {
    transfer(app, "git.pull", extra, tl!("Pulling…"));
}

/// Runs `command` (`git.push`, `git.pull`) after making a version of the changes, which both need
/// committed; a missing token is asked for.
fn transfer(app: &mut App, command: &'static str, extra: Value, running: &str) {
    if (app.session.unversioned() || app.session.is_dirty())
        && let Err(e) = app.session.execute("history.version", &json!({}))
    {
        app.view.status = Some((crate::i18n::msg(&e), true));
        return;
    }
    let mut params = json!({"background": true});
    if let (Some(to), Some(from)) = (params.as_object_mut(), extra.as_object()) {
        to.extend(from.clone());
    }
    match app.session.execute(command, &params) {
        Ok(_) => app.view.status = Some((running.to_owned(), false)),
        Err(e) => {
            app.view.status = Some((crate::i18n::msg(&e), true));
            crate::sync::after_failure(app, command);
        }
    }
}

/// A push ended.
pub(crate) fn pushed(app: &mut App, done: &Value) {
    let at = format!("{}/{}", done["remote"].as_str().unwrap_or_default(), done["branch"].as_str().unwrap_or_default());
    let said = if done["up_to_date"] == true { tl!("{remote} has these commits already.") } else { tl!("Pushed to {remote}.") };
    app.view.status = Some((said.replace("{remote}", &at), false));
}

/// A pull ended: what it brought.
pub(crate) fn git_pulled(app: &mut App, done: &Value) {
    let at = format!("{}/{}", done["remote"].as_str().unwrap_or_default(), done["branch"].as_str().unwrap_or_default());
    let files: Vec<&str> = done["changed"].as_array().into_iter().flatten().filter_map(|c| c["path"].as_str()).collect();
    let said = if done["up_to_date"] == true {
        tl!("Up to date with {remote}.").replace("{remote}", &at)
    } else if done["merged"] == true {
        tl!("Merged {remote} into the project: {files}.").replace("{remote}", &at).replace("{files}", &files.join(", "))
    } else if files.is_empty() {
        tl!("Pulled {remote}: no file of the project changed.").replace("{remote}", &at)
    } else {
        tl!("Pulled {remote}: {files}.").replace("{remote}", &at).replace("{files}", &files.join(", "))
    };
    app.view.status = Some((said, false));
}

/// The confirmation before bringing back the compared file: as it was in the chosen version, or
/// just before it when that version deleted it.
fn restore_file(view: &HistoryView) -> Option<Dialog> {
    let diff = view.diff.as_ref()?;
    let commit = view.commits.iter().find(|c| c.id == diff.commit)?;
    let (version, title) = if diff.change == "deleted" {
        (commit.parent.clone()?, tl!("Restore {file} as it was before it was deleted?"))
    } else {
        (commit.id.clone(), tl!("Restore {file} as it was {when}?"))
    };
    let when = commit.time.map(|t| crate::i18n::ago(t, chrono::Utc::now())).unwrap_or_default();
    let file = diff.path.rsplit('/').next().unwrap_or(&diff.path);
    let params = json!({"commit": version, "path": diff.path});
    Some(Dialog::Confirm(Confirm {
        title: title.replace("{file}", file).replace("{when}", &when),
        message: tl!("It comes back as unsaved changes. The next save makes a new version: the history keeps every version.").to_owned(),
        action: tl!("Restore"),
        command: "history.restore",
        params,
    }))
}

/// The files a version changed, by name: at most three, then how many others.
fn changed_files(changes: &[(String, String)]) -> String {
    let names: Vec<&str> = changes.iter().map(|(p, _)| p.rsplit('/').next().unwrap_or(p)).collect();
    match names.len() {
        0 => tl!("no files").to_owned(),
        1..=3 => names.join(", "),
        n => format!("{}, {}", names[..2].join(", "), trn(n - 2, "and {n} other", "and {n} others")),
    }
}

/// A message's body: what follows its subject line, trimmed.
fn body(message: &str) -> &str {
    message.split_once('\n').map_or("", |(_, rest)| rest.trim())
}

/// A version: its message's subject, then when, who, and the files it changed, on a second line;
/// the message's body on hover (and as the row's description).
fn commit_row(ui: &mut egui::Ui, t: &Tokens, c: &Commit, selected: bool, now: chrono::DateTime<chrono::Utc>) -> egui::Response {
    let height = 2.0 * t.row_height - 2.0 * t.unit;
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    let message = c.message.lines().next().unwrap_or_default();
    let when = c.time.map(|time| crate::i18n::ago(time, now)).unwrap_or_default();
    let files = changed_files(&c.changes);
    let meta = format!("{when} · {} · {files}", c.author);
    let name = format!("{message}, {when}, {}, {files}", c.author);
    let details = body(&c.message);
    crate::widgets::item_info(&r, egui::Role::TreeItem, true, selected, &name);
    ui.ctx().accesskit_node_builder(r.id, |node| {
        node.set_expanded(selected);
        if !details.is_empty() {
            node.set_description(details.to_owned());
        }
    });
    let r = if details.is_empty() { r } else { r.on_hover_text(details) };
    if !ui.is_rect_visible(rect) {
        return r;
    }
    let base = if selected { crate::theme::blend(t.frame, t.accent_soft) } else { t.frame };
    let fill = widgets::state_fill(t, &r, base);
    let inner = rect.shrink2(vec2(t.unit, 0.0));
    if fill != t.frame {
        ui.painter().rect_filled(inner, t.corner(), fill);
    }
    let x = rect.left() + 2.0 * t.unit;
    let icon = egui::Rect::from_min_size(egui::pos2(x, rect.top()), vec2(t.icon_size, height / 2.0 + t.unit));
    crate::icons::paint(ui, icon, "git-commit-horizontal", t.icon_size, if selected { t.accent } else { t.text_muted });
    let left = x + t.icon_size + 2.0 * t.unit;
    let width = (rect.right() - left - t.unit).max(0.0);
    let line = |text: &str, font: egui::FontId, color: egui::Color32| {
        let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
        job.wrap = egui::text::TextWrapping::truncate_at_width(width);
        ui.painter().layout_job(job)
    };
    let top = line(message, if selected { t.strong() } else { t.body() }, t.text);
    let bottom = line(&meta, t.small(), t.text_muted);
    let gap = (height - top.size().y - bottom.size().y) / 3.0;
    ui.painter().galley(egui::pos2(left, rect.top() + gap), top.clone(), t.text);
    ui.painter().galley(egui::pos2(left, rect.top() + 2.0 * gap + top.size().y), bottom, t.text_muted);
    widgets::focus_ring(ui, t, &r, inner, t.corner());
    r
}

/// The compared file: its name, what changed, Restore, and the lines.
fn diff_view(ui: &mut egui::Ui, t: &Tokens, diff: &Diff, action: &mut Option<Action>) {
    widgets::hairline(ui, t);
    ui.allocate_ui_with_layout(vec2(ui.available_width(), t.toolbar_height), Layout::left_to_right(Align::Center), |ui| {
        ui.add_space(t.unit * 2.0);
        let name = diff.path.rsplit('/').next().unwrap_or(&diff.path);
        ui.add(egui::Label::new(RichText::new(name).font(t.strong()).color(t.text)).truncate());
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if widgets::icon_button(ui, t, "x", tl!("Close the Comparison"), true).clicked() {
                *action = Some(Action::CloseDiff);
            }
            if diff.error.is_none() && widgets::text_button(ui, t, tl!("Restore This File…"), true).clicked() {
                *action = Some(Action::RestoreFile);
            }
        });
    });
    let summary = if let Some(e) = &diff.error {
        crate::i18n::msg(e)
    } else if diff.binary {
        tl!("{change}; not a text file, so its lines are not compared.").replace("{change}", change_word(&diff.change))
    } else {
        let added = trn(diff.added, "{n} line added", "{n} lines added");
        let removed = trn(diff.removed, "{n} line removed", "{n} lines removed");
        format!("{} · {added}, {removed}", change_word(&diff.change))
    };
    ui.horizontal(|ui| {
        ui.add_space(t.unit * 2.0);
        let color = if diff.error.is_some() { t.error } else { t.text_muted };
        let label = ui.add(egui::Label::new(RichText::new(&summary).font(t.small()).color(color)).wrap());
        crate::status::announce(ui, &label, &format!("{}: {summary}", diff.path));
    });
    if diff.truncated {
        ui.horizontal(|ui| {
            ui.add_space(t.unit * 2.0);
            ui.label(RichText::new(tl!("The comparison is too long: only its start is shown.")).font(t.small()).color(t.warning));
        });
    }
    let row = t.code_line_height.max(t.row_height - 2.0 * t.unit);
    egui::ScrollArea::both().id_salt("history-diff-lines").auto_shrink([false, false]).show_rows(ui, row, diff.lines.len(), |ui, range| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for i in range {
            let Some(line) = diff.lines.get(i) else { continue };
            if diff_line(ui, t, line, row).clicked() {
                *action = Some(Action::ShowLine(i + 1));
                // The key that chose the line is spent: the editor, given the keyboard in the
                // same frame, does not type it too.
                ui.input_mut(|i| {
                    i.consume_key(egui::Modifiers::NONE, egui::Key::Enter);
                    i.consume_key(egui::Modifiers::NONE, egui::Key::Space);
                });
            }
        }
    });
}

/// One line of the comparison: a + or − mark (not colour alone), its number, its text. A click,
/// or Enter or Space on it, shows the line in the editor (#200); the left-out lines' mark is not
/// a control.
fn diff_line(ui: &mut egui::Ui, t: &Tokens, line: &Line, height: f32) -> egui::Response {
    let font = t.code_font();
    let (mark, fill, said) = match line.kind {
        Kind::Added => ("+", Some(t.diff_added), crate::i18n::tc("line", "Added")),
        Kind::Removed => ("−", Some(t.diff_removed), crate::i18n::tc("line", "Removed")),
        Kind::Same => (" ", None, tl!("Unchanged")),
        Kind::Gap => ("⋯", None, tl!("Unchanged lines left out")),
    };
    let text = if line.kind == Kind::Gap { String::new() } else { line.text.replace('\t', "    ") };
    let text_width = ui.painter().layout_no_wrap(text.clone(), font.clone(), t.text).size().x;
    let gutter = 9.0 * t.unit;
    let width = ui.available_width().max(gutter + text_width + 2.0 * t.unit);
    let gap = line.kind == Kind::Gap;
    let (rect, r) = ui.allocate_exact_size(vec2(width, height), if gap { Sense::hover() } else { Sense::click() });
    let number = line.number.map(|n| n.to_string()).unwrap_or_default();
    let name = if gap { said.to_owned() } else { format!("{said} {number}: {}", line.text) };
    r.widget_info(|| egui::WidgetInfo::labeled(if gap { egui::Role::Label } else { egui::Role::Button }, true, &name));
    if !gap {
        ui.ctx().accesskit_node_builder(r.id, |node| node.set_description(tl!("Shows this line in the editor")));
    }
    let r = if gap { r } else { r.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tl!("Show this line in the editor")) };
    if !ui.is_rect_visible(rect) {
        return r;
    }
    if let Some(fill) = fill {
        ui.painter().rect_filled(rect, 0.0, fill);
    }
    if !gap && (r.hovered() || r.has_focus()) {
        ui.painter().rect_filled(rect, 0.0, t.hover);
    }
    widgets::focus_ring(ui, t, &r, rect.shrink(2.0), 0);
    let y = rect.center().y;
    ui.painter().text(egui::pos2(rect.left() + 5.0 * t.unit, y), Align2::RIGHT_CENTER, &number, t.small(), t.text_muted);
    ui.painter().text(egui::pos2(rect.left() + 6.5 * t.unit, y), Align2::CENTER_CENTER, mark, font.clone(), t.text);
    ui.painter().text(egui::pos2(rect.left() + gutter, y), Align2::LEFT_CENTER, text, font, t.text);
    r
}
