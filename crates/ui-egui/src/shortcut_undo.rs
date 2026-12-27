//! Changing many shortcuts at once, by an import or a shortcut scheme, and Undo Shortcut Change
//! (`shortcuts.undo`), which puts the shortcuts and the scheme back as they were (#86).

use craft_keymap::Overrides;
use serde_json::{Value, json};

use crate::App;
use crate::shortcut_schemes::Scheme;

/// The shortcuts before the last such change and after it.
pub(crate) struct Changed {
    before: (Scheme, Overrides),
    after: (Scheme, Overrides),
}

fn now(app: &App) -> (Scheme, Overrides) {
    (app.keys.scheme(), app.keys.keymap.overrides().clone())
}

fn set(app: &mut App, scheme: Scheme, overrides: Overrides) {
    app.keys.set(scheme, overrides.clone());
    app.prefs.shortcuts = overrides;
    app.prefs.shortcut_scheme = scheme.id().to_owned();
    app.prefs_changed = true;
}

pub(crate) fn change(app: &mut App, scheme: Scheme, overrides: Overrides) {
    let before = now(app);
    set(app, scheme, overrides);
    app.shortcuts_changed = Some(Changed { before, after: now(app) });
}

/// Whether the last change can be undone: the shortcuts are still as it left them.
pub(crate) fn enabled(app: &App) -> Result<(), String> {
    match &app.shortcuts_changed {
        None => Err(tl!("No shortcuts were imported and no scheme was chosen since TeXCraft started.").to_owned()),
        Some(c) if c.after != now(app) => Err(tl!("The shortcuts were changed after that.").to_owned()),
        Some(_) => Ok(()),
    }
}

/// `shortcuts.undo`.
pub(crate) fn undo(app: &mut App) -> Result<Value, String> {
    enabled(app)?;
    if let Some(changed) = app.shortcuts_changed.take() {
        let (scheme, overrides) = changed.before;
        set(app, scheme, overrides);
        // The Keyboard Shortcuts dialog's own Undo and Cancel would bring the change back.
        app.keys.dialog = None;
    }
    app.view.status = Some((tl!("The shortcuts are as they were before.").to_owned(), false));
    Ok(json!({"scheme": app.keys.scheme().id()}))
}

/// Runs a command of the shortcuts as a menu entry does: a failure goes to the status line.
pub(crate) fn run(app: &mut App, id: &str, params: &Value) {
    if let Err(e) = command(app, id, params) {
        app.view.status = Some((e, true));
    }
}

/// The `shortcuts.` commands, which answer what they did.
pub(crate) fn command(app: &mut App, id: &str, params: &Value) -> Result<Value, String> {
    match id {
        "shortcuts.undo" => undo(app),
        "shortcuts.scheme" => crate::shortcut_schemes::command(app, params),
        _ => crate::shortcut_import::command(app, params),
    }
}
