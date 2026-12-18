//! Who commits are made by (#205): the name and email a version carries.
//!
//! Each of the two comes from the first place that has it:
//! 1. the project's repository's own configuration (`user.name`, `user.email` in its `.git/config`),
//!    as git itself would use them;
//! 2. TeXCraft's (`git.set_identity`, kept with the preferences): for the name, without one of its
//!    own, the name comments carry;
//! 3. git's configuration for the user (`~/.gitconfig` and the like);
//! 4. none: a commit is then refused with [`EMAIL_NEEDED`] when the session asks for an email
//!    ([`Session::set_asks_for_email`], the window, which then asks the user), else made without
//!    one (agents, the command line), as git's own `user.email` would be blank. The name falls
//!    back to "TeXCraft".
//!
//! - `git.identity`: the name and email commits carry, where each comes from, and each place's.
//! - `git.set_identity`: TeXCraft's name and email.

use serde_json::{Value, json};
use texcraft_history::{Configured, Person};

use super::{CommandSpec, always};
use crate::{Result, Session};

/// The error of a commit refused for want of an email (see the module's documentation): the
/// window asks for one when an operation fails with it.
pub const EMAIL_NEEDED: &str = "A version needs your email, which git commits carry with your name: give it in Settings › Review.";

/// Whether `error`, a command's, is a commit refused for want of an email.
pub fn needs_email(error: &str) -> bool {
    error.contains(EMAIL_NEEDED)
}

/// TeXCraft's own name and email for commits (`git.set_identity`), kept with the preferences.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct GitIdentity {
    /// Empty: the name comments carry.
    pub name: String,
    /// Empty: none given.
    pub email: String,
}

/// Where a name or an email commits carry comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum From {
    /// The project's repository's own configuration.
    Repository,
    /// TeXCraft's settings.
    TeXCraft,
    /// The name comments carry.
    Comments,
    /// Git's configuration for the user.
    Git,
    /// None anywhere: "TeXCraft" for the name.
    Default,
}

impl From {
    pub fn as_str(self) -> &'static str {
        match self {
            From::Repository => "repository",
            From::TeXCraft => "texcraft",
            From::Comments => "comments",
            From::Git => "git",
            From::Default => "default",
        }
    }
}

/// The name and email commits carry now, with where each comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    pub name: (String, From),
    pub email: Option<(String, From)>,
    /// What each place has.
    pub repository: Configured,
    pub git: Configured,
}

fn blank_none(s: &str) -> Option<String> {
    let s = s.trim();
    (!s.is_empty()).then(|| s.to_owned())
}

/// The name and email commits carry in session `s` now.
pub fn resolve(s: &mut Session) -> Resolved {
    let repository = s.history.as_ref().map(texcraft_history::History::configured).unwrap_or_default();
    let git = s.git_globals.get_or_insert_with(texcraft_history::global_configured).clone();
    let own = &s.settings.git_identity;
    let name = repository
        .name
        .clone()
        .map(|n| (n, From::Repository))
        .or_else(|| blank_none(&own.name).map(|n| (n, From::TeXCraft)))
        .or_else(|| s.author.as_ref().and_then(|a| blank_none(&a.name)).map(|n| (n, From::Comments)))
        .or_else(|| git.name.clone().map(|n| (n, From::Git)))
        .unwrap_or_else(|| ("TeXCraft".to_owned(), From::Default));
    let email = repository
        .email
        .clone()
        .map(|e| (e, From::Repository))
        .or_else(|| blank_none(&own.email).map(|e| (e, From::TeXCraft)))
        .or_else(|| git.email.clone().map(|e| (e, From::Git)));
    Resolved { name, email, repository, git }
}

/// Who a commit of session `s` is made by; refused with [`EMAIL_NEEDED`] when no email is known
/// and the session asks for one.
pub(crate) fn committer(s: &mut Session) -> Result<Person> {
    let resolved = resolve(s);
    match resolved.email {
        Some((email, _)) => Ok(Person::new(resolved.name.0, email)),
        None if s.asks_for_email => Err(EMAIL_NEEDED.to_owned()),
        None => Ok(Person::new(resolved.name.0, "")),
    }
}

/// Who a commit of session `s` is made by, without an email when none is known: for the
/// versions TeXCraft makes along the way of another operation, which has no moment to ask.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn committer_or_none(s: &mut Session) -> Person {
    let resolved = resolve(s);
    Person::new(resolved.name.0, resolved.email.map(|e| e.0).unwrap_or_default())
}

/// An email as git can carry it: something@somewhere, without spaces or angle brackets.
pub fn check_email(email: &str) -> Result<()> {
    let ok = email.split_once('@').is_some_and(|(user, host)| !user.is_empty() && !host.is_empty())
        && !email.chars().any(|c| c.is_whitespace() || c == '<' || c == '>');
    if ok { Ok(()) } else { Err(format!("{email} is not an email address: it reads as name@example.org.")) }
}

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            id: "git.identity",
            label: "Your Name and Email in Versions",
            menu: &[],
            shortcut: None,
            params: super::no_params,
            enabled: always,
            run: identity,
            changes: false,
        },
        CommandSpec {
            id: "git.set_identity",
            label: "Set Your Name and Email",
            menu: &[],
            shortcut: None,
            params: set_schema,
            enabled: always,
            run: set_identity,
            changes: true,
        },
    ]
}

fn set_schema() -> Value {
    json!({"type": "object", "description": "Sets the name and email TeXCraft's versions (git commits) carry, kept with the preferences. A project whose repository's own configuration sets `user.name` or `user.email` keeps those. Without either here, git's configuration for the user (~/.gitconfig) gives them; the name falls back to the name comments carry.",
        "properties": {
        "name": {"type": "string", "description": "The name; empty: the name comments carry."},
        "email": {"type": "string", "description": "The email (name@example.org); empty: none of TeXCraft's own."}
    }, "additionalProperties": false})
}

fn both(c: &Configured) -> Value {
    json!({"name": c.name, "email": c.email})
}

/// `git.identity`.
fn identity(s: &mut Session, _: &Value) -> Result<Value> {
    let r = resolve(s);
    let own = &s.settings.git_identity;
    Ok(json!({
        "name": r.name.0,
        "name_from": r.name.1.as_str(),
        "email": r.email.as_ref().map(|e| &e.0),
        "email_from": r.email.as_ref().map(|e| e.1.as_str()),
        "texcraft": {"name": own.name, "email": own.email},
        "repository": both(&r.repository),
        "git": both(&r.git),
    }))
}

/// `git.set_identity`.
fn set_identity(s: &mut Session, p: &Value) -> Result<Value> {
    let name = p.get("name").and_then(Value::as_str).map(str::trim);
    let email = p.get("email").and_then(Value::as_str).map(str::trim);
    if name.is_none() && email.is_none() {
        return Err("Give a `name`, an `email`, or both.".to_owned());
    }
    if let Some(email) = email.filter(|e| !e.is_empty()) {
        check_email(email)?;
    }
    if name.is_some_and(|n| n.chars().any(|c| c == '<' || c == '>' || c == '\n')) {
        return Err("A name in git cannot hold angle brackets or line breaks.".to_owned());
    }
    if let Some(name) = name {
        s.settings.git_identity.name = name.to_owned();
    }
    if let Some(email) = email {
        s.settings.git_identity.email = email.to_owned();
    }
    identity(s, &json!({}))
}
