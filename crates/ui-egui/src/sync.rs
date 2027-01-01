//! Sync (docs/forges.md, step 6): beside the project's name in the top bar, for a project with a
//! remote (its folder's git remote, or the forge branch it is linked to), one button that makes a
//! version of the changes, takes in the remote's new commits and sends the project's (issue #61).
//! It names where it syncs with, inside the button with its mark ("Sync with Overleaf", "Sync
//! with GitLab", "Sync with git.example.org"); a narrow window shows the mark and "Sync", the
//! whole name staying in its accessible name and tooltip. What waits to be sent and received is
//! said beside it in words ("1 change to send", "2 to send · 1 to receive"), not by colour, and
//! nothing is said when nothing waits. Files in conflict open the dialog that chooses which
//! version of each to keep; a server that wants a token asks for one here (an Overleaf git token,
//! a forge's personal access token).
//!
//! Everything goes through `project.sync`, `git.remotes` and `forge.status`.

use egui::RichText;
use serde_json::{Value, json};
use texcraft_engine::ForgeProblem;

use crate::App;
use crate::dialogs::{Dialog, Outcome, buttons, title};
use crate::i18n::trn;
use crate::theme::Tokens;

/// The folder's remote, as `git.remotes` last said it, and whether a Sync runs.
#[derive(Default)]
pub(crate) struct SyncView {
    remote: Value,
    /// What the remote was read at: the project, its latest version, the transfer running.
    pub key: Option<String>,
    /// A Sync was started and has not ended: its failure opens what gets it through.
    pub running: bool,
    /// When a live project's Sync began, on egui's clock, while it runs.
    live_since: Option<f64>,
    /// Where the branch and the remote branch were (`Session::git_stamp`), and when that was
    /// looked at: git run outside TeXCraft moves them (#177).
    stamp: Option<String>,
    stamped_at: Option<f64>,
    /// What a Sync would send (`project.sync_summary`), in words, and what it was read at.
    summary: Option<(String, String)>,
}

/// How often the repository's branches are looked at, in seconds.
const STAMP_EVERY: f64 = 2.0;

/// The Sync button's counts, and the service recognised.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Counts {
    /// Versions to send (a Sync makes one of the changes since the latest first); none when the
    /// remote has nothing of the project yet. For a forge branch: files changed.
    pub up: Option<usize>,
    /// Versions to receive, as last seen (a Sync or a pull).
    pub down: usize,
    /// The project is linked to a forge branch: `up` counts files.
    pub files: bool,
    /// The project is shared live: `up` is 1 while something is not in its repository yet.
    pub live: bool,
    /// Files in conflict, to settle before a Sync.
    pub conflicts: usize,
    /// The hosting service the remote is on, by name.
    pub hosting: Option<&'static str>,
    /// The remote's name and branch (`origin/main`), or the forge branch.
    pub place: String,
    pub url: String,
    /// What the Sync button names: the service, the server's host, or the remote.
    pub to: Partner,
}

/// Where a Sync goes, as the button names it, and its icon: a known service's mark (drawn in the
/// text colour, as on the Import cards), ours for a server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Partner {
    pub name: String,
    pub icon: &'static str,
}

impl Partner {
    fn new(name: &str, icon: &'static str) -> Self {
        Partner { name: name.to_owned(), icon }
    }
}

/// The partner of a forge-linked project: GitLab or GitHub by name and mark on their public
/// instances, a self-managed server by its host.
pub(crate) fn forge_partner(address: &texcraft_engine::forge::Address) -> Partner {
    use texcraft_engine::forge::Service;
    let public = Some(address.instance.as_str()) == texcraft_engine::forge::oauth::instance(address.service);
    match (address.service, public) {
        (Service::GitLab, true) => Partner::new(Service::GitLab.name(), "brand-gitlab"),
        (Service::GitHub, true) => Partner::new(Service::GitHub.name(), "brand-github"),
        _ => Partner::new(texcraft_engine::forge::servers::host_of(&address.instance), "server"),
    }
}

/// The partner of a folder's remote, from `git.remotes`: the service it is on when known, else
/// its host, else (a remote on this computer) its name.
pub(crate) fn remote_partner(remote: &Value, name: &str) -> Partner {
    use texcraft_engine::forge::Service;
    match (remote["service"].as_str(), remote["host"].as_str()) {
        (Some("overleaf"), _) => Partner::new(texcraft_engine::GitHosting::Overleaf.name(), "brand-overleaf"),
        (Some("gitlab"), _) => Partner::new(Service::GitLab.name(), "brand-gitlab"),
        (Some("github"), _) => Partner::new(Service::GitHub.name(), "brand-github"),
        (_, Some(host)) => Partner::new(host, "server"),
        _ => Partner::new(name, "git-commit-horizontal"),
    }
}

/// Reads the folder's remote again when the project, its latest version or a transfer changed.
fn refresh(app: &mut App) {
    let now = app.ctx.input(|i| i.time);
    if app.sync.stamped_at.is_none_or(|at| now - at >= STAMP_EVERY || now < at) {
        app.sync.stamped_at = Some(now);
        app.sync.stamp = git_stamp(app);
    }
    let key = format!(
        "{:?}\n{:?}\n{}\n{}\n{:?}",
        app.session.dir(),
        app.session.git_busy(),
        app.session.unversioned(),
        app.session.is_dirty(),
        app.sync.stamp
    );
    if app.sync.key.as_ref() == Some(&key) {
        return;
    }
    app.sync.remote = app.session.execute("git.remotes", &json!({})).unwrap_or_default();
    app.sync.key = Some(key);
}

/// The folder's remotes, as `git.remotes` says them now.
pub(crate) fn remotes(app: &mut App) -> Value {
    refresh(app);
    app.sync.remote.clone()
}

#[cfg(not(target_arch = "wasm32"))]
fn git_stamp(app: &App) -> Option<String> {
    app.session.git_stamp()
}

#[cfg(target_arch = "wasm32")]
fn git_stamp(_: &App) -> Option<String> {
    None
}

/// The counts, when the project has a remote to sync with.
pub(crate) fn counts(app: &mut App) -> Option<Counts> {
    if app.session.live_shared() {
        let status = app.session.execute("live.status", &json!({})).unwrap_or_default();
        let place = status["where"].as_str().unwrap_or_default().to_owned();
        let to = match (app.session.forge(), crate::live::forge_of(&status)) {
            (Some(link), _) => forge_partner(&link.address),
            (None, Some((name, _))) => {
                let icon = match name.as_str() {
                    "GitHub" => "brand-github",
                    "GitLab" => "brand-gitlab",
                    _ => "server",
                };
                Partner::new(&name, icon)
            }
            (None, None) => Partner::new(tl!("the repository"), "git-commit-horizontal"),
        };
        return Some(Counts {
            up: Some(usize::from(status["unsaved"] == true)),
            down: 0,
            files: false,
            live: true,
            conflicts: app.session.live_conflicts().len(),
            hosting: None,
            url: place.clone(),
            place,
            to,
        });
    }
    if let Some(link) = app.session.forge().cloned() {
        let now = app.ctx.input(|i| i.time);
        let changed = crate::forge::changed_count(app, now);
        return Some(Counts {
            up: Some(changed),
            down: 0,
            files: true,
            live: false,
            conflicts: app.session.forge_conflicts().len(),
            hosting: None,
            place: format!("{} · {}", link.address.path, link.branch),
            url: link.web_url.clone(),
            to: forge_partner(&link.address),
        });
    }
    refresh(app);
    let remote = &app.sync.remote;
    let name = remote["remote"].as_str()?;
    let pending = usize::from(app.session.unversioned());
    let up = remote["tracking"].as_str().map(|_| remote["ahead"].as_u64().unwrap_or(0) as usize + pending);
    let hosting = remote["url"].as_str().and_then(texcraft_engine::git_hosting).map(texcraft_engine::GitHosting::name);
    Some(Counts {
        up,
        down: remote["behind"].as_u64().unwrap_or(0) as usize,
        files: false,
        live: false,
        conflicts: 0,
        hosting,
        place: format!("{name}/{}", remote["remote_branch"].as_str().unwrap_or_default()),
        url: remote["url"].as_str().unwrap_or_default().to_owned(),
        to: remote_partner(remote, name),
    })
}

/// Whether the project has a remote to sync with, as last read (the top bar reads it each frame).
pub(crate) fn has_remote(app: &App) -> bool {
    app.session.live_shared() || app.session.forge().is_some() || app.sync.remote["remote"].is_string()
}

/// The button's text after "Sync": the counts, as arrows and numbers.
pub(crate) fn arrows(c: &Counts) -> String {
    let mut out = String::new();
    match c.up {
        Some(0) => {}
        Some(n) => out.push_str(&format!(" ↑{n}")),
        None => out.push_str(" ↑"),
    }
    if c.down > 0 {
        out.push_str(&format!(" ↓{}", c.down));
    }
    out
}

/// The counts in words, with the service the remote is on, for the History panel's names.
pub(crate) fn said(c: &Counts) -> String {
    let mut out = counts_said(c);
    if let Some(service) = c.hosting {
        out.push_str(", ");
        out.push_str(&tl!("on {service}").replace("{service}", service));
    }
    out
}

/// The counts in words, exactly (versions, or a forge branch's changed files).
fn counts_said(c: &Counts) -> String {
    let mut parts = Vec::new();
    if c.conflicts > 0 {
        parts.push(trn(c.conflicts, "{n} file in conflict", "{n} files in conflict"));
    }
    match (c.up, c.files) {
        (Some(1..), _) if c.live => parts.push(tl!("changes to send").to_owned()),
        (None, _) => parts.push(tl!("nothing sent to the remote yet").to_owned()),
        (Some(0), _) => {}
        (Some(n), false) => parts.push(trn(n, "{n} version to send", "{n} versions to send")),
        (Some(n), true) => parts.push(trn(n, "{n} changed file to send", "{n} changed files to send")),
    }
    if c.down > 0 {
        parts.push(trn(c.down, "{n} version to receive", "{n} versions to receive"));
    }
    if parts.is_empty() {
        parts.push(tl!("up to date, as last synced").to_owned());
    }
    parts.join(", ")
}

/// What waits, in words, beside the Sync button: "1 change to send", "3 changes to receive", "2 to
/// send · 1 to receive"; `short`, a narrow window's, always without "change". None when nothing
/// waits. A change is what Sync sends or takes in: a version, or a forge branch's changed file;
/// the button's name says which.
pub(crate) fn pending(c: &Counts, short: bool) -> Option<String> {
    if c.conflicts > 0 {
        return Some(trn(c.conflicts, "{n} file in conflict", "{n} files in conflict"));
    }
    if c.live {
        return c.up.is_some_and(|n| n > 0).then(|| tl!("Changes to send").to_owned());
    }
    let up = match c.up {
        None => return Some(tl!("Not sent yet").to_owned()),
        Some(n) => n,
    };
    let send = |n| trn(n, "{n} to send", "{n} to send");
    let receive = |n| trn(n, "{n} to receive", "{n} to receive");
    match (up, c.down) {
        (0, 0) => None,
        (n, 0) if short => Some(send(n)),
        (n, 0) => Some(trn(n, "{n} change to send", "{n} changes to send")),
        (0, n) if short => Some(receive(n)),
        (0, n) => Some(trn(n, "{n} change to receive", "{n} changes to receive")),
        (n, m) => Some(format!("{} · {}", send(n), receive(m))),
    }
}

/// The width of a narrow window's Sync button (its mark and "Sync"), when the project has a
/// remote: the top bar keeps that room beside the project's name.
pub(crate) fn compact_width(app: &mut App, ui: &egui::Ui) -> Option<f32> {
    counts(app)?;
    let t = app.tokens;
    let word = ui.painter().layout_no_wrap(tl!("Syncing…").to_owned(), t.body(), t.text).size().x;
    Some(crate::widgets::framed_button_width(&t, word, true))
}

/// The Sync button, naming where it syncs with, and what waits beside it. `compact`: a narrow
/// window's, the mark and the word only. Whether what waits was said.
pub(crate) fn button(app: &mut App, ui: &mut egui::Ui, compact: bool) -> bool {
    let Some(c) = counts(app) else { return false };
    let t = app.tokens;
    let busy = app.session.git_busy() == Some("sync") || app.sync.live_since.is_some() || (app.sync.running && app.session.forge_busy().is_some());
    let can = texcraft_engine::cmd::find("project.sync").map_or(Ok(()), |s| (s.enabled)(&app.session));
    let full = if busy { tf!("Syncing with {partner}…", partner = c.to.name) } else { tf!("Sync with {partner}", partner = c.to.name) };
    let text = match (compact, busy) {
        (false, _) => full.clone(),
        (true, false) => tl!("Sync").to_owned(),
        (true, true) => tl!("Syncing…").to_owned(),
    };
    let name = format!("{full}: {} ({})", counts_said(&c), c.place);
    let r = crate::widgets::framed_button(ui, &t, Some(c.to.icon), &text, &name, can.is_ok() && !busy);
    let r = match &can {
        Err(why) if !busy => r.on_disabled_hover_text(crate::i18n::msg(why)),
        _ => r,
    };
    // What a Sync sends and takes in, read when the pointer is on the button (#178).
    let r = if r.hovered() && !busy { r.on_hover_text(summary(app)) } else { r };
    if r.clicked() {
        start(app, json!({}));
    }
    if !compact && app.session.forge().is_some() {
        more(app, ui, &t, &c);
    }
    // Narrow, only when it fits whole (the button's name says it all the same).
    if let Some(words) = pending(&c, compact) {
        let text = RichText::new(&words).font(t.small()).color(t.text_muted);
        let width = ui.painter().layout_no_wrap(words.clone(), t.small(), t.text_muted).size().x;
        if !compact || width <= ui.available_width() {
            ui.add(egui::Label::new(text).sense(egui::Sense::hover())).on_hover_text(counts_said(&c));
            return true;
        }
    }
    false
}

/// Beside Sync, for a project on a forge, what else there is to do with it (#259): a commit with
/// a message of one's own, taking in the others' changes only, and the project's page.
fn more(app: &mut App, ui: &mut egui::Ui, t: &Tokens, c: &Counts) {
    let button = crate::widgets::icon_button(ui, t, "chevron-down", tl!("More ways to sync"), true);
    crate::widgets::keyboard_menu(ui, &button);
    egui::Popup::menu(&button).show(|ui| {
        ui.set_min_width(60.0 * t.unit);
        ui.horizontal(|ui| {
            ui.add_space(2.0 * t.unit);
            ui.label(RichText::new(&c.place).font(t.small()).color(t.text_muted));
        });
        // A live project is saved with Sync alone, for everyone.
        if !c.live {
            for (id, icon) in [("forge.commit", "git-commit-horizontal"), ("forge.pull", "refresh-cw")] {
                let (label, can) = crate::ui_cmd::menu_entry(app, id);
                if crate::widgets::menu_row(ui, t, Some(icon), label, None, can.is_ok()) {
                    crate::ui_cmd::run(app, id);
                }
            }
        }
        let label = tl!("Open on {forge}").replace("{forge}", &c.to.name);
        let url = if c.url.contains("://") { c.url.clone() } else { format!("https://{}", c.url) };
        if crate::widgets::menu_row(ui, t, Some("external-link"), &label, None, !c.url.is_empty()) {
            app.ctx.open_url(egui::OpenUrl::new_tab(url));
        }
    });
}

/// Each frame: a live project's Sync ends once its repository has everything (the copy that
/// saves for everyone may be another), and that is said.
pub(crate) fn tick_live(app: &mut App) {
    /// In seconds: after this the others' copy that saves does not answer.
    const PATIENCE: f64 = 60.0;
    let Some(since) = app.sync.live_since else { return };
    let now = app.ctx.input(|i| i.time);
    let status = app.session.execute("live.status", &json!({})).unwrap_or_default();
    let error = status["error"].is_string();
    let done = status["unsaved"] == false && status["running"].is_null();
    if app.session.live_shared() && !error && !done && now - since < PATIENCE {
        return;
    }
    app.sync.live_since = None;
    app.sync.running = false;
    let Some(c) = counts(app).filter(|c| c.live && !error) else { return };
    app.view.status = Some(if done {
        (tl!("Synced with {remote}.").replace("{remote}", &c.to.name), false)
    } else {
        (tl!("Your changes are kept here, but {remote} does not have them yet. They are sent by themselves.").replace("{remote}", &c.to.name), true)
    });
}

/// What a Sync would send and take in, in words: the changes, as a version's message says them,
/// the versions to receive, and the folder's files git does not track, which it never sends.
/// Read again when the project or the repository changed.
fn summary(app: &mut App) -> String {
    let at = format!("{:?}\n{}\n{}", app.sync.key, app.session.revision(), app.session.review_revision());
    if let Some((key, said)) = &app.sync.summary
        && *key == at
    {
        return said.clone();
    }
    let said = match app.session.execute("project.sync_summary", &json!({})) {
        Ok(v) => summary_words(&v),
        Err(e) => crate::i18n::msg(&e),
    };
    app.sync.summary = Some((at, said.clone()));
    said
}

/// `project.sync_summary`'s answer in words.
pub(crate) fn summary_words(v: &Value) -> String {
    if v["to"] == "live" {
        return if v["unsaved"] == true {
            tl!("Saves everyone's changes to the repository now. They are also saved by themselves.").to_owned()
        } else {
            tl!("Everyone's changes are in the repository.").to_owned()
        };
    }
    let mut parts = Vec::new();
    match v["send"].as_str() {
        Some(what) => parts.push(format!("{}\n{what}", tl!("Sync sends:"))),
        None => parts.push(tl!("Nothing to send.").to_owned()),
    }
    if let Some(n) = v["behind"].as_u64().filter(|n| *n > 0) {
        parts.push(trn(n as usize, "{n} version to receive, as last fetched.", "{n} versions to receive, as last fetched."));
    }
    let left: Vec<&str> = v["left_out"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    if !left.is_empty() {
        let names = if left.len() > 3 { format!("{}…", left[..3].join(", ")) } else { left.join(", ") };
        parts.push(
            trn(left.len(), "{n} file git does not track is not sent: {names}", "{n} files git does not track are not sent: {names}")
                .replace("{names}", &names),
        );
    }
    parts.join("\n\n")
}

/// A remote's hosting service: our own small icon and its name, with the address on hover.
pub(crate) fn hosting_label(ui: &mut egui::Ui, t: &Tokens, service: &str, url: &str) {
    crate::icons::decorative(ui, "online-project", t.icon_size - 2.0, t.text_muted);
    let hint = tl!("The remote is on {service}: {url}").replace("{service}", service).replace("{url}", url);
    let label = ui.add(egui::Label::new(RichText::new(service).font(t.small()).color(t.text_muted)).sense(egui::Sense::hover()));
    label.on_hover_text(hint);
}

/// Starts a Sync, in the background, with `extra` parameters (a token, choices for conflicts).
pub(crate) fn start(app: &mut App, extra: Value) {
    let mut params = json!({"background": true});
    if let (Some(to), Some(from)) = (params.as_object_mut(), extra.as_object()) {
        to.extend(from.clone());
    }
    match app.session.execute("project.sync", &params) {
        Ok(done) if done["started"] == true => {
            app.sync.running = true;
            app.view.status = Some((tl!("Syncing…").to_owned(), false));
        }
        Ok(done) => synced(app, &done),
        Err(e) if crate::git_identity::ask(app, &e, Some(("project.sync", extra.clone())), false) => {}
        Err(e) => {
            app.view.status = Some((crate::i18n::msg(&e), true));
            after_failure(app, "project.sync");
        }
    }
}

/// A Sync ended: what it did, on the status line.
pub(crate) fn synced(app: &mut App, done: &Value) {
    if done["live"] == true {
        app.sync.running = true;
        app.sync.live_since = Some(app.ctx.input(|i| i.time));
        app.view.status = Some((tl!("Syncing…").to_owned(), false));
        return;
    }
    app.sync.running = false;
    app.sync.key = None;
    let at = format!("{}/{}", done["pulled"]["remote"].as_str().unwrap_or("origin"), done["pulled"]["branch"].as_str().unwrap_or_default());
    let files: Vec<&str> = done["pulled"]["changed"].as_array().into_iter().flatten().filter_map(|c| c["path"].as_str()).collect();
    let sent = done["pushed"]["up_to_date"] != true;
    let said = match (files.is_empty(), sent) {
        (true, false) => tl!("Up to date with {remote}.").replace("{remote}", &at),
        (true, true) => tl!("Synced with {remote}: your versions are sent.").replace("{remote}", &at),
        (false, _) => tl!("Synced with {remote}: took in {files}.").replace("{remote}", &at).replace("{files}", &files.join(", ")),
    };
    app.view.status = Some((said, false));
}

/// Asks for a token for `instance`, with which `command` runs again.
pub(crate) fn ask_token(app: &mut App, command: &'static str, instance: String, hosting: Option<texcraft_engine::GitHosting>) {
    app.view.dialog = Some(Dialog::GitToken(Box::new(TokenForm { command, instance, hosting, token: String::new(), focus: true, remember: true })));
}

/// A push, a pull or a Sync failed (`command` is what ran): files in conflict open the dialog
/// that chooses which version of each to keep; a missing or refused token asks for one.
pub(crate) fn after_failure(app: &mut App, command: &'static str) {
    app.sync.running = false;
    match app.session.forge_problem().cloned() {
        Some(ForgeProblem::NeedsToken { instance, hosting }) => {
            ask_token(app, command, instance, hosting);
        }
        Some(ForgeProblem::Conflicts(_)) if command == "project.sync" => crate::forge::ask_resolve_sync(app),
        // A forge branch that does not take this user's commits: the commit dialog offers a new
        // branch and a merge request.
        Some(ForgeProblem::CannotPush) if command == "project.sync" => crate::forge::ask_commit(app),
        _ => {}
    }
}

/// An operation the window ran in the background failed: whether it was a Sync's (or a push's
/// or a pull's this module answers).
pub(crate) fn failed(app: &mut App, was: Option<&str>, e: &str) -> bool {
    let command = match was {
        Some("sync") => "project.sync",
        Some("commit" | "pull") if app.sync.running => "project.sync",
        Some("git_push") => "git.push",
        Some("git_pull") => "git.pull",
        _ => return false,
    };
    let problem = app.session.forge_problem().cloned();
    let answered = matches!(problem, Some(ForgeProblem::NeedsToken { .. }))
        || (command == "project.sync" && matches!(problem, Some(ForgeProblem::Conflicts(_))));
    if !answered && command != "project.sync" {
        return false;
    }
    app.view.status = Some((crate::i18n::msg(e), true));
    after_failure(app, command);
    true
}

/// The dialog that asks for a token for a remote's server.
pub(crate) struct TokenForm {
    /// What to run again with it: `project.sync`, `git.push`, `git.pull` or `live.share`.
    pub command: &'static str,
    pub instance: String,
    pub hosting: Option<texcraft_engine::GitHosting>,
    pub token: String,
    pub focus: bool,
    /// Remember on this computer: the token is kept for the server (`git.keep_credential`).
    pub remember: bool,
}

/// The token dialog, while it is open.
pub(crate) fn dialog(app: &mut App, ctx: &egui::Context) {
    let t = app.tokens;
    let browser = app.session.library().is_some();
    let kept = app.session.git_token_kept();
    let mut outcome = Outcome::Open;
    let modal = crate::sheet::show(ctx, &t, "texcraft-git-token", 440.0, crate::sheet::Leave::Close, |ui| {
        if let Some(Dialog::GitToken(form)) = app.view.dialog.as_mut() {
            outcome = token_form(ui, &t, form, browser, kept);
        }
    });
    if modal.close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        outcome = Outcome::Cancel;
    }
    match outcome {
        Outcome::Open | Outcome::Discard => {}
        Outcome::Cancel => app.view.dialog = None,
        Outcome::Run => {
            let Some(Dialog::GitToken(form)) = app.view.dialog.take() else { return };
            if form.remember {
                let host = texcraft_engine::forge::servers::host_of(&form.instance).to_owned();
                // Said if it could not be kept; the operation goes on with the token all the same.
                let _ = app.run("git.keep_credential", json!({"host": host, "token": form.token.trim()}));
            }
            let token = json!({"token": form.token.trim()});
            match form.command {
                "git.push" => crate::history::push_with(app, token),
                "git.pull" => crate::history::pull_with(app, token),
                "live.share" => crate::live::share_now(app, token),
                _ => start(app, token),
            }
        }
    }
}

fn token_form(ui: &mut egui::Ui, t: &Tokens, form: &mut TokenForm, browser: bool, kept: &str) -> Outcome {
    let host = texcraft_engine::forge::servers::host_of(&form.instance).to_owned();
    let service = form.hosting.map_or(host.clone(), |h| h.name().to_owned());
    title(ui, t, &tl!("A Token for {service}").replace("{service}", &service));
    let how = match form.hosting {
        Some(_) => tl!(
            "{service} lets git reach a project with a git authentication token: make one in your {service} account's settings, then paste it here."
        )
        .replace("{service}", &service),
        None => tl!(
            "{host} asks for a personal access token that can read and write the repository. Signing in to GitLab or GitHub in Settings › Accounts works too."
        )
        .replace("{host}", &host),
    };
    ui.label(how);
    if form.hosting == Some(texcraft_engine::GitHosting::Overleaf) {
        ui.add_space(t.unit * 2.0);
        crate::import::overleaf_settings_button(ui);
        ui.add_space(t.unit * 2.0);
    }
    let field = crate::forge::field(ui, t, tl!("Token"), &mut form.token, "", true);
    if std::mem::take(&mut form.focus) {
        field.request_focus();
    }
    ui.add_space(t.unit * 2.0);
    let label = match (browser, kept) {
        (true, "browser") => tl!("Remember in this browser"),
        (true, _) => tl!("Remember in this tab"),
        _ => tl!("Remember on this computer"),
    };
    ui.checkbox(&mut form.remember, label);
    let kept = match (form.remember, browser) {
        (true, false) => {
            tl!(
                "Kept in the system's keychain, so that Sync, push and pull ask no more. Settings › Accounts lists it, with Replace… and Disconnect…."
            )
        }
        (true, true) if kept == "browser" => {
            tl!("Kept in this browser's storage for this site, for every tab. Settings › Accounts lists it, with Replace… and Disconnect….")
        }
        (true, true) => {
            tl!("Kept in this tab's session storage until the tab is closed. Settings › Accounts lists it, with Replace… and Disconnect….")
        }
        (false, false) => tl!("Kept while TeXCraft runs, then forgotten."),
        (false, true) => tl!("Kept while this page is open, then forgotten."),
    };
    ui.label(RichText::new(kept).font(t.small()).color(t.text_muted));
    let ready = !form.token.trim().is_empty();
    let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    let action = match form.command {
        "git.push" => tl!("Push"),
        "git.pull" => crate::i18n::tc("button", "Pull"),
        "live.share" => tl!("Share the Project"),
        _ => tl!("Sync"),
    };
    match buttons(ui, t, action, false, ready) {
        Outcome::Open if enter && ready => Outcome::Run,
        o => o,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counts(up: Option<usize>, down: usize) -> Counts {
        Counts {
            up,
            down,
            files: false,
            live: false,
            conflicts: 0,
            hosting: None,
            place: String::new(),
            url: String::new(),
            to: Partner::new("GitLab", "brand-gitlab"),
        }
    }

    #[test]
    fn what_waits_is_said_in_words_with_plurals_and_nothing_when_nothing_waits() {
        let said = |up, down, short| pending(&counts(up, down), short);
        assert_eq!(said(Some(0), 0, false), None);
        assert_eq!(said(Some(0), 0, true), None);
        assert_eq!(said(Some(1), 0, false).as_deref(), Some("1 change to send"));
        assert_eq!(said(Some(2), 0, false).as_deref(), Some("2 changes to send"));
        assert_eq!(said(Some(0), 1, false).as_deref(), Some("1 change to receive"));
        assert_eq!(said(Some(0), 3, false).as_deref(), Some("3 changes to receive"));
        assert_eq!(said(Some(2), 0, true).as_deref(), Some("2 to send"), "a narrow window's words are not the short ones it has room for");
        let both = said(Some(1), 2, false).unwrap_or_default();
        assert!(both.contains("1 to send") && both.contains("2 to receive"), "{both}");
        assert!(said(None, 0, false).is_some(), "a remote with nothing sent yet says nothing");
    }
}
