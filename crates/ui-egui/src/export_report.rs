//! After an export of the project's sources: the files the document needs that are not in the zip,
//! each with why, so nobody sends a zip that does not compile thinking it does.

use egui::RichText;
use serde_json::Value;

use crate::App;
use crate::dialogs::{Dialog, actions, primary, title};
use crate::i18n::trn;
use crate::theme::Tokens;

pub(crate) struct Form {
    path: String,
    /// The files that are not in the zip: name, where the document names it, why.
    missing: Vec<(String, Option<String>, &'static str)>,
    /// The files added from outside the project.
    added: Vec<String>,
    /// Close takes the keyboard when the dialog opens.
    focus: bool,
}

/// Why a file is not in the zip (`build.export`'s `reason`).
fn why(reason: &str) -> &'static str {
    match reason {
        "outside_path" => tl!("Named by its place outside the project. Add it to the project, and name it by its path there."),
        "not_found" => tl!("Named in the document, but not in the project."),
        "font" => tl!("A font installed on this computer: the other computer needs it too."),
        "link" => tl!("A link to something outside the project's folder. Put the file itself in the project."),
        "too_large" => tl!("Too large for the zip."),
        _ => tl!("It could not be read."),
    }
}

/// Opens the report on the export `done`, when something is missing from its zip.
pub(crate) fn open(app: &mut App, done: &Value) {
    let missing: Vec<_> = done["missing"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| {
            let place = m["named_in"].as_str().map(|f| m["line"].as_u64().map_or_else(|| f.to_owned(), |l| format!("{f}:{l}")));
            Some((m["file"].as_str()?.to_owned(), place, why(m["reason"].as_str().unwrap_or_default())))
        })
        .collect();
    if missing.is_empty() {
        return;
    }
    let path = done["path"].as_str().unwrap_or_default().to_owned();
    if app.view.dialog.is_some() {
        // Not over another dialog: the status line says it all.
        let names: Vec<&str> = missing.iter().map(|(f, ..)| f.as_str()).collect();
        let said = tf!("Exported to {path}, without files the document may need: {files}.", path = path, files = names.join(", "));
        app.view.status = Some((said, true));
        return;
    }
    let said = trn(missing.len(), "Exported without {n} file the document may need", "Exported without {n} files the document may need");
    app.view.status = Some((said, true));
    let added = done["added"].as_array().into_iter().flatten().filter_map(|a| a["file"].as_str().map(str::to_owned)).collect();
    app.view.dialog = Some(Dialog::ExportReport(Box::new(Form { path, missing, added, focus: true })));
}

pub(crate) fn dialog(app: &mut App, ctx: &egui::Context) {
    let t = app.tokens;
    let mut close = false;
    let shown = crate::sheet::show(ctx, &t, "texcraft-export-report", 520.0, crate::sheet::Leave::Close, |ui| {
        if let Some(Dialog::ExportReport(form)) = app.view.dialog.as_mut() {
            close = report(ui, &t, form);
        }
    });
    if close || shown.close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.view.dialog = None;
    }
}

/// The report; whether Close was chosen.
fn report(ui: &mut egui::Ui, t: &Tokens, form: &mut Form) -> bool {
    title(ui, t, tl!("Some Files Are Not in the Zip"));
    let intro = tf!("The project's sources are in {path}, but the document may not compile elsewhere without these files:", path = form.path);
    let r = ui.label(intro.as_str());
    if form.focus {
        crate::status::announce(ui, &r, &intro);
    }
    ui.add_space(t.unit * 2.0);
    egui::ScrollArea::vertical().max_height(280.0).show(ui, |ui| {
        for (file, place, why) in &form.missing {
            ui.label(RichText::new(file).font(t.strong()));
            let why = place.as_ref().map_or_else(|| (*why).to_owned(), |p| format!("{p}: {why}"));
            ui.label(RichText::new(why).color(t.text_muted));
            ui.add_space(t.unit);
        }
        if !form.added.is_empty() {
            ui.add_space(t.unit);
            ui.label(tf!("Added to the zip from your TeX folders: {files}.", files = form.added.join(", ")));
        }
    });
    ui.add_space(t.unit * 3.0);
    let mut close = false;
    actions(ui, |ui| {
        let r = primary(ui, t, tl!("Close"), true, false);
        if std::mem::take(&mut form.focus) {
            r.request_focus();
        }
        close = r.clicked();
    });
    close
}
