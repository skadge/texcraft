//! File › Project Settings… (#206): the open project's own settings, kept with this copy of it in
//! `.retex/texcraft-project.toml` (`texcraft_engine::project_settings`; in the browser, with the
//! project in its storage), not shared through versions or sync. Each control shows the value in
//! use; changing it sets the project's own, through `project.settings`. A row the project sets says so and has Reset, which takes the project's
//! value out so the user's own (Settings) applies again; Reset all takes them all out.

use egui::RichText;
use serde_json::{Value, json};
use texcraft_engine::project_settings::{INDENT_WIDTHS, REFLOW_WIDTHS};
use texcraft_engine::{Engine, Output, PdfX};

use crate::App;
use crate::dialogs::{Dialog, actions, secondary, title};
use crate::prefs::Indent;
use crate::settings::{SPELLING_LANGUAGES, setting, spelling_language_name};
use crate::theme::Tokens;

/// The open dialog's state.
pub(crate) struct Form {
    /// The first control takes the keyboard when the dialog opens.
    focus: bool,
}

/// `view.project_settings`: opens the dialog.
pub(crate) fn open(app: &mut App) {
    crate::editor::send_edits(app);
    app.view.dialog = Some(Dialog::ProjectSettings(Box::new(Form { focus: true })));
}

/// The indentation the editor uses: the project's, else the user's.
pub(crate) fn indent(app: &App) -> (Indent, usize) {
    let project = app.session.project_settings();
    let indent = match project.indent() {
        Some("tab") => Indent::Tab,
        Some("spaces") => Indent::Spaces,
        Some(_) => Indent::Detect,
        None => app.prefs.indent,
    };
    (indent, project.indent_width().unwrap_or(app.prefs.indent_width).clamp(*INDENT_WIDTHS.start(), *INDENT_WIDTHS.end()))
}

/// How long Reflow Paragraph makes lines: the project's width, else the user's.
pub(crate) fn reflow_width(app: &App) -> usize {
    app.session.project_settings().reflow_width().unwrap_or(app.prefs.reflow_width).clamp(*REFLOW_WIDTHS.start(), *REFLOW_WIDTHS.end())
}

/// A setting's help in Settings: `help`, and when the open project sets any of `keys` for itself,
/// that it does, so a change here that seems to do nothing is explained.
pub(crate) fn help(app: &App, keys: &[&str], help: &str) -> String {
    let project = app.session.project_settings();
    if keys.iter().any(|k| project.get(k).is_some()) {
        format!("{help} {}", tl!("The open project sets its own (File › Project Settings…)."))
    } else {
        help.to_owned()
    }
}

fn engine_name(e: Engine) -> &'static str {
    match e {
        Engine::Auto => tl!("Chosen from the document"),
        Engine::LuaLatex => "LuaLaTeX",
        Engine::PdfLatex => "pdfLaTeX",
    }
}

fn output_name(o: Output) -> &'static str {
    match o {
        Output::Screen => tl!("Screen"),
        Output::Accessible => tl!("Accessible"),
        Output::Print => crate::i18n::tc("pdf", "Print"),
    }
}

fn indent_name(i: Indent) -> &'static str {
    match i {
        Indent::Detect => tl!("As the file does"),
        Indent::Tab => tl!("A tab"),
        Indent::Spaces => tl!("Spaces"),
    }
}

/// The help under a row: whose value it is, and the user's own when the project overrides it.
fn whose(set: bool, users: &str) -> String {
    if set { tl!("Set for this project. Yours: {value}.").replace("{value}", users) } else { tl!("Yours, from Settings.").to_owned() }
}

/// A combo box of `choices` (value, name), `now` selected; the value chosen.
fn choice<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    t: &Tokens,
    salt: &str,
    label: &str,
    now: T,
    choices: &[(T, String)],
) -> (egui::Response, Option<T>) {
    let shown = choices.iter().find(|(c, _)| *c == now).map_or(String::new(), |(_, n)| n.clone());
    let mut chosen = None;
    let combo = crate::combo::ComboBox::from_id_salt(salt).width(t.settings_field_width).selected_text(shown).show_ui(ui, |ui| {
        for (c, name) in choices {
            if ui.selectable_label(*c == now, name.as_str()).clicked() {
                chosen = Some(*c);
            }
        }
    });
    let response = combo.response.accessible_name(label);
    (response, chosen)
}

/// Reset beside a row's control, when the project sets it: takes the project's value out.
fn reset_button(ui: &mut egui::Ui, label: &str, set: bool, changes: &mut Vec<(&'static str, Value)>, key: &'static str) {
    if set {
        let r = ui.button(tl!("Reset")).accessible_name(format!("{}: {label}", tl!("Reset")));
        if r.clicked() {
            changes.push((key, Value::Null));
        }
    }
}

/// The dialog, while it is open.
pub(crate) fn dialog(app: &mut App, ctx: &egui::Context) {
    let t = app.tokens;
    let mut changes: Vec<(&'static str, Value)> = Vec::new();
    let mut reset_all = false;
    let mut close = false;
    let modal = crate::sheet::show(ctx, &t, "texcraft-project-settings", 560.0, crate::sheet::Leave::Close, |ui| {
        (reset_all, close) = form(app, ui, &t, &mut changes);
    });
    if modal.close || close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.view.dialog = None;
        return;
    }
    for (key, value) in changes {
        app.run("project.settings", json!({ key: value }));
    }
    if reset_all {
        app.run("project.reset_settings", json!({}));
    }
}

/// The dialog's rows; whether Reset all and Close were pressed.
fn form(app: &mut App, ui: &mut egui::Ui, t: &Tokens, changes: &mut Vec<(&'static str, Value)>) -> (bool, bool) {
    let focus = match app.view.dialog.as_mut() {
        Some(Dialog::ProjectSettings(f)) => std::mem::take(&mut f.focus),
        _ => false,
    };
    let project = app.session.project_settings();
    let set = |k: &str| project.get(k).is_some();
    let used = app.session.build_options();
    let user = app.session.settings.build;
    title(ui, t, tl!("Project Settings"));
    let file = texcraft_engine::project_settings::FILE;
    let about = if app.session.library().is_some() {
        tl!(
            "Kept with this project in this browser only: not shared through versions or sync. What the project does not set is yours, from Settings."
        )
        .to_owned()
    } else {
        tl!("Kept with this copy of the project on this computer only, in {file}: not shared through versions or sync. What the project does not set is yours, from Settings.")
            .replace("{file}", file)
    };
    ui.label(RichText::new(about).font(t.small()).color(t.text_muted));
    if app.session.dir().is_none() {
        ui.label(RichText::new(tl!("The project is not saved yet: its settings are kept when it is.")).font(t.small()).color(t.text_muted));
    }
    for problem in &project.problems {
        let said = ui.label(RichText::new(crate::i18n::msg(problem)).color(t.error));
        crate::status::announce(ui, &said, problem);
    }
    ui.add_space(t.unit * 2.0);

    // The main document.
    let tex: Vec<String> = app.session.project().paths().filter(|p| p.extension() == "tex").map(|p| p.as_str().to_owned()).collect();
    let main = app.session.project().chosen_main().map(|p| p.as_str().to_owned());
    let found = app.session.project().found_main().map(|p| p.as_str().to_owned()).unwrap_or_default();
    let label = tl!("Main document");
    let help = if set("main") {
        tl!("Set for this project. TeXCraft would find {file}.").replace("{file}", &found)
    } else {
        tl!("Found by TeXCraft: main.tex, else the first file with \\documentclass.").to_owned()
    };
    setting(ui, t, label, &help, |ui| {
        let choices: Vec<(usize, String)> = tex.iter().cloned().enumerate().collect();
        let now = tex.iter().position(|p| Some(p) == main.as_ref()).unwrap_or(usize::MAX);
        let (r, chosen) = choice(ui, t, "project-main", label, now, &choices);
        if focus {
            r.request_focus();
        }
        if let Some(path) = chosen.and_then(|i| tex.get(i)) {
            changes.push(("main", json!(path)));
        }
        reset_button(ui, label, set("main"), changes, "main");
        None
    });

    // How it is built.
    let label = tl!("Engine");
    setting(ui, t, label, &whose(set("engine"), engine_name(user.engine)), |ui| {
        let choices: Vec<(Engine, String)> =
            [Engine::Auto, Engine::LuaLatex, Engine::PdfLatex].iter().map(|e| (*e, engine_name(*e).to_owned())).collect();
        if let (_, Some(e)) = choice(ui, t, "project-engine", label, used.engine, &choices) {
            changes.push(("engine", json!(e)));
        }
        reset_button(ui, label, set("engine"), changes, "engine");
        None
    });
    let label = tl!("PDF for");
    setting(ui, t, label, &whose(set("output"), output_name(user.output)), |ui| {
        let choices: Vec<(Output, String)> =
            [Output::Screen, Output::Accessible, Output::Print].iter().map(|o| (*o, output_name(*o).to_owned())).collect();
        if let (_, Some(o)) = choice(ui, t, "project-output", label, used.output, &choices) {
            changes.push(("output", json!(o)));
        }
        reset_button(ui, label, set("output"), changes, "output");
        None
    });
    if used.output == Output::Print {
        let label = tl!("PDF/X standard");
        setting(ui, t, label, &whose(set("pdfx"), user.pdfx.name()), |ui| {
            let choices: Vec<(PdfX, String)> = [PdfX::X4, PdfX::X1a].iter().map(|p| (*p, p.name().to_owned())).collect();
            if let (_, Some(p)) = choice(ui, t, "project-pdfx", label, used.pdfx, &choices) {
                changes.push(("pdfx", json!(p)));
            }
            reset_button(ui, label, set("pdfx"), changes, "pdfx");
            None
        });
        let label = tl!("Bleed");
        setting(ui, t, label, &whose(set("bleed_mm"), &format!("{:.1} mm", user.bleed_mm)), |ui| {
            let mut mm = used.bleed_mm;
            let r = ui.add(egui::DragValue::new(&mut mm).range(0.0..=texcraft_engine::MAX_BLEED_MM).speed(0.5).suffix(" mm")).accessible_name(label);
            if r.changed() {
                changes.push(("bleed_mm", json!(mm)));
            }
            reset_button(ui, label, set("bleed_mm"), changes, "bleed_mm");
            None
        });
        let label = tl!("Crop marks");
        let yours = if user.crop_marks { tl!("on") } else { tl!("off") };
        setting(ui, t, label, &whose(set("crop_marks"), yours), |ui| {
            let mut on = used.crop_marks;
            let r = ui.add(egui::Checkbox::without_text(&mut on)).accessible_name(label);
            if r.changed() {
                changes.push(("crop_marks", json!(on)));
            }
            reset_button(ui, label, set("crop_marks"), changes, "crop_marks");
            None
        });
    }

    // Spelling.
    let label = tl!("Spelling language");
    let users = &app.session.settings.spelling.language;
    let name = |tag: &str| if tag == "auto" { tl!("From the document").to_owned() } else { spelling_language_name(tag) };
    setting(ui, t, label, &whose(set("spelling_language"), &name(users)), |ui| {
        let now = project.spelling_language().unwrap_or(users).to_owned();
        let mut choices: Vec<(usize, String)> = vec![(0, name("auto"))];
        choices.extend(SPELLING_LANGUAGES.iter().enumerate().map(|(i, (_, n))| (i + 1, crate::i18n::t(n).to_owned())));
        let at = |tag: &str| SPELLING_LANGUAGES.iter().position(|(c, _)| c.eq_ignore_ascii_case(tag)).map_or(0, |i| i + 1);
        if let (_, Some(i)) = choice(ui, t, "project-spelling", label, at(&now), &choices) {
            let tag = i.checked_sub(1).and_then(|i| SPELLING_LANGUAGES.get(i)).map_or("auto", |(c, _)| *c);
            changes.push(("spelling_language", json!(tag)));
        }
        reset_button(ui, label, set("spelling_language"), changes, "spelling_language");
        None
    });

    // The source's layout.
    let (indent, width) = indent(app);
    let label = tl!("Indentation");
    setting(ui, t, label, &whose(set("indent"), indent_name(app.prefs.indent)), |ui| {
        let choices: Vec<(Indent, String)> = [Indent::Detect, Indent::Tab, Indent::Spaces].iter().map(|i| (*i, indent_name(*i).to_owned())).collect();
        if let (_, Some(i)) = choice(ui, t, "project-indent", label, indent, &choices) {
            let name = match i {
                Indent::Detect => "detect",
                Indent::Tab => "tab",
                Indent::Spaces => "spaces",
            };
            changes.push(("indent", json!(name)));
        }
        reset_button(ui, label, set("indent"), changes, "indent");
        None
    });
    if indent != Indent::Tab {
        let label = tl!("Spaces in one level");
        setting(ui, t, label, &whose(set("indent_width"), &app.prefs.indent_width.to_string()), |ui| {
            let mut w = width;
            let r = ui.add(egui::DragValue::new(&mut w).range(INDENT_WIDTHS).suffix(tl!(" spaces"))).accessible_name(label);
            if r.changed() {
                changes.push(("indent_width", json!(w)));
            }
            reset_button(ui, label, set("indent_width"), changes, "indent_width");
            None
        });
    }
    let label = tl!("Reflow width");
    setting(ui, t, label, &whose(set("reflow_width"), &app.prefs.reflow_width.to_string()), |ui| {
        let mut w = reflow_width(app);
        let r = ui.add(egui::DragValue::new(&mut w).range(REFLOW_WIDTHS).suffix(tl!(" characters"))).accessible_name(label);
        if r.changed() {
            changes.push(("reflow_width", json!(w)));
        }
        reset_button(ui, label, set("reflow_width"), changes, "reflow_width");
        None
    });

    let mut reset_all = false;
    let mut close = false;
    ui.add_space(t.unit * 4.0);
    actions(ui, |ui| {
        close = secondary(ui, tl!("Close"), true).clicked();
        reset_all = secondary(ui, tl!("Reset all"), !project.values().is_empty()).clicked();
    });
    (reset_all, close)
}
