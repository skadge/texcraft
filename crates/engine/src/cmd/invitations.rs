//! Invitations to work on a GitHub repository, for the account signed in to github.com:
//! `forge.invitations` lists them, `forge.answer_invitation` accepts or declines one. Nothing is
//! ever accepted that was not asked for. GitLab and Gitea add people at once and have none.

use serde_json::{Value, json};
use texcraft_forge::invitations::{self, Invitation};
use texcraft_forge::members::Access;
use texcraft_forge::task::Pending;
use texcraft_forge::{GITHUB_COM, Service};

use super::CommandSpec;
use super::forge::{Renewed, key_at, start};
use crate::{Result, Session};

/// What GitHub was asked.
#[derive(Clone)]
enum Asked {
    List,
    Answer { id: u64, accept: bool },
}

/// A question to GitHub running in the background.
pub(crate) struct Task {
    asked: Asked,
    pending: Pending<Vec<Invitation>>,
    renewed: Renewed,
}

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            id: "forge.invitations",
            label: "GitHub Invitations",
            menu: &[],
            shortcut: None,
            params: list_schema,
            enabled: can_ask,
            run: |s, p| ask(s, p, Asked::List),
            changes: false,
        },
        CommandSpec {
            id: "forge.answer_invitation",
            label: "Answer a GitHub Invitation",
            menu: &[],
            shortcut: None,
            params: answer_schema,
            enabled: can_ask,
            run: answer,
            changes: false,
        },
    ]
}

const BACKGROUND: &str = "Return at once; the outcome arrives later. Default: wait for it (not in the browser).";

fn list_schema() -> Value {
    json!({"type": "object", "properties": {"background": {"type": "boolean", "description": BACKGROUND}}, "additionalProperties": false})
}

fn answer_schema() -> Value {
    json!({"type": "object", "properties": {
        "id": {"type": "integer", "description": "The invitation, as forge.invitations lists it."},
        "accept": {"type": "boolean", "description": "true accepts it: the account can then open the repository. false declines it: only a new invitation gives access."},
        "background": {"type": "boolean", "description": BACKGROUND}
    }, "required": ["id", "accept"], "additionalProperties": false})
}

fn can_ask(s: &Session) -> Result<()> {
    if s.invitations.is_some() {
        return Err("GitHub is still answering about the invitations: wait for it to end.".to_owned());
    }
    s.forge_offered(GITHUB_COM)?;
    if s.forge_reaches(GITHUB_COM, Service::GitHub) { Ok(()) } else { Err("Sign in to GitHub first.".to_owned()) }
}

fn answer(s: &mut Session, p: &Value) -> Result<Value> {
    let id = p.get("id").and_then(Value::as_u64).ok_or("id: an invitation's number, as forge.invitations lists it.")?;
    let accept = p.get("accept").and_then(Value::as_bool).ok_or("accept: true or false.")?;
    ask(s, p, Asked::Answer { id, accept })
}

fn ask(s: &mut Session, p: &Value, asked: Asked) -> Result<Value> {
    let key = key_at(s, p, GITHUB_COM, Service::GitHub)?;
    let (connect, clients, renewed) = (s.forge_transport.clone(), s.forge_auth_clients(), Renewed::default());
    let (filled, what) = (renewed.clone(), asked.clone());
    let make = move || async move {
        let transport = connect();
        let token = key.token(&*transport, &clients, &filled).await?;
        match what {
            Asked::List => invitations::list(&*transport, &token).await,
            Asked::Answer { id, accept } => invitations::answer(&*transport, &token, id, accept).await.map(|()| Vec::new()),
        }
    };
    let started = start(p, make);
    s.keep_renewed(&renewed);
    match started.map_err(|e| said(s, &e))? {
        Ok(pending) => {
            let mut v = named(&asked);
            v["started"] = json!(true);
            s.invitations = Some(Task { asked, pending, renewed });
            Ok(v)
        }
        Err(listed) => Ok(done(&asked, &listed)),
    }
}

fn said(s: &mut Session, e: &texcraft_forge::Error) -> String {
    let said = e.to_string();
    s.note_signed_out(&said, Some(GITHUB_COM));
    said
}

fn named(asked: &Asked) -> Value {
    match asked {
        Asked::List => json!({"operation": "invitations"}),
        Asked::Answer { id, accept } => json!({"operation": "answer_invitation", "id": id, "accept": accept}),
    }
}

fn done(asked: &Asked, listed: &[Invitation]) -> Value {
    let mut v = named(asked);
    if matches!(asked, Asked::List) {
        let one = |i: &Invitation| json!({"id": i.id, "repo": i.repo, "url": i.url(), "by": i.by, "access": if i.access == Access::Write { "edit" } else { "view" }});
        v["invitations"] = listed.iter().map(one).collect();
    }
    v
}

impl Session {
    /// The answer of GitHub to `forge.invitations` or `forge.answer_invitation` in the
    /// background, once it came; why it failed is its `error`.
    pub fn poll_invitations(&mut self) -> Option<Value> {
        let outcome = self.invitations.as_mut()?.pending.poll()?;
        let task = self.invitations.take()?;
        self.keep_renewed(&task.renewed);
        Some(match outcome {
            Ok(listed) => done(&task.asked, &listed),
            Err(e) => {
                let mut v = named(&task.asked);
                v["error"] = json!(said(self, &e));
                v
            }
        })
    }

    /// Whether GitHub is being asked about invitations.
    pub fn invitations_busy(&self) -> bool {
        self.invitations.is_some()
    }
}
