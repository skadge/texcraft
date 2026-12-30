//! Live sessions (docs/collaboration.md §5; first version: one copy hosts over TCP on the local
//! network, the others join it by address), and live projects: a project shared through its
//! repository, whose copies meet there when they are not online together (§5.5).

use serde_json::{Value, json};

use super::{CommandSpec, Result};
use crate::Session;

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            id: "session.start",
            label: "Start a Live Session…",
            menu: &["File"],
            shortcut: None,
            params: start_schema,
            enabled: can_start,
            run: start,
            changes: true,
        },
        CommandSpec {
            id: "session.join",
            label: "Join a Live Session…",
            menu: &["File"],
            shortcut: None,
            params: join_schema,
            enabled: no_session,
            run: join,
            changes: true,
        },
        CommandSpec {
            id: "session.online",
            label: "Go Online with the Live Project",
            menu: &["File"],
            shortcut: None,
            params: online_schema,
            enabled: can_go_online,
            run: online,
            changes: true,
        },
        CommandSpec {
            id: "session.leave",
            label: "Leave the Live Session",
            menu: &["File"],
            shortcut: None,
            params: none_schema,
            enabled: in_session,
            run: leave,
            changes: true,
        },
        CommandSpec {
            id: "session.status",
            label: "Live Session Status",
            menu: &[],
            shortcut: None,
            params: none_schema,
            enabled: super::always,
            run: status,
            changes: false,
        },
        CommandSpec {
            id: "session.say",
            label: "Send a Message to the Session",
            menu: &[],
            shortcut: None,
            params: say_schema,
            enabled: in_session,
            run: say,
            changes: true,
        },
        CommandSpec {
            id: "live.share",
            label: "Share the Project Live",
            menu: &["File"],
            shortcut: None,
            params: token_schema,
            enabled: can_share,
            run: share,
            changes: true,
        },
        CommandSpec {
            id: "live.status",
            label: "Live Project Status",
            menu: &[],
            shortcut: None,
            params: none_schema,
            enabled: super::always,
            run: live_status,
            changes: false,
        },
        CommandSpec {
            id: "live.restore_file",
            label: "Bring Back a Deleted File",
            menu: &[],
            shortcut: None,
            params: lost_schema,
            enabled: has_lost,
            run: restore_file,
            changes: true,
        },
        CommandSpec {
            id: "live.discard_file",
            label: "Let a Deleted File Go",
            menu: &[],
            shortcut: None,
            params: lost_schema,
            enabled: has_lost,
            run: discard_file,
            changes: true,
        },
        CommandSpec {
            id: "live.publish",
            label: "Save to the Repository Now",
            menu: &["File"],
            shortcut: None,
            params: wait_schema,
            enabled: is_live,
            run: publish,
            changes: true,
        },
        CommandSpec {
            id: "live.fetch",
            label: "Get the Others' Work",
            menu: &["File"],
            shortcut: None,
            params: fetch_schema,
            enabled: can_fetch,
            run: fetch,
            changes: true,
        },
        CommandSpec {
            id: "live.invite",
            label: "Invite to the Project…",
            menu: &["File"],
            shortcut: None,
            params: invite_schema,
            enabled: is_live,
            run: invite,
            changes: true,
        },
        CommandSpec {
            id: "live.remove",
            label: "Remove from the Project…",
            menu: &[],
            shortcut: None,
            params: remove_schema,
            enabled: is_live,
            run: remove,
            changes: true,
        },
        CommandSpec {
            id: "live.people",
            label: "Who Takes Part",
            menu: &[],
            shortcut: None,
            params: people_schema,
            enabled: is_live,
            run: people,
            changes: false,
        },
        CommandSpec {
            id: "live.link",
            label: "Copy the Project's Link",
            menu: &[],
            shortcut: None,
            params: none_schema,
            enabled: is_live,
            run: link,
            changes: false,
        },
        CommandSpec {
            id: "live.open_link",
            label: "Open a Project's Link…",
            menu: &["File"],
            shortcut: None,
            params: open_link_schema,
            enabled: super::always,
            run: open_link,
            changes: true,
        },
        CommandSpec {
            id: "session.messages",
            label: "The Session's Messages",
            menu: &[],
            shortcut: None,
            params: none_schema,
            enabled: super::always,
            run: messages,
            changes: false,
        },
    ]
}

fn none_schema() -> Value {
    json!({"type": "object", "properties": {}, "additionalProperties": false})
}

fn start_schema() -> Value {
    json!({"type": "object", "properties": {
        "port": {"type": "integer", "minimum": 0, "maximum": 65535, "description": "The port to listen on; default 7860, 0 for any free one."},
        "name": {"type": "string", "description": "The name the others see, for this session only; default your name, the one comments carry (Settings › General, or the interface command `app.name`)."}
    }, "additionalProperties": false})
}

fn join_schema() -> Value {
    json!({"type": "object", "properties": {
        "address": {"type": "string", "description": "The host's address, `host:port`."},
        "folder": {"type": "string", "description": "An empty or new folder to keep the shared project in. Without one, a live project joins with this copy: what was done here while apart goes to the others."},
        "name": {"type": "string", "description": "The name the others see, for this session only; default your name, the one comments carry (Settings › General, or the interface command `app.name`)."}
    }, "required": ["address"], "additionalProperties": false})
}

fn online_schema() -> Value {
    json!({"type": "object", "properties": {
        "name": {"type": "string", "description": "The name the others see, for this session only; default your name, the one comments carry (Settings › General, or the interface command `app.name`)."},
        "relays": {"type": "array", "items": {"type": "string"}, "description": "The relays to meet on (`wss://…`), instead of the project's."}
    }, "additionalProperties": false})
}

fn wait_schema() -> Value {
    json!({"type": "object", "properties": {
        "wait": {"type": "number", "description": "Seconds to wait for the repository to answer (default 0: the command returns at once, and live.status says how it went)."}
    }, "additionalProperties": false})
}

fn token_schema() -> Value {
    json!({"type": "object", "properties": {
        "token": {"type": "string", "description": "An access token for the project's forge, when not signed in to it; kept for this session."}
    }, "additionalProperties": false})
}

fn fetch_schema() -> Value {
    json!({"type": "object", "properties": {
        "wait": {"type": "number", "description": "Seconds to wait for the repository to answer (default 0)."},
        "token": {"type": "string", "description": "An access token for the project's forge, when not signed in to it: opens a live project that could not be opened without one."}
    }, "additionalProperties": false})
}

fn invite_schema() -> Value {
    json!({"type": "object", "properties": {
        "user": {"type": "string", "description": "Their user name on the project's forge (GitLab: added as a member; GitHub: invited as a collaborator, which they accept on GitHub). Someone who takes part already gets the access given: the way to change it."},
        "access": {"type": "string", "enum": ["edit", "view"], "description": "Can Edit (default: GitLab's Developer, GitHub's push) or Can View (GitLab's Reporter, GitHub's pull: they watch, and edit nothing)."},
        "wait": {"type": "number", "description": "Seconds to wait for the forge to answer (default 0: live.people says how it went: its `invited` has `done`, with `accept` when they accept an invitation on the forge first, or `error`, with `noUser` when the forge has no such user). Waited for, a refusal is an error (\"No user … on GitLab.\")."}
    }, "required": ["user"], "additionalProperties": false})
}

fn remove_schema() -> Value {
    json!({"type": "object", "properties": {
        "user": {"type": "string", "description": "Their user name on the project's forge: their access is taken away there, and the project moves to a new room key. They keep the copy they already had."},
        "wait": {"type": "number", "description": "Seconds to wait for the forge to answer (default 0)."}
    }, "required": ["user"], "additionalProperties": false})
}

fn people_schema() -> Value {
    json!({"type": "object", "properties": {
        "search": {"type": "string", "description": "Find the forge's users whose name has these letters, to invite; `previous` (people remembered from this forge's other projects, not in this one) is narrowed to them too, as is `elsewhere` (people known on other forges only, with their `handles` there: ask for their user name on this one)."},
        "refresh": {"type": "boolean", "description": "Ask the forge again (default true); false answers with what was last known."},
        "wait": {"type": "number", "description": "Seconds to wait for the forge to answer (default 0: the answer has what was known)."}
    }, "additionalProperties": false})
}

fn open_link_schema() -> Value {
    json!({"type": "object", "properties": {
        "link": {"type": "string", "description": "A project's link (texcraft://join#repo=…&branch=…), as live.link gives it."},
        "folder": {"type": "string", "description": "The whole path of a new folder to keep the project in. Without one (always in the browser), the project opens from its forge through its web API."},
        "background": {"type": "boolean", "description": "Clone in the background (the window does; project.cancel_clone stops it)."},
        "token": {"type": "string", "description": "An access token for the forge, when not signed in to it."},
        "open": {"type": "boolean", "description": "Open the project once it is cloned (default: true)."}
    }, "required": ["link"], "additionalProperties": false})
}

fn say_schema() -> Value {
    json!({"type": "object", "properties": {"text": {"type": "string"}}, "required": ["text"], "additionalProperties": false})
}

fn no_session(s: &Session) -> Result<()> {
    if s.live_role().is_some() { Err("A live session is already running.".to_owned()) } else { Ok(()) }
}

fn can_start(s: &Session) -> Result<()> {
    no_session(s)?;
    if s.project().is_empty() { Err("Open a project to share first.".to_owned()) } else { Ok(()) }
}

fn in_session(s: &Session) -> Result<()> {
    if s.live_role().is_some() { Ok(()) } else { Err("There is no live session.".to_owned()) }
}

fn name(s: &Session, p: &Value) -> String {
    p.get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(str::to_owned)
        .or_else(|| s.author().map(|a| a.name.clone()))
        .unwrap_or_else(|| "Guest".to_owned())
}

#[cfg(not(target_arch = "wasm32"))]
fn start(s: &mut Session, p: &Value) -> Result<Value> {
    if s.roots().is_some() {
        return Err("Live sessions are not available to agents: they open a network port.".to_owned());
    }
    let port = match p.get("port").and_then(Value::as_u64) {
        Some(port) => u16::try_from(port).map_err(|_| format!("{port} is not a port"))?,
        None => 7860,
    };
    let waker = s.live_waker();
    let link = texcraft_collab::net::Link::host(port, waker).map_err(|e| format!("Cannot listen on port {port}: {e}"))?;
    let port = texcraft_collab::Transport::port(&link).unwrap_or(port);
    let name = name(s, p);
    s.live_host(Box::new(link), &name)?;
    Ok(json!({"port": port, "addresses": addresses(port)}))
}

#[cfg(target_arch = "wasm32")]
fn start(_: &mut Session, _: &Value) -> Result<Value> {
    Err("Live sessions are not available in the browser yet.".to_owned())
}

/// Where others on the local network can reach this copy: its address on the network the
/// default route leaves through (found without sending anything), and the loopback address.
#[cfg(not(target_arch = "wasm32"))]
fn addresses(port: u16) -> Vec<String> {
    let mut out = Vec::new();
    // Connecting a UDP socket sends nothing; it only picks the interface a packet would use.
    if let Ok(socket) = std::net::UdpSocket::bind(("0.0.0.0", 0))
        && socket.connect(("192.0.2.1", 9)).is_ok()
        && let Ok(local) = socket.local_addr()
        && !local.ip().is_unspecified()
    {
        out.push(format!("{}:{port}", local.ip()));
    }
    out.push(format!("127.0.0.1:{port}"));
    out
}

#[cfg(not(target_arch = "wasm32"))]
fn join(s: &mut Session, p: &Value) -> Result<Value> {
    if s.roots().is_some() {
        return Err("Live sessions are not available to agents: they open a network connection.".to_owned());
    }
    let address = super::string(p, "address")?.trim().to_owned();
    let folder = p.get("folder").and_then(Value::as_str).map(str::trim).filter(|f| !f.is_empty()).map(std::path::PathBuf::from);
    if folder.is_none() && !s.live_project() {
        return Err("Choose an empty or new folder for the shared project (this project is not live here).".to_owned());
    }
    let waker = s.live_waker();
    let link = texcraft_collab::net::Link::join(&address, waker).map_err(|e| format!("Cannot reach {address}: {e}"))?;
    let name = name(s, p);
    match folder {
        Some(folder) => s.live_join(Box::new(link), &address, folder, &name)?,
        None => s.live_join_here(Box::new(link), &address, &name)?,
    }
    Ok(json!({}))
}

#[cfg(target_arch = "wasm32")]
fn join(_: &mut Session, _: &Value) -> Result<Value> {
    Err("Live sessions are not available in the browser yet.".to_owned())
}

fn leave(s: &mut Session, _: &Value) -> Result<Value> {
    s.live_leave();
    Ok(json!({}))
}

fn status(s: &mut Session, _: &Value) -> Result<Value> {
    Ok(s.live_status_json())
}

fn say(s: &mut Session, p: &Value) -> Result<Value> {
    s.live_say(super::string(p, "text")?)?;
    Ok(json!({}))
}

fn messages(s: &mut Session, _: &Value) -> Result<Value> {
    let list: Vec<Value> =
        s.live_messages().iter().map(|m| json!({"from": m.name, "peer": m.peer.to_string(), "time": m.time, "text": m.text})).collect();
    Ok(json!({"messages": list}))
}

fn can_go_online(s: &Session) -> Result<()> {
    no_session(s)?;
    is_live(s)
}

/// Meets the live project's other copies through its relays (docs/collaboration.md §5.2); in the
/// browser too, through its WebSocket.
fn online(s: &mut Session, p: &Value) -> Result<Value> {
    if s.roots().is_some() {
        return Err("Live sessions are not available to agents: they open a network connection.".to_owned());
    }
    let relays: Vec<String> = match p.get("relays").and_then(Value::as_array) {
        Some(list) => list.iter().filter_map(Value::as_str).map(str::to_owned).collect(),
        None => s.live_relays(),
    };
    let room = s.live_room().ok_or("The project is not live: share it live first (File › Share the Project Live).")?;
    let link = s.live_connect(&relays, &room)?;
    let name = name(s, p);
    s.live_go_online(link, relays.clone(), &name)?;
    Ok(json!({"relays": relays}))
}

fn lost_schema() -> Value {
    json!({"type": "object", "properties": {
        "id": {"type": "string", "description": "The file's id, as `live.status` (or `session.status`) lists it under `lost`: text files deleted while someone else typed in them, with that text."}
    }, "required": ["id"], "additionalProperties": false})
}

/// Whether there are deleted files to bring back, and this copy may.
fn has_lost(s: &Session) -> Result<()> {
    if s.live_lost().is_empty() {
        return Err("No file was deleted while someone typed in it.".to_owned());
    }
    can_save(s)
}

fn restore_file(s: &mut Session, p: &Value) -> Result<Value> {
    let path = s.live_restore(super::string(p, "id")?)?;
    super::file_show(s, &path);
    Ok(json!({"path": path.as_str()}))
}

fn discard_file(s: &mut Session, p: &Value) -> Result<Value> {
    s.live_discard(super::string(p, "id")?)?;
    Ok(json!({}))
}

fn is_live(s: &Session) -> Result<()> {
    if s.live_project() { Ok(()) } else { Err("The project is not live: share it live first (File › Share the Project Live).".to_owned()) }
}

fn can_fetch(s: &Session) -> Result<()> {
    if s.live_project() || s.history.is_some() { Ok(()) } else { is_live(s) }
}

fn can_share(s: &Session) -> Result<()> {
    if s.live_project() {
        return Err("The project is live already.".to_owned());
    }
    if s.dir().is_none() && s.forge().is_none() {
        return Err("Save the project to GitLab or GitHub first: a live project is shared through its repository.".to_owned());
    }
    if let Some(host) = s.live_unsupported() {
        return Err(format!(
            "{} keeps a single branch of a project, and a live project needs a second one: save the project to GitLab or GitHub to share it live.",
            host.name()
        ));
    }
    // Sharing makes this person the project's first member, by their name and key (#107).
    if s.author().is_none_or(|a| a.key.is_empty() || a.name.trim().is_empty()) {
        return Err("Choose your name first (Settings › General).".to_owned());
    }
    Ok(())
}

fn share(s: &mut Session, p: &Value) -> Result<Value> {
    if s.roots().is_some() {
        return Err("Sharing live is not available to agents: it writes to the project's repository on its forge.".to_owned());
    }
    // A project linked to a forge branch (opened from it, the browser's): through its web API.
    if let Some((backend, renewed)) = s.live_forge_backend(p, None)? {
        s.live_share_with(backend)?;
        s.live_keep_renewed(renewed);
        return Ok(json!({"started": true}));
    }
    share_from_folder(s, p)
}

#[cfg(not(target_arch = "wasm32"))]
fn share_from_folder(s: &mut Session, p: &Value) -> Result<Value> {
    let (backend, renewed) = super::git::live_backend(s, p)?;
    s.live_share_with(Box::new(backend))?;
    s.live_keep_renewed(renewed);
    Ok(json!({"started": true}))
}

#[cfg(target_arch = "wasm32")]
fn share_from_folder(_: &mut Session, _: &Value) -> Result<Value> {
    Err("Save the project to GitLab or GitHub first: a live project is shared through its repository.".to_owned())
}

fn live_status(s: &mut Session, _: &Value) -> Result<Value> {
    s.repo_step();
    let mut v = s.live_repo_json();
    if s.live_project() {
        v["unsaved"] = json!(s.live_unsaved());
        let nearby: Vec<Value> = s.live_nearby().iter().map(|f| json!({"name": f.name, "address": f.address})).collect();
        v["nearby"] = json!(nearby);
    }
    Ok(v)
}

fn waited(s: &mut Session, p: &Value) -> Value {
    let seconds = p.get("wait").and_then(Value::as_f64).unwrap_or(0.0).clamp(0.0, 300.0);
    let done = if seconds > 0.0 { s.live_repo_wait(seconds) } else { false };
    let mut v = s.live_repo_json();
    v["done"] = json!(done);
    v
}

fn publish(s: &mut Session, p: &Value) -> Result<Value> {
    sign_in_again(s, p)?;
    s.live_save_now(None)?;
    let seconds = p.get("wait").and_then(Value::as_f64).unwrap_or(0.0).clamp(0.0, 300.0);
    let saved = seconds > 0.0 && s.live_wait_saved(seconds);
    let mut v = s.live_repo_json();
    v["done"] = json!(saved);
    Ok(v)
}

/// Whether this copy can have the live project saved to its repository.
pub(super) fn can_save(s: &Session) -> Result<()> {
    if s.live_watching() { Err("You may watch this project but not edit it.".to_owned()) } else { Ok(()) }
}

/// How long a Sync that is waited for (not `background`) gives the repository, in seconds.
const SAVE_PATIENCE: f64 = 60.0;

/// Sync, in a live project: what everyone wrote saved to its repository, in one commit named
/// `message` (or after who took part), with what was committed outside TeXCraft taken in. In a
/// session one copy saves for all: it is asked. Waits for it unless `background`.
pub(super) fn save(s: &mut Session, p: &Value, message: Option<String>) -> Result<Value> {
    sign_in_again(s, p)?;
    if let Some(dir) = s.dir().cloned().filter(|_| s.is_dirty()) {
        super::project::write_to(s, &dir)?;
    }
    s.live_save_now(message)?;
    s.mark_versioned();
    let asked = s.live_save_asked();
    if super::forge::background(p) {
        return Ok(json!({"live": true, "started": false, "asked": asked, "saved": false}));
    }
    let saved = s.live_wait_saved(SAVE_PATIENCE);
    if let Some(e) = s.live_repo_status().and_then(|r| r.error.clone()) {
        return Err(e);
    }
    if !saved {
        return Err("The project is not saved to its repository yet: it will be as soon as it can be reached. Your work is kept here.".to_owned());
    }
    Ok(json!({"live": true, "started": false, "asked": asked, "saved": true, "conflicts": s.live_conflicts()}))
}

fn fetch(s: &mut Session, p: &Value) -> Result<Value> {
    if !s.live_project() && s.forge().is_some() {
        s.live_probe_forge(false);
        return Ok(waited(s, p));
    }
    #[cfg(not(target_arch = "wasm32"))]
    if !s.live_project() {
        let opened = open_if_live(s, p).ok_or("The project is not live: share it live first (File › Share the Project Live).")?;
        if let Some(e) = opened.get("error").and_then(Value::as_str) {
            return Err(e.to_owned());
        }
    }
    sign_in_again(s, p)?;
    s.live_fetch();
    Ok(waited(s, p))
}

/// A token given, or a repository that did not answer: its next call goes with the sign-in there
/// is now.
pub(super) fn sign_in_again(s: &mut Session, p: &Value) -> Result<()> {
    let given = p.get("token").and_then(Value::as_str).is_some_and(|t| !t.trim().is_empty());
    if !given && !s.live_failing() {
        return Ok(());
    }
    match s.live_sign_in_again(p) {
        Err(e) if given => Err(e),
        _ => Ok(()),
    }
}

impl Session {
    /// The hosting service the project's folder syncs with, when a project cannot be shared live
    /// through it: Overleaf's git access refuses every branch but its own (#280).
    pub fn live_unsupported(&self) -> Option<super::git::Hosting> {
        #[cfg(not(target_arch = "wasm32"))]
        return if self.forge.is_some() { None } else { super::git::remote_hosting(self) };
        #[cfg(target_arch = "wasm32")]
        None
    }

    /// The live project's repository is talked to with the sign-in there is now, or the token `p`
    /// gives.
    pub(crate) fn live_sign_in_again(&mut self, p: &Value) -> Result<()> {
        if let Some((backend, renewed)) = self.live_forge_backend(p, None)? {
            self.live_replace_backend(backend, renewed);
            return Ok(());
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let (backend, renewed) = super::git::live_backend(self, p)?;
            self.live_replace_backend(Box::new(backend), renewed);
        }
        Ok(())
    }
}

/// The commit of the live branch in the clone, as last fetched from the remote it follows.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn live_branch(h: &texcraft_history::History) -> std::result::Result<Option<String>, String> {
    let remote = h.upstream()?.map_or_else(|| "origin".to_owned(), |(r, _)| r);
    h.ref_id(&format!("refs/remotes/{remote}/{}", texcraft_collab::git::LIVE_BRANCH))
}

/// Opening a project: it is live when its clone has the live branch, as last fetched (no network
/// here; the backend is read in the background). What to add to the answer, if anything.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn open_if_live(s: &mut Session, p: &Value) -> Option<Value> {
    if s.roots().is_some() {
        return None;
    }
    let h = s.history.as_ref()?;
    live_branch(h).ok().flatten()?;
    let opened = super::git::live_backend(s, p).and_then(|(backend, renewed)| {
        let live = s.live_open_with(Box::new(backend))?;
        s.live_keep_renewed(renewed);
        Ok(live)
    });
    Some(match opened {
        Ok(live) => json!({"live": live}),
        Err(e) => json!({"live": false, "error": e}),
    })
}

fn invite(s: &mut Session, p: &Value) -> Result<Value> {
    let access = match p.get("access").and_then(Value::as_str).unwrap_or("edit") {
        "edit" => texcraft_collab::Access::Write,
        "view" => texcraft_collab::Access::Read,
        other => return Err(format!("Give the access as edit or view, not {other}.")),
    };
    s.live_invite(super::string(p, "user")?, access)?;
    let mut v = waited(s, p);
    // Waited for, and refused (no such user on the forge, …): an error, as the panel says it.
    if v["done"] == json!(true)
        && let Some(failed) = s.live_invited().filter(|i| i.failed())
    {
        return Err(failed.message());
    }
    v["people"] = s.live_people_json(None);
    if let Ok(link) = project_link(s) {
        v["link"] = json!(link);
    }
    Ok(v)
}

fn remove(s: &mut Session, p: &Value) -> Result<Value> {
    s.live_remove(super::string(p, "user")?)?;
    let mut v = waited(s, p);
    v["people"] = s.live_people_json(None);
    Ok(v)
}

fn people(s: &mut Session, p: &Value) -> Result<Value> {
    let search = p.get("search").and_then(Value::as_str);
    if search.is_some() || p.get("refresh").and_then(Value::as_bool).unwrap_or(true) {
        s.live_ask_people(search);
    }
    let _ = waited(s, p);
    Ok(s.live_people_json(search))
}

fn link(s: &mut Session, _: &Value) -> Result<Value> {
    Ok(json!({"link": project_link(s)?}))
}

/// The project's link: from its forge link (a project opened from a forge, the browser's), or
/// its folder's remote.
fn project_link(s: &Session) -> Result<String> {
    if let Some(link) = s.forge() {
        let made = make_link(&link.address.web_url(), &link.branch);
        // In the browser, the page's own address with the same fragment: it opens in a browser.
        return Ok(match (cfg!(target_arch = "wasm32"), s.web_page(), made.split_once('#')) {
            (true, Some(page), Some((_, fragment))) => format!("{page}#{fragment}"),
            _ => made,
        });
    }
    #[cfg(not(target_arch = "wasm32"))]
    return super::git::live_link(s);
    #[cfg(target_arch = "wasm32")]
    Err("This project is on no forge: save it to GitLab or GitHub first.".to_owned())
}

/// A project's link: where its repository is, and its branch. It holds no secret: without
/// access to the repository it opens nothing (docs/collaboration.md §5.3).
pub fn make_link(repo: &str, branch: &str) -> String {
    format!("texcraft://join#repo={}&branch={}", texcraft_forge::encode(repo), texcraft_forge::encode(branch))
}

/// The repository and branch a project's link names.
pub fn read_link(link: &str) -> Result<(String, Option<String>)> {
    let bad = || "This is not a TeXCraft project link (texcraft://join#repo=…).".to_owned();
    let fragment = link.trim().split_once('#').map(|(_, f)| f).ok_or_else(bad)?;
    let mut repo = None;
    let mut branch = None;
    for (k, v) in fragment.split('&').filter_map(|kv| kv.split_once('=')) {
        let v = percent_decode(v);
        match k {
            "repo" => repo = Some(v),
            "branch" => branch = Some(v).filter(|b| !b.is_empty()),
            _ => {}
        }
    }
    let repo = repo.filter(|r| r.starts_with("https://")).ok_or_else(bad)?;
    Ok((repo, branch))
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(h) = s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(h);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// In the browser (or with no folder given): the project opened from its forge through the API,
/// then joined when it is live there.
fn open_link_from_forge(s: &mut Session, p: &Value, repo: &str, branch: Option<String>) -> Result<Value> {
    let mut params = json!({"url": repo});
    if let Some(b) = branch {
        params["branch"] = json!(b);
    }
    for key in ["background", "token", "remember"] {
        if let Some(v) = p.get(key) {
            params[key] = v.clone();
        }
    }
    s.live_open_asked = true;
    let opened = s.execute("forge.open", &params);
    if opened.is_err() {
        s.live_open_asked = false;
    }
    opened.map_err(|e| format!("{e} If the project is private, ask its owner to add you on its forge, with your user name there."))
}

fn open_link(s: &mut Session, p: &Value) -> Result<Value> {
    let (repo, branch) = read_link(super::string(p, "link")?)?;
    if cfg!(target_arch = "wasm32") || p.get("folder").and_then(Value::as_str).is_none_or(|f| f.trim().is_empty()) {
        return open_link_from_forge(s, p, &repo, branch);
    }
    let mut params = json!({"url": repo, "folder": super::string(p, "folder")?});
    if let Some(b) = branch {
        params["branch"] = json!(b);
    }
    for key in ["background", "token", "open"] {
        if let Some(v) = p.get(key) {
            params[key] = v.clone();
        }
    }
    s.execute("project.clone", &params)
        .map_err(|e| format!("{e} If the project is private, ask its owner to add you on its forge, with your user name there."))
}

/// The repository's name a project's link names (for its new folder), when it reads as one.
pub fn link_name(link: &str) -> Option<String> {
    let (repo, _) = read_link(link).ok()?;
    let last = repo.trim_end_matches('/').rsplit('/').next()?;
    let name = last.strip_suffix(".git").unwrap_or(last);
    (!name.is_empty()).then(|| name.to_owned())
}
