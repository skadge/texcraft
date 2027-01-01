//! Push and pull for project folders (docs/forges.md, step 5): the project's git repository (C8)
//! and its remotes, over git's smart HTTP protocol (`texcraft-gitwire`), on the desktop. And a new
//! repository on GitLab or GitHub for a project that has none (Save Project Online):
//! made, set as the folder's `origin`, and the whole history pushed to it; in the browser, where
//! no git protocol reaches the forges, the files are its first commit and the project is linked
//! to it as one opened from it.
//!
//! The network is reached on an operation's own thread: with `background` the commands return
//! at once and [`Session::poll_forge`] gives the outcome; without it they wait. Credentials are
//! the sign-in or the token given for the remote's server, as for the forges' API, and go into
//! the git requests' basic authentication only.

use serde_json::{Value, json};
use texcraft_forge::create::{Created, Creator, NewRepository, Owner, Visibility};
use texcraft_forge::task::Pending;
use texcraft_forge::{Link, Service};

use super::forge::{Key, Renewed, key_at, start};
use super::{CommandSpec, string};
use crate::{Result, Session};

/// The message of the commit made of changes not committed before a push to a new repository.
pub const SAVE_MESSAGE: &str = "Saved from TeXCraft";

/// A git or repository operation running in the background.
pub(crate) enum Task {
    #[cfg(not(target_arch = "wasm32"))]
    Push {
        pending: Pending<std::result::Result<texcraft_gitwire::Pushed, String>>,
        remote: String,
        branch: String,
        renewed: Renewed,
        kept: desktop::Kept,
        /// The Sync this push ends, with what it did before.
        sync: Option<Box<Syncing>>,
        /// The new project this push ends (`project.from_template` on a forge): its outcome so far.
        made: Option<Box<Value>>,
    },
    #[cfg(not(target_arch = "wasm32"))]
    Pull {
        pending: Pending<std::result::Result<texcraft_gitwire::Fetched, String>>,
        remote: String,
        branch: String,
        renewed: Renewed,
        kept: desktop::Kept,
        /// For files in conflict, the side to keep.
        choices: texcraft_forge::Choices,
        /// The Sync this pull starts: a push follows it.
        sync: Option<Box<Syncing>>,
    },
    /// A repository made (and, on the desktop, the history pushed to it); `project`: for a new
    /// project from a template.
    Create { pending: Pending<Made>, renewed: Renewed, key: Key, project: bool },
    /// Where the account can make repositories.
    Owners { pending: Pending<Vec<Owner>>, renewed: Renewed, key: Key, instance: String },
    /// Whether a repository's name is free.
    Available { pending: Pending<(bool, String)>, renewed: Renewed, key: Key, instance: String, name: String },
    /// Link to a Repository's check, or its link in the browser (`link.rs`).
    Link(Box<super::link::Task>),
}

/// A Sync under way (`project.sync`): its parameters, the version it made, and once pulled what
/// the pull did.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) struct Syncing {
    params: Value,
    version: Value,
    pulled: Option<Value>,
    /// The remote this Sync brings together with the project, just linked (`git.add_remote`).
    added: Option<Value>,
}

/// A git hosting service TeXCraft recognises by its address, to name it beside the remote: the
/// service a remote is on is a fact about the user's project, not the name of a feature of ours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hosting {
    /// Overleaf's git access (`https://git.overleaf.com/<project id>`), which takes a git
    /// authentication token as the password of the user `git`.
    Overleaf,
}

impl Hosting {
    pub fn id(self) -> &'static str {
        match self {
            Hosting::Overleaf => "overleaf",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Hosting::Overleaf => "Overleaf",
        }
    }

    /// The user name git's basic authentication takes with the service's token.
    pub fn user(self) -> &'static str {
        match self {
            Hosting::Overleaf => "git",
        }
    }
}

/// The host a git address names (`https://user@host/path`, `ssh://git@host:22/path`,
/// `git@host:path`), in lower case; none for one that names none.
pub fn remote_host(url: &str) -> Option<String> {
    let url = url.trim();
    let rest = match url.split_once("://") {
        Some((_, rest)) => rest.split('/').next().unwrap_or_default(),
        // scp-like: user@host:path
        None => url.split_once(':').map(|(h, _)| h).filter(|h| !h.contains('/'))?,
    };
    let host = rest.rsplit_once('@').map_or(rest, |(_, h)| h);
    let host = host.split(':').next().unwrap_or_default().to_ascii_lowercase();
    (!host.is_empty()).then_some(host)
}

/// The hosting service a git address is on, when TeXCraft recognises it.
pub fn hosting(url: &str) -> Option<Hosting> {
    match remote_host(url)?.as_str() {
        "git.overleaf.com" => Some(Hosting::Overleaf),
        _ => None,
    }
}

/// A new project from a template that goes into the repository being made (`project.from_template`
/// with `forge`): written once the repository is made.
pub(crate) struct FromTemplate {
    /// The template's id.
    pub template: String,
    /// The folder (the desktop) or the library's name (the browser) of the project.
    pub folder: String,
    /// The browser: the template's files, which are the repository's first commit.
    pub files: Vec<(String, Vec<u8>)>,
    /// The commit's message.
    pub message: String,
    /// The desktop: the push runs in the background.
    #[cfg(not(target_arch = "wasm32"))]
    pub background: bool,
}

/// What making a repository did.
pub(crate) struct Made {
    created: Created,
    /// The new project to make in it.
    template: Option<FromTemplate>,
    /// The desktop: the push of the history, or why it failed.
    #[cfg(not(target_arch = "wasm32"))]
    pushed: Option<std::result::Result<texcraft_gitwire::Pushed, String>>,
    /// The desktop: the name of the folder's remote set to the repository.
    #[cfg(not(target_arch = "wasm32"))]
    remote: String,
    /// The browser: the link to the first commit.
    linked: Option<Link>,
    branch: String,
}

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            id: "git.remotes",
            label: "Git Remotes",
            menu: &[],
            shortcut: None,
            params: super::no_params,
            enabled: super::always,
            run: remotes,
            changes: false,
        },
        CommandSpec {
            id: "git.set_remote",
            label: "Set a Git Remote",
            menu: &[],
            shortcut: None,
            params: set_remote_schema,
            enabled: has_repository,
            run: set_remote,
            changes: true,
        },
        CommandSpec {
            id: "git.follow_remote",
            label: "Sync with Another Remote",
            menu: &[],
            shortcut: None,
            params: follow_remote_schema,
            enabled: can_follow,
            run: follow_remote,
            changes: true,
        },
        CommandSpec {
            id: "git.push",
            label: "Push",
            menu: &["File"],
            shortcut: None,
            params: transfer_schema,
            enabled: can_transfer,
            run: push,
            changes: true,
        },
        CommandSpec {
            id: "git.pull",
            label: "Pull",
            menu: &["File"],
            shortcut: None,
            params: transfer_schema,
            enabled: can_transfer,
            run: pull,
            changes: true,
        },
        CommandSpec {
            id: "project.sync",
            label: "Sync",
            menu: &["File"],
            shortcut: None,
            params: sync_schema,
            enabled: can_sync,
            run: sync,
            changes: true,
        },
        CommandSpec {
            id: "project.sync_summary",
            label: "What Sync Sends",
            menu: &[],
            shortcut: None,
            params: super::no_params,
            enabled: super::always,
            run: sync_summary,
            changes: false,
        },
        CommandSpec {
            id: "forge.owners",
            label: "Where a Repository Can Be Made",
            menu: &[],
            shortcut: None,
            params: owners_schema,
            enabled: idle,
            run: owners,
            changes: false,
        },
        CommandSpec {
            id: "forge.name_available",
            label: "Whether a Repository Name Is Free",
            menu: &[],
            shortcut: None,
            params: available_schema,
            enabled: idle,
            run: available,
            changes: false,
        },
        CommandSpec {
            id: "forge.create_repository",
            label: "Save Project Online…",
            menu: &["File"],
            shortcut: None,
            params: create_schema,
            enabled: can_create,
            run: create,
            changes: true,
        },
        CommandSpec {
            id: "forge.save_to_github",
            label: "Save Project to GitHub…",
            menu: &["File"],
            shortcut: None,
            params: || create_schema_for(Service::GitHub),
            enabled: |s| can_create_on(s, Service::GitHub),
            run: |s, p| create(s, &with_service(p, Service::GitHub)),
            changes: true,
        },
        CommandSpec {
            id: "forge.save_to_gitea",
            label: "Save Project to a Gitea or Forgejo Server…",
            menu: &["File"],
            shortcut: None,
            params: || create_schema_for(Service::Gitea),
            enabled: |s| can_create_on(s, Service::Gitea),
            run: |s, p| create(s, &with_service(p, Service::Gitea)),
            changes: true,
        },
        CommandSpec {
            id: "forge.save_to_gitlab",
            label: "Save Project to GitLab…",
            menu: &["File"],
            shortcut: None,
            params: || create_schema_for(Service::GitLab),
            enabled: |s| can_create_on(s, Service::GitLab),
            run: |s, p| create(s, &with_service(p, Service::GitLab)),
            changes: true,
        },
    ]
}

const BACKGROUND: &str = "Return at once; the outcome arrives later, in the window's status line. Default: wait for it (not in the browser).";
const TOKEN: &str = "A personal access token for the server (GitLab: the api scope to push, read_api or read_repository to pull; GitHub: a classic token with the repo scope, which reaches every repository one can; a fine-grained one reaches only one owner's); may be left out when one was given, kept (git.credentials) or a sign-in made for the server. Kept for this session only.";

fn set_remote_schema() -> Value {
    json!({"type": "object", "properties": {
        "name": {"type": "string", "description": "The remote's name: origin, most often."},
        "url": {"type": "string", "description": "Its address: https://host/owner/name.git (an SSH address of the same server is reached over HTTPS)."}
    }, "required": ["name", "url"], "additionalProperties": false})
}

fn follow_remote_schema() -> Value {
    json!({"type": "object", "properties": {
        "name": {"type": "string", "description": "The remote Sync, Push and Pull go to from now on: one of git.remotes'."},
        "branch": {"type": "string", "description": "Its branch: by default the one named as the branch checked out, or the only one known there."}
    }, "required": ["name"], "additionalProperties": false})
}

fn transfer_schema() -> Value {
    json!({"type": "object", "properties": {
        "remote": {"type": "string", "description": "The remote: the branch's upstream remote, else origin."},
        "branch": {"type": "string", "description": "The branch on the remote: the upstream's, else the branch checked out."},
        "token": {"type": "string", "description": TOKEN},
        "background": {"type": "boolean", "description": BACKGROUND}
    }, "additionalProperties": false})
}

fn sync_schema() -> Value {
    json!({"type": "object", "properties": {
        "token": {"type": "string", "description": "A token for the remote's server, kept for this session (and in place of the one kept for it, if one is): a personal access token (GitLab, GitHub) or a git authentication token (Overleaf); may be left out when one was given, kept (git.credentials) or a sign-in made for the server."},
        "resolve": {"type": "object", "additionalProperties": {"enum": ["mine", "theirs"]}, "description": "For files in conflict (forge.status lists them after a refused Sync): \"mine\" keeps the project's version, \"theirs\" takes the remote's, by path."},
        "background": {"type": "boolean", "description": BACKGROUND}
    }, "additionalProperties": false})
}

fn owners_schema() -> Value {
    json!({"type": "object", "properties": {
        "service": {"enum": ["gitlab", "github", "gitea"]},
        "instance": {"type": "string", "description": "The server: https://gitlab.com or https://github.com by default, or a server added."},
        "token": {"type": "string", "description": TOKEN},
        "background": {"type": "boolean", "description": BACKGROUND}
    }, "required": ["service"], "additionalProperties": false})
}

fn available_schema() -> Value {
    json!({"type": "object", "properties": {
        "service": {"enum": ["gitlab", "github", "gitea"]},
        "instance": {"type": "string", "description": "The server: https://gitlab.com or https://github.com by default, or a server added."},
        "owner": {"type": "string", "description": "A GitHub organisation or a GitLab group (its path, from forge.owners); the account itself when left out."},
        "name": {"type": "string", "description": "The repository's name."},
        "token": {"type": "string", "description": TOKEN},
        "background": {"type": "boolean", "description": BACKGROUND}
    }, "required": ["service", "name"], "additionalProperties": false})
}

/// The parameters of a repository to make, shared by forge.create_repository and
/// project.from_template's `forge`.
pub(super) fn repository_properties() -> Value {
    json!({
        "service": {"enum": ["gitlab", "github", "gitea"]},
        "instance": {"type": "string", "description": "The server: https://gitlab.com or https://github.com by default, or a server added (for gitea, the first Gitea or Forgejo server added by default)."},
        "owner": {"type": "string", "description": "A GitHub or Gitea organisation or a GitLab group (its path) to make it in, from forge.owners; the account itself when left out."},
        "name": {"type": "string", "description": "The repository's name: letters, digits, '.', '-' and '_'."},
        "visibility": {"enum": ["private", "internal", "public"], "description": "Who sees it: only those given access (private, the default), everyone signed in to the server (internal, GitLab only), or anyone (public)."},
        "private": {"type": "boolean", "description": "Only those given access see it (the default); visibility says more."},
        "description": {"type": "string"},
        "token": {"type": "string", "description": "A personal access token that can make repositories (GitLab: api; GitHub: a classic token with the repo scope; Gitea and Forgejo: write:repository and write:user, with write:organization for an organisation)."}
    })
}

fn create_schema() -> Value {
    let mut properties = repository_properties();
    properties["push"] = json!({"type": "boolean", "description": "Desktop: set it as the folder's origin and push the whole history (the default; changes not committed are committed first). In the browser the files are always its first commit."});
    properties["remote"] = json!({"type": "string", "description": "Desktop: the name of the folder's remote for it (default origin). With another name, a folder that has a remote already keeps it, and follows the new one from then on: Sync goes there."});
    properties["message"] =
        json!({"type": "string", "description": "The message of the commit of changes not committed yet (\"Saved from TeXCraft\" by default)."});
    properties["background"] = json!({"type": "boolean", "description": BACKGROUND});
    json!({"type": "object", "properties": properties, "required": ["service", "name"], "additionalProperties": false})
}

/// forge.create_repository's parameters for one service: the same, without `service`.
fn create_schema_for(_: Service) -> Value {
    let mut schema = create_schema();
    if let Some(props) = schema["properties"].as_object_mut() {
        props.remove("service");
    }
    schema["required"] = json!(["name"]);
    schema
}

/// `p` with `service` set (the menu's Save Project to GitHub… and to GitLab…).
fn with_service(p: &Value, service: Service) -> Value {
    let mut p = if p.is_object() { p.clone() } else { json!({}) };
    p["service"] = json!(service.id());
    p
}

fn idle(s: &Session) -> Result<()> {
    if s.git_task.is_some() {
        return Err("A push, a pull or a new repository is still under way: wait for it to end.".to_owned());
    }
    match s.forge_busy() {
        Some(_) => Err("The forge is still answering the last request: wait for it to end.".to_owned()),
        None => Ok(()),
    }
}

fn has_repository(s: &Session) -> Result<()> {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = s;
        Err("Git's remotes, push and pull are for project folders on the desktop: in the browser, use File › Save Project Online.".to_owned())
    }
    #[cfg(not(target_arch = "wasm32"))]
    match &s.history {
        Some(_) => Ok(()),
        None => Err("The project has no git repository yet: save it in a folder first.".to_owned()),
    }
}

/// Sync's remote can change while nothing is on its way, and not in a live project, whose session
/// goes through its own.
fn can_follow(s: &Session) -> Result<()> {
    has_repository(s)?;
    if s.live_project() {
        return Err("The project is in a live session, which keeps it on its repository.".to_owned());
    }
    idle(s)
}

fn can_transfer(s: &Session) -> Result<()> {
    has_repository(s)?;
    idle(s)
}

impl Session {
    /// Whether the project has a repository elsewhere to share it through: the forge branch it
    /// is linked to, or its folder's remote (Share the Project saves it to a forge first when
    /// not).
    pub fn has_repository_elsewhere(&self) -> bool {
        if self.forge.is_some() {
            return true;
        }
        #[cfg(not(target_arch = "wasm32"))]
        return desktop::has_remote(self);
        #[cfg(target_arch = "wasm32")]
        false
    }
}

/// Sync needs somewhere to sync with: the forge branch the project is linked to, or its folder's
/// remote; and nothing else running.
fn can_sync(s: &Session) -> Result<()> {
    idle(s)?;
    if s.live_shared() {
        return super::live::can_save(s);
    }
    if s.forge.is_some() {
        return Ok(());
    }
    #[cfg(not(target_arch = "wasm32"))]
    if desktop::has_remote(s) {
        return Ok(());
    }
    Err("The project has no remote to sync with: save it to GitLab or GitHub, or give its folder a remote (git.set_remote).".to_owned())
}

/// Sync (`project.sync`): a version of the changes made, the remote's new commits taken in (merged
/// with this project's, files in conflict left to `resolve`), then this project's sent. For a
/// project linked to a forge branch, its changes committed to the branch with a message saying
/// what changed (which takes in the branch's new commits too), or, with none, the branch's new
/// commits taken in.
///
/// A live project's text is everyone's already: its Sync saves it to the repository once for all of
/// them (`live::save`), so that two people who press it make no commits against each other (#260).
fn sync(s: &mut Session, p: &Value) -> Result<Value> {
    if s.live_shared() {
        return super::live::save(s, p, None);
    }
    if let Some(link) = s.forge.clone() {
        let version = super::history::make_version(s, None, false)?;
        let changes = s.forge_changes()?;
        let mut params = json!({});
        for key in ["token", "resolve", "background"] {
            if let Some(v) = p.get(key) {
                params[key] = v.clone();
            }
        }
        let mut result = if changes.is_empty() {
            super::forge::run_pull(s, &params)?
        } else {
            let files = s.forge_files(false)?;
            let before: Vec<(String, String)> = link.files.iter().map(|(p, id)| (p.clone(), id.clone())).collect();
            params["message"] = json!(crate::describe::message(&before, &files, &|_| None));
            super::forge::run_commit(s, &params)?
        };
        // The changes went to the branch: the session's versions are not amended any more.
        s.versions_sent();
        result["sync"] = json!(true);
        result["version"] = version;
        return Ok(result);
    }
    #[cfg(not(target_arch = "wasm32"))]
    return desktop::sync(s, p);
    #[cfg(target_arch = "wasm32")]
    Err("The project has no remote to sync with.".to_owned())
}

/// What a Sync would send and take in (#178), without sending anything: `send`, the changes
/// since the remote branch in the words of a version's message (none: nothing to send); `ahead`
/// and `behind`, the versions to send and to receive as last fetched (a forge branch: none);
/// `left_out`, the folder's files git does not track, which no version holds (#179).
fn sync_summary(s: &mut Session, _: &Value) -> Result<Value> {
    if s.live_shared() {
        let unsaved = s.live_unsaved();
        return Ok(json!({"to": "live", "send": null, "unsaved": unsaved, "ahead": null, "behind": null, "left_out": []}));
    }
    if let Some(link) = s.forge.clone() {
        let files = s.forge_files(false)?;
        let before: Vec<(String, String)> = link.files.iter().map(|(p, id)| (p.clone(), id.clone())).collect();
        let send = crate::describe::message_if_changed(&before, &files, &|_| None);
        return Ok(json!({"to": "forge", "send": send, "ahead": null, "behind": null, "left_out": []}));
    }
    #[cfg(not(target_arch = "wasm32"))]
    return desktop::sync_summary(s);
    #[cfg(target_arch = "wasm32")]
    Err("The project has no remote to sync with.".to_owned())
}

fn can_create(s: &Session) -> Result<()> {
    idle(s)?;
    if s.forge.is_some() {
        return Err("This project is on a forge already: commit to it instead.".to_owned());
    }
    #[cfg(not(target_arch = "wasm32"))]
    if s.library.is_none() && s.dir.is_none() {
        return Err("Save the project in a folder first: its history is what goes to the new repository.".to_owned());
    }
    Ok(())
}

/// [`can_create`], on a forge of `service` the site offers: its public one, or a server.
fn can_create_on(s: &Session, service: Service) -> Result<()> {
    can_create(s)?;
    if s.forge_site().offers_public(service) || s.forge_servers().iter().any(|v| v.service == service) {
        return Ok(());
    }
    if service == Service::Gitea && s.forge_site().user_servers() {
        return Err("Add a Gitea or Forgejo server first: Settings › Accounts › Add a Connection… (forge.check_server, forge.add_server).".to_owned());
    }
    Err(format!("This TeXCraft's site offers no {} server.", service.name()))
}

/// The `service` parameter.
fn service(p: &Value) -> Result<Service> {
    let id = string(p, "service")?;
    Service::parse(id).ok_or_else(|| format!("service: say \"gitlab\", \"github\" or \"gitea\", not {id:?}."))
}

/// The `instance` parameter, or the service's public one (or, when the site does not offer that,
/// or for Gitea, which has none, its first server of `service`): scheme and host, no `/` at the
/// end; refused when the site does not offer it.
fn instance(s: &Session, p: &Value, service: Service) -> Result<String> {
    let instance = instance_given(s, p, service)?;
    s.forge_offered(&instance)?;
    Ok(instance)
}

fn instance_given(s: &Session, p: &Value, service: Service) -> Result<String> {
    match p.get("instance").and_then(Value::as_str).map(str::trim).filter(|i| !i.is_empty()) {
        None if !s.forge_site().offers_public(service) => s
            .forge_servers()
            .into_iter()
            .find(|v| v.service == service)
            .map(|v| v.instance)
            .or_else(|| texcraft_forge::oauth::instance(service).map(str::to_owned))
            .ok_or_else(|| format!("instance: give the {} server's address (https://git.example.org).", service.name())),
        None => texcraft_forge::oauth::instance(service)
            .map(str::to_owned)
            .ok_or_else(|| format!("instance: give the {} server's address (https://git.example.org).", service.name())),
        Some(i) => {
            let i = i.trim_end_matches('/');
            let host =
                i.strip_prefix("https://").or_else(|| i.strip_prefix("http://").filter(|h| h.starts_with("localhost") || h.starts_with("127.0.0.1")));
            match host {
                Some(h) if !h.is_empty() && !h.contains('/') => Ok(i.to_owned()),
                _ => Err(format!("instance: {i} is not a server's address (https://host).")),
            }
        }
    }
}

/// The key for a write: a sign-in that can only read is refused, with the way out.
fn write_key(s: &mut Session, p: &Value, instance: &str, service: Service) -> Result<Key> {
    let key = key_at(s, p, instance, service)?;
    if let Key::Grant(grant, _) = &key
        && !grant.can_commit()
    {
        s.forge_problem = Some(super::forge::Problem::NeedsWrite);
        return Err(format!(
            "TeXCraft's sign-in to {}, made by an earlier version, can only read: this needs permission to write. Sign in again (forge.sign_in), which asks for it, then try again.",
            grant.service.name()
        ));
    }
    Ok(key)
}

/// The key to make a repository with: a sign-in may be able to commit but not to do that.
fn create_key(s: &mut Session, p: &Value, instance: &str, service: Service) -> Result<Key> {
    let key = write_key(s, p, instance, service)?;
    if let Key::Grant(grant, _) = &key
        && !grant.can_create()
    {
        return Err("TeXCraft's sign-in to this server, made by an earlier version, cannot make repositories. Remove TeXCraft on the server, under Settings › Applications › Authorized OAuth2 applications, then sign in again (forge.sign_in).".to_owned());
    }
    Ok(key)
}

fn owners(s: &mut Session, p: &Value) -> Result<Value> {
    let service = service(p)?;
    let instance = instance(s, p, service)?;
    let key = key_at(s, p, &instance, service)?;
    let (connect, sent, clients, slot) = (s.forge_transport.clone(), key.clone(), s.forge_auth_clients(), Renewed::default());
    let (filled, at) = (slot.clone(), instance.clone());
    let make = move || async move {
        let token = sent.token(&*connect(), &clients, &filled).await?;
        Creator::new(connect(), service, &at, token).owners().await
    };
    let started = start(p, make);
    s.keep_renewed(&slot);
    match started.map_err(|e| e.to_string())? {
        Ok(pending) => {
            s.git_task = Some(Task::Owners { pending, renewed: slot, key, instance });
            Ok(json!({"operation": "owners", "started": true}))
        }
        Err(found) => listed_owners(s, found, key, &instance),
    }
}

fn listed_owners(s: &mut Session, owners: Vec<Owner>, key: Key, instance: &str) -> Result<Value> {
    s.keep_key(instance, key);
    let list: Vec<Value> = owners.iter().map(|o| json!({"path": o.path, "personal": o.personal})).collect();
    Ok(json!({"operation": "owners", "instance": instance, "owners": list}))
}

fn available(s: &mut Session, p: &Value) -> Result<Value> {
    let service = service(p)?;
    let instance = instance(s, p, service)?;
    let name = string(p, "name")?.trim().to_owned();
    texcraft_forge::create::check_name(&name).map_err(|e| e.to_string())?;
    let owner = p.get("owner").and_then(Value::as_str).map(str::trim).filter(|o| !o.is_empty()).map(str::to_owned);
    let key = key_at(s, p, &instance, service)?;
    let (connect, sent, clients, slot) = (s.forge_transport.clone(), key.clone(), s.forge_auth_clients(), Renewed::default());
    let (filled, at, asked) = (slot.clone(), instance.clone(), name.clone());
    let make = move || async move {
        let token = sent.token(&*connect(), &clients, &filled).await?;
        Creator::new(connect(), service, &at, token).exists(owner.as_deref(), &asked).await
    };
    let started = start(p, make);
    s.keep_renewed(&slot);
    match started.map_err(|e| e.to_string())? {
        Ok(pending) => {
            s.git_task = Some(Task::Available { pending, renewed: slot, key, instance, name });
            Ok(json!({"operation": "name_available", "started": true}))
        }
        Err(found) => Ok(answered(s, found, key, &instance, &name)),
    }
}

fn answered(s: &mut Session, (taken, project): (bool, String), key: Key, instance: &str, name: &str) -> Value {
    s.keep_key(instance, key);
    json!({"operation": "name_available", "instance": instance, "name": name, "project": project, "available": !taken})
}

/// The `visibility` parameter (or the older `private`): private unless said otherwise.
fn visibility(p: &Value, service: Service) -> Result<Visibility> {
    let v = match p.get("visibility").and_then(Value::as_str) {
        Some(id) => Visibility::parse(id).ok_or_else(|| format!("visibility: say private, internal or public, not {id:?}."))?,
        None if p.get("private").and_then(Value::as_bool) == Some(false) => Visibility::Public,
        None => Visibility::Private,
    };
    if v == Visibility::Internal && service == Service::GitHub {
        return Err("GitHub keeps internal repositories for an enterprise's organisations: choose private or public.".to_owned());
    }
    if v == Visibility::Internal && service == Service::Gitea {
        return Err("Gitea and Forgejo have no internal repositories: choose private or public.".to_owned());
    }
    Ok(v)
}

fn create(s: &mut Session, p: &Value) -> Result<Value> {
    start_create(s, p, None).map(|done| done.unwrap_or_else(|| json!({"operation": "create_repository", "started": true})))
}

/// Checks what a repository to make needs from the session, before anything is made: the name's
/// form, the visibility, a key that can write. For project.from_template's `forge`.
pub(super) fn check_repository(s: &mut Session, p: &Value) -> Result<()> {
    idle(s)?;
    let service = service(p)?;
    let instance = instance(s, p, service)?;
    texcraft_forge::create::check_name(string(p, "name")?.trim()).map_err(|e| e.to_string())?;
    visibility(p, service)?;
    create_key(s, p, &instance, service).map(|_| ())
}

/// Makes the repository `p` describes; then pushes the folder's history to it (the desktop), or
/// commits the files to it (the browser); or, with `template`, makes the new project in it.
/// `Ok(None)` while it runs in the background.
pub(super) fn start_create(s: &mut Session, p: &Value, template: Option<FromTemplate>) -> Result<Option<Value>> {
    let service = service(p)?;
    let instance = instance(s, p, service)?;
    let name = string(p, "name")?.trim().to_owned();
    texcraft_forge::create::check_name(&name).map_err(|e| e.to_string())?;
    let owner = p.get("owner").and_then(Value::as_str).map(str::trim).filter(|o| !o.is_empty()).map(str::to_owned);
    let visibility = visibility(p, service)?;
    let description = p.get("description").and_then(Value::as_str).map(str::to_owned);
    let key = create_key(s, p, &instance, service)?;
    let browser = s.library.is_some();
    let new = NewRepository { owner: None, name, visibility, description, initialize: browser && service == Service::GitHub };
    let (connect, sent, clients, slot) = (s.forge_transport.clone(), key.clone(), s.forge_auth_clients(), Renewed::default());
    let filled = slot.clone();
    let task = match &template {
        Some(t) if browser => Prepared::Browser(t.files.clone()),
        #[cfg(not(target_arch = "wasm32"))]
        Some(_) => Prepared::Later,
        #[cfg(target_arch = "wasm32")]
        Some(_) => return Err("Projects in the browser are not stored in folders.".to_owned()),
        None if browser => Prepared::Browser(s.forge_files(true)?),
        None => prepare_push(s, p, service)?,
    };
    let template_made = template.is_some();
    let message = match &template {
        Some(t) => t.message.clone(),
        None => p.get("message").and_then(Value::as_str).map(str::trim).filter(|m| !m.is_empty()).unwrap_or(SAVE_MESSAGE).to_owned(),
    };
    #[cfg(not(target_arch = "wasm32"))]
    let http = s.git_http.clone();
    let make = move || async move {
        let token = sent.token(&*connect(), &clients, &filled).await?;
        let creator = Creator::new(connect(), service, &instance, token.clone());
        let mut new = new;
        if let Some(path) = owner {
            let owners = creator.owners().await?;
            let found = owners.into_iter().find(|o| o.path.eq_ignore_ascii_case(&path));
            new.owner = Some(found.ok_or_else(|| {
                texcraft_forge::Error::Name(format!("The account cannot make repositories in {path}, or has no such organisation or group."))
            })?);
        }
        let created = creator.create(&new).await?;
        match task {
            Prepared::Browser(files) => {
                let branch = created.default_branch.clone();
                let link = Creator::new(connect(), service, &instance, token).first_commit(&created, &files, &message).await?;
                #[cfg(not(target_arch = "wasm32"))]
                return Ok(Made { created, template, pushed: None, remote: "origin".to_owned(), linked: Some(link), branch });
                #[cfg(target_arch = "wasm32")]
                Ok(Made { created, template, linked: Some(link), branch })
            }
            // The project is written once the repository is made, then pushed.
            #[cfg(not(target_arch = "wasm32"))]
            Prepared::Later => {
                let branch = created.default_branch.clone();
                Ok(Made { created, template, pushed: None, remote: "origin".to_owned(), linked: None, branch })
            }
            #[cfg(not(target_arch = "wasm32"))]
            Prepared::Push { git_dir, head, branch, remote: name } => {
                let pushed = match head {
                    Some(head) => {
                        let remote = texcraft_gitwire::Remote::new(&created.clone_url, Some(credentials(service, &token)));
                        let reference = format!("refs/heads/{branch}");
                        Some(texcraft_gitwire::push(&*http(), &remote, &git_dir, &head, &reference, false).map_err(|e| e.to_string()))
                    }
                    None => None,
                };
                Ok(Made { created, template, pushed, remote: name, linked: None, branch })
            }
            #[cfg(not(target_arch = "wasm32"))]
            Prepared::NoPush { branch, remote } => Ok(Made { created, template, pushed: None, remote, linked: None, branch }),
        }
    };
    let started = start(p, make);
    s.keep_renewed(&slot);
    match started.map_err(|e| s.forge_failed(e))? {
        Ok(pending) => {
            s.git_task = Some(Task::Create { pending, renewed: slot, key, project: template_made });
            Ok(None)
        }
        Err(made) => created(s, made, key),
    }
}

/// What a new repository's thread needs from the session.
enum Prepared {
    /// The browser: the files to commit.
    Browser(Vec<(String, Vec<u8>)>),
    /// The desktop: the repository and the commit to push to `branch`.
    #[cfg(not(target_arch = "wasm32"))]
    Push { git_dir: std::path::PathBuf, head: Option<String>, branch: String, remote: String },
    #[cfg(not(target_arch = "wasm32"))]
    NoPush { branch: String, remote: String },
    /// The desktop's new project: nothing to push until the repository is made.
    #[cfg(not(target_arch = "wasm32"))]
    Later,
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) use desktop::remote_hosting;

#[cfg(target_arch = "wasm32")]
fn prepare_push(_: &mut Session, _: &Value, _: Service) -> Result<Prepared> {
    Err("Save the project first.".to_owned())
}

#[cfg(not(target_arch = "wasm32"))]
fn prepare_push(s: &mut Session, p: &Value, _service: Service) -> Result<Prepared> {
    desktop::prepare_push(s, p)
}

/// The new repository's outcome: on the desktop set as `origin`, the branch following it once
/// pushed; in the browser the project linked to it. For a new project, the project made in it
/// first; `Ok(None)` while its push runs in the background.
fn created(s: &mut Session, mut made: Made, key: Key) -> Result<Option<Value>> {
    s.keep_key(&made.created.address.instance, key);
    if let Some(template) = made.template.take() {
        return super::template::made_on_forge(s, &made, template);
    }
    let Made { created, linked, branch, .. } = &made;
    let mut result = json!({
        "operation": "create_repository",
        "service": created.address.service.id(),
        "instance": created.address.instance,
        "project": created.address.path,
        "web_url": created.web_url,
        "clone_url": created.clone_url,
        "branch": branch,
    });
    if let Some(link) = linked.clone() {
        result["linked"] = json!(true);
        result["commit"] = json!(link.base);
        result["note"] = json!("The files went as one commit: the project's history stays in this browser.");
        link_project(s, link)?;
        return Ok(Some(result));
    }
    #[cfg(not(target_arch = "wasm32"))]
    desktop::created(s, &made, &mut result)?;
    Ok(Some(result))
}

/// A repository's outcome, for a new project: where it is, as a result says it.
pub(super) fn made_json(made: &Made) -> Value {
    let created = &made.created;
    json!({
        "service": created.address.service.id(),
        "instance": created.address.instance,
        "project": created.address.path,
        "web_url": created.web_url,
        "clone_url": created.clone_url,
        "branch": made.branch,
    })
}

/// The browser: the open project linked to the repository's first commit, and saved so.
pub(super) fn link_project(s: &mut Session, link: Link) -> Result<()> {
    s.set_forge(Some(link));
    if let Some(dir) = s.dir.clone() {
        super::project::save_to(s, &dir)?;
    }
    Ok(())
}

/// The browser's link to a new repository's first commit.
pub(super) fn made_link(made: &Made) -> Option<Link> {
    made.linked.clone()
}

/// The desktop: a new project's folder, written once its repository was made, set to push to it
/// (`origin`), its first commit pushed. `Ok(None)` while the push runs in the background.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn push_new_project(s: &mut Session, made: &Made, message: &str, background: bool, mut result: Value) -> Result<Option<Value>> {
    let Prepared::Push { branch, .. } = desktop::prepare_push(s, &json!({"message": message}))? else {
        return Err("The new project has nothing to push.".to_owned());
    };
    desktop::created(s, made, &mut result)?;
    desktop::push_made(s, &json!({"remote": "origin", "branch": branch, "background": background}), result)
}

/// The credentials git over HTTPS takes for a forge's token: GitLab's `oauth2` user (any name
/// works for its personal access tokens), GitHub's `x-access-token`.
#[cfg(not(target_arch = "wasm32"))]
fn credentials(service: Service, token: &texcraft_forge::Token) -> texcraft_gitwire::Credentials {
    let user = match service {
        // Gitea takes any user name with a token (checked on Gitea 1.24).
        Service::GitLab | Service::Gitea => "oauth2",
        Service::GitHub => "x-access-token",
    };
    texcraft_gitwire::Credentials::new(user, token.secret())
}

/// The credentials for a remote at `url` on `service`: the user the address names
/// (`https://git@host/…`), else the recognised hosting service's, else the forge's.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn remote_credentials(url: &str, service: Service, token: &texcraft_forge::Token) -> texcraft_gitwire::Credentials {
    let named = url.split_once("://").and_then(|(_, rest)| rest.split('/').next()).and_then(|h| h.rsplit_once('@')).map(|(u, _)| u);
    let named = named.map(|u| u.split(':').next().unwrap_or(u)).filter(|u| !u.is_empty());
    match (named, hosting(url)) {
        (Some(user), _) => texcraft_gitwire::Credentials::new(user, token.secret()),
        (None, Some(h)) => texcraft_gitwire::Credentials::new(h.user(), token.secret()),
        (None, None) => credentials(service, token),
    }
}

fn remotes(s: &mut Session, _: &Value) -> Result<Value> {
    #[cfg(not(target_arch = "wasm32"))]
    return desktop::remotes(s);
    #[cfg(target_arch = "wasm32")]
    {
        let _ = s;
        Ok(json!({"repository": false, "remotes": [], "why": "In the browser a project has no git repository: Save Project Online links it to one."}))
    }
}

fn set_remote(s: &mut Session, p: &Value) -> Result<Value> {
    #[cfg(not(target_arch = "wasm32"))]
    return desktop::set_remote(s, p);
    #[cfg(target_arch = "wasm32")]
    {
        let _ = p;
        has_repository(s).map(|()| Value::Null)
    }
}

fn follow_remote(s: &mut Session, p: &Value) -> Result<Value> {
    #[cfg(not(target_arch = "wasm32"))]
    return desktop::follow_remote(s, p);
    #[cfg(target_arch = "wasm32")]
    {
        let _ = p;
        has_repository(s).map(|()| Value::Null)
    }
}

fn push(s: &mut Session, p: &Value) -> Result<Value> {
    #[cfg(not(target_arch = "wasm32"))]
    return desktop::push(s, p);
    #[cfg(target_arch = "wasm32")]
    {
        let _ = p;
        has_repository(s).map(|()| Value::Null)
    }
}

fn pull(s: &mut Session, p: &Value) -> Result<Value> {
    #[cfg(not(target_arch = "wasm32"))]
    return desktop::pull(s, p);
    #[cfg(target_arch = "wasm32")]
    {
        let _ = p;
        has_repository(s).map(|()| Value::Null)
    }
}

impl Session {
    /// The push, pull or new repository under way: `git_push`, `git_pull`, `create_repository` or
    /// `owners`.
    pub fn git_busy(&self) -> Option<&'static str> {
        self.git_task.as_ref().map(|t| match t {
            #[cfg(not(target_arch = "wasm32"))]
            Task::Push { sync: Some(_), .. } | Task::Pull { sync: Some(_), .. } => "sync",
            #[cfg(not(target_arch = "wasm32"))]
            Task::Push { made: Some(_), .. } => "new_project",
            #[cfg(not(target_arch = "wasm32"))]
            Task::Push { .. } => "git_push",
            #[cfg(not(target_arch = "wasm32"))]
            Task::Pull { .. } => "git_pull",
            Task::Create { project: true, .. } => "new_project",
            Task::Create { .. } => "create_repository",
            Task::Owners { .. } => "owners",
            Task::Available { .. } => "name_available",
            Task::Link(link) => link.name(),
        })
    }

    /// A new project on a forge under way (`project.from_template` with `forge`): `repository`
    /// while the repository is made, `push` while the project is sent to it.
    pub fn new_project_phase(&self) -> Option<&'static str> {
        match self.git_task.as_ref()? {
            Task::Create { project: true, .. } => Some("repository"),
            #[cfg(not(target_arch = "wasm32"))]
            Task::Push { made: Some(_), .. } => Some("push"),
            _ => None,
        }
    }

    /// The outcome of the push, pull or new repository running in the background, once it has
    /// ended (as [`Session::poll_forge`] gives it).
    pub(crate) fn poll_git(&mut self) -> Option<Result<Value>> {
        if matches!(self.git_task, Some(Task::Link(_))) {
            return super::link::poll(self);
        }
        let ended = match self.git_task.as_mut()? {
            #[cfg(not(target_arch = "wasm32"))]
            Task::Push { pending, .. } => Ended::Pushed(pending.poll()?),
            #[cfg(not(target_arch = "wasm32"))]
            Task::Pull { pending, .. } => Ended::Fetched(pending.poll()?),
            Task::Create { pending, .. } => Ended::Made(pending.poll()?.map(Box::new)),
            Task::Owners { pending, .. } => Ended::Owners(pending.poll()?),
            Task::Available { pending, .. } => Ended::Available(pending.poll()?),
            Task::Link(_) => return None,
        };
        let task = self.git_task.take()?;
        let renewed = match &task {
            #[cfg(not(target_arch = "wasm32"))]
            Task::Push { renewed, .. } | Task::Pull { renewed, .. } => renewed.clone(),
            Task::Create { renewed, .. } | Task::Owners { renewed, .. } | Task::Available { renewed, .. } => renewed.clone(),
            Task::Link(_) => Renewed::default(),
        };
        self.keep_renewed(&renewed);
        Some(match (ended, task) {
            #[cfg(not(target_arch = "wasm32"))]
            (Ended::Pushed(done), Task::Push { remote, branch, kept, made: Some(made), .. }) => {
                let done = done.map_err(|e| e.to_string()).and_then(|d| desktop::settle(self, kept, d));
                desktop::pushed_made(self, &remote, &branch, done, *made)
            }
            #[cfg(not(target_arch = "wasm32"))]
            (Ended::Pushed(done), Task::Push { remote, branch, sync, kept, .. }) => {
                let done = done.map(|d| desktop::settle(self, kept, d));
                let pushed = done.map_err(|e| self.forge_failed(e)).and_then(|pushed| desktop::pushed(self, &remote, &branch, pushed));
                match sync {
                    Some(sync) => pushed.map(|pushed| desktop::synced(*sync, pushed)),
                    None => pushed,
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            (Ended::Fetched(done), Task::Pull { remote, branch, choices, sync, kept, .. }) => {
                let fetched = done
                    .map(|d| desktop::settle(self, kept, d))
                    .map_err(|e| self.forge_failed(e))
                    .and_then(|fetched| desktop::fetched(self, &remote, &branch, fetched, &choices, sync.is_some()));
                match (fetched, sync) {
                    (Ok(pulled), Some(mut sync)) => {
                        sync.pulled = Some(pulled);
                        match desktop::push_for_sync(self, sync) {
                            // The push runs: its end is the Sync's.
                            Ok(None) => return None,
                            Ok(Some(done)) => Ok(done),
                            Err(e) => Err(e),
                        }
                    }
                    (fetched, _) => fetched,
                }
            }
            (Ended::Made(done), Task::Create { key, .. }) => {
                match done.map_err(|e| self.forge_failed(e)).and_then(|made| created(self, *made, key)) {
                    // The new project's push runs: its end is the outcome.
                    Ok(None) => return None,
                    Ok(Some(done)) => Ok(done),
                    Err(e) => Err(e),
                }
            }
            (Ended::Available(done), Task::Available { key, instance, name, .. }) => {
                done.map_err(|e| self.forge_failed(e)).map(|found| answered(self, found, key, &instance, &name))
            }
            (Ended::Owners(done), Task::Owners { key, instance, .. }) => {
                done.map_err(|e| self.forge_failed(e)).and_then(|owners| listed_owners(self, owners, key, &instance))
            }
            _ => Err(texcraft_forge::Error::Stopped.to_string()),
        })
    }
}

/// A background operation's outcome.
enum Ended {
    #[cfg(not(target_arch = "wasm32"))]
    Pushed(texcraft_forge::Result<std::result::Result<texcraft_gitwire::Pushed, String>>),
    #[cfg(not(target_arch = "wasm32"))]
    Fetched(texcraft_forge::Result<std::result::Result<texcraft_gitwire::Fetched, String>>),
    Made(texcraft_forge::Result<Box<Made>>),
    Owners(texcraft_forge::Result<Vec<Owner>>),
    Available(texcraft_forge::Result<(bool, String)>),
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod desktop;
#[cfg(not(target_arch = "wasm32"))]
pub use desktop::{GitHttp, default_http};
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use desktop::{live_backend, live_link};

#[cfg(test)]
mod tests {
    use super::{Hosting, hosting, remote_host};

    #[test]
    fn overleaf_is_recognised_in_each_form_of_its_address() {
        for url in ["https://git.overleaf.com/69cb8d545624606190d85c57", "https://git@git.overleaf.com/69cb8d5456", "https://GIT.OVERLEAF.COM/abc/"] {
            assert_eq!(hosting(url), Some(Hosting::Overleaf), "{url}");
        }
        for url in ["https://github.com/ada/paper.git", "https://overleaf.com.example.org/x", "git@gitlab.com:ada/paper.git", "not an address"] {
            assert_eq!(hosting(url), None, "{url}");
        }
        assert_eq!(remote_host("ssh://git@host.example:2222/ada/paper.git").as_deref(), Some("host.example"));
    }
}
