//! Going between the PDF and the source, for agents as the window does: a point of a page to the
//! source line that made it, and a source line to its place in the PDF; finding in the PDF's text;
//! and the checks of a print or accessible build. Pages are from 1, points are PDF points from the page's top left corner,
//! lines are from 1.

use serde_json::{Value, json};

use super::{CommandSpec, always, path_param};
use crate::{Result, Session};

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            id: "pdf.source",
            label: "Go to Source",
            menu: &[],
            shortcut: None,
            params: source_schema,
            enabled: always,
            run: source,
            changes: false,
        },
        CommandSpec {
            id: "pdf.locate",
            label: "Show in PDF",
            menu: &[],
            shortcut: None,
            params: locate_schema,
            enabled: always,
            run: locate,
            changes: false,
        },
        CommandSpec {
            id: "pdf.find",
            label: "Find in the PDF",
            menu: &[],
            shortcut: None,
            params: find_schema,
            enabled: always,
            run: find,
            changes: false,
        },
        CommandSpec {
            id: "pdf.checks",
            label: "Pre-flight Checks",
            menu: &[],
            shortcut: None,
            params: super::no_params,
            enabled: always,
            run: checks,
            changes: false,
        },
    ]
}

fn source_schema() -> Value {
    json!({"type": "object", "properties": {
        "page": {"type": "integer", "minimum": 1},
        "x": {"type": "number", "description": "PDF points from the page's left edge."},
        "y": {"type": "number", "description": "PDF points from the page's top edge."}
    }, "required": ["page", "x", "y"], "additionalProperties": false})
}

fn locate_schema() -> Value {
    json!({"type": "object", "properties": {"path": {"type": "string"}, "line": {"type": "integer", "minimum": 1}}, "required": ["path", "line"], "additionalProperties": false})
}

fn number(p: &Value, name: &str) -> Result<f64> {
    p.get(name).and_then(Value::as_f64).ok_or_else(|| format!("`{name}` is missing"))
}

fn source(s: &mut Session, p: &Value) -> Result<Value> {
    let page = p.get("page").and_then(Value::as_u64).filter(|n| *n >= 1).ok_or("`page` (from 1) is missing")?;
    let (x, y) = (number(p, "x")? as f32, number(p, "y")? as f32);
    match s.source_at(page as u32 - 1, x, y) {
        Some((path, line)) => Ok(json!({"path": path.as_str(), "line": line})),
        None => Err("No source line is known there: build the project first, or point at its text.".to_owned()),
    }
}

fn locate(s: &mut Session, p: &Value) -> Result<Value> {
    let path = path_param(p, "path")?;
    let line = p.get("line").and_then(Value::as_u64).filter(|n| *n >= 1).ok_or("`line` (from 1) is missing")?;
    let rects: Vec<Value> =
        s.locate(&path, line as u32).iter().map(|r| json!({"page": r.page + 1, "x": r.x, "y": r.y, "width": r.width, "height": r.height})).collect();
    Ok(json!({"rects": rects}))
}

/// At most this many matches are listed in one answer, and no other page is read after this long:
/// the window's own thread answers, and a long book must not hold it up.
const FOUND: usize = 1000;
const FIND_MS: i64 = 1000;

fn find_schema() -> Value {
    json!({"type": "object", "properties": {
        "pattern": {"type": "string", "description": "What to find in the text of the PDF. Ligatures are read as their letters, line breaks as a space, and a word hyphenated at the end of a line is found whole."},
        "regex": {"type": "boolean", "description": "`pattern` is a regular expression (Rust's regex syntax)."},
        "case": {"type": "boolean", "description": "Match case. Without it, a pattern in lower case matches any case and one with a capital letter its case."},
        "word": {"type": "boolean", "description": "Whole words only."},
        "from_page": {"type": "integer", "minimum": 1, "description": "The page to find from (1 by default): the `next_page` of an answer that was truncated."}
    }, "required": ["pattern"], "additionalProperties": false})
}

/// The matches in the PDF shown (the last one a build wrote), with their page and where on it. An
/// answer cut short says so (`truncated`) and the page to go on from (`next_page`): the matches of
/// a page are never split between two answers, unless one page alone has too many.
fn find(s: &mut Session, p: &Value) -> Result<Value> {
    let finder = crate::pdf_find::Finder::new(&super::file::query(p)?)?;
    let from = match p.get("from_page") {
        None | Some(Value::Null) => 1,
        Some(v) => v.as_u64().and_then(|n| usize::try_from(n).ok()).filter(|n| *n >= 1).ok_or("`from_page` must be a page, from 1")?,
    };
    let pdf = s.pdf().ok_or("There is no PDF yet: compile the project first.")?;
    let doc = texcraft_preview::Document::open(pdf.clone()).map_err(|e| e.to_string())?;
    let pages = doc.page_count();
    if from > pages {
        return Err(format!("The PDF has {pages} pages: there is no page {from}."));
    }
    let mut matches: Vec<Value> = Vec::new();
    let mut unread: Vec<usize> = Vec::new();
    let mut truncated = false;
    let mut next_page = None;
    let started = chrono::Utc::now();
    for page in from..=pages {
        if page > from && (chrono::Utc::now() - started).num_milliseconds() > FIND_MS {
            next_page = Some(page);
            break;
        }
        // A page that cannot be read is said, not passed over.
        let Ok(text) = doc.page_text(page - 1) else {
            unread.push(page);
            continue;
        };
        let found = finder.on_page(&text, FOUND + 1);
        if matches.len() + found.len() > FOUND && !matches.is_empty() {
            next_page = Some(page);
            break;
        }
        truncated |= found.len() > FOUND;
        let ranges: Vec<_> = found.iter().map(|f| f.range.clone()).collect();
        let around = crate::find::places(text.text(), &ranges);
        matches.extend(found.iter().zip(around).take(FOUND).map(|(f, at)| {
            let rects: Vec<Value> = f.rects.iter().map(|[l, t, r, b]| json!({"x": l, "y": t, "width": r - l, "height": b - t})).collect();
            json!({"page": page, "text": f.text, "before": at.before, "after": at.after, "rects": rects})
        }));
    }
    let mut answer = json!({
        "count": matches.len(), "matches": matches, "pages": pages, "truncated": truncated || next_page.is_some(), "stale": s.is_stale(),
    });
    if let Some(obj) = answer.as_object_mut() {
        if let Some(next) = next_page {
            obj.insert("next_page".to_owned(), json!(next));
        }
        if !unread.is_empty() {
            obj.insert("unread_pages".to_owned(), json!(unread));
        }
    }
    Ok(answer)
}

/// Every check of the last print or accessible build, by category, each with its status and its
/// findings' places; or why there are none.
fn checks(s: &mut Session, _: &Value) -> Result<Value> {
    let (stale, building, output) = (s.is_stale(), s.is_building(), s.build_options().output);
    let Some(o) = s.last_outcome() else {
        return Ok(
            json!({"status": "none", "reason": "Nothing has been built yet: build the project for print or as an accessible PDF to check it.", "output": output, "building": building}),
        );
    };
    let Some(checks) = texcraft_compile::checks::checks(o) else {
        return Ok(
            json!({"status": "none", "reason": "The last build was for the screen, which is not checked: build for print (PDF/X) or as an accessible PDF (PDF/UA).", "output": output, "building": building}),
        );
    };
    let kind = if checks.output == texcraft_compile::Output::Print { "pdfx" } else { "pdf" };
    let mut v = serde_json::to_value(&checks).map_err(|e| e.to_string())?;
    if let Some(obj) = v.as_object_mut() {
        obj.insert("status".to_owned(), json!("checked"));
        obj.insert("file".to_owned(), json!(s.output_name(kind)));
        // The sources changed since: the checks are of the file as it was built.
        obj.insert("stale".to_owned(), json!(stale));
        obj.insert("building".to_owned(), json!(building));
    }
    Ok(v)
}
