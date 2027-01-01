//! Coming back to the dialog the browser's page was left from to sign in to a forge (issue #106).
//!
//! In the browser, signing in to GitLab, GitHub or a Gitea sends the whole page to its page, which sends it
//! back to a new page. Before it goes, [`kept`] says what the user was doing: the project open (its
//! name in this browser), whether the Live panel was open, and the dialog shown with what was
//! typed in it; never a token. `forge.sign_in {resume}` keeps it with the sign-in waiting in this
//! tab's session storage, and on the return [`restore`] opens the project, the panel and the
//! dialog again; the engine forgets it once taken. The desktop does not leave the window, so its
//! dialog simply stays open.

use serde_json::{Value, json};

use crate::dialogs::Dialog;
use crate::{App, Side};

/// What to come back to, if anything: `{project?, live_panel?, share_live?, dialog?, …the dialog's values}`.
pub(crate) fn kept(app: &App) -> Option<Value> {
    let mut kept = match &app.view.dialog {
        Some(Dialog::ForgeSave(form)) => crate::forge_save::kept(form),
        Some(Dialog::ForgeCommit(form)) => Some(json!({"dialog": "forge_commit", "message": form.message})),
        Some(Dialog::Import(form)) => crate::import::kept(form),
        Some(Dialog::Settings) => Some(json!({"dialog": "settings", "tab": crate::settings::tab_name(app)})),
        // Add a Connection… opened from Save Project Online: back to that.
        Some(Dialog::Connection(_)) => app.save_online.as_ref().and_then(|a| crate::forge_save::kept(&a.form)),
        _ => None,
    }
    .unwrap_or_else(|| json!({}));
    // The browser keeps projects by name: the one open comes back by it.
    if app.session.library().is_some()
        && let Some(name) = app.session.dir().and_then(|d| d.to_str())
    {
        kept["project"] = json!(name);
    }
    if app.view.side == Some(Side::Live) {
        kept["live_panel"] = json!(true);
    }
    if app.live.share_after.is_some() {
        kept["share_live"] = json!(true);
    }
    kept.as_object().is_some_and(|o| !o.is_empty()).then_some(kept)
}

/// The page came back from the forge with `kept`: the project, the Live panel and the dialog again.
/// A dialog about the project (Save to GitLab or GitHub, Commit) comes back only with its project.
pub(crate) fn restore(app: &mut App, kept: &Value) {
    let text = |k: &str| kept.get(k).and_then(Value::as_str).unwrap_or_default().to_owned();
    let project = text("project");
    let reopened = !project.is_empty() && app.session.library().is_some_and(|l| l.contains(&project)) && {
        app.open_project(&project);
        app.session.dir().and_then(|d| d.to_str()) == Some(project.as_str())
    };
    if kept.get("live_panel") == Some(&json!(true)) && reopened {
        crate::live::open(app);
    }
    if kept.get("share_live") == Some(&json!(true)) && reopened {
        crate::live::share_when_signed_in(app);
    }
    match text("dialog").as_str() {
        "forge_save" if reopened => crate::forge_save::restore(app, kept),
        "forge_commit" if reopened => crate::forge::restore_commit(app, text("message")),
        "import" => crate::import::restore(app, kept),
        "settings" => crate::ui_cmd::run_with(app, "app.settings", &json!({"tab": text("tab")})),
        _ => {}
    }
}
