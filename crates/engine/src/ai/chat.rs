//! The AI chat (issue #60): a conversation with the connected model about the open file, the whole
//! project or a selection, in which the model can propose changes.
//!
//! Each message sends the conversation so far (its last turns, at most [`MAX_HISTORY_CHARS`]),
//! the person's message, and the open file or every text file of the project with numbered lines;
//! with a selection, the selection too, so "this" in the message means it. The answer's `path:line`
//! places become links ([`super::links`]). A change the model proposes, as a block
//!
//! ```text
//! <<<CHANGE main.tex
//! the exact text to replace
//! =====
//! the text to put in its place
//! CHANGE>>>
//! ```
//!
//! becomes a suggested change by "AI (<model>)" on the first place that text is found (at or
//! after the selection's start), never an edit: the person applies it (`review.accept`, one
//! undoable edit) or dismisses it (`review.reject`). A change whose text is not in the file, or
//! that drops or alters a label, reference, citation or formula, is not offered, and why is said.
//!
//! The conversation is kept in the session, in memory, for the project it was held about: never
//! in the document, the project's folder or the preferences. Another project starts a new one.

use std::path::PathBuf;

use craft_ai_core::history::{EndRecord, HISTORY_SCHEMA, Outcome as Logged};
use craft_ai_core::{HistoryRecord, InputRole, Request};
use serde_json::{Value, json};
use texcraft_project::{Contents, Project, ProjectPath};

use super::ask::{Link, find_quote, links, numbered, sent_with_project};
use super::write::{How, bytes_of, refusal, unfenced};
use super::{Answer, CHAT, Event, MAX_ASK_CHARS, Task, Work, kind_of, now_ms, prompts};
use crate::{Result, Session};

/// The longest message, in characters.
pub const MAX_MESSAGE_CHARS: usize = 4000;
/// The most of the conversation so far sent with a message, in characters (its last turns).
pub const MAX_HISTORY_CHARS: usize = 12_000;
/// The longest selection sent, in characters.
pub const MAX_SELECTION_CHARS: usize = 16_000;
/// Turns kept (the oldest go first).
const MAX_TURNS: usize = 60;
/// Changes offered from one answer, at most.
const MAX_CHANGES: usize = 8;

/// What a message is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatScope {
    /// A selection, with the file it is in.
    Selection,
    /// The open file.
    File,
    /// Every text file of the project.
    Project,
}

impl ChatScope {
    pub fn parse(scope: &str) -> Result<Self> {
        match scope {
            "selection" => Ok(Self::Selection),
            "file" => Ok(Self::File),
            "project" => Ok(Self::Project),
            _ => Err(format!("`scope` is selection, file or project, not `{scope}`.")),
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Selection => "selection",
            Self::File => "file",
            Self::Project => "project",
        }
    }
}

/// A selection a message is about: characters `start..end` of `path` (from 0), and its text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selected {
    pub path: String,
    pub start: usize,
    pub end: usize,
    pub text: String,
    /// Its first and last lines, from 1.
    pub lines: (usize, usize),
}

/// What a message sends: exactly these parts, in [`Chatting::prompt`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chatting {
    pub message: String,
    pub scope: ChatScope,
    /// The open file (the selection's, with one): where a change that names no file goes.
    pub path: Option<String>,
    pub selection: Option<Selected>,
    /// The files sent, with their text.
    pub files: Vec<(String, String)>,
    /// The conversation so far, as sent: the person's messages and the model's answers.
    pub history: Vec<(String, String)>,
}

/// A change the model proposed, offered as a suggested change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proposal {
    /// The suggested change's id (`review.accept` and `review.reject` take it).
    pub suggestion: String,
    pub path: String,
    /// The text it replaces, as in the file, and what it puts there.
    pub old: String,
    pub new: String,
}

/// The model's side of a turn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChatReply {
    Running,
    Done {
        /// The answer, without its change blocks.
        text: String,
        links: Vec<Link>,
        model: String,
        proposals: Vec<Proposal>,
        /// Why each change it proposed is not offered.
        dropped: Vec<String>,
    },
    Failed(String),
    Cancelled,
}

/// One message and its answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Turn {
    pub message: String,
    pub scope: ChatScope,
    /// What it was about: the selection's file and lines, the file, or the project.
    pub about: Value,
    pub reply: ChatReply,
}

/// The conversation: the project it is about (its folder; `None` for one without), and its turns.
#[derive(Default)]
pub(crate) struct Conversation {
    pub(crate) dir: Option<PathBuf>,
    pub(crate) turns: Vec<Turn>,
}

/// A change block of an answer: the file it names (empty for none), the old text and the new.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proposed {
    pub path: String,
    pub old: String,
    pub new: String,
}

/// An answer's text without its change blocks, and the blocks. A block left open is text.
pub fn changes(answer: &str) -> (String, Vec<Proposed>) {
    let lines: Vec<&str> = answer.lines().collect();
    let mut text: Vec<&str> = Vec::new();
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(line) = lines.get(i) {
        let Some(path) = line.trim().strip_prefix("<<<CHANGE") else {
            text.push(line);
            i += 1;
            continue;
        };
        let rest = lines.get(i + 1..).unwrap_or_default();
        let split = rest.iter().position(|l| l.trim() == "=====");
        let close = rest.iter().position(|l| l.trim() == "CHANGE>>>");
        match (split, close) {
            (Some(s), Some(c)) if s < c => {
                let old = unfenced(&rest.get(..s).unwrap_or_default().join("\n"));
                let new = unfenced(&rest.get(s + 1..c).unwrap_or_default().join("\n"));
                out.push(Proposed { path: path.trim().trim_matches(['`', '"']).to_owned(), old, new });
                i += c + 2;
            }
            _ => {
                text.push(line);
                i += 1;
            }
        }
    }
    let text = text.join("\n");
    // The blank lines a block leaves behind, folded.
    let mut folded = String::with_capacity(text.len());
    let mut blank = 0;
    for l in text.trim().lines() {
        if l.trim().is_empty() {
            blank += 1;
            if blank > 1 {
                continue;
            }
        } else {
            blank = 0;
        }
        folded.push_str(l);
        folded.push('\n');
    }
    (folded.trim_end().to_owned(), out)
}

/// The line (from 1) of character `at` of `text`.
fn line_of(text: &str, at: usize) -> usize {
    text.chars().take(at).filter(|c| *c == '\n').count() + 1
}

impl Chatting {
    /// What sending `message` sends: about `scope`, the open file `path`, and `selection`
    /// (characters `start..end` of `path`) for a selection; `history` is the conversation so far.
    pub fn of(
        project: &Project,
        message: &str,
        scope: ChatScope,
        path: Option<&str>,
        selection: Option<(usize, usize)>,
        history: Vec<(String, String)>,
    ) -> Result<Self> {
        let message = message.trim();
        if message.is_empty() {
            return Err("Write a message: `message`.".to_owned());
        }
        if message.chars().count() > MAX_MESSAGE_CHARS {
            return Err(format!("Write at most {MAX_MESSAGE_CHARS} characters in a message."));
        }
        let open = |path: &str| -> Result<String> {
            Ok(project.text(&ProjectPath::new(path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?.to_owned())
        };
        let mut selected = None;
        let files: Vec<(String, String)> = match scope {
            ChatScope::Selection | ChatScope::File => {
                let path = path.ok_or("Name the open file: `path`.")?;
                let text = open(path)?;
                if scope == ChatScope::Selection {
                    let (start, end) = selection.ok_or("Name the selection: `start` and `end`.")?;
                    if end <= start {
                        return Err("The selection is empty: select some text, or send the message about the file.".to_owned());
                    }
                    if end - start > MAX_SELECTION_CHARS {
                        return Err(format!("Select at most {MAX_SELECTION_CHARS} characters to send with a message."));
                    }
                    let (s, e) = bytes_of(&text, start, end).ok_or_else(|| format!("{path} has fewer than {end} characters."))?;
                    let chosen = text.get(s..e).unwrap_or_default().to_owned();
                    let lines = (line_of(&text, start), line_of(&text, end.saturating_sub(1).max(start)));
                    selected = Some(Selected { path: path.to_owned(), start, end, text: chosen, lines });
                }
                vec![(path.to_owned(), text)]
            }
            ChatScope::Project => project
                .files()
                .filter(|(p, c)| sent_with_project(p, c))
                .filter_map(|(p, c)| match c {
                    Contents::Text(t) => Some((p.as_str().to_owned(), t.clone())),
                    Contents::Binary(_) => None,
                })
                .collect(),
        };
        let size: usize = files.iter().map(|(_, t)| t.chars().count()).sum();
        if size > MAX_ASK_CHARS {
            return Err(format!(
                "That is {size} characters of text, more than the {MAX_ASK_CHARS} a message sends at most: send it about the open file instead."
            ));
        }
        if files.is_empty() {
            return Err("The project has no text file to talk about.".to_owned());
        }
        // The last turns that fit, oldest first.
        let mut kept = Vec::new();
        let mut room = MAX_HISTORY_CHARS;
        for (m, a) in history.into_iter().rev() {
            let n = m.chars().count() + a.chars().count();
            if n > room {
                break;
            }
            room -= n;
            kept.push((m, a));
        }
        kept.reverse();
        Ok(Self { message: message.to_owned(), scope, path: path.map(str::to_owned), selection: selected, files, history: kept })
    }

    fn parts(&self) -> prompts::Parts {
        let files: Vec<String> = self.files.iter().map(|(path, text)| format!("<<<FILE {path}\n{}\nFILE>>>", numbered(text))).collect();
        let history = if self.history.is_empty() {
            String::new()
        } else {
            let turns: Vec<String> = self.history.iter().map(|(m, a)| format!("Author: {m}\nYou: {a}")).collect();
            format!("The conversation so far:\n<<<CONVERSATION\n{}\nCONVERSATION>>>", turns.join("\n\n"))
        };
        let selection = match &self.selection {
            Some(s) => format!(
                "The author selected lines {} to {} of {}; \"this\" in the message means it:\n<<<SELECTION\n{}\nSELECTION>>>",
                s.lines.0, s.lines.1, s.path, s.text
            ),
            None => String::new(),
        };
        vec![
            ("message", self.message.clone(), None),
            ("history", history, Some(InputRole::Context)),
            ("selection", selection, Some(InputRole::Source)),
            ("files", files.join("\n\n"), Some(InputRole::Context)),
        ]
    }

    /// The whole text sent to the model, with `template` (the chat's prompt).
    pub fn prompt(&self, template: &str) -> String {
        prompts::prompt(template, &self.parts())
    }

    pub(super) fn request(&self, template: &str) -> Result<Request> {
        prompts::request(CHAT, template, &self.parts())
    }

    /// What it was about, for the window and agents.
    pub fn about(&self) -> Value {
        match &self.selection {
            Some(s) => json!({"scope": "selection", "path": s.path, "start": s.start, "end": s.end, "lines": [s.lines.0, s.lines.1]}),
            None if self.scope == ChatScope::Project => json!({"scope": "project"}),
            None => json!({"scope": "file", "path": self.path}),
        }
    }

    pub(super) fn describe(&self, template: &str) -> Value {
        json!({
            "message": self.message,
            "about": self.about(),
            "files": self.files.iter().map(|(p, _)| p).collect::<Vec<_>>(),
            "history": self.history.len(),
            "prompt": self.prompt(template),
        })
    }
}

/// A turn for automation.
pub fn turn_json(t: &Turn) -> Value {
    let reply = match &t.reply {
        ChatReply::Running => json!({"state": "running"}),
        ChatReply::Done { text, links, model, proposals, dropped } => json!({
            "state": "done",
            "text": text,
            "model": model,
            "links": links.iter().map(|l| json!({"start": l.start, "end": l.end, "path": l.path, "line": l.line})).collect::<Vec<_>>(),
            "proposals": proposals.iter().map(|p| json!({"suggestion": p.suggestion, "path": p.path, "old": p.old, "new": p.new})).collect::<Vec<_>>(),
            "dropped": dropped,
        }),
        ChatReply::Failed(e) => json!({"state": "failed", "error": e}),
        ChatReply::Cancelled => json!({"state": "cancelled"}),
    };
    json!({"message": t.message, "about": t.about, "reply": reply})
}

impl Session {
    /// The project the conversation is about: its folder (none for a project without one, or the
    /// browser's library).
    fn chat_dir(&self) -> Option<PathBuf> {
        self.dir.clone().filter(|_| self.library.is_none())
    }

    /// The conversation about the open project, the oldest turn first.
    pub fn ai_chat(&self) -> &[Turn] {
        if self.ai.chat.dir == self.chat_dir() { &self.ai.chat.turns } else { &[] }
    }

    /// `ai.chat_clear`: starts a new conversation. Stops a message being answered.
    pub(crate) fn ai_chat_clear(&mut self) -> Value {
        if self.ai.task.as_ref().is_some_and(|t| matches!(t.work, Work::Chat { .. })) {
            self.ai_cancel(false);
        }
        let n = self.ai_chat().len();
        self.ai.chat = super::chat::Conversation { dir: self.chat_dir(), turns: Vec::new() };
        json!({"cleared": n})
    }

    /// What `ai.chat`'s (or `ai.disclose`'s) parameters send.
    pub(super) fn ai_chatting(&self, p: &Value) -> Result<Chatting> {
        let place = |name: &str| p.get(name).and_then(Value::as_u64).and_then(|n| usize::try_from(n).ok());
        let selection = place("start").zip(place("end"));
        let default = if selection.is_some() { "selection" } else { "file" };
        let scope = ChatScope::parse(p.get("scope").and_then(Value::as_str).unwrap_or(default))?;
        let path = p.get("path").and_then(Value::as_str).map(str::to_owned).or_else(|| self.current().map(|c| c.as_str().to_owned()));
        let history = self
            .ai_chat()
            .iter()
            .filter_map(|t| match &t.reply {
                ChatReply::Done { text, .. } => Some((t.message.clone(), text.clone())),
                _ => None,
            })
            .collect();
        Chatting::of(&self.project, p.get("message").and_then(Value::as_str).unwrap_or_default(), scope, path.as_deref(), selection, history)
    }

    /// `ai.chat`: sends a message of the conversation; the answer, and the changes it proposes as
    /// suggested changes, come as its turn.
    pub(crate) fn ai_chat_send(&mut self, p: &Value, background: bool) -> Result<Value> {
        self.ai_ready()?;
        let chatting = self.ai_chatting(p)?;
        let opts = craft_ai::GenOpts { max_tokens: 2500, temperature: 0.3 };
        let (template, note) = self.ai_template("chat");
        let (model, run, answer) = self.begin(&chatting.request(&template)?, ("chat", "Chat"), chatting.prompt(&template), opts, Answer::Text)?;
        self.ai.prompt_note = note;
        if self.ai.chat.dir != self.chat_dir() {
            self.ai.chat = super::chat::Conversation { dir: self.chat_dir(), turns: Vec::new() };
        }
        self.ai.chat.turns.push(Turn {
            message: chatting.message.clone(),
            scope: chatting.scope,
            about: chatting.about(),
            reply: ChatReply::Running,
        });
        let over = self.ai.chat.turns.len().saturating_sub(MAX_TURNS);
        self.ai.chat.turns.drain(..over);
        self.ai.task = Some(Task { work: Work::Chat { chatting: Box::new(chatting), model, run }, answer, cancelled: Default::default() });
        if background {
            return Ok(json!({"started": true}));
        }
        self.wait_ai()?;
        match self.ai.chat.turns.last() {
            Some(t @ Turn { reply: ChatReply::Done { .. }, .. }) => Ok(turn_json(t)),
            Some(Turn { reply: ChatReply::Failed(e), .. }) => Err(e.clone()),
            _ => Err("The request was cancelled.".to_owned()),
        }
    }

    /// The message in flight is answered with `reply`.
    pub(super) fn set_chat_reply(&mut self, reply: ChatReply) {
        if let Some(last) = self.ai.chat.turns.last_mut().filter(|t| t.reply == ChatReply::Running) {
            last.reply = reply;
        }
    }

    pub(super) fn finish_chat(&mut self, chatting: &Chatting, model: &str, run: String, answer: std::result::Result<Answer, String>) -> Event {
        match answer {
            Ok(Answer::Text(text)) => {
                self.log(HistoryRecord::End(EndRecord { v: HISTORY_SCHEMA, run, at_ms: now_ms(), outcome: Logged::Done, usage: None }));
                let (text, proposed) = changes(text.trim());
                let (proposals, dropped) = self.offer_changes(chatting, proposed, model);
                let project = &self.project;
                let found = links(&text, |path| ProjectPath::new(path).ok().and_then(|p| project.text(&p).ok()).map(|t| t.lines().count()));
                let counts = (proposals.len(), dropped.len());
                self.set_chat_reply(ChatReply::Done { text, links: found, model: model.to_owned(), proposals, dropped });
                Event::Chatted(Ok(counts))
            }
            other => {
                let e = other.err().unwrap_or_else(|| "The model's answer could not be read.".to_owned());
                let kind = kind_of(&e);
                self.log(HistoryRecord::End(EndRecord { v: HISTORY_SCHEMA, run, at_ms: now_ms(), outcome: Logged::Failed { kind }, usage: None }));
                self.set_chat_reply(ChatReply::Failed(e.clone()));
                Event::Chatted(Err(e))
            }
        }
    }

    /// Each change the model proposed, a suggested change where its text is found; why the others
    /// are not offered.
    fn offer_changes(&mut self, chatting: &Chatting, proposed: Vec<Proposed>, model: &str) -> (Vec<Proposal>, Vec<String>) {
        let mut proposals = Vec::new();
        let mut dropped = Vec::new();
        let extra = proposed.len().saturating_sub(MAX_CHANGES);
        for c in proposed.into_iter().take(MAX_CHANGES) {
            match self.offer_change(chatting, &c, model) {
                Ok(p) => proposals.push(p),
                Err(why) => dropped.push(why),
            }
        }
        if extra > 0 {
            dropped.push(format!("{extra} more changes were proposed than the {MAX_CHANGES} offered from one answer."));
        }
        (proposals, dropped)
    }

    fn offer_change(&mut self, chatting: &Chatting, c: &Proposed, model: &str) -> Result<Proposal> {
        let named = if c.path.is_empty() { chatting.path.clone().unwrap_or_default() } else { c.path.trim_start_matches("./").to_owned() };
        let path = ProjectPath::new(&named).map_err(|_| format!("A change names a file that is not in the project ({named})."))?;
        let source = self.project.text(&path).map_err(|_| format!("A change names a file that is not in the project ({named})."))?.to_owned();
        if c.old.trim().is_empty() {
            return Err("A change did not say which text it replaces.".to_owned());
        }
        let from = chatting.selection.as_ref().filter(|s| s.path == named).map_or(0, |s| s.start);
        let exact = {
            let from_byte = source.char_indices().nth(from).map_or(source.len(), |(b, _)| b);
            source.get(from_byte..).and_then(|rest| rest.find(&c.old)).map(|b| b + from_byte).or_else(|| source.find(&c.old)).map(|b| {
                let start = source[..b].chars().count();
                (start, start + c.old.chars().count())
            })
        };
        let (start, end) = exact
            .or_else(|| find_quote(&source, &c.old, from))
            .ok_or_else(|| format!("A change to {named} is not offered: the text it replaces is not in the file."))?;
        let (s, e) = bytes_of(&source, start, end).ok_or("A change's place is past the end of the file.")?;
        let old = source.get(s..e).unwrap_or_default().to_owned();
        if old == c.new {
            return Err(format!("A change to {named} left the text as it was."));
        }
        if let Some(why) = refusal(&How::Instruct(String::new()), &old, &c.new) {
            return Err(why);
        }
        let suggestion = self.suggest_change(&path, &source, start, end, &c.new, model)?;
        Ok(Proposal { suggestion, path: named, old, new: c.new.clone() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn change_blocks_are_taken_out_of_the_answer_and_an_open_one_stays_text() {
        let answer =
            "Here is a shorter one.\n\n<<<CHANGE main.tex\nThe long sentence.\n=====\nShort.\nCHANGE>>>\n\nAnything else?\n<<<CHANGE\nunclosed";
        let (text, found) = changes(answer);
        assert_eq!(found, vec![Proposed { path: "main.tex".into(), old: "The long sentence.".into(), new: "Short.".into() }]);
        assert!(text.contains("shorter one") && text.contains("Anything else?") && text.contains("unclosed"), "{text}");
        assert!(!text.contains("====="), "{text}");
    }
}
