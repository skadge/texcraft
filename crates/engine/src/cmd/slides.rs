//! A beamer presentation's slides (docs/ROADMAP.md, F6): list them, add one, move one, hide one
//! (`\begin{frame}<0>`: left out of the PDF, not counted, kept in the source), for the
//! formatted view's cards and for agents alike. Each is one edit of the file that writes only the
//! frame's lines ([`texcraft_latex::slides`]): one undo takes it back.
//!
//! Positions are characters from the start of the file, as everywhere in the commands: a slide
//! is named by any position inside its frame.

use serde_json::{Value, json};
use texcraft_latex::slides::{self, Target};

use super::floats::{byte_at, chars, commit};
use super::{CommandSpec, always, path_param};
use crate::{Result, Session};

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            id: "slide.list",
            label: "List Slides",
            menu: &[],
            shortcut: None,
            params: list_schema,
            enabled: always,
            run: list,
            changes: false,
        },
        CommandSpec {
            id: "slide.insert",
            label: "New Slide",
            menu: &[],
            shortcut: None,
            params: insert_schema,
            enabled: always,
            run: insert,
            changes: true,
        },
        CommandSpec {
            id: "slide.move",
            label: "Move Slide",
            menu: &[],
            shortcut: None,
            params: move_schema,
            enabled: always,
            run: move_slide,
            changes: true,
        },
        CommandSpec {
            id: "slide.hide",
            label: "Hide Slide",
            menu: &[],
            shortcut: None,
            params: hide_schema,
            enabled: always,
            run: hide,
            changes: true,
        },
    ]
}

fn list_schema() -> Value {
    json!({"type": "object", "properties": {
        "path": {"type": "string", "description": "The .tex file."}
    }, "required": ["path"], "additionalProperties": false})
}

fn insert_schema() -> Value {
    json!({"type": "object", "properties": {
        "path": {"type": "string", "description": "The .tex file."},
        "at": {"type": "integer", "minimum": 0, "description": "The new slide goes after the top-level block holding this position (a slide; a section heading: it becomes the section's first slide), or before the first block after it."},
        "title": {"type": "string", "description": "The slide's title, as LaTeX source; empty by default."}
    }, "required": ["path", "at"], "additionalProperties": false})
}

fn move_schema() -> Value {
    json!({"type": "object", "properties": {
        "path": {"type": "string", "description": "The .tex file."},
        "at": {"type": "integer", "minimum": 0, "description": "A position inside the slide's frame."},
        "direction": {"type": "string", "enum": ["up", "down"], "description": "Over the block before it, or under the block after it (a slide, or a section heading: the slide then changes section)."},
        "before": {"type": "integer", "minimum": 0, "description": "Instead of `direction`: the slide goes just before the top-level block holding this position."},
        "after": {"type": "integer", "minimum": 0, "description": "Instead of `direction`: the slide goes just after the top-level block holding this position."}
    }, "required": ["path", "at"], "additionalProperties": false})
}

fn hide_schema() -> Value {
    json!({"type": "object", "properties": {
        "path": {"type": "string", "description": "The .tex file."},
        "at": {"type": "integer", "minimum": 0, "description": "A position inside the slide's frame."},
        "hidden": {"type": "boolean", "description": "true leaves the slide out of the presentation (`\\begin{frame}<0>`: beamer sets none of it and does not count it), false puts it back."}
    }, "required": ["path", "at", "hidden"], "additionalProperties": false})
}

fn position(p: &Value, name: &str) -> Option<u64> {
    p.get(name).and_then(Value::as_u64)
}

fn list(s: &mut Session, p: &Value) -> Result<Value> {
    let path = path_param(p, "path")?;
    let text = s.project.text(&path).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    let mut section = None;
    for u in slides::units(text) {
        let src = text.get(u.range.clone()).unwrap_or_default();
        if u.heading {
            section = Some(src.to_owned());
        }
        if !u.frame {
            continue;
        }
        let title = slides::title_slot(text, u.range.start).and_then(|s| title_at(text, s));
        out.push(json!({
            "start": chars(text, u.range.start),
            "end": chars(text, u.range.end),
            "title": title,
            "section": section,
            "movable": u.core.is_some(),
            "hidden": u.hidden,
        }));
    }
    Ok(json!({"slides": out, "aspectRatio": slides::aspect_ratio(text)}))
}

/// The title written in the braces opening at byte `slot`.
fn title_at(text: &str, slot: usize) -> Option<String> {
    let mut depth = 0usize;
    for (i, c) in text.get(slot..)?.char_indices() {
        match c {
            '{' => depth += 1,
            '}' if depth == 0 => return text.get(slot..slot + i).map(str::to_owned),
            '}' => depth -= 1,
            '\n' if text.get(slot + i..).is_some_and(|r| r.starts_with("\n\n")) => return None,
            _ => {}
        }
    }
    None
}

fn insert(s: &mut Session, p: &Value) -> Result<Value> {
    let path = path_param(p, "path")?;
    let title = p.get("title").and_then(Value::as_str).unwrap_or_default();
    if title.contains("\n\n") {
        return Err("a title cannot hold a blank line".to_owned());
    }
    let text = s.project.text(&path).map_err(|e| e.to_string())?.to_owned();
    let at = byte_at(&text, position(p, "at").ok_or("the parameter `at` (a character offset) is missing")?, &path)?;
    let placed = slides::new_frame(&text, at, title);
    commit(s, &path, &text, &placed.changes)?;
    let after = s.project.text(&path).map_err(|e| e.to_string())?;
    let slot = slides::title_slot(after, placed.start).unwrap_or(placed.start);
    Ok(json!({"revision": s.revision, "start": chars(after, placed.start), "title": chars(after, slot)}))
}

fn move_slide(s: &mut Session, p: &Value) -> Result<Value> {
    let path = path_param(p, "path")?;
    let text = s.project.text(&path).map_err(|e| e.to_string())?.to_owned();
    let at = byte_at(&text, position(p, "at").ok_or("the parameter `at` (a character offset) is missing")?, &path)?;
    let to = match (p.get("direction").and_then(Value::as_str), position(p, "before"), position(p, "after")) {
        (Some("up"), None, None) => Target::Up,
        (Some("down"), None, None) => Target::Down,
        (None, Some(b), None) => Target::Before(byte_at(&text, b, &path)?),
        (None, None, Some(a)) => Target::After(byte_at(&text, a, &path)?),
        (Some(d), None, None) => return Err(format!("`direction` is up or down, not `{d}`")),
        _ => return Err("give one of `direction`, `before` and `after`".to_owned()),
    };
    let placed = slides::move_frame(&text, at, to).map_err(|r| r.describe().to_owned())?;
    commit(s, &path, &text, &placed.changes)?;
    let after = s.project.text(&path).map_err(|e| e.to_string())?;
    Ok(json!({"revision": s.revision, "start": chars(after, placed.start), "moved": !placed.changes.is_empty()}))
}

fn hide(s: &mut Session, p: &Value) -> Result<Value> {
    let path = path_param(p, "path")?;
    let on = p.get("hidden").and_then(Value::as_bool).ok_or("the parameter `hidden` (a boolean) is missing")?;
    let text = s.project.text(&path).map_err(|e| e.to_string())?.to_owned();
    let at = byte_at(&text, position(p, "at").ok_or("the parameter `at` (a character offset) is missing")?, &path)?;
    let placed = slides::hide_frame(&text, at, on).map_err(|r| r.describe())?;
    commit(s, &path, &text, &placed.changes)?;
    let after = s.project.text(&path).map_err(|e| e.to_string())?;
    Ok(json!({"revision": s.revision, "start": chars(after, placed.start), "hidden": on, "changed": !placed.changes.is_empty()}))
}
