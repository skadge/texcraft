//! Your email for versions (#205): the first time a commit needs an email and none is known
//! (`texcraft_engine::cmd::identity`), a dialog asks for it, with the name, and runs again what
//! needed it; Cancel leaves the version unmade and says so.

use egui::RichText;
use serde_json::{Value, json};
use texcraft_engine::cmd::identity::needs_email;

use crate::App;
use crate::dialogs::{Dialog, Outcome, buttons, title};
use crate::theme::Tokens;

/// The dialog's state.
pub(crate) struct Form {
    pub name: String,
    pub email: String,
    /// The command that needed the email, with its parameters: run again once it is given.
    retry: Option<(String, Value)>,
    /// Asked for a live project (#256): the others see the name, and the email may wait.
    live: bool,
    /// The version was TeXCraft's own (after a pause in typing): after Cancel, the next ones are
    /// not asked about again while the window is open.
    automatic: bool,
    focus: bool,
    error: Option<String>,
}

/// After `error`, of command `retry`: when it is a commit refused for want of an email, asks for
/// one (unless the user said no to an automatic version's question before). Whether it did.
pub(crate) fn ask(app: &mut App, error: &str, retry: Option<(&str, Value)>, automatic: bool) -> bool {
    if !needs_email(error) || (automatic && app.view.email_declined) || app.view.dialog.is_some() {
        return false;
    }
    let known = app.session.execute("git.identity", &json!({})).unwrap_or_default();
    let form = Form {
        name: known["name"].as_str().filter(|_| known["name_from"] != "default").unwrap_or_default().to_owned(),
        email: String::new(),
        retry: retry.map(|(id, p)| (id.to_owned(), p)),
        live: false,
        automatic,
        focus: true,
        error: None,
    };
    app.view.dialog = Some(Dialog::GitIdentity(Box::new(form)));
    true
}

/// Joining a live project without a name (#256): asks for it, and for the email versions carry.
pub(crate) fn ask_name(app: &mut App) {
    let known = app.session.execute("git.identity", &json!({})).unwrap_or_default();
    let form = Form {
        name: known["name"].as_str().filter(|_| known["name_from"] != "default").unwrap_or_default().to_owned(),
        email: known["email"].as_str().unwrap_or_default().to_owned(),
        retry: None,
        live: true,
        automatic: false,
        focus: true,
        error: None,
    };
    app.view.dialog = Some(Dialog::GitIdentity(Box::new(form)));
}

/// The name and email given for a live project, kept.
fn keep_name(app: &mut App, name: &str, email: &str) -> Result<(), String> {
    if !email.is_empty() {
        app.session.execute("git.set_identity", &json!({"name": name, "email": email}))?;
        app.view.email_declined = false;
    }
    crate::prefs::set_name(app, name)
}

/// The dialog, while it is open.
pub(crate) fn dialog(app: &mut App, ctx: &egui::Context) {
    let t = app.tokens;
    let mut outcome = Outcome::Open;
    let modal = crate::sheet::show(ctx, &t, "texcraft-git-identity", 440.0, crate::sheet::Leave::Close, |ui| {
        if let Some(Dialog::GitIdentity(form)) = app.view.dialog.as_mut() {
            outcome = form_ui(ui, &t, form);
        }
    });
    if modal.close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        outcome = Outcome::Cancel;
    }
    match outcome {
        Outcome::Open | Outcome::Discard => {}
        Outcome::Cancel => {
            let Some(Dialog::GitIdentity(form)) = app.view.dialog.take() else { return };
            if form.live {
                app.view.status = Some((tl!("Your work in this project waits here until you give your name.").to_owned(), true));
                return;
            }
            app.view.email_declined |= form.automatic;
            let said = tl!("No version was made: versions carry your email. Give it in Settings › General to make them.");
            app.view.status = Some((said.to_owned(), true));
        }
        Outcome::Run => {
            let Some(Dialog::GitIdentity(mut form)) = app.view.dialog.take() else { return };
            let name = form.name.trim().to_owned();
            if form.live {
                if let Err(e) = keep_name(app, &name, form.email.trim()) {
                    form.error = Some(crate::i18n::msg(&e));
                    form.focus = true;
                    app.view.dialog = Some(Dialog::GitIdentity(form));
                }
                return;
            }
            match app.session.execute("git.set_identity", &json!({"name": name, "email": form.email.trim()})) {
                Ok(_) => {
                    rename_comments(app, &name);
                    app.view.email_declined = false;
                    if let Some((id, params)) = form.retry.take() {
                        rerun(app, &id, params);
                    }
                }
                Err(e) => {
                    form.error = Some(crate::i18n::msg(&e));
                    form.focus = true;
                    app.view.dialog = Some(Dialog::GitIdentity(form));
                }
            }
        }
    }
}

/// The name given is the comments' one too: one name for the user.
fn rename_comments(app: &mut App, name: &str) {
    let Some(identity) = app.prefs.identity.as_mut() else { return };
    if !name.is_empty() && identity.name != name {
        identity.name = name.to_owned();
        app.session.set_author(Some(identity.author()));
        app.prefs_changed = true;
    }
}

/// Runs again the command that needed the email.
fn rerun(app: &mut App, id: &str, params: Value) {
    if id == "project.sync" {
        crate::sync::start(app, params);
        return;
    }
    if let Some(done) = app.run(id, params) {
        let said = if done["commit"].is_string() || done["history"]["commit"].is_string() {
            tl!("Version made, with your name and email.")
        } else {
            tl!("Your name and email are kept for versions.")
        };
        app.view.status = Some((said.to_owned(), false));
    }
}

fn form_ui(ui: &mut egui::Ui, t: &Tokens, form: &mut Form) -> Outcome {
    if form.live {
        title(ui, t, tl!("Who are you?"));
        ui.label(tl!(
            "This project is shared: the others see your name beside your cursor, your comments and your changes. Your email goes with the versions you make, and you can give it later. TeXCraft keeps both for every project."
        ));
    } else {
        title(ui, t, tl!("Your email for versions"));
        ui.label(tl!(
            "Versions are git commits, which carry your name and email: those who share the project see them, and GitLab and GitHub link them to your account. TeXCraft keeps them for every project."
        ));
    }
    let name = crate::forge::field(ui, t, tl!("Your name"), &mut form.name, "", false);
    let email = crate::forge::field(ui, t, tl!("Your email"), &mut form.email, "name@example.org", false);
    if std::mem::take(&mut form.focus) {
        if form.name.trim().is_empty() { name.request_focus() } else { email.request_focus() }
    }
    if let Some(error) = &form.error {
        ui.add_space(t.unit * 2.0);
        let said = ui.label(RichText::new(error.as_str()).color(t.error));
        crate::status::announce(ui, &said, error);
    }
    ui.add_space(t.unit * 2.0);
    ui.label(RichText::new(tl!("Settings › General changes them later.")).font(t.small()).color(t.text_muted));
    let ready = if form.live { !form.name.trim().is_empty() } else { !form.email.trim().is_empty() };
    let enter = (name.lost_focus() || email.lost_focus()) && ui.input(|i| i.key_pressed(egui::Key::Enter));
    let action = if form.live { tl!("Continue") } else { tl!("Make the version") };
    match buttons(ui, t, action, false, ready) {
        Outcome::Open if enter && ready => Outcome::Run,
        o => o,
    }
}
