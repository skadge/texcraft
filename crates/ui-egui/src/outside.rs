//! Files changed outside TeXCraft (docs/design/outside-changes.md): the window looks at the
//! project's folder every second while it has the keyboard focus or builds, every three seconds
//! otherwise (`project.check_outside`), says in the status line what it took in (a live region:
//! the change happened away from the caret and never takes the keyboard), and shows a bar above
//! the editor for each file changed here and outside in ways that do not merge, to keep one side
//! or both (`file.resolve_outside`). It is a bar, not a dialog: the conflict comes while the user
//! types, and a dialog would take the keyboard.

use egui::{RichText, Sense, vec2};
use serde_json::{Value, json};

use crate::App;

/// When the folder was last looked at, and how often it is.
pub(crate) struct Outside {
    last: Option<f64>,
    /// Seconds between looks with the keyboard focus (or a build running), and without.
    pub every: (f64, f64),
    /// What the last look that failed said, so it is said once.
    said: Option<String>,
}

impl Default for Outside {
    fn default() -> Self {
        Self { last: None, every: (1.0, 3.0), said: None }
    }
}

/// Each frame: looks at the folder when it is time, and says what was taken in.
pub(crate) fn tick(app: &mut App, ctx: &egui::Context) {
    if app.start || app.session.dir().is_none() || app.session.library().is_some() {
        return;
    }
    let (now, focused) = ctx.input(|i| (i.time, i.focused));
    let every = if focused || app.session.is_building() { app.outside.every.0 } else { app.outside.every.1 };
    if let Some(last) = app.outside.last
        && now - last < every
    {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(every - (now - last)));
        return;
    }
    app.outside.last = Some(now);
    // The editor's edits not sent yet go first: a merge is made with the text as it is.
    if crate::editor::send_edits(app) {
        app.view.last_edit = Some(now);
    }
    match app.session.execute("project.check_outside", &json!({})) {
        Ok(done) => {
            app.outside.said = None;
            say(app, &done);
        }
        Err(e) => {
            if app.outside.said.as_ref() != Some(&e) {
                app.view.status = Some((e.clone(), true));
                app.outside.said = Some(e);
            }
        }
    }
    ctx.request_repaint_after(std::time::Duration::from_secs_f64(every));
}

fn files(done: &Value, key: &str) -> Option<String> {
    let names: Vec<&str> = done[key].as_array()?.iter().filter_map(Value::as_str).collect();
    (!names.is_empty()).then(|| names.join(", "))
}

/// Says in the status line what a look took in, the most pressing first.
fn say(app: &mut App, done: &Value) {
    let said = if let Some(f) = files(done, "conflicts") {
        Some((tl!("{files}: changed here and outside TeXCraft — choose what to keep").replace("{files}", &f), true))
    } else if let Some(problem) = done["problems"].get(0).and_then(Value::as_str) {
        Some((crate::i18n::msg(problem), true))
    } else if let Some(f) = files(done, "merged") {
        Some((tl!("{files} changed outside TeXCraft: merged with your changes").replace("{files}", &f), false))
    } else if let Some(f) = files(done, "reloaded") {
        Some((tl!("{files} changed outside TeXCraft: reloaded").replace("{files}", &f), false))
    } else if let Some(f) = files(done, "deleted") {
        Some((tl!("Deleted outside TeXCraft: {files}").replace("{files}", &f), false))
    } else {
        files(done, "added").map(|f| (tl!("Added outside TeXCraft: {files}").replace("{files}", &f), false))
    };
    if let Some(said) = said {
        app.view.status = Some(said);
    }
}

/// A bar above the editor for each file in conflict with a change made outside TeXCraft.
pub(crate) fn bars(app: &mut App, ui: &mut egui::Ui) {
    let conflicts = app.session.outside_conflicts();
    if conflicts.is_empty() {
        return;
    }
    let t = app.tokens;
    let mut chosen = None;
    for (path, deleted) in &conflicts {
        let text_file = matches!(app.session.project().get(path), Some(texcraft_engine::project::Contents::Text(_)));
        let fill = crate::theme::blend(t.surface, t.warning.gamma_multiply(0.14));
        egui::Frame::new().fill(fill).inner_margin(egui::Margin::symmetric(12, 6)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = vec2(t.unit * 2.0, t.unit * 1.5);
            // Its words first, then its buttons, in reading order.
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(t.icon_size, t.icon_size), Sense::hover());
                crate::icons::paint(ui, rect, "triangle-exclamation-point", t.icon_size - 2.0, t.warning);
                let note = if *deleted {
                    tl!("{file} was deleted outside TeXCraft and has changes here: it is not saved until you choose.")
                } else {
                    tl!("{file} changed here and outside TeXCraft: your text is kept, and not saved until you choose.")
                };
                ui.add(egui::Label::new(RichText::new(note.replace("{file}", path.as_str())).font(t.small()).color(t.text)).wrap());
            });
            ui.horizontal(|ui| {
                let mut button = |ui: &mut egui::Ui, label: &str, tip: &str, keep: &'static str| {
                    let r = ui.add(egui::Button::new(RichText::new(label).font(t.small())));
                    let name = format!("{label}: {path}");
                    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
                    if r.on_hover_text(tip).clicked() {
                        chosen = Some((path.clone(), keep));
                    }
                };
                button(ui, tl!("Keep Mine"), tl!("Keep your text and save it; theirs stays in a version"), "mine");
                let theirs = if *deleted {
                    tl!("Delete the file, as it was deleted outside; yours stays in a version")
                } else {
                    tl!("Take the file as it is outside; yours stays in a version")
                };
                button(ui, tl!("Take Theirs"), theirs, "theirs");
                if !*deleted && text_file {
                    button(ui, tl!("Show Both"), tl!("Put both texts of each passage in the file, between markers, to edit"), "both");
                }
            });
        });
        crate::widgets::hairline(ui, &t);
    }
    if let Some((path, keep)) = chosen {
        resolve(app, &path, keep);
    }
}

/// Settles `path`'s conflict, and says what became of the other side.
pub(crate) fn resolve(app: &mut App, path: &texcraft_engine::project::ProjectPath, keep: &str) {
    let Some(done) = app.run("file.resolve_outside", json!({"path": path.as_str(), "keep": keep})) else { return };
    let file = path.as_str();
    let said = match keep {
        "mine" => tl!("Kept your {file}; the version changed outside TeXCraft is in the history"),
        "theirs" => tl!("Took {file} as changed outside TeXCraft; yours is in the history"),
        _ => tl!("Both texts of each passage in conflict are in {file}, between markers: edit them to keep what you want"),
    }
    .replace("{file}", file);
    let failed = done["version"]["error"].as_str();
    app.view.status = Some(match failed {
        Some(why) => (tl!("{done}, but no version could be made: {why}").replace("{done}", &said).replace("{why}", &crate::i18n::msg(why)), true),
        None => (said, false),
    });
    app.view.last_edit = Some(app.ctx.input(|i| i.time));
    // The bar and its buttons are gone: the keyboard goes back to the text.
    app.editor.focus = true;
}
