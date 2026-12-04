//! Live sessions (docs/collaboration.md §5; first version: one copy hosts over TCP on the local
//! network, the others join it by address).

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
        "name": {"type": "string", "description": "The name the others see; default the name comments carry."}
    }, "additionalProperties": false})
}

fn join_schema() -> Value {
    json!({"type": "object", "properties": {
        "address": {"type": "string", "description": "The host's address, `host:port`."},
        "folder": {"type": "string", "description": "An empty or new folder to keep the shared project in."},
        "name": {"type": "string", "description": "The name the others see; default the name comments carry."}
    }, "required": ["address", "folder"], "additionalProperties": false})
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

#[cfg(not(target_arch = "wasm32"))]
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
    let folder = std::path::PathBuf::from(super::string(p, "folder")?);
    let waker = s.live_waker();
    let link = texcraft_collab::net::Link::join(&address, waker).map_err(|e| format!("Cannot reach {address}: {e}"))?;
    let name = name(s, p);
    s.live_join(Box::new(link), &address, folder, &name)?;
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
