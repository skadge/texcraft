//! Signing in to GitLab and GitHub (docs/forges.md, step 4), so that opening and committing need
//! no personal access token.
//!
//! - **GitLab** (gitlab.com): OAuth with PKCE. On the desktop, `forge.sign_in` listens on the
//!   loopback address for GitLab's redirect and gives the page to open in the system's browser;
//!   the code that comes back is exchanged in the background. In the browser it gives the page to
//!   go to (the whole page goes, and comes back): the state and the verifier wait in the store
//!   meanwhile, and the shell hands the code back with `forge.sign_in_return`. It asks once for
//!   what opening, committing and sharing live need (`api read_user`). A dialog the page was left
//!   from waits with them (`forge.sign_in {resume}`, never a secret), so that the page comes back
//!   to it ([`Session::take_forge_resume`]).
//! - **GitHub** (github.com): on the desktop, the device flow. The code to enter on GitHub's page
//!   comes from [`Session::forge_signing_in`]; GitHub is asked in the background until it is
//!   entered. In the browser, the same round trip as GitLab, on TeXCraft's own pages only
//!   ([`oauth::GITHUB_PAGES`]): its code is exchanged through TeXCraft's server.
//!
//! - **Self-managed servers** (a GitLab, a GitHub Enterprise Server): the user registers TeXCraft
//!   as an application there and gives its id (`forge.check_server`, then `forge.add_server`); the
//!   same flows then sign in to it (`forge.sign_in {instance}`). Servers are kept in the
//!   preferences by the shell ([`Session::forge_servers_saved`]); an organisation's file adds
//!   servers that cannot be removed ([`Session::set_forge_provided_servers`]).
//!
//! A sign-in ([`Grant`]) is kept in the store the shell gives ([`Session::set_forge_secrets`]):
//! the system's keychain on the desktop; in the browser, its local storage, or the tab's session
//! storage when "Remember sign-ins in this browser" is off ([`crate::browser_secrets`]); this
//! session only otherwise. Never in the preferences, the library, a log or a command's result. Expired
//! access tokens are renewed with the refresh token before an operation; `forge.sign_out`
//! revokes the token (GitLab) and forgets it.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serde_json::{Value, json};
use texcraft_forge::oauth::{self, Clients, Grant, Pkce};
use texcraft_forge::servers::{self, Probed, Registration, Server};
use texcraft_forge::site::Site;
use texcraft_forge::task::Pending;
use texcraft_forge::{Service, Token};

use super::{CommandSpec, always, no_params};
use crate::ai::{SecretString, Secrets, SessionSecrets};
use crate::{Result, Session};

/// How long the desktop waits for the browser to come back from GitLab or a Gitea.
#[cfg(not(target_arch = "wasm32"))]
const WAIT: Duration = Duration::from_secs(10 * 60);

/// The store's entry of the GitLab (or Gitea) sign-in waiting for the browser to come back.
pub(crate) const PENDING: &str = "texcraft.forge.pending";

/// Largest `resume` a sign-in keeps for the page's return, as JSON.
const MAX_RESUME: usize = 64 * 1024;

/// Where a sign-in stands, for the interface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Progress {
    /// Starting: asking GitHub for a code, or exchanging GitLab's or Gitea's code.
    Starting,
    /// Waiting for the user to let TeXCraft in on `url`, in the system's browser (GitLab, Gitea).
    Browser { url: String },
    /// Waiting for the user to enter `user_code` at `verification_uri` (GitHub).
    Code { user_code: String, verification_uri: String },
}

/// Why signing in to a service is not offered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unavailable {
    /// This build has no application on the service: its client id is still the placeholder.
    NoApplication,
    /// The browser: GitHub's token endpoint does not answer web pages, and TeXCraft's relay to it
    /// does not serve this page, this server or the site's own application.
    Browser,
    /// A server TeXCraft has no application on: it is added first (Settings › Accounts).
    UnknownServer,
    /// A forge the site does not offer (`texcraft.toml`'s `[forges]`).
    NotOffered,
}

/// A sign-in running in the background.
struct SignIn {
    service: Service,
    instance: String,
    pending: Pending<Grant>,
    stop: Arc<AtomicBool>,
    progress: Arc<Mutex<Progress>>,
}

// A sign-in dropped (another started, or the session ended) stops waiting.
impl Drop for SignIn {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// The session's sign-ins.
pub(crate) struct State {
    secrets: Arc<dyn Secrets>,
    /// The sign-ins kept, by instance.
    grants: BTreeMap<String, Grant>,
    /// The sign-ins their forge no longer takes (a renewal refused, or a token revoked), by
    /// instance, as they were then: signing in again, or another tab's renewal, puts another in
    /// `grants`, which this no longer is.
    refused: BTreeMap<String, Grant>,
    /// Why the store could not be read, when it could not.
    store_error: Option<String>,
    /// The applications signing in uses: the build's (`own_clients`), with the site's own in
    /// their place where its file names them.
    clients: Clients,
    own_clients: Clients,
    /// Where the desktop listens for GitLab's redirect.
    loopback: String,
    /// The browser's page, which GitLab sends back to (none on the desktop).
    redirect: Option<String>,
    /// How long one of GitHub's seconds lasts while polling (tests make it short).
    second: Duration,
    task: Option<SignIn>,
    signing_out: Option<(Service, Pending<()>)>,
    /// The servers the user added, kept in the preferences.
    servers: Vec<Server>,
    /// The forges the site offers (`texcraft.toml`, read by the shell), and what in its file
    /// could not be read.
    site: Arc<Site>,
    site_problems: Vec<String>,
    /// Goes up when `servers` changes, so the shell keeps them.
    revision: u64,
    /// A server being checked (`forge.check_server` in the background).
    checking: Option<Pending<Probed>>,
    /// The servers whose token is kept in the store (Remember on this computer: gitlab.com,
    /// github.com, a server added, Overleaf's git server, any git server), by host, kept in the
    /// preferences by the shell (no secret in them).
    git_hosts: Vec<String>,
    /// Goes up when `git_hosts` changes.
    git_revision: u64,
    /// The default connection's instance (Settings › Accounts › Set as Default), kept in the
    /// preferences by the shell.
    pub(super) default: Option<String>,
    /// Goes up when `default` changes.
    pub(super) default_revision: u64,
    /// Who the personal access tokens checked in this session are for, by host (no secret).
    pub(super) token_users: BTreeMap<String, oauth::User>,
    /// Remember sign-ins in this browser, as last seen (none where the store has no such choice),
    /// kept in the preferences by the shell.
    remembered: Option<bool>,
    /// Goes up when `remembered` changes.
    remember_revision: u64,
    /// A token being checked before it is kept (`accounts.add`).
    pub(super) adding: Option<super::accounts::Adding>,
    /// What the page asked to have back when it came back from GitLab or a Gitea
    /// (`forge.sign_in {resume}`), until the interface takes it.
    resume: Option<Value>,
}

impl State {
    /// The applications signing in uses: the site's on gitlab.com and github.com where its file
    /// names them, the build's otherwise.
    fn lay_clients(&mut self) {
        let site = |service| self.site.client_id(service).map(str::to_owned);
        self.clients = Clients {
            gitlab: site(Service::GitLab).unwrap_or_else(|| self.own_clients.gitlab.clone()),
            github: site(Service::GitHub).unwrap_or_else(|| self.own_clients.github.clone()),
        };
    }
}

impl Default for State {
    fn default() -> Self {
        Self {
            secrets: Arc::new(SessionSecrets::default()),
            grants: BTreeMap::new(),
            refused: BTreeMap::new(),
            store_error: None,
            clients: Clients::default(),
            own_clients: Clients::default(),
            loopback: oauth::LOOPBACK.to_owned(),
            redirect: None,
            second: Duration::from_secs(1),
            task: None,
            signing_out: None,
            servers: Vec::new(),
            site: Arc::new(Site::default()),
            site_problems: Vec::new(),
            revision: 0,
            checking: None,
            git_hosts: Vec::new(),
            git_revision: 0,
            default: None,
            default_revision: 0,
            token_users: BTreeMap::new(),
            adding: None,
            remembered: None,
            remember_revision: 0,
            resume: None,
        }
    }
}

/// The sign-in to `instance` `secrets` holds, if it holds one that can be read.
pub(super) fn stored_grant(secrets: &dyn Secrets, instance: &str) -> Option<Grant> {
    let kept = secrets.get(&handle(instance)).ok()??;
    Grant::from_stored(kept.expose()).ok().filter(|g| g.instance == instance)
}

/// Whether `host` reads as a server's name: letters, digits, `.`, `-` and a port.
pub(super) fn is_host(host: &str) -> bool {
    !host.is_empty() && host.len() <= 253 && host.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':'))
}

/// The store's entry of the git credential kept for `host` (a git server's token, Overleaf's
/// git token).
fn git_handle(host: &str) -> String {
    format!("texcraft.git.{}", host.to_ascii_lowercase())
}

/// The store's entry of the sign-in to `instance`.
pub(super) fn handle(instance: &str) -> String {
    let host = instance.split_once("://").map_or(instance, |(_, h)| h);
    format!("texcraft.forge.{host}")
}

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            id: "forge.sign_in",
            label: "Sign In to GitLab or GitHub…",
            menu: &[],
            shortcut: None,
            params: sign_in_schema,
            enabled: always,
            run: sign_in,
            changes: false,
        },
        CommandSpec {
            id: "forge.sign_in_return",
            label: "Finish Signing In",
            menu: &[],
            shortcut: None,
            params: return_schema,
            enabled: always,
            run: sign_in_return,
            changes: false,
        },
        CommandSpec {
            id: "forge.cancel_sign_in",
            label: "Cancel Signing In",
            menu: &[],
            shortcut: None,
            params: no_params,
            enabled: signing_in,
            run: cancel,
            changes: false,
        },
        CommandSpec {
            id: "forge.sign_out",
            label: "Sign Out of GitLab or GitHub",
            menu: &[],
            shortcut: None,
            params: sign_out_schema,
            enabled: always,
            run: sign_out,
            changes: false,
        },
        CommandSpec {
            id: "forge.check_server",
            label: "Check a GitLab or GitHub Server",
            menu: &[],
            shortcut: None,
            params: check_server_schema,
            enabled: always,
            run: check_server,
            changes: false,
        },
        CommandSpec {
            id: "forge.add_server",
            label: "Add a GitLab or GitHub Server",
            menu: &[],
            shortcut: None,
            params: add_server_schema,
            enabled: always,
            run: add_server,
            changes: false,
        },
        CommandSpec {
            id: "forge.remove_server",
            label: "Remove a GitLab or GitHub Server",
            menu: &[],
            shortcut: None,
            params: remove_server_schema,
            enabled: always,
            run: remove_server,
            changes: false,
        },
        CommandSpec {
            id: "forge.accounts",
            label: "GitLab and GitHub Accounts",
            menu: &[],
            shortcut: None,
            params: no_params,
            enabled: always,
            run: accounts,
            changes: false,
        },
    ]
}

fn sign_in_schema() -> Value {
    json!({"type": "object", "properties": {
        "service": {"enum": ["gitlab", "github", "gitea"], "description": "Where to sign in: gitlab.com (OAuth in the browser), github.com (a code to enter on GitHub's page on the desktop; OAuth in the browser, on TeXCraft's own site only), or gitea for a Gitea or Forgejo server (OAuth in the browser; give its instance). Default: gitlab."},
        "instance": {"type": "string", "description": "A server added with forge.add_server (https://git.example.org), instead of gitlab.com or github.com. Required for gitea."},
        "resume": {"type": "object", "description": "The browser: what to have back when the page comes back from the server's sign-in page (the dialog it was left from, and what was typed in it; never a secret), kept in this tab meanwhile. Ignored on the desktop, which does not leave."}
    }, "additionalProperties": false})
}

fn return_schema() -> Value {
    json!({"type": "object", "properties": {
        "code": {"type": "string", "description": "The code the forge (GitLab, a Gitea) sent the page back with."},
        "state": {"type": "string", "description": "The state it came back with."},
        "error": {"type": "string", "description": "The forge's error, when the user did not let TeXCraft in."},
        "error_description": {"type": "string"}
    }, "additionalProperties": false})
}

fn sign_out_schema() -> Value {
    json!({"type": "object", "properties": {
        "service": {"enum": ["gitlab", "github", "gitea"], "description": "Default: gitlab."},
        "instance": {"type": "string", "description": "A server added with forge.add_server, instead of gitlab.com or github.com. Required for gitea."}
    }, "additionalProperties": false})
}

fn check_server_schema() -> Value {
    json!({"type": "object", "properties": {
        "address": {"type": "string", "description": "The server's address (https://git.example.org), or any page on it."},
        "service": {"enum": ["gitlab", "github", "gitea"], "description": "gitlab, github for a GitHub Enterprise Server, or gitea for a Gitea or Forgejo server (forgejo is taken as gitea). Default: gitlab."},
        "background": {"type": "boolean", "description": "Return at once; the outcome comes as the forge operation's (check_server)."}
    }, "required": ["address"], "additionalProperties": false})
}

fn add_server_schema() -> Value {
    json!({"type": "object", "properties": {
        "address": {"type": "string", "description": "The server's address (https://git.example.org)."},
        "service": {"enum": ["gitlab", "github", "gitea"], "description": "Default: gitlab."},
        "client_id": {"type": "string", "description": "The Application ID (GitLab) or Client ID (GitHub, Gitea) of the application registered on the server for TeXCraft, as forge.check_server's `register` says. Public: not a secret."}
    }, "required": ["address", "client_id"], "additionalProperties": false})
}

fn remove_server_schema() -> Value {
    json!({"type": "object", "properties": {
        "address": {"type": "string", "description": "The server's address. Its sign-in, if any, is signed out of."}
    }, "required": ["address"], "additionalProperties": false})
}

pub(super) fn service(p: &Value) -> Result<Service> {
    match p.get("service").and_then(Value::as_str) {
        Some(s) => Service::parse(s).ok_or_else(|| format!("service: say \"gitlab\", \"github\" or \"gitea\", not {s:?}.")),
        None => Ok(Service::GitLab),
    }
}

fn signing_in(s: &Session) -> Result<()> {
    match s.forge_auth.task {
        Some(_) => Ok(()),
        None => Err("No sign-in is running.".to_owned()),
    }
}

/// The instance `p` names (`instance`), or `service`'s public one; Gitea has none, so its
/// server must be named.
pub(super) fn instance_of(p: &Value, service: Service) -> Result<String> {
    let public = oauth::instance(service);
    match p.get("instance").and_then(Value::as_str).map(str::trim).filter(|i| !i.is_empty()) {
        Some(i) => match servers::parse_instance(i) {
            Ok(instance) => Ok(instance),
            // gitlab.com and github.com are refused as servers to add, not as places to sign in.
            Err(_) if public.is_some_and(|public| i.trim_end_matches('/') == public) => Ok(public.unwrap_or_default().to_owned()),
            Err(e) => Err(e.to_string()),
        },
        None => public.map(str::to_owned).ok_or_else(|| format!("instance: give the {} server's address (https://git.example.org).", service.name())),
    }
}

/// `why` signing in to `service` is not offered, in words.
pub(super) fn unavailable(service: Service, why: Unavailable) -> String {
    match why {
        Unavailable::UnknownServer => match service {
            Service::GitLab => "TeXCraft has no application on this server: add it first (Settings › Accounts › Add a Connection… › GitLab Server, or forge.add_server), or use a personal access token.".to_owned(),
            Service::GitHub => "TeXCraft has no application on this server: add it first (Settings › Accounts › Add a Connection… › GitHub Enterprise Server, or forge.add_server), or use a personal access token.".to_owned(),
            Service::Gitea => "TeXCraft has no application on this server: add it first (Settings › Accounts › Add a Connection… › Gitea or Forgejo Server, or forge.add_server), or use a personal access token.".to_owned(),
        },
        Unavailable::NoApplication => {
            format!("This build has no {} application yet, so it cannot sign in: use a personal access token instead.", service.name())
        }
        Unavailable::Browser => "In the browser, GitHub needs a personal access token: GitHub's sign-in does not answer web pages.".to_owned(),
        Unavailable::NotOffered => match oauth::instance(service) {
            Some(public) => format!("This TeXCraft's site does not offer {}.", servers::host_of(public)),
            None => format!("This TeXCraft's site does not offer this {} server.", service.name()),
        },
    }
}

/// Starts `make` in the background as the sign-in to `service`, in place of any other.
fn run<F, Fut>(s: &mut Session, service: Service, instance: &str, progress: Progress, stop: Arc<AtomicBool>, make: F) -> Result<Arc<Mutex<Progress>>>
where
    F: FnOnce(Arc<Mutex<Progress>>) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = texcraft_forge::Result<Grant>> + 'static,
{
    stop_sign_in(s);
    let progress = Arc::new(Mutex::new(progress));
    let shared = progress.clone();
    let pending = texcraft_forge::task::spawn(move || make(shared))?;
    s.forge_auth.task = Some(SignIn { service, instance: instance.to_owned(), pending, stop, progress: progress.clone() });
    Ok(progress)
}

pub(super) fn stop_sign_in(s: &mut Session) {
    if let Some(task) = s.forge_auth.task.take() {
        task.stop.store(true, Ordering::Relaxed);
    }
}

fn sign_in(s: &mut Session, p: &Value) -> Result<Value> {
    let service = service(p)?;
    let instance = instance_of(p, service)?;
    s.forge_offered(&instance)?;
    if let Some(why) = s.forge_sign_in_unavailable_at(service, &instance) {
        return Err(unavailable(service, why));
    }
    let client_id = s.forge_client_id(&instance, service).ok_or_else(|| unavailable(service, Unavailable::UnknownServer))?;
    match service {
        Service::GitLab | Service::Gitea => authorization_code(s, service, instance, client_id, p.get("resume")),
        Service::GitHub if s.forge_in_browser() => authorization_code(s, service, instance, client_id, p.get("resume")),
        Service::GitHub => github(s, instance, client_id),
    }
}

/// GitLab and Gitea, and GitHub in the browser: the page to let TeXCraft in, and the redirect
/// waited for (the desktop) or the page left for it (the browser), with `resume` kept for its
/// return.
fn authorization_code(s: &mut Session, service: Service, instance: String, client_id: String, resume: Option<&Value>) -> Result<Value> {
    let pkce = Pkce::new().map_err(|e| e.to_string())?;
    let state = oauth::new_state().map_err(|e| e.to_string())?;
    let scopes = match service {
        Service::GitLab => oauth::GITLAB_SCOPES,
        Service::GitHub => &[oauth::GITHUB_SCOPE],
        Service::Gitea => oauth::GITEA_SCOPES,
    };
    if let Some(page) = s.forge_auth.redirect.clone() {
        let resume = resume.filter(|r| !r.is_null());
        if let Some(r) = resume {
            if !r.is_object() {
                return Err("forge.sign_in's resume must be an object.".to_owned());
            }
            if r.to_string().len() > MAX_RESUME {
                return Err(format!(
                    "What the dialog holds is too long to keep while the page goes to {}: shorten it, or sign in from Settings › Accounts first.",
                    servers::host_of(&instance)
                ));
            }
        }
        let pending = SecretString::new(oauth::pending_json(&state, &pkce, &page, &instance, service, resume));
        s.forge_auth
            .secrets
            .put(PENDING, &pending)
            .map_err(|e| format!("This page cannot keep the sign-in while it goes to {}: {e}", servers::host_of(&instance)))?;
        let url = oauth::authorize_url(service, &instance, &client_id, &page, scopes, &state, &pkce);
        return Ok(json!({"operation": "sign_in", "service": service.id(), "instance": instance, "navigate": url}));
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let listener = oauth::Loopback::bind(&s.forge_auth.loopback).map_err(|e| e.to_string())?;
        let redirect = listener.redirect_uri();
        let url = oauth::authorize_url(service, &instance, &client_id, &redirect, scopes, &state, &pkce);
        let connect = s.forge_transport.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let at = instance.clone();
        let make = move |progress: Arc<Mutex<Progress>>| async move {
            let code = listener.wait(&state, WAIT, &stopped)?;
            *progress.lock().unwrap_or_else(PoisonError::into_inner) = Progress::Starting;
            let transport = connect();
            let grant = oauth::exchange(&*transport, service, &at, &client_id, &code, &redirect, &pkce).await?;
            oauth::with_user(&*transport, grant).await
        };
        run(s, service, &instance, Progress::Browser { url: url.clone() }, stop, make)?;
        Ok(json!({"operation": "sign_in", "service": service.id(), "instance": instance, "started": true, "open": url}))
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (instance, client_id);
        Err("This page did not say its address, which the forge sends the browser back to.".to_owned())
    }
}

/// GitHub on the desktop: the device flow, in the background; its code comes from
/// [`Session::forge_signing_in`].
fn github(s: &mut Session, instance: String, client_id: String) -> Result<Value> {
    let connect = s.forge_transport.clone();
    let second = s.forge_auth.second;
    let stop = Arc::new(AtomicBool::new(false));
    let stopped = stop.clone();
    let at = instance.clone();
    let make = move |progress: Arc<Mutex<Progress>>| async move {
        let transport = connect();
        let device = oauth::device_code_at(&*transport, &at, &client_id, oauth::GITHUB_SCOPE).await?;
        *progress.lock().unwrap_or_else(PoisonError::into_inner) =
            Progress::Code { user_code: device.user_code.clone(), verification_uri: device.verification_uri.clone() };
        let wait = |seconds: u64| {
            pause(second * u32::try_from(seconds).unwrap_or(u32::MAX), &stopped);
            std::future::ready(())
        };
        let grant = oauth::device_flow(&*transport, &client_id, &device, wait, &stopped).await?;
        oauth::with_user(&*transport, grant).await
    };
    run(s, Service::GitHub, &instance, Progress::Starting, stop, make)?;
    Ok(json!({"operation": "sign_in", "service": "github", "instance": instance, "started": true}))
}

/// Waits `time` on the sign-in's own thread, or less when it is stopped.
fn pause(time: Duration, stop: &AtomicBool) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let end = std::time::Instant::now() + time;
        while !stop.load(Ordering::Relaxed) {
            let left = end.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() {
                break;
            }
            std::thread::sleep(left.min(Duration::from_millis(100)));
        }
    }
    #[cfg(target_arch = "wasm32")]
    let _ = (time, stop);
}

/// The browser came back from the forge: the code it brought is exchanged in the
/// background, if its state is the one this page sent. What the page kept to come back to waits
/// for the interface ([`Session::take_forge_resume`]), whether or not the server let TeXCraft in.
fn sign_in_return(s: &mut Session, p: &Value) -> Result<Value> {
    let kept = s.forge_auth.secrets.get(PENDING).map_err(|e| format!("The sign-in this page kept cannot be read: {e}"))?;
    let _ = s.forge_auth.secrets.remove(PENDING);
    let Some(kept) = kept else { return Err("No sign-in was waiting on this page: sign in again.".to_owned()) };
    let kept: Value = serde_json::from_str(kept.expose()).map_err(|_| "The sign-in this page kept is damaged: sign in again.".to_owned())?;
    s.forge_auth.resume = kept.get("resume").filter(|r| r.is_object()).cloned();
    let text = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default().to_owned();
    // A sign-in kept before Gitea was supported is GitLab's.
    let service = Service::parse(&text(&kept, "service")).unwrap_or(Service::GitLab);
    let name = service.name();
    if let Some(error) = p.get("error").and_then(Value::as_str) {
        let why = p.get("error_description").and_then(Value::as_str).filter(|d| !d.is_empty()).unwrap_or(error);
        return Err(format!("{name} did not let TeXCraft in: {why}"));
    }
    let state = text(&kept, "state");
    if state.is_empty() || text(p, "state") != state {
        return Err(format!("{name}'s answer is not for the sign-in this page started: sign in again."));
    }
    let code = Token::new(&text(p, "code")).map_err(|_| format!("{name} came back with no code: sign in again."))?;
    let pkce = Pkce::from_verifier(&text(&kept, "verifier")).map_err(|e| e.to_string())?;
    let redirect = text(&kept, "redirect");
    let instance = Some(text(&kept, "instance"))
        .filter(|i| !i.is_empty())
        .or_else(|| oauth::instance(service).map(str::to_owned))
        .ok_or_else(|| "The sign-in this page kept names no server: sign in again.".to_owned())?;
    let client_id = s.forge_client_id(&instance, service).ok_or_else(|| unavailable(service, Unavailable::UnknownServer))?;
    let connect = s.forge_transport.clone();
    let at = instance.clone();
    let make = move |_: Arc<Mutex<Progress>>| async move {
        let transport = connect();
        let grant = oauth::exchange(&*transport, service, &at, &client_id, &code, &redirect, &pkce).await?;
        oauth::with_user(&*transport, grant).await
    };
    run(s, service, &instance, Progress::Starting, Arc::new(AtomicBool::new(false)), make)?;
    Ok(json!({"operation": "sign_in", "service": service.id(), "instance": instance, "started": true}))
}

fn cancel(s: &mut Session, _: &Value) -> Result<Value> {
    stop_sign_in(s);
    Ok(json!({"operation": "sign_in", "cancelled": true}))
}

fn sign_out(s: &mut Session, p: &Value) -> Result<Value> {
    let service = service(p)?;
    let instance = instance_of(p, service)?;
    let Some(grant) = s.forge_auth.grants.get(&instance).filter(|g| g.service == service).cloned() else {
        return Err(format!("TeXCraft is not signed in to {}.", servers::host_of(&instance)));
    };
    Ok(forget(s, grant))
}

/// Forgets `grant` here and in the store, and revokes it on its forge (GitLab) in the background;
/// GitHub and Gitea let TeXCraft revoke nothing, and the user is told where to.
pub(super) fn forget(s: &mut Session, grant: Grant) -> Value {
    let (service, instance) = (grant.service, grant.instance.clone());
    s.forge_auth.grants.remove(&instance);
    let removed = s.forge_auth.secrets.remove(&handle(&instance));
    let mut result = json!({"operation": "sign_out", "service": service.id(), "instance": instance});
    if let Err(e) = removed {
        result["warning"] = json!(format!("The sign-in could not be removed from the keychain: {e}"));
    }
    match service {
        Service::GitHub => {
            // GitHub lets only the application's server revoke a token: the user does it there.
            drop(grant);
            result["revoked"] = json!(false);
            result["revoke"] = json!(oauth::GITHUB_REVOKE);
        }
        Service::Gitea => {
            // Gitea has no endpoint to end a sign-in: the user removes TeXCraft on the server.
            drop(grant);
            result["revoked"] = json!(false);
            result["revoke"] = json!(oauth::GITEA_REVOKE);
        }
        Service::GitLab => {
            let client_id = s.forge_client_id(&instance, service).unwrap_or_else(|| s.forge_auth.clients.id(service).to_owned());
            let connect = s.forge_transport.clone();
            match texcraft_forge::task::spawn(move || async move { oauth::revoke(&*connect(), &client_id, &grant).await }) {
                Ok(pending) => {
                    s.forge_auth.signing_out = Some((service, pending));
                    result["revoking"] = json!(true);
                }
                Err(e) => result["warning"] = json!(format!("Signed out here, but GitLab could not be told to revoke the token: {e}")),
            }
        }
    }
    result
}

/// What to register on `instance` for `service`, as `forge.check_server` says it.
fn registration_json(r: &Registration) -> Value {
    json!({
        "page": r.page,
        "admin_page": r.admin_page,
        "name": r.name,
        "redirect_uris": r.redirect_uris,
        "scopes": r.scopes,
        "homepage": r.homepage,
        "confidential": false,
        "device_flow": r.service == Service::GitHub,
    })
}

fn probed_json(s: &Session, probed: &Probed) -> Value {
    json!({
        "operation": "check_server",
        "instance": probed.instance,
        "service": probed.service.id(),
        "version": probed.version,
        "register": registration_json(&s.forge_registration(probed.service, &probed.instance)),
        "added": s.forge_client_id(&probed.instance, probed.service).is_some(),
    })
}

/// Checks a server is reachable and answers as its service; says what to register on it.
fn check_server(s: &mut Session, p: &Value) -> Result<Value> {
    let service = service(p)?;
    let instance = servers::parse_instance(super::string(p, "address")?).map_err(|e| e.to_string())?;
    s.forge_user_server_allowed(&instance)?;
    let connect = s.forge_transport.clone();
    let browser = s.forge_in_browser();
    let make = move || async move { servers::probe(&*connect(), &instance, service, browser).await };
    if cfg!(target_arch = "wasm32") || p.get("background").and_then(Value::as_bool).unwrap_or(false) {
        s.forge_auth.checking = Some(texcraft_forge::task::spawn(make)?);
        return Ok(json!({"operation": "check_server", "started": true}));
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let probed = texcraft_forge::task::block_on(make()).map_err(|e| e.to_string())?;
        Ok(probed_json(s, &probed))
    }
    #[cfg(target_arch = "wasm32")]
    Err("A server is checked in the background here.".to_owned())
}

/// Adds a server (or gives one added before a new application id).
fn add_server(s: &mut Session, p: &Value) -> Result<Value> {
    let service = service(p)?;
    let server = Server::new(super::string(p, "address")?, service, super::string(p, "client_id")?).map_err(|e| e.to_string())?;
    if s.forge_auth.site.servers().iter().any(|o| o.instance == server.instance) {
        return Err(format!("{} is provided by your organisation, with its own application: it cannot be changed here.", server.host()));
    }
    s.forge_user_server_allowed(&server.instance)?;
    let instance = server.instance.clone();
    s.forge_auth.servers.retain(|o| o.instance != instance);
    s.forge_auth.servers.push(server);
    s.forge_auth.revision += 1;
    s.load_grant(&instance);
    Ok(json!({"operation": "add_server", "instance": instance, "service": service.id(), "signed_in": s.forge_auth.grants.contains_key(&instance)}))
}

/// Removes a server the user added, signing out of it.
fn remove_server(s: &mut Session, p: &Value) -> Result<Value> {
    let instance = servers::parse_instance(super::string(p, "address")?).map_err(|e| e.to_string())?;
    if s.forge_auth.site.servers().iter().any(|o| o.instance == instance) {
        return Err(format!("{} is provided by your organisation: it cannot be removed here.", servers::host_of(&instance)));
    }
    let before = s.forge_auth.servers.len();
    s.forge_auth.servers.retain(|o| o.instance != instance);
    if s.forge_auth.servers.len() == before {
        return Err(format!("{} is not among the servers added.", servers::host_of(&instance)));
    }
    s.forge_auth.revision += 1;
    let mut result = json!({"operation": "remove_server", "instance": instance});
    if let Some(grant) = s.forge_auth.grants.get(&instance).cloned() {
        result["signed_out"] = forget(s, grant);
    }
    // Nothing of the server stays: the token kept for it, the session's, the default.
    let host = servers::host_of(&instance).to_owned();
    match s.forget_git_token(&host) {
        Ok(forgot) => result["forgot_token"] = json!(forgot),
        Err(e) => result["warning"] = json!(format!("The token kept for {host} could not be removed from where it is kept: {e}")),
    }
    s.forge_tokens.remove(&instance);
    s.forge_auth.token_users.remove(&host);
    if s.forge_auth.default.as_deref() == Some(instance.as_str()) {
        s.forge_auth.default = None;
        s.forge_auth.default_revision += 1;
    }
    Ok(result)
}

/// A sign-in as `forge.accounts` and `forge.sign_in`'s outcome say it: no token.
fn account_json(grant: &Grant) -> Value {
    json!({
        "service": grant.service.id(),
        "instance": grant.instance,
        "name": grant.user.as_ref().map(|u| u.name.clone()),
        "username": grant.user.as_ref().map(|u| u.username.clone()),
        "can_commit": grant.can_commit(),
        "scopes": grant.scopes,
    })
}

fn server_json(s: &Session, server: &Server) -> Value {
    json!({
        "instance": server.instance,
        "service": server.service.id(),
        "name": server.name,
        "client_id": server.client_id,
        "provided": server.provided,
        "signed_in": s.forge_auth.grants.get(&server.instance).map(account_json),
    })
}

fn accounts(s: &mut Session, _: &Value) -> Result<Value> {
    let available: serde_json::Map<String, Value> = [Service::GitLab, Service::GitHub]
        .into_iter()
        .map(|service| (service.id().to_owned(), s.forge_sign_in_unavailable(service).map_or(json!(true), |why| json!(unavailable(service, why)))))
        .collect();
    let signing_in = s.forge_signing_in().map(|(service, progress)| {
        let mut v = json!({"service": service.id(), "instance": s.forge_signing_in_instance()});
        match progress {
            Progress::Starting => v["step"] = json!("starting"),
            Progress::Browser { url } => {
                v["step"] = json!("browser");
                v["url"] = json!(url);
            }
            Progress::Code { user_code, verification_uri } => {
                v["step"] = json!("code");
                v["user_code"] = json!(user_code);
                v["verification_uri"] = json!(verification_uri);
            }
        }
        v
    });
    let public: Vec<&str> = [Service::GitLab, Service::GitHub]
        .into_iter()
        .filter(|&v| s.forge_auth.site.offers_public(v))
        .filter_map(oauth::instance)
        .map(servers::host_of)
        .collect();
    Ok(json!({
        "accounts": s.forge_auth.grants.values().map(account_json).collect::<Vec<_>>(),
        "sign_in": available,
        "signing_in": signing_in,
        "kept": s.forge_sign_in_kept(),
        "store_error": s.forge_auth.store_error,
        "servers": s.forge_servers().iter().map(|server| server_json(s, server)).collect::<Vec<_>>(),
        "server_problems": s.forge_auth.site_problems,
        "site": {
            "public": public,
            "user_servers": s.forge_auth.site.user_servers(),
            "overleaf": s.forge_auth.site.offers_overleaf(),
            "unreadable": s.forge_auth.site.unreadable_why(),
        },
    }))
}

impl Session {
    /// Keeps sign-ins in `secrets` (the system's keychain on the desktop, the tab's storage in the
    /// browser), and reads those it already holds.
    pub fn set_forge_secrets(&mut self, secrets: Arc<dyn Secrets>) {
        self.forge_auth.remembered = secrets.remembering();
        self.forge_auth.secrets = secrets;
        self.forge_auth.grants.clear();
        self.forge_auth.store_error = None;
        let instances: Vec<String> = [Service::GitLab, Service::GitHub]
            .into_iter()
            .filter_map(oauth::instance)
            .map(str::to_owned)
            .chain(self.forge_servers().into_iter().map(|s| s.instance))
            .collect();
        for instance in instances {
            self.load_grant(&instance);
        }
        self.prune_git_hosts();
    }

    /// Remember sign-ins in this browser, as the shell kept it (the preferences): what the store
    /// keeps is moved to match. Nothing where the store has no such choice (the desktop).
    pub fn restore_remember_in_browser(&mut self, on: bool) {
        let Some(now) = self.forge_auth.secrets.remembering() else { return };
        if now != on
            && let Err(e) = self.forge_auth.secrets.remember(on)
        {
            log::warn!("the sign-ins kept could not be moved: {e}");
        }
        self.forge_auth.remembered = self.forge_auth.secrets.remembering();
    }

    /// Remember sign-ins in this browser (none where it is not a choice), to keep in the
    /// preferences, and a number that goes up when it changes.
    pub fn remember_in_browser_saved(&self) -> (Option<bool>, u64) {
        (self.forge_auth.remembered, self.forge_auth.remember_revision)
    }

    /// Turns Remember sign-ins in this browser on or off (`accounts.remember_in_browser`).
    pub(super) fn set_remember_in_browser(&mut self, on: bool) -> std::result::Result<(), String> {
        let moved = self.forge_auth.secrets.remember(on);
        self.note_remembering();
        moved
    }

    /// Takes in the store's choice, when it changed.
    fn note_remembering(&mut self) {
        let now = self.forge_auth.secrets.remembering();
        if now != self.forge_auth.remembered {
            self.forge_auth.remembered = now;
            self.forge_auth.remember_revision += 1;
        }
    }

    /// Reads again what the store keeps (`accounts.reload`): another of the browser's tabs signed
    /// in, renewed a sign-in, disconnected, kept a token or changed Remember sign-ins in this
    /// browser. A sign-in the store no longer has is forgotten; one it cannot be read for stays.
    pub(super) fn reload_kept(&mut self) {
        self.note_remembering();
        let secrets = self.forge_auth.secrets.clone();
        let instances: Vec<String> = [Service::GitLab, Service::GitHub]
            .into_iter()
            .filter_map(oauth::instance)
            .map(str::to_owned)
            .chain(self.forge_servers().into_iter().map(|s| s.instance))
            .collect();
        for instance in &instances {
            match secrets.get(&handle(instance)) {
                Ok(Some(kept)) => match Grant::from_stored(kept.expose()) {
                    Ok(grant) if grant.instance == *instance => {
                        self.forge_auth.grants.insert(instance.clone(), grant);
                    }
                    _ => log::warn!("the sign-in kept for {instance} cannot be read"),
                },
                Ok(None) => {
                    self.forge_auth.grants.remove(instance);
                }
                Err(e) => log::warn!("the sign-ins kept cannot be read: {e}"),
            }
        }
        // Tokens kept for the forges' hosts by another tab: the browser reaches no other server.
        let before = self.forge_auth.git_hosts.clone();
        let mut hosts = before.clone();
        for instance in &instances {
            let host = servers::host_of(instance).to_ascii_lowercase();
            if !hosts.contains(&host) && matches!(secrets.get(&git_handle(&host)), Ok(Some(_))) {
                hosts.push(host);
            }
        }
        hosts.retain(|h| !matches!(secrets.get(&git_handle(h)), Ok(None)));
        hosts.sort();
        if hosts != before {
            self.forge_auth.git_hosts = hosts;
            self.forge_auth.git_revision += 1;
        }
    }

    /// The sign-in to `instance` for `service` the store holds now, if it holds one: another tab
    /// may have renewed it since this one read it.
    pub(super) fn stored_grant(&self, instance: &str, service: Service) -> Option<Grant> {
        stored_grant(&*self.forge_auth.secrets, instance).filter(|g| g.service == service)
    }

    /// The store, for an operation that re-reads a sign-in before and after renewing it.
    pub(super) fn forge_secrets(&self) -> Arc<dyn Secrets> {
        self.forge_auth.secrets.clone()
    }

    /// Drops the hosts listed as kept whose token the store no longer has (the browser tab that
    /// kept it was closed, the keychain's entry was removed), so that none is listed as kept
    /// without being so. A store that cannot be read keeps the list as it is.
    fn prune_git_hosts(&mut self) {
        let secrets = self.forge_auth.secrets.clone();
        let before = self.forge_auth.git_hosts.len();
        self.forge_auth.git_hosts.retain(|h| !matches!(secrets.get(&git_handle(h)), Ok(None)));
        if self.forge_auth.git_hosts.len() != before {
            self.forge_auth.git_revision += 1;
        }
    }

    /// Reads the sign-in to `instance` the store holds, if it holds one and none is read yet.
    fn load_grant(&mut self, instance: &str) {
        if self.forge_auth.grants.contains_key(instance) {
            return;
        }
        match self.forge_auth.secrets.get(&handle(instance)) {
            Ok(Some(kept)) => match Grant::from_stored(kept.expose()) {
                Ok(grant) if grant.instance == instance => {
                    self.forge_auth.grants.insert(instance.to_owned(), grant);
                }
                Ok(_) => log::warn!("the sign-in kept for {instance} is for another instance"),
                Err(e) => log::warn!("the sign-in to {instance} kept cannot be read: {e}"),
            },
            Ok(None) => {}
            Err(e) => {
                log::warn!("the sign-ins kept cannot be read: {e}");
                self.forge_auth.store_error = Some(e);
            }
        }
    }

    /// Restores the servers the user added, as the shell kept them (the preferences), and reads
    /// their sign-ins from the store.
    pub fn restore_forge_servers(&mut self, servers: Vec<Server>) {
        self.forge_auth.servers = servers.into_iter().filter_map(|s| Server::new(&s.instance, s.service, &s.client_id).ok()).collect();
        for instance in self.forge_auth.servers.iter().map(|s| s.instance.clone()).collect::<Vec<_>>() {
            self.load_grant(&instance);
        }
    }

    /// The servers the user added, to keep (no secret in them), and a number that goes up when
    /// they change.
    pub fn forge_servers_saved(&self) -> (&[Server], u64) {
        (&self.forge_auth.servers, self.forge_auth.revision)
    }

    /// The forges the site offers (`texcraft.toml`'s `[forges]`, read by the shell), and what in
    /// its file could not be read. Its servers come before the user's, and cannot be removed; no
    /// request reaches a forge it does not offer.
    pub fn set_forge_site(&mut self, site: Site, problems: Vec<String>) {
        self.forge_auth.site = Arc::new(site);
        self.forge_auth.site_problems = problems;
        self.forge_auth.lay_clients();
        self.forge_transport = guarded(&self.forge_auth.site, &self.forge_transport_unguarded);
        for instance in self.forge_auth.site.servers().iter().map(|s| s.instance.clone()).collect::<Vec<_>>() {
            self.load_grant(&instance);
        }
    }

    /// Reads this computer's site (`texcraft.toml`, then the older `texcraft-forges.toml`) from
    /// the system-wide folder, then from `config` (the preferences' folder) when given; what cannot
    /// be read is logged and said in Settings › Accounts.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn use_computer_site(&mut self, config: Option<&std::path::Path>) {
        let (site, problems) = texcraft_forge::site::load(&texcraft_forge::site::folders(config));
        for problem in &problems {
            log::warn!("the site's forges: {problem}");
        }
        self.set_forge_site(site, problems);
    }

    /// The forges the site offers.
    pub fn forge_site(&self) -> &Site {
        &self.forge_auth.site
    }

    /// Whether the site offers a project source or connection of kind `id` (`import.sources`,
    /// `accounts.list`'s `add`): `gitlab` and `github` when it offers gitlab.com and github.com;
    /// `gitlab_server`, `github_server` and `gitea_server` when it lists such a server or users
    /// may add one.
    pub fn forge_source_offered(&self, id: &str) -> bool {
        let site = &self.forge_auth.site;
        let listed = |service: Service| self.forge_servers().iter().any(|v| v.service == service);
        match id {
            "gitlab" => site.offers_public(Service::GitLab),
            "github" => site.offers_public(Service::GitHub),
            "gitlab_server" => site.user_servers() || listed(Service::GitLab),
            "github_server" => site.user_servers() || listed(Service::GitHub),
            "gitea_server" => site.user_servers() || listed(Service::Gitea),
            "overleaf" => site.offers_overleaf(),
            _ => true,
        }
    }

    /// Whether the site offers forge `instance`; if not, why, in words.
    pub fn forge_offered(&self, instance: &str) -> Result<()> {
        if self.forge_auth.site.offers(instance) { Ok(()) } else { Err(self.forge_auth.site.refusal(instance)) }
    }

    /// Whether git may reach the server at `url` (clone, remote, push, pull); if not, why.
    pub fn git_offered(&self, url: &str) -> Result<()> {
        if self.forge_auth.site.offers_git(url) { Ok(()) } else { Err(self.forge_auth.site.refusal(url)) }
    }

    /// Whether the user may add server `instance` here: not when the site lets users add none.
    fn forge_user_server_allowed(&self, instance: &str) -> Result<()> {
        if self.forge_auth.site.user_servers() || self.forge_auth.site.servers().iter().any(|o| o.instance == instance) {
            return Ok(());
        }
        Err(match self.forge_auth.site.unreadable_why() {
            Some(_) => self.forge_auth.site.refusal(instance),
            None => "This TeXCraft's site does not let users add servers: ask its administrator to list the one you need.".to_owned(),
        })
    }

    /// Every server signing in reaches besides gitlab.com and github.com: the site's, then the
    /// user's that the site offers (one the site lists too is the site's).
    pub fn forge_servers(&self) -> Vec<Server> {
        let site = &self.forge_auth.site;
        let provided = site.servers();
        provided
            .iter()
            .chain(self.forge_auth.servers.iter().filter(|s| !provided.iter().any(|o| o.instance == s.instance) && site.offers(&s.instance)))
            .cloned()
            .collect()
    }

    /// What the site's file has that could not be read.
    pub fn forge_server_problems(&self) -> &[String] {
        &self.forge_auth.site_problems
    }

    /// The client id signing in to `instance` for `service` uses: this build's for gitlab.com and
    /// github.com, the server's application for a server added; none when there is none.
    pub fn forge_client_id(&self, instance: &str, service: Service) -> Option<String> {
        if oauth::instance(service) == Some(instance) {
            return self.forge_auth.clients.has(service).then(|| self.forge_auth.clients.id(service).trim().to_owned());
        }
        self.forge_servers().into_iter().find(|s| s.instance.eq_ignore_ascii_case(instance) && s.service == service).map(|s| s.client_id)
    }

    /// What to register on `instance` for `service`: the browser's page is among the redirects.
    pub fn forge_registration(&self, service: Service, instance: &str) -> Registration {
        servers::registration(service, instance, self.forge_auth.redirect.as_deref())
    }

    /// The git servers whose credential the store keeps, as the shell kept them (the
    /// preferences); hosts that are not one are dropped.
    pub fn restore_git_hosts(&mut self, hosts: Vec<String>) {
        let mut hosts: Vec<String> = hosts.into_iter().map(|h| h.trim().to_ascii_lowercase()).filter(|h| is_host(h)).collect();
        hosts.sort();
        hosts.dedup();
        self.forge_auth.git_hosts = hosts;
        // Against the store the shell gave; the session's own (none given yet) knows nothing.
        if self.forge_auth.secrets.lasting() {
            self.prune_git_hosts();
        }
    }

    /// The git servers whose credential the store keeps, to keep in the preferences (no secret
    /// in them), and a number that goes up when they change.
    pub fn git_hosts_saved(&self) -> (&[String], u64) {
        (&self.forge_auth.git_hosts, self.forge_auth.git_revision)
    }

    /// The token the store keeps for git server `host`, if it keeps one.
    pub(crate) fn kept_git_token(&self, host: &str) -> Option<Token> {
        if !self.forge_auth.git_hosts.iter().any(|h| h.eq_ignore_ascii_case(host)) {
            return None;
        }
        match self.forge_auth.secrets.get(&git_handle(host)) {
            Ok(Some(secret)) => Token::new(secret.expose()).ok(),
            Ok(None) => None,
            Err(e) => {
                log::warn!("the git credential kept for {host} cannot be read: {e}");
                None
            }
        }
    }

    /// Keeps `token` for git server `host` in the store (the keychain on the desktop, the tab's
    /// session storage in the browser), in place of any kept before. Says why when the store
    /// could not keep it.
    pub(crate) fn keep_git_token(&mut self, host: &str, token: &Token) -> std::result::Result<(), String> {
        let host = host.to_ascii_lowercase();
        if !is_host(&host) {
            return Err(format!("{host} is not a server's name."));
        }
        self.forge_auth.secrets.put(&git_handle(&host), &SecretString::new(token.secret().to_owned()))?;
        if !self.forge_auth.git_hosts.contains(&host) {
            self.forge_auth.git_hosts.push(host);
            self.forge_auth.git_hosts.sort();
            self.forge_auth.git_revision += 1;
        }
        Ok(())
    }

    /// Forgets the credential kept for git server `host`: from the store, and for this session.
    pub(crate) fn forget_git_token(&mut self, host: &str) -> std::result::Result<bool, String> {
        let host = host.trim().to_ascii_lowercase();
        let known = self.forge_auth.git_hosts.contains(&host);
        self.forge_auth.secrets.remove(&git_handle(&host))?;
        self.forge_auth.git_hosts.retain(|h| *h != host);
        if known {
            self.forge_auth.git_revision += 1;
        }
        Ok(known)
    }

    /// Whether a credential for git server `host` is known: given in this session, or kept in the
    /// store (never which one).
    pub fn has_git_credential(&self, host: &str) -> bool {
        let host = host.to_ascii_lowercase();
        self.forge_tokens.contains_key(&format!("https://{host}")) || self.forge_auth.git_hosts.contains(&host)
    }

    /// Where a git credential remembered is kept: `keychain`, `tab` or `session`.
    pub fn git_token_kept(&self) -> &'static str {
        self.forge_sign_in_kept()
    }

    /// The sign-ins kept, by instance.
    pub(crate) fn forge_grants(&self) -> &BTreeMap<String, Grant> {
        &self.forge_auth.grants
    }

    /// Why the store could not be read, when it could not.
    pub(super) fn forge_store_error(&self) -> Option<&str> {
        self.forge_auth.store_error.as_deref()
    }

    /// Whether this window is the browser's.
    pub(super) fn accounts_in_browser(&self) -> bool {
        self.forge_in_browser() || self.library.is_some()
    }

    /// Whether a server is being checked.
    pub fn forge_checking(&self) -> bool {
        self.forge_auth.checking.is_some()
    }

    /// Whether this session is the browser's (no loopback redirect; CORS applies).
    fn forge_in_browser(&self) -> bool {
        cfg!(target_arch = "wasm32") || self.forge_auth.redirect.is_some()
    }

    /// Signs in as the applications `clients` names (tests; a build's own are its constants).
    pub fn set_forge_clients(&mut self, clients: Clients) {
        self.forge_auth.own_clients = clients;
        self.forge_auth.lay_clients();
    }

    /// Listens for GitLab's redirect on `addr` instead of `127.0.0.1:47321` (tests: port 0).
    pub fn set_forge_loopback(&mut self, addr: &str) {
        addr.clone_into(&mut self.forge_auth.loopback);
    }

    /// The browser's page, which GitLab sends back to after signing in: the page leaves for
    /// GitLab and comes back to it, instead of the desktop's loopback listener.
    pub fn set_forge_redirect(&mut self, page: &str) {
        self.forge_auth.redirect = Some(page.to_owned());
    }

    /// The page TeXCraft is served from (the web build), as its shell gave it.
    pub(crate) fn web_page(&self) -> Option<&str> {
        self.forge_auth.redirect.as_deref()
    }

    /// Makes GitHub's seconds between polls last `second` (tests make them short).
    pub fn set_forge_poll_second(&mut self, second: Duration) {
        self.forge_auth.second = second;
    }

    /// The sign-in to `service`'s own instance (gitlab.com, github.com), if any: who, and whether it
    /// can commit. None for Gitea, which has no such instance.
    pub fn forge_signed_in(&self, service: Service) -> Option<&Grant> {
        oauth::instance(service).and_then(|instance| self.forge_auth.grants.get(instance))
    }

    /// The sign-in to `instance` (gitlab.com, github.com or a server added), if any.
    pub fn forge_signed_in_at(&self, instance: &str) -> Option<&Grant> {
        self.forge_auth.grants.get(instance)
    }

    pub(crate) fn forge_auth_clients_ref(&self) -> &Clients {
        &self.forge_auth.clients
    }

    /// The sign-in that reaches `instance` for `service`, if any.
    pub(crate) fn forge_grant(&self, instance: &str, service: Service) -> Option<&Grant> {
        self.forge_auth.grants.get(instance).filter(|g| g.service == service)
    }

    /// The sign-in running: its service and where it stands.
    pub fn forge_signing_in(&self) -> Option<(Service, Progress)> {
        let task = self.forge_auth.task.as_ref()?;
        Some((task.service, task.progress.lock().unwrap_or_else(PoisonError::into_inner).clone()))
    }

    /// The instance the sign-in running signs in to.
    pub fn forge_signing_in_instance(&self) -> Option<&str> {
        self.forge_auth.task.as_ref().map(|t| t.instance.as_str())
    }

    /// Why signing in to `service`'s public instance (gitlab.com, github.com) is not offered here,
    /// if it is not. Gitea has no public instance: only its servers added can be signed in to.
    pub fn forge_sign_in_unavailable(&self, service: Service) -> Option<Unavailable> {
        match oauth::instance(service) {
            Some(instance) => self.forge_sign_in_unavailable_at(service, instance),
            None => Some(Unavailable::UnknownServer),
        }
    }

    /// Why signing in to `instance` for `service` is not offered here, if it is not: no
    /// application there, or GitHub in a browser page TeXCraft's relay does not serve.
    pub fn forge_sign_in_unavailable_at(&self, service: Service, instance: &str) -> Option<Unavailable> {
        if !self.forge_auth.site.offers(instance) {
            return Some(Unavailable::NotOffered);
        }
        if self.forge_client_id(instance, service).is_none() {
            return Some(if oauth::instance(service) == Some(instance) { Unavailable::NoApplication } else { Unavailable::UnknownServer });
        }
        (service == Service::GitHub && self.forge_in_browser() && !self.github_relayed(instance)).then_some(Unavailable::Browser)
    }

    /// Whether TeXCraft's relay finishes signing in to `instance` from this page: github.com, with
    /// the build's own application, on one of TeXCraft's own pages.
    fn github_relayed(&self, instance: &str) -> bool {
        oauth::instance(Service::GitHub) == Some(instance)
            && self.forge_auth.site.client_id(Service::GitHub).is_none()
            && self.forge_auth.redirect.as_deref().is_some_and(|page| oauth::GITHUB_PAGES.contains(&page))
    }

    /// Where sign-ins are kept: `keychain` (the desktop), `browser` (the browser's local storage,
    /// every tab's), `tab` (this tab's session storage), or `session` (in memory only).
    pub fn forge_sign_in_kept(&self) -> &'static str {
        match self.forge_auth.secrets.remembering() {
            Some(true) => return "browser",
            Some(false) => return "tab",
            None => {}
        }
        match (self.forge_auth.secrets.lasting(), cfg!(target_arch = "wasm32")) {
            (true, false) => "keychain",
            (true, true) => "tab",
            (false, _) => "session",
        }
    }

    /// Keeps `grant` (renewed, or new) in place of the one for its instance. Says why when the
    /// store could not keep it (it is then kept for this session only).
    pub(crate) fn keep_grant(&mut self, grant: Grant) -> Option<String> {
        let kept = self.forge_auth.secrets.put(&handle(&grant.instance), &SecretString::new(grant.stored()));
        self.forge_auth.grants.insert(grant.instance.clone(), grant);
        self.live_try_again();
        kept.err().map(|e| format!("The sign-in is kept for this session only: the keychain could not keep it ({e})."))
    }

    /// Whether the sign-in to `instance` is over: its forge no longer takes it, or it expired and
    /// cannot be renewed. Signing in again is then the way on.
    pub fn forge_sign_in_over(&self, instance: &str) -> bool {
        self.forge_auth
            .grants
            .get(instance)
            .is_some_and(|g| self.forge_auth.refused.get(instance) == Some(g) || g.expired(oauth::now()) && !g.renewable())
    }

    /// An operation failed with `said`: when that says its forge no longer takes the sign-in, the
    /// sign-in is over. `instance`: where, when known; else the one expired sign-in there is to
    /// that forge.
    pub(crate) fn note_signed_out(&mut self, said: &str, instance: Option<&str>) {
        let now = oauth::now();
        let over: Vec<Grant> = self
            .forge_auth
            .grants
            .values()
            .filter(|g| instance.map_or_else(|| g.expired(now), |i| i == g.instance))
            .filter(|g| !self.forge_tokens.contains_key(&g.instance) && !self.has_kept_token(&g.instance))
            .filter(|g| {
                // One renewed since the operation began has not expired: it is not the one refused.
                let again = texcraft_forge::Error::SignInAgain { forge: g.service }.to_string();
                texcraft_forge::Error::says_signed_out(g.service, said) && (g.expired(now) || !said.contains(&again))
            })
            .cloned()
            .collect();
        if let [grant] = over.as_slice() {
            self.forge_auth.refused.insert(grant.instance.clone(), grant.clone());
        }
    }

    /// `instance` answered: it takes the sign-in.
    pub(crate) fn note_signed_in(&mut self, instance: &str) {
        self.forge_auth.refused.remove(instance);
    }

    /// The outcome of a sign-in or a sign-out that ended, if one did.
    pub(crate) fn poll_forge_auth(&mut self) -> Option<Result<Value>> {
        if let Some(task) = self.forge_auth.task.as_mut()
            && let Some(outcome) = task.pending.poll()
        {
            self.forge_auth.task = None;
            return Some(match outcome {
                Ok(grant) => {
                    let mut done = account_json(&grant);
                    done["operation"] = json!("sign_in");
                    done["kept"] = json!(self.forge_sign_in_kept());
                    if let Some(warning) = self.keep_grant(grant) {
                        done["warning"] = json!(warning);
                    }
                    Ok(done)
                }
                Err(e) => Err(e.to_string()),
            });
        }
        if let Some(done) = super::accounts::poll(self) {
            return Some(done);
        }
        if let Some(pending) = self.forge_auth.checking.as_mut()
            && let Some(outcome) = pending.poll()
        {
            self.forge_auth.checking = None;
            return Some(outcome.map(|probed| probed_json(self, &probed)).map_err(|e| e.to_string()));
        }
        if let Some((service, pending)) = self.forge_auth.signing_out.as_mut()
            && let Some(outcome) = pending.poll()
        {
            let service = *service;
            self.forge_auth.signing_out = None;
            return Some(match outcome {
                Ok(()) => Ok(json!({"operation": "sign_out", "service": service.id(), "revoked": true})),
                Err(e) => Err(format!("Signed out of {name} here, but {name} could not be told to revoke the token: {e}", name = service.name())),
            });
        }
        None
    }

    /// Whether a sign-in or a sign-out is running.
    pub fn forge_auth_busy(&self) -> bool {
        self.forge_auth.task.is_some()
            || self.forge_auth.signing_out.is_some()
            || self.forge_auth.checking.is_some()
            || self.forge_auth.adding.is_some()
    }

    /// What the page asked to have back when it came back from signing in to GitLab or a Gitea
    /// (the dialog it was left from, `forge.sign_in {resume}`), once: taking it forgets it.
    pub fn take_forge_resume(&mut self) -> Option<Value> {
        self.forge_auth.resume.take()
    }
}

/// `connect`, refusing every request to a forge `site` does not offer.
pub(crate) fn guarded(site: &Arc<Site>, connect: &super::forge::Connect) -> super::forge::Connect {
    let (site, connect) = (Arc::clone(site), Arc::clone(connect));
    Arc::new(move || site.guard(connect()))
}

impl State {
    /// The forges the site offers.
    pub(crate) fn site_arc(&self) -> &Arc<Site> {
        &self.site
    }
}
