//! Letting a project's documents run programs while they are built (#195, LaTeX's shell escape):
//! the question that allows it, which only the person at the window answers, the row of File ›
//! Project Settings… that says whether it is allowed and turns it off, and the status bar's
//! reminder while it is. The answer goes straight to the session
//! ([`texcraft_engine::Session::allow_programs`]), not through a command, so that agents and
//! scripts, which run commands, cannot give it (docs/control-protocol.md).

use egui::{RichText, vec2};
use serde_json::{Value, json};

use crate::App;
use crate::dialogs::{Confirm, Dialog};
use crate::settings::setting;
use crate::theme::Tokens;

/// The question's [`Confirm::command`]: no command of the registry, so nothing else runs it.
pub(crate) const ALLOW: &str = "(allow programs)";

/// Whether the question can be asked now, or why not.
pub(crate) fn enabled(app: &App) -> Result<(), String> {
    app.session.programs_possible()?;
    if app.session.programs_allowed() {
        return Err(tl!("This project may run programs already.").to_owned());
    }
    Ok(())
}

/// `view.allow_programs`: asks whether the open project's documents may run programs.
pub(crate) fn ask(app: &mut App) {
    if let Err(why) = enabled(app) {
        app.view.status = Some((why, true));
        return;
    }
    let Some(folder) = app.session.programs_folder() else {
        app.view.status = Some((tl!("The project's folder cannot be read.").to_owned(), true));
        return;
    };
    let message = tl!(
        "Each time they are compiled, its documents will be able to run any program on this computer, as you: read, change or delete your files, and send them over the network. TeXCraft cannot check what they run.\n\nAllow it only if you trust every file of the project and everyone who changes it: what collaborators, a sync, another program or an AI write in it is run too.\n\nThis is for this folder on this computer, not for its copies: {folder}"
    )
    .replace("{folder}", &folder);
    app.view.dialog = Some(Dialog::Confirm(Confirm {
        title: tl!("Let the documents of {project} run programs?").replace("{project}", &app.project_name()),
        message,
        action: tl!("Allow Programs"),
        command: ALLOW,
        params: json!({"folder": folder}),
    }));
}

/// The person agreed in the question about the folder of `params`.
pub(crate) fn agreed(app: &mut App, params: &Value) {
    match app.session.allow_programs(params["folder"].as_str().unwrap_or_default()) {
        Ok(()) => {
            compile_again(app);
            let said = tl!("The project's documents may run programs. File › Project Settings… turns it off.");
            app.view.status = Some((said.to_owned(), false));
        }
        Err(why) => app.view.status = Some((why, true)),
    }
}

/// The PDF was made the other way: builds again, when the window builds by itself.
fn compile_again(app: &mut App) {
    if app.session.settings.auto_compile && app.session.project().main().is_some() {
        app.run("build.compile", json!({}));
    }
}

/// Project Settings' row: whether documents may run programs, with Allow… or Turn Off.
pub(crate) fn row(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    let allowed = app.session.programs_allowed();
    let possible = app.session.programs_possible();
    let help = match &possible {
        _ if allowed => tl!(
            "The project's documents can run any program on this computer when they are compiled. Kept on this computer, for this folder only: its copies do not have it."
        )
        .to_owned(),
        Ok(()) => tl!("Some packages, such as pyluatex, run programs while the document is compiled (LaTeX's shell escape). minted does not need it.").to_owned(),
        Err(why) => crate::i18n::msg(why),
    };
    let label = tl!("Running programs");
    let (mut ask_now, mut off) = (false, false);
    setting(ui, t, label, &help, |ui| {
        let (state, color) = if allowed { (tl!("Allowed"), t.warning) } else { (tl!("Not allowed"), t.text) };
        ui.label(RichText::new(state).color(color));
        if allowed {
            off = ui.button(tl!("Turn Off")).accessible_name(format!("{}: {label}", tl!("Turn Off"))).clicked();
        } else if possible.is_ok() {
            ask_now = ui.button(tl!("Allow…")).accessible_name(format!("{}: {label}", tl!("Allow…"))).clicked();
        }
        None
    });
    if off && app.run("project.programs", json!({"allowed": false})).is_some() {
        compile_again(app);
        app.view.status = Some((tl!("The project's documents no longer run programs.").to_owned(), false));
    }
    if ask_now {
        ask(app);
    }
}

/// The status bar's reminder while documents may run programs: a button to the row that turns it
/// off.
pub(crate) fn status(app: &mut App, ui: &mut egui::Ui) {
    if !app.session.programs_allowed() {
        return;
    }
    let t = app.tokens;
    let r = ui
        .horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = t.unit;
            let size = t.icon_size - 2.0;
            let (at, _) = ui.allocate_exact_size(vec2(size, size), egui::Sense::hover());
            crate::icons::paint(ui, at, "triangle-exclamation-point", size, t.warning);
            ui.add(egui::Button::new(RichText::new(tl!("Runs programs")).font(t.small()).color(t.text)).frame_when_inactive(false))
        })
        .inner;
    crate::widgets::focus_ring(ui, &t, &r, r.rect, t.corner());
    let name = tl!("Runs programs: this project's documents may run programs on this computer");
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    if r.on_hover_text(tl!(
        "This project's documents may run programs on this computer when they are compiled. Click to turn it off in Project Settings."
    ))
    .clicked()
    {
        crate::ui_cmd::run(app, "view.project_settings");
    }
}
