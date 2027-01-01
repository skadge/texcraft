//! File › Project Settings… (#206): the open project's own settings, kept with this copy of it in
//! `.retex/texcraft-project.toml` (`texcraft_engine::project_settings`; in the browser, with the
//! project in its storage), not shared through versions or sync. It is laid out as Settings is, its
//! rows in pages (on a phone, one after the other); the last has the project's remote servers, which
//! are its repository's, not settings of that file. Each control shows the value in
//! use; changing it sets the project's own, through `project.settings`. A row the project sets says so and has Reset, which takes the project's
//! value out so the user's own (Settings) applies again; Reset all takes them all out.

use egui::RichText;
use serde_json::{Value, json};
use texcraft_engine::project_settings::{INDENT_WIDTHS, REFLOW_WIDTHS};
use texcraft_engine::{Engine, Output, PdfX};

use crate::App;
use crate::dialogs::{Dialog, title};
use crate::prefs::Indent;
use crate::settings::{
    SPELLING_LANGUAGES, between_rows, page_name, scrolled, setting, sidebar_group, sidebar_row, spelling_language_name, two_panes,
};
use crate::theme::Tokens;

/// A page of the dialog.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Building,
    Writing,
    Remotes,
}

impl Page {
    const ALL: [Page; 3] = [Page::Building, Page::Writing, Page::Remotes];

    fn icon(self) -> &'static str {
        match self {
            Page::Building => "play",
            Page::Writing => "pencil",
            Page::Remotes => "server",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Page::Building => tl!("Building"),
            Page::Writing => tl!("Writing"),
            Page::Remotes => tl!("Remote Servers"),
        }
    }

    fn about(self) -> &'static str {
        match self {
            Page::Building => tl!("The project's main document, and how its PDF is built."),
            Page::Writing => tl!("The language of its text, and how its source is laid out."),
            Page::Remotes => tl!("Where the project is kept online, and what it syncs with."),
        }
    }
}

/// The open dialog's state.
pub(crate) struct Form {
    page: Page,
    /// The first control takes the keyboard when the dialog opens.
    focus: bool,
}

/// `view.project_settings`: opens the dialog, on the page `{"page": …}` names (`building`,
/// `writing`, `remotes`).
pub(crate) fn open(app: &mut App, params: &Value) {
    // The remotes are read again: git may have been run outside TeXCraft.
    app.sync.key = None;
    let page = match params["page"].as_str() {
        Some("writing") => Page::Writing,
        Some("remotes") => Page::Remotes,
        _ => Page::Building,
    };
    crate::editor::send_edits(app);
    app.view.dialog = Some(Dialog::ProjectSettings(Box::new(Form { page, focus: true })));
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
fn choice<T: Copy + PartialEq + Send + Sync + 'static>(
    ui: &mut egui::Ui,
    t: &Tokens,
    salt: &str,
    label: &str,
    now: T,
    choices: &[(T, String)],
) -> (egui::Response, Option<T>) {
    crate::widgets::select(ui, salt, label, t.settings_field_width, &now, None, choices)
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
    let narrow = crate::sheet::narrow(ctx, &t);
    let mut changes: Vec<(&'static str, Value)> = Vec::new();
    let mut reset_all = false;
    let mut close = false;
    // A menu open in the dialog takes Escape first.
    let popup = egui::Popup::is_any_open(ctx);
    let shown = crate::sheet::show(ctx, &t, "texcraft-project-settings", t.settings_width, crate::sheet::Leave::Close, |ui| {
        if narrow {
            title(ui, &t, tl!("Project Settings"));
            for page in Page::ALL {
                ui.add_space(t.unit * 4.0);
                page_name(ui, &t, page.name());
                rows(app, ui, &t, page, &mut changes);
            }
            reset_all = reset_all_button(app, ui, &t);
            return;
        }
        close = crate::dialogs::header(ui, &t, tl!("Project Settings"), None, true, |_| {}).close;
        two_panes(
            app,
            ui,
            &t,
            None,
            |app, ui| sidebar(app, ui, &t),
            |app, ui, room| {
                let Some(Dialog::ProjectSettings(form)) = &app.view.dialog else { return };
                let page = form.page;
                scrolled(ui, &t, &format!("project-settings-{}", page.icon()), room, false, |ui| {
                    page_name(ui, &t, page.name());
                    ui.add(egui::Label::new(RichText::new(page.about()).color(t.text_muted)).wrap());
                    rows(app, ui, &t, page, &mut changes);
                    reset_all = page != Page::Remotes && reset_all_button(app, ui, &t);
                });
            },
        );
    });
    if shown.close || close || (!popup && ctx.input(|i| i.key_pressed(egui::Key::Escape))) {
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

/// The pages, under the project's name.
fn sidebar(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    let project = app.project_name();
    ui.spacing_mut().item_spacing.y = 2.0;
    sidebar_group(ui, t, &project, true);
    let Some(Dialog::ProjectSettings(form)) = app.view.dialog.as_mut() else { return };
    let mut shown = Vec::new();
    for (i, page) in Page::ALL.into_iter().enumerate() {
        let selected = form.page == page;
        let r = sidebar_row(ui, t, page.icon(), page.name(), None, selected);
        ui.ctx().accesskit_node_builder(r.id, |node| {
            node.set_role(egui::accesskit::Role::Tab);
            node.set_selected(selected);
        });
        if r.clicked() {
            form.page = page;
        }
        shown.push((i, r));
    }
    between_rows(ui, &shown);
}

/// Reset all, under a page's rows: every setting of the project, whatever the page.
fn reset_all_button(app: &App, ui: &mut egui::Ui, t: &Tokens) -> bool {
    ui.add_space(t.unit * 4.0);
    let any = !app.session.project_settings().values().is_empty();
    ui.add_enabled(any, egui::Button::new(tl!("Reset all"))).clicked()
}

/// A page's rows; what they change goes to `changes`.
fn rows(app: &mut App, ui: &mut egui::Ui, t: &Tokens, page: Page, changes: &mut Vec<(&'static str, Value)>) {
    ui.spacing_mut().item_spacing.y = t.unit * 2.0;
    ui.add_space(t.unit * 2.0);
    match page {
        Page::Building => building(app, ui, t, changes),
        Page::Writing => writing(app, ui, t, changes),
        Page::Remotes => remotes(app, ui, t),
    }
}

fn building(app: &mut App, ui: &mut egui::Ui, t: &Tokens, changes: &mut Vec<(&'static str, Value)>) {
    let focus = match app.view.dialog.as_mut() {
        Some(Dialog::ProjectSettings(f)) => std::mem::take(&mut f.focus),
        _ => false,
    };
    let project = app.session.project_settings();
    let set = |k: &str| project.get(k).is_some();
    let used = app.session.build_options();
    let user = app.session.settings.build;
    for problem in &project.problems {
        let said = ui.label(RichText::new(crate::i18n::msg(problem)).color(t.error));
        crate::status::announce(ui, &said, problem);
    }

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

    crate::programs::row(app, ui, t);
}

fn writing(app: &mut App, ui: &mut egui::Ui, t: &Tokens, changes: &mut Vec<(&'static str, Value)>) {
    let project = app.session.project_settings();
    let set = |k: &str| project.get(k).is_some();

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
}

/// A remote of the project's.
struct Remote {
    /// Its name in git; none for a forge branch the project is linked to.
    name: Option<String>,
    partner: crate::sync::Partner,
    /// Where it is, as shown, and its page when it has one.
    address: String,
    page: Option<String>,
    /// Sync, Push and Pull go there.
    synced: bool,
}

/// `url` without a user name or password it holds (`https://ada:token@host/…`), to be shown.
fn shown_address(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else { return url.to_owned() };
    let (host, path) = rest.find('/').map_or((rest, ""), |at| rest.split_at(at));
    format!("{scheme}://{}{path}", host.rsplit_once('@').map_or(host, |(_, h)| h))
}

/// The project's remotes: the forge branch it is linked to, or its folder's git remotes.
fn remotes_of(app: &mut App) -> Vec<Remote> {
    if let Some(link) = app.session.forge() {
        return vec![Remote {
            name: None,
            partner: crate::sync::forge_partner(&link.address),
            address: link.web_url.clone(),
            page: Some(link.web_url.clone()),
            synced: true,
        }];
    }
    let read = crate::sync::remotes(app);
    let list = read["remotes"].as_array().cloned().unwrap_or_default();
    list.iter()
        .filter_map(|r| {
            let name = r["name"].as_str()?;
            let page = r["web_url"].as_str().map(str::to_owned);
            Some(Remote {
                name: Some(name.to_owned()),
                partner: crate::sync::remote_partner(r, name),
                address: page.clone().unwrap_or_else(|| shown_address(r["url"].as_str().unwrap_or_default())),
                page,
                synced: read["remote"] == name,
            })
        })
        .collect()
}

/// The project's remote servers, each with its address, Sync with This Remote when Sync goes to
/// another, and Unlink; and Add Remote Server, which
/// opens Save Project Online as the History panel's does.
fn remotes(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    let list = remotes_of(app);
    let counts = crate::sync::counts(app);
    // A live project keeps the remote its session goes through.
    let live = app.session.live_project();
    let (mut unlink, mut follow) = (None, None);
    for remote in &list {
        let service = &remote.partner.name;
        let label = match &remote.name {
            Some(name) if name != service => format!("{service} ({name})"),
            _ => service.clone(),
        };
        let help = match counts.as_ref().filter(|_| remote.synced) {
            Some(c) => tl!("Sync goes there: {place}, {state}.").replace("{place}", &c.place).replace("{state}", &crate::sync::said(c)),
            None => tl!("Not the one Sync goes to.").to_owned(),
        };
        setting(ui, t, &label, &help, |ui| {
            crate::icons::decorative(ui, remote.partner.icon, t.icon_size, t.text_muted);
            match &remote.page {
                Some(page) => ui.hyperlink_to(remote.address.trim_start_matches("https://"), page),
                None => ui.add(egui::Label::new(&remote.address).wrap()),
            };
            if let Some(name) = remote.name.as_ref().filter(|_| !live && !remote.synced)
                && ui.button(tl!("Sync with This Remote")).accessible_name(format!("{}: {label}", tl!("Sync with This Remote"))).clicked()
            {
                follow = Some(name.clone());
            }
            if !live && ui.button(tl!("Unlink…")).accessible_name(format!("{}: {label}", tl!("Unlink…"))).clicked() {
                unlink = Some(remote.name.as_ref().map_or(json!({}), |name| json!({"name": name})));
            }
            None
        });
    }
    if list.is_empty() {
        let none = if live {
            tl!("The project is in a live session, which keeps it on its repository.")
        } else {
            tl!("None yet: the project is on this device only. Add a server to keep it there too, and to sync it with the people you work with.")
        };
        ui.add(egui::Label::new(RichText::new(none).color(t.text_muted)).wrap());
    }
    // Not for a project on a forge's branch, nor for a live one: each has the one it goes to.
    const ADD: &str = "forge.create_repository";
    let mut add = false;
    if crate::ui_cmd::in_menus(app, ADD) {
        ui.add_space(t.unit * 2.0);
        let can = texcraft_engine::cmd::find(ADD).map_or(Ok(()), |c| (c.enabled)(&app.session));
        let icon = crate::icons::image("plus", t.icon_size - 2.0, t.text);
        add = ui.add_enabled(can.is_ok(), egui::Button::image_and_text(icon, tl!("Add Remote Server"))).clicked();
        if let Err(why) = can {
            ui.add(egui::Label::new(RichText::new(crate::i18n::msg(&why)).font(t.small()).color(t.text_muted)).wrap());
        }
    }
    if let Some(name) = follow {
        if app.run("git.follow_remote", json!({"name": name})).is_some() {
            app.sync.key = None;
            app.view.status = Some((tl!("Sync goes to {remote} from now on.").replace("{remote}", &name), false));
        }
    } else if let Some(params) = unlink {
        crate::ui_cmd::run_with(app, "git.remove_remote", &params);
    } else if add {
        crate::ui_cmd::run(app, ADD);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn an_address_is_shown_without_the_credentials_it_holds() {
        assert_eq!(super::shown_address("https://ada:secret@git.example.org/ada/paper.git"), "https://git.example.org/ada/paper.git");
        assert_eq!(super::shown_address("https://git.example.org/@ada/paper"), "https://git.example.org/@ada/paper");
        assert_eq!(super::shown_address("git@example.org:ada/paper.git"), "git@example.org:ada/paper.git");
    }
}
