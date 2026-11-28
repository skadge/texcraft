//! Files changed outside TeXCraft (docs/design/outside-changes.md): the window looks at the
//! project's folder every second while it has the keyboard focus or builds, every three seconds
//! otherwise (`project.check_outside`), says in the status line what it took in (a live region:
//! the change happened away from the caret and never takes the keyboard), and shows a bar above
//! the editor for each file changed here and outside in ways that do not merge (`conflicts::bars`),
//! to keep one side, both, or choose passage by passage. It is a bar, not a dialog: the conflict
//! comes while the user types, and a dialog would take the keyboard.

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
