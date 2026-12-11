//! Word Count (#141): the document's words, headings, floats and formulas, through the files it
//! includes ([`texcraft_latex::words`]), and a passage's of one file.

use std::sync::Arc;

use serde_json::{Value, json};
use texcraft_project::ProjectPath;

use super::CommandSpec;
use super::floats::byte_at;
use crate::{Result, Session};

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![CommandSpec {
        id: "project.word_count",
        label: "Word Count",
        menu: &[],
        shortcut: None,
        params: schema,
        enabled: has_main,
        run: word_count,
        changes: false,
    }]
}

fn schema() -> Value {
    json!({"type": "object", "description": "Counts the words of the main document and the files it inputs and includes: in the text, in headings, and in captions and footnotes; and its headings, floats (figures and tables), inline and displayed formulas; and the characters of the words and their punctuation, without spaces and with a space between each two runs of them (`characters`, `characters_with_spaces`). \
Commands, their keys and options, comments and formulas are not words. With `path`, `start` and `end`, also counts that passage of one file (`selection`). \
Includes that could not be counted are listed in `not_counted`.",
        "properties": {
        "path": {"type": "string", "description": "A .tex file with a passage to count."},
        "start": {"type": "integer", "minimum": 0, "description": "Where the passage starts (characters from the file's start)."},
        "end": {"type": "integer", "minimum": 0, "description": "Where it ends."}
    }, "additionalProperties": false})
}

fn has_main(s: &Session) -> Result<()> {
    s.project.main().map(|_| ()).ok_or_else(|| "The project has no main document to count.".to_owned())
}

fn word_count(s: &mut Session, p: &Value) -> Result<Value> {
    let main = s.project.main().cloned().ok_or("The project has no main document to count.")?;
    let project = &s.project;
    let read = |p: &str| -> Option<Arc<str>> { ProjectPath::new(p).ok().and_then(|p| project.text(&p).ok()).map(Arc::from) };
    let exists = |p: &str| ProjectPath::new(p).ok().is_some_and(|p| project.get(&p).is_some());
    let counted = texcraft_latex::words::document(main.as_str(), &read, &exists);
    let mut out = json!({
        "main": main.as_str(),
        "document": counts(&counted.counts),
        "files": counted.files,
        "not_counted": counted.not_counted,
    });
    if let Some(path) = p.get("path").and_then(Value::as_str) {
        let path = ProjectPath::new(path).map_err(|e| e.to_string())?;
        let text = s.project.text(&path).map_err(|e| e.to_string())?;
        let at = |name: &str| p.get(name).and_then(Value::as_u64).ok_or_else(|| format!("the parameter `{name}` (a character offset) is missing"));
        let (start, end) = (byte_at(text, at("start")?, &path)?, byte_at(text, at("end")?, &path)?);
        out["selection"] = counts(&texcraft_latex::words::count(text, Some(start.min(end)..start.max(end))));
    }
    Ok(out)
}

/// The counts, and all the words.
fn counts(c: &texcraft_latex::words::Counts) -> Value {
    let mut v = json!(c);
    v["words"] = json!(c.words());
    v
}
