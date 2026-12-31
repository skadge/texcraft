//! Keep Packages with the Project (#273, `build.keep_packages`), as the window runs it: at once the
//! first time; when the project has packages already, after asking whether to replace them, since
//! keeping them is meant to stop them from changing.

use egui::RichText;
use serde_json::{Value, json};

use crate::App;
use crate::dialogs::{Dialog, actions, primary, secondary, title};

pub(crate) const COMMAND: &str = "build.keep_packages";

/// Runs the command, or asks first.
pub(crate) fn start(app: &mut App) {
    if let Err(why) = crate::ui_cmd::command_enabled(app, COMMAND) {
        app.view.status = Some((why, true));
    } else if app.session.kept_packages() == 0 {
        keep(app, true);
    } else {
        app.view.dialog = Some(Dialog::KeepPackages { focus: true });
    }
}

fn keep(app: &mut App, update: bool) {
    let Some(done) = app.run(COMMAND, json!({"update": update})) else { return };
    app.view.status = Some((said(&done), false));
}

/// What the command did, for the status bar.
fn said(done: &Value) -> String {
    let count = |key: &str| done[key].as_array().map_or(0, Vec::len);
    let folder = done["folder"].as_str().unwrap_or_default();
    let (added, updated, left) = (count("added"), count("updated"), count("left"));
    let mut said = if added + updated == 0 {
        tf!("{folder}/ already has the packages the document uses: nothing changed.", folder = folder)
    } else {
        tf!(
            "Packages kept in {folder}/: {added} files added, {updated} updated. Builds use them from now on.",
            folder = folder,
            added = added,
            updated = updated
        )
    };
    if left > 0 {
        said.push(' ');
        said.push_str(&tf!("{left} files were not found in TeX Live and stay as they were.", left = left));
    }
    said
}

/// The question when the project has packages already.
pub(crate) fn dialog(app: &mut App, ctx: &egui::Context) {
    let t = app.tokens;
    let focus = match app.view.dialog.as_mut() {
        Some(Dialog::KeepPackages { focus }) => std::mem::take(focus),
        _ => return,
    };
    let mut update = None;
    let mut cancel = false;
    let modal = crate::sheet::show(ctx, &t, "texcraft-keep-packages", 480.0, crate::sheet::Leave::Close, |ui| {
        let heading = tl!("The project has its own packages already");
        title(ui, &t, heading);
        let what = tl!(
            "Add the packages the document uses since, and leave the others as they are? Or replace them all with your TeX Live's current versions?"
        );
        let asked = ui.label(what);
        crate::status::announce(ui, &asked, &format!("{heading}. {what}"));
        ui.add_space(t.unit * 2.0);
        let warning = tl!("After an update the document can be typeset differently, and changes made to the files in packages/ are lost.");
        ui.label(RichText::new(warning).font(t.small()).color(t.text_muted));
        ui.add_space(t.unit * 3.0);
        actions(ui, |ui| {
            let add = primary(ui, &t, tl!("Add New Ones"), true, false);
            if focus {
                add.request_focus();
            }
            if add.clicked() {
                update = Some(false);
            }
            if secondary(ui, tl!("Update All"), true).clicked() {
                update = Some(true);
            }
            cancel = secondary(ui, tl!("Cancel"), true).clicked();
        });
    });
    if modal.close || cancel || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.view.dialog = None;
    } else if let Some(update) = update {
        app.view.dialog = None;
        keep(app, update);
    }
}
