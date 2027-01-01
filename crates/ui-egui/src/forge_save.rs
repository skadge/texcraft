//! Save Project Online… (docs/forges.md, step 5; the File menu, and the History panel's Add Remote
//! Server): a dialog with the connections as cards, as New Project's "Where to Keep It" has them,
//! and Add a Connection…, that makes a new repository for the project on the one chosen, for the
//! account or one of its organisations (GitHub) or groups (GitLab), private by default; then, on
//! the desktop, sets it as the folder's `origin` (or beside the remote it has) and pushes the whole history to it, and in the
//! browser commits the files to it and links the project to it. A name taken is said in the
//! dialog, which stays open; once saved, the dialog links to the repository's page.
//!
//! Everything goes through `forge.owners` and `forge.create_repository`, in the background.

use egui::RichText;
use serde_json::{Value, json};
use texcraft_engine::forge::Service;

use crate::App;
use crate::dialogs::{Dialog, Outcome, actions, buttons, title};
use crate::forge::{SignInAction, field, say, sign_in_or_token, sign_in_view, token_hint, token_note};
use crate::import::{Tone, hint, row};
use crate::theme::Tokens;
use crate::where_step::{Cards, Connection, Place};

/// The Save Project Online dialog's fields and state.
pub(crate) struct SaveForm {
    pub service: Service,
    /// The server: the service's public one, or one added; empty while there is none.
    pub instance: String,
    /// Where the account can make repositories, the account first; empty until looked up.
    pub owners: Vec<String>,
    /// The owner chosen (an organisation or group); none for the account itself.
    pub owner: Option<String>,
    /// The server and key the owners were last asked for.
    owners_for: Option<String>,
    /// Why the owners could not be listed.
    owners_error: Option<String>,
    pub name: String,
    pub private: bool,
    pub description: String,
    pub token: String,
    pub use_token: bool,
    /// The repository is being made (and the history pushed).
    pub running: bool,
    /// Why the last try did not work: the dialog stays open with it.
    pub error: Option<String>,
    /// Share the Project: once the repository is made, the project is shared live.
    pub share: bool,
    /// The folder has a remote already, on this service or host, which it keeps beside the new
    /// one: the new one's name.
    pub beside: Option<(String, String)>,
    /// The repository made.
    pub done: Option<Saved>,
    /// The name gets the keyboard next frame (Share the Project), or the page's button.
    pub focus: bool,
    /// The chosen card does.
    focus_card: bool,
}

/// The dialog put aside while Add a Connection… is open, and those connected before.
pub(crate) struct Adding {
    pub form: Box<SaveForm>,
    before: Vec<String>,
}

/// A repository made: its path and page, and how the push went (the desktop).
pub(crate) struct Saved {
    pub project: String,
    pub web_url: String,
    /// The folder's remote for it (the desktop).
    remote: String,
    /// Why the push did not work, when it did not (the repository is made and set as origin).
    pub push_error: Option<String>,
}

/// Opens the dialog, with a name made from the project's, at a connection of `service`; or at the
/// default one, else the first one signed in to, else the first.
pub(crate) fn ask(app: &mut App, service: Option<Service>) {
    let conns = connections(app);
    let mut offered: Vec<_> = conns.iter().filter(|c| service.is_none_or(|s| s == c.service)).collect();
    offered.sort_by_key(|c| (!c.default, service.is_none() && !c.connected));
    let (service, instance) = match offered.first() {
        Some(c) => (c.service, c.instance.clone()),
        // None yet: only Add a Connection… is offered.
        None => (service.unwrap_or_default(), String::new()),
    };
    let use_token = app.session.forge_sign_in_unavailable_at(service, &instance).is_some();
    let beside = beside(app, &instance);
    app.view.dialog = Some(Dialog::ForgeSave(Box::new(SaveForm {
        service,
        instance,
        owners: Vec::new(),
        owner: None,
        owners_for: None,
        owners_error: None,
        name: texcraft_engine::forge::create::suggest_name(&app.project_name()),
        private: true,
        description: String::new(),
        token: String::new(),
        use_token,
        running: false,
        error: None,
        share: false,
        beside,
        done: None,
        focus: false,
        focus_card: true,
    })));
}

/// Share the Project for a project on no forge, or on one that cannot hold a live project: the
/// dialog for `service`, after which the project is shared live.
pub(crate) fn ask_to_share(app: &mut App, service: Service) {
    ask(app, Some(service));
    if let Some(Dialog::ForgeSave(form)) = app.view.dialog.as_mut() {
        form.share = true;
        form.focus = true;
        form.focus_card = false;
    }
}

/// The service or host the project's folder syncs with already, and a name for a second remote, on
/// `instance`; none when the folder has no remote, or in the browser.
fn beside(app: &mut App, instance: &str) -> Option<(String, String)> {
    let remotes = app.session.execute("git.remotes", &json!({})).ok()?;
    let host = ["hosting_name", "host", "url"].iter().find_map(|k| remotes[*k].as_str())?.to_owned();
    let taken: Vec<String> = remotes["remotes"].as_array().into_iter().flatten().filter_map(|r| r["name"].as_str().map(str::to_owned)).collect();
    Some((host, texcraft_engine::cmd::suggested_name(instance, &taken)))
}

/// Another card: what was typed stays, except the token, which is its server's.
fn choose(app: &mut App, service: Service, instance: String) {
    let use_token = app.session.forge_sign_in_unavailable_at(service, &instance).is_some();
    let beside = beside(app, &instance);
    let Some(Dialog::ForgeSave(form)) = app.view.dialog.as_mut() else { return };
    if form.instance == instance {
        return;
    }
    form.service = service;
    form.instance = instance;
    form.owners.clear();
    form.owner = None;
    form.owners_error = None;
    form.token.clear();
    form.use_token = use_token;
    form.beside = beside;
    form.error = None;
}

/// Add a Connection… from the dialog, which comes back after ([`resume`]).
fn add_connection(app: &mut App) {
    let before = connections(app).into_iter().filter(|c| c.connected).map(|c| c.instance).collect();
    let Some(Dialog::ForgeSave(form)) = app.view.dialog.take() else { return };
    crate::accounts::open_add(app, None);
    app.save_online = Some(Adding { form, before });
}

/// Add a Connection… ended (connected, or closed): the dialog comes back, the new connection's
/// card chosen. Whether it was waiting for it.
pub(crate) fn resume(app: &mut App) -> bool {
    let Some(Adding { mut form, before }) = app.save_online.take() else { return false };
    form.focus_card = true;
    app.view.dialog = Some(Dialog::ForgeSave(form));
    if let Some(new) = connections(app).into_iter().find(|c| c.connected && !before.contains(&c.instance)) {
        choose(app, new.service, new.instance);
    }
    true
}

/// What the dialog keeps while the browser's page goes to GitLab to sign in ([`crate::resume`]):
/// where and what to make, as typed; never the token. Nothing once it is making or has made one.
pub(crate) fn kept(form: &SaveForm) -> Option<Value> {
    (!form.running && form.done.is_none()).then(|| {
        json!({"dialog": "forge_save", "service": form.service.id(), "instance": form.instance, "owner": form.owner,
            "name": form.name, "private": form.private, "description": form.description, "share": form.share})
    })
}

/// The dialog again, as [`kept`] kept it, once the page is back from GitLab or a Gitea.
pub(crate) fn restore(app: &mut App, kept: &Value) {
    let Some(service) = kept["service"].as_str().and_then(Service::parse) else { return };
    let id = match service {
        Service::GitLab => "forge.save_to_gitlab",
        Service::GitHub => "forge.save_to_github",
        Service::Gitea => "forge.save_to_gitea",
    };
    crate::ui_cmd::run_with(app, id, &json!({}));
    if let Some(instance) = kept["instance"].as_str().filter(|i| servers(app, service).iter().any(|s| s == i)) {
        choose(app, service, instance.to_owned());
    }
    let Some(Dialog::ForgeSave(form)) = app.view.dialog.as_mut() else { return };
    form.owner = kept["owner"].as_str().map(str::to_owned);
    if let Some(name) = kept["name"].as_str() {
        name.clone_into(&mut form.name);
    }
    form.private = kept["private"].as_bool().unwrap_or(form.private);
    kept["description"].as_str().unwrap_or_default().clone_into(&mut form.description);
    form.share = kept["share"] == true;
}

/// The cards: the connections, then GitLab and GitHub when the site offers them and nobody is
/// signed in there yet, which the dialog can do itself.
fn connections(app: &mut App) -> Vec<Connection> {
    let mut conns = crate::where_step::connections(app);
    for service in [Service::GitLab, Service::GitHub, Service::Gitea] {
        for instance in servers(app, service) {
            if !conns.iter().any(|c| c.instance == instance) {
                conns.push(Connection::signed_out(service, instance));
            }
        }
    }
    conns
}

/// The connections of `service`, which can all create repositories: the default first, then its
/// public server (when the site offers it) and those added.
fn servers(app: &App, service: Service) -> Vec<String> {
    let mut out = Vec::new();
    if app.session.forge_site().offers_public(service)
        && let Some(public) = texcraft_engine::forge::oauth::instance(service)
    {
        out.push(public.to_owned());
    }
    out.extend(app.session.forge_servers().into_iter().filter(|s| s.service == service).map(|s| s.instance));
    if let Some((default, _)) = app.session.default_connection().filter(|(_, s)| *s == service)
        && let Some(at) = out.iter().position(|i| *i == default)
    {
        let first = out.remove(at);
        out.insert(0, first);
    }
    out
}

/// Asks where the account can make repositories, once per server and key, when it can be asked.
fn look_up_owners(app: &mut App) {
    let Some(Dialog::ForgeSave(form)) = app.view.dialog.as_ref() else { return };
    let token = if form.use_token { form.token.trim().to_owned() } else { String::new() };
    let reaches = !token.is_empty() || (!form.use_token && app.session.forge_reaches(&form.instance, form.service));
    let key = format!("{}\n{}\n{}", form.instance, form.use_token, token.len());
    if !reaches || form.owners_for.as_ref() == Some(&key) || app.session.git_busy().is_some() || form.running {
        return;
    }
    let mut params = json!({"service": form.service.id(), "instance": form.instance, "background": true});
    if !token.is_empty() {
        params["token"] = json!(token);
    }
    let started = app.session.execute("forge.owners", &params);
    if let Some(Dialog::ForgeSave(form)) = app.view.dialog.as_mut() {
        form.owners_for = Some(key);
        form.owners_error = started.err();
    }
}

/// The owners listed: the account first, chosen unless an owner listed was.
pub(crate) fn owners_listed(app: &mut App, done: &Value) {
    let Some(Dialog::ForgeSave(form)) = app.view.dialog.as_mut() else { return };
    if done["instance"].as_str() != Some(form.instance.as_str()) {
        return;
    }
    form.owners = done["owners"].as_array().into_iter().flatten().filter_map(|o| o["path"].as_str().map(str::to_owned)).collect();
    form.owners_error = None;
    if form.owner.as_ref().is_some_and(|o| !form.owners.contains(o)) {
        form.owner = None;
    }
}

/// The repository made: the dialog says so, with its page.
pub(crate) fn saved(app: &mut App, done: &Value) {
    let project = done["project"].as_str().unwrap_or_default().to_owned();
    let web_url = done["web_url"].as_str().unwrap_or_default().to_owned();
    let remote = done["remote"].as_str().unwrap_or("origin").to_owned();
    let push_error = done["push_error"].as_str().map(str::to_owned);
    let service = done["service"].as_str().and_then(Service::parse).unwrap_or_default();
    let said = say(
        service,
        tl!("Saved the project to {project} on GitLab."),
        tl!("Saved the project to {project} on GitHub."),
        tl!("Saved the project to {project} on the server."),
    )
    .replace("{project}", &project);
    app.view.status = Some(match &push_error {
        Some(e) => (format!("{said} {}", tl!("The push did not work: {why}").replace("{why}", &crate::i18n::msg(e))), true),
        None => (said, false),
    });
    app.remember_project();
    // Share the Project: shared live at once, and the Live panel shows its people and link.
    if push_error.is_none()
        && let Some(Dialog::ForgeSave(form)) = app.view.dialog.as_ref()
        && form.share
    {
        app.view.dialog = None;
        if app.run("live.share", json!({})).is_some() {
            app.view.status = Some((tl!("Saved. Sharing the project live through its repository…").to_owned(), false));
        }
        crate::live::open(app);
        return;
    }
    match app.view.dialog.as_mut() {
        Some(Dialog::ForgeSave(form)) => {
            form.running = false;
            form.error = None;
            form.done = Some(Saved { project, web_url, remote, push_error });
            form.focus = true;
        }
        _ => {
            app.view.dialog = None;
        }
    }
}

/// An operation of this dialog failed: said in it, which stays open. Whether it was one.
pub(crate) fn failed(app: &mut App, was: Option<&str>, e: &str) -> bool {
    let Some(Dialog::ForgeSave(form)) = app.view.dialog.as_mut() else { return false };
    match was {
        Some("create_repository") => {
            form.running = false;
            form.error = Some(e.to_owned());
            true
        }
        Some("owners") => {
            form.owners_error = Some(e.to_owned());
            true
        }
        _ => false,
    }
}

/// What the status line says while the repository is made.
pub(crate) fn busy_text(app: &App, op: &str) -> Option<&'static str> {
    let service = match app.view.dialog.as_ref() {
        Some(Dialog::ForgeSave(form)) => form.service,
        _ => Service::GitLab,
    };
    Some(match op {
        "create_repository" => {
            say(service, tl!("Saving the project to GitLab…"), tl!("Saving the project to GitHub…"), tl!("Saving the project to the server…"))
        }
        "new_project" => tl!("Making the new project…"),
        "git_push" => tl!("Pushing…"),
        "git_pull" => tl!("Pulling…"),
        "sync" => tl!("Syncing…"),
        _ => return None,
    })
}

/// What the dialog's form was asked besides its outcome.
#[derive(Default)]
struct Asked {
    sign: Option<SignInAction>,
    place: Option<Place>,
    add: bool,
    link: bool,
}

/// The dialog, while it is open.
pub(crate) fn dialog(app: &mut App, ctx: &egui::Context) {
    look_up_owners(app);
    let t = app.tokens;
    let browser = app.session.library().is_some();
    let (service, instance, share, done) = match &app.view.dialog {
        Some(Dialog::ForgeSave(form)) => (form.service, form.instance.clone(), form.share, form.done.is_some()),
        _ => return,
    };
    let view = sign_in_view(app, service, &instance);
    // Share the Project chose the service already: its connections only.
    let conns: Vec<Connection> = connections(app).into_iter().filter(|c| !share || c.service == service).collect();
    let info = Info { browser, narrow: crate::sheet::narrow(ctx, &t), conns: &conns, can_add: !share && crate::accounts::can_add(app) };
    let mut outcome = Outcome::Open;
    let mut asked = Asked::default();
    let mut open_page = None;
    let width = if done || info.cards(share).is_none() { 560.0 } else { 866.0 };
    let modal = crate::sheet::show(ctx, &t, "texcraft-forge-save", width, crate::sheet::Leave::Close, |ui| {
        if let Some(Dialog::ForgeSave(form)) = app.view.dialog.as_mut() {
            outcome = match &form.done {
                Some(_) => done_form(ui, &t, form, &mut open_page),
                None => save_form(ui, &t, form, &info, &view, &mut asked),
            };
        }
    });
    if modal.close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        outcome = Outcome::Cancel;
    }
    if let Some(url) = open_page {
        ctx.open_url(egui::OpenUrl::new_tab(url));
    }
    if let Some(action) = asked.sign {
        crate::forge::act(app, action);
    }
    if let Some(Place::Forge(instance)) = asked.place
        && let Some(c) = conns.iter().find(|c| c.instance == instance)
    {
        choose(app, c.service, instance);
    }
    if asked.add {
        add_connection(app);
        return;
    }
    if asked.link {
        crate::ui_cmd::run(app, "git.add_remote");
        return;
    }
    match outcome {
        Outcome::Open | Outcome::Discard => {}
        // The operation goes on in the background: its outcome is said on the status line.
        Outcome::Cancel => app.view.dialog = None,
        Outcome::Run => start(app),
    }
}

/// What the form shows that comes from the window, gathered before it is drawn.
struct Info<'a> {
    browser: bool,
    narrow: bool,
    conns: &'a [Connection],
    can_add: bool,
}

impl Info<'_> {
    /// The cards, unless there is no choice to make (Share the Project, with one connection).
    fn cards(&self, share: bool) -> Option<Cards<'_>> {
        (!share || self.conns.len() > 1).then(|| Cards {
            label: tl!("Connection"),
            here: None,
            conns: self.conns,
            add: self.can_add,
            narrow: self.narrow,
        })
    }
}

/// Starts making the repository with the form's choices.
fn start(app: &mut App) {
    let Some(Dialog::ForgeSave(form)) = app.view.dialog.as_ref() else { return };
    let mut params = json!({
        "service": form.service.id(),
        "instance": form.instance,
        "name": form.name.trim(),
        "private": form.private,
        "background": true,
    });
    if let Some(owner) = &form.owner {
        params["owner"] = json!(owner);
    }
    if !form.description.trim().is_empty() {
        params["description"] = json!(form.description.trim());
    }
    if form.use_token {
        params["token"] = json!(form.token.trim());
    }
    if let Some((_, name)) = &form.beside {
        params["remote"] = json!(name);
    }
    let started = app.session.execute("forge.create_repository", &params);
    if let Some(Dialog::ForgeSave(form)) = app.view.dialog.as_mut() {
        match started {
            Ok(_) => {
                form.running = true;
                form.error = None;
            }
            Err(e) => form.error = Some(e),
        }
    }
}

fn save_form(ui: &mut egui::Ui, t: &Tokens, form: &mut SaveForm, info: &Info<'_>, view: &crate::forge::SignInView, asked: &mut Asked) -> Outcome {
    let (browser, narrow) = (info.browser, info.narrow);
    let heading = if form.share {
        say(form.service, tl!("Save Project to GitLab"), tl!("Save Project to GitHub"), tl!("Save Project to a Gitea or Forgejo Server"))
    } else {
        tl!("Save Project Online")
    };
    title(ui, t, heading);
    if let Some(cards) = info.cards(form.share) {
        ui.add_space(t.unit * 2.0);
        let chosen = Place::Forge(form.instance.clone());
        let focus = std::mem::take(&mut form.focus_card);
        let clicked = ui.add_enabled_ui(!form.running, |ui| crate::where_step::cards(ui, t, cards, Some(&chosen), focus)).inner;
        match clicked {
            Some(Some(place)) => asked.place = Some(place),
            Some(None) => asked.add = true,
            None => {}
        }
        ui.add_space(t.unit * 2.0);
    }
    if !form.share && !form.running {
        let r = ui.link(tl!("The repository exists already? Link to it…"));
        asked.link = r.clicked();
        ui.add_space(t.unit * 2.0);
    }
    if form.instance.is_empty() {
        ui.label(RichText::new(tl!("Add a connection first: the project goes to a new repository on it.")).color(t.text_muted));
        return buttons(ui, t, tl!("Save"), false, false);
    }
    let what = if browser {
        say(
            form.service,
            tl!(
                "TeXCraft makes a new project on GitLab and commits this project's files to it, as one commit; the versions kept in this browser stay here. The project then commits to it."
            ),
            tl!(
                "TeXCraft makes a new repository on GitHub and commits this project's files to it, as one commit; the versions kept in this browser stay here. The project then commits to it."
            ),
            tl!(
                "TeXCraft makes a new repository on the server and commits this project's files to it, as one commit; the versions kept in this browser stay here. The project then commits to it."
            ),
        )
    } else {
        say(
            form.service,
            tl!(
                "TeXCraft makes a new project on GitLab, sets it as this folder's remote (origin), and pushes the project's whole history to it. Changes not committed yet are committed first."
            ),
            tl!(
                "TeXCraft makes a new repository on GitHub, sets it as this folder's remote (origin), and pushes the project's whole history to it. Changes not committed yet are committed first."
            ),
            tl!(
                "TeXCraft makes a new repository on the server, sets it as this folder's remote (origin), and pushes the project's whole history to it. Changes not committed yet are committed first."
            ),
        )
    };
    let what = match &form.beside {
        Some((host, remote)) => tl!(
            "TeXCraft makes a new repository and pushes the project's whole history to it. This folder keeps its remote on {service}, and gets the new one beside it ({remote}): Sync goes to the new one from then on, and the project on {service} no longer gets your changes."
        )
        .replace("{service}", host)
        .replace("{remote}", remote),
        None => what.to_owned(),
    };
    ui.label(RichText::new(what).font(t.small()).color(t.text_muted));
    if form.share {
        let accounts = say(
            form.service,
            tl!("Everyone who works on this project needs an account on GitLab: you add them by their user name there once it is shared."),
            tl!("Everyone who works on this project needs an account on GitHub: you add them by their user name there once it is shared."),
            tl!("Everyone who works on this project needs an account on the server: you add them by their user name there once it is shared."),
        );
        ui.label(RichText::new(accounts).font(t.small()).color(t.text));
    }
    ui.add_space(t.unit * 2.0);
    owner_choice(ui, t, form, narrow);
    let bad_name = texcraft_engine::forge::create::check_name(form.name.trim()).err().map(|e| e.to_string());
    let name = row(ui, t, narrow, tl!("Name"), |ui, label| {
        let r = text_field(ui, &mut form.name, "paper", false).labelled_by(label);
        if let Some(why) = &bad_name
            && !form.name.trim().is_empty()
        {
            hint(ui, t, &crate::i18n::msg(why), Tone::Bad);
        }
        r
    });
    if std::mem::take(&mut form.focus) {
        name.request_focus();
    }
    let mut responses = vec![name];
    let group = tl!("Who can see it");
    row(ui, t, narrow, group, |ui, _| {
        ui.horizontal(|ui| {
            for (private, text) in [(true, tl!("Private")), (false, tl!("Public"))] {
                let on = form.private == private;
                let r = ui.radio(on, text);
                let name = format!("{text}: {group}");
                r.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, &name));
                if r.clicked() {
                    form.private = private;
                }
            }
        });
        let note = if form.private { tl!("Only you, and those you give access to, see it.") } else { tl!("Anyone can see it, and copy it.") };
        hint(ui, t, note, Tone::Plain);
    });
    responses
        .push(row(ui, t, narrow, tl!("Description"), |ui, label| text_field(ui, &mut form.description, tl!("Optional"), false).labelled_by(label)));
    let signed_in = sign_in_or_token(ui, t, view, &mut form.use_token, true, &mut asked.sign);
    // Signed in by an earlier version, which did not ask for what making a project needs.
    let mut needs_write = signed_in && !view.may_create;
    if needs_write {
        ui.label(crate::forge::sign_in_again_words(form.service));
        if ui.button(RichText::new(tl!("Sign In Again")).font(t.strong())).clicked() {
            asked.sign = Some(SignInAction::SignIn { service: form.service, instance: form.instance.clone() });
        }
        needs_write = !form.use_token;
    }
    if form.use_token {
        let token = field(ui, t, tl!("Personal access token"), &mut form.token, token_hint(form.service), true);
        if token.changed() {
            form.owners_for = None;
        }
        responses.push(token);
        ui.add_space(t.unit);
        let kept = if browser {
            tl!("Kept while this page is open; a token kept for this server (Settings › Accounts) is replaced by it.")
        } else {
            tl!("Kept while TeXCraft runs; a token kept for this server (Settings › Accounts) is replaced by it.")
        };
        token_note(ui, t, kept, form.service);
    }
    // Why the last try did not work, or what is going on: a live region says it as it changes.
    let (text, color) = match (&form.error, form.running) {
        (Some(e), _) => (crate::i18n::msg(e), t.error),
        (None, true) => (
            if browser { tl!("Making the repository and committing the files…") } else { tl!("Making the repository and pushing the history…") }
                .to_owned(),
            t.text_muted,
        ),
        (None, false) => (String::new(), t.text_muted),
    };
    if !text.is_empty() {
        ui.add_space(t.unit * 2.0);
        let said = ui.add(egui::Label::new(RichText::new(&text).color(color)).wrap());
        crate::status::announce(ui, &said, &text);
    }
    let enter = responses.iter().any(|r| r.lost_focus()) && ui.input(|i| i.key_pressed(egui::Key::Enter));
    let has_key = signed_in || (form.use_token && !form.token.trim().is_empty());
    let ready = bad_name.is_none() && has_key && !needs_write && !form.running;
    let label = say(form.service, tl!("Save to GitLab"), tl!("Save to GitHub"), tl!("Save to the Server"));
    match buttons(ui, t, label, false, ready) {
        Outcome::Open if enter && ready => Outcome::Run,
        o => o,
    }
}

/// A one-line field of a [`row`].
fn text_field(ui: &mut egui::Ui, value: &mut String, hint: &str, password: bool) -> egui::Response {
    let edit = egui::TextEdit::singleline(value).password(password).hint_text(hint);
    ui.add(edit.desired_width(f32::INFINITY).margin(egui::vec2(8.0, 6.0)))
}

/// The owner drop-down: the account, then its organisations or groups, once listed.
fn owner_choice(ui: &mut egui::Ui, t: &Tokens, form: &mut SaveForm, narrow: bool) {
    row(ui, t, narrow, tl!("Owner"), |ui, _| {
        let Some(account) = form.owners.first().cloned() else {
            match &form.owners_error {
                Some(e) => hint(ui, t, &crate::i18n::msg(e), Tone::Bad),
                None => hint(ui, t, tl!("You: sign in, or give a token, to choose another owner."), Tone::Plain),
            }
            return;
        };
        // The first owner is the account itself: no owner of its own.
        let choices: Vec<(Option<String>, String)> =
            form.owners.iter().enumerate().map(|(i, o)| (if i == 0 { None } else { Some(o.clone()) }, o.clone())).collect();
        let shown = form.owner.clone().unwrap_or(account);
        let width = ui.available_width().min(360.0);
        let (_, chosen) = crate::widgets::select(ui, "forge-save-owner", tl!("Owner"), width, &form.owner, Some(&shown), &choices);
        if let Some(c) = chosen {
            form.owner = c;
        }
    });
}

fn done_form(ui: &mut egui::Ui, t: &Tokens, form: &mut SaveForm, open_page: &mut Option<String>) -> Outcome {
    let Some(saved) = &form.done else { return Outcome::Cancel };
    title(ui, t, say(form.service, tl!("Saved to GitLab"), tl!("Saved to GitHub"), tl!("Saved to the Server")));
    let said = match &saved.push_error {
        None if saved.remote == "origin" => {
            tl!("The project is in {project}: its remote, origin, from now on. Push and Pull are in the History panel.")
                .replace("{project}", &saved.project)
        }
        None => tl!("The project is in {project}: its remote, {remote}, from now on. Push and Pull are in the History panel.")
            .replace("{project}", &saved.project)
            .replace("{remote}", &saved.remote),
        Some(e) => {
            tl!("{project} was made and set as the folder's remote ({remote}), but the push did not work: {why} Push again from the History panel.")
                .replace("{project}", &saved.project)
                .replace("{remote}", &saved.remote)
                .replace("{why}", &crate::i18n::msg(e))
        }
    };
    let color = if saved.push_error.is_some() { t.error } else { t.text };
    let label = ui.add(egui::Label::new(RichText::new(&said).color(color)).wrap());
    crate::status::announce(ui, &label, &said);
    ui.add_space(t.unit * 2.0);
    let open = ui.button(tl!("Open in Browser"));
    if std::mem::take(&mut form.focus) {
        open.request_focus();
    }
    if open.clicked() {
        *open_page = Some(saved.web_url.clone());
    }
    let mut outcome = Outcome::Open;
    ui.add_space(t.unit * 4.0);
    actions(ui, |ui| {
        if crate::dialogs::secondary(ui, tl!("Close"), true).clicked() {
            outcome = Outcome::Cancel;
        }
    });
    outcome
}
