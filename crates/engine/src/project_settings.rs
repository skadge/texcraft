//! A project's own settings (#206): the main document, how it is built, its spelling language and
//! how its source is laid out. They are kept with this copy of the project only, in
//! `.retex/texcraft-project.toml` in its folder: `.retex/` is retex's build folder, which a
//! project never has files in (hidden folders are not loaded) and which versions, sync, zips and
//! the `.gitignore` TeXCraft writes leave out, so the settings are not shared with collaborators
//! or other computers; the file can be copied by hand. The browser keeps the same text with the
//! project in its library ([`crate::library::Stored::settings`]); a project with neither a
//! folder nor a name yet keeps it in the session until it is saved. A setting the file does not
//! name is the user's own (Settings); one it names overrides it in this project only.
//!
//! The file is small TOML, one `key = value` a line. TeXCraft changes only the lines of the keys
//! it sets, so comments and keys it does not know (from a newer TeXCraft) stay as they are.

use std::collections::BTreeMap;
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use texcraft_compile::{Engine, MAX_BLEED_MM, Options, Output, PdfX};
use texcraft_project::{Project, ProjectPath};

use crate::{Result, Session};

/// The file, from the project's folder: in retex's build folder, so it is never a file of the
/// project.
pub const FILE: &str = ".retex/texcraft-project.toml";

/// The most of the file read: a settings file is a few lines.
const MAX_BYTES: u64 = 64 * 1024;

/// The fewest and the most spaces one level of indentation can be.
pub const INDENT_WIDTHS: RangeInclusive<usize> = 1..=8;

/// The narrowest and widest a reflowed line can be set to, in characters.
pub const REFLOW_WIDTHS: RangeInclusive<usize> = 20..=200;

/// The first lines of a file TeXCraft makes.
const HEADER: &str = "# This copy of the project's settings for TeXCraft (File › Project Settings…).\n# A setting not named here is the user's own, from Settings.\n# Not shared through versions or sync: copy this file by hand to share them.\n";

/// What a key's value is.
#[derive(Debug, Clone, Copy)]
enum Kind {
    /// A `.tex` file of the project.
    Main,
    /// One of these names.
    Choice(&'static [&'static str]),
    Bool,
    /// Millimetres, from 0 to [`MAX_BLEED_MM`].
    Bleed,
    /// A whole number in the range.
    Width(usize, usize),
    /// A BCP 47 language tag, or `auto` (from the document).
    Language,
}

/// A setting a project can have.
#[derive(Debug, Clone, Copy)]
pub struct Key {
    pub name: &'static str,
    kind: Kind,
    /// What it is, for agents (`project.settings`' schema).
    pub about: &'static str,
}

/// Every setting a project can have, in the order the file and the dialog list them.
pub const KEYS: &[Key] = &[
    Key { name: "main", kind: Kind::Main, about: "The main document: the .tex file built (the project's path)." },
    Key {
        name: "engine",
        kind: Kind::Choice(&["auto", "lualatex", "pdflatex"]),
        about: "The engine the build is like: chosen from the document (auto), LuaLaTeX or pdfLaTeX.",
    },
    Key {
        name: "output",
        kind: Kind::Choice(&["screen", "accessible", "print"]),
        about: "The kind of PDF: for the screen, accessible (tagged, PDF/UA) or for print (a PDF/X beside it).",
    },
    Key { name: "pdfx", kind: Kind::Choice(&["x4", "x1a"]), about: "For print: PDF/X-4 or PDF/X-1a." },
    Key { name: "bleed_mm", kind: Kind::Bleed, about: "For print: the bleed, in millimetres." },
    Key { name: "crop_marks", kind: Kind::Bool, about: "For print: crop marks outside the bleed." },
    Key {
        name: "spelling_language",
        kind: Kind::Language,
        about: "The language spelling is checked in: a language tag such as en-GB or fr, or `auto` (the document's).",
    },
    Key {
        name: "indent",
        kind: Kind::Choice(&["detect", "tab", "spaces"]),
        about: "One level of indentation in the source: as the file indents (detect), a tab, or spaces.",
    },
    Key {
        name: "indent_width",
        kind: Kind::Width(*INDENT_WIDTHS.start(), *INDENT_WIDTHS.end()),
        about: "How many spaces one level of indentation is.",
    },
    Key {
        name: "reflow_width",
        kind: Kind::Width(*REFLOW_WIDTHS.start(), *REFLOW_WIDTHS.end()),
        about: "How long Reflow Paragraph makes lines, in characters.",
    },
];

fn key(name: &str) -> Option<&'static Key> {
    KEYS.iter().find(|k| k.name == name)
}

/// What a value is, for a message.
fn wanted(kind: Kind) -> String {
    match kind {
        Kind::Main => "the path of a .tex file of the project".to_owned(),
        Kind::Choice(names) => format!("one of {}", names.join(", ")),
        Kind::Bool => "true or false".to_owned(),
        Kind::Bleed => format!("a number of millimetres from 0 to {MAX_BLEED_MM}"),
        Kind::Width(min, max) => format!("a whole number from {min} to {max}"),
        Kind::Language => "a language tag such as en-GB or fr, or auto".to_owned(),
    }
}

/// `value` for setting `key` of `project`, as it is kept; or why it cannot be.
fn check(key: &Key, value: &Value, project: &Project) -> Result<Value> {
    let bad = || format!("`{}` must be {}.", key.name, wanted(key.kind));
    match key.kind {
        Kind::Main => {
            let path = value.as_str().ok_or_else(bad)?;
            let path = ProjectPath::new(path).map_err(|_| bad())?;
            if path.extension() != "tex" {
                return Err(format!("`main` must be a .tex file: `{path}` is not one."));
            }
            if project.get(&path).is_none() {
                return Err(format!("`main` names `{path}`, which the project does not have."));
            }
            Ok(json!(path.as_str()))
        }
        Kind::Choice(names) => value.as_str().filter(|v| names.contains(v)).map(|v| json!(v)).ok_or_else(bad),
        Kind::Bool => value.as_bool().map(Value::Bool).ok_or_else(bad),
        Kind::Bleed => value.as_f64().filter(|mm| (0.0..=f64::from(MAX_BLEED_MM)).contains(mm)).map(|mm| json!(mm)).ok_or_else(bad),
        Kind::Width(min, max) => value.as_u64().filter(|w| (min as u64..=max as u64).contains(w)).map(|w| json!(w)).ok_or_else(bad),
        Kind::Language => {
            let tag = value.as_str().map(str::trim).ok_or_else(bad)?;
            if tag != "auto" && craft_proof::lang::normalize_tag(tag).is_none() {
                return Err(bad());
            }
            Ok(json!(tag))
        }
    }
}

/// A project's settings, as its file sets them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ProjectSettings {
    /// The settings the file sets, by key, each valid.
    values: BTreeMap<&'static str, Value>,
    /// The project has the file.
    pub exists: bool,
    /// What in the file is not used, and why: a value that is not valid, a key TeXCraft does not
    /// know, a file that is not TOML.
    pub problems: Vec<String>,
}

impl ProjectSettings {
    /// The settings `text` (the file's; `None` without one) sets for `project`.
    pub fn read(text: Option<&str>, project: &Project) -> Self {
        let Some(text) = text else { return Self::default() };
        let mut out = Self { exists: true, ..Self::default() };
        let table: toml::Table = match toml::from_str(text) {
            Ok(table) => table,
            Err(e) => {
                out.problems.push(format!("{FILE} is not valid TOML, so none of its settings is used: {}", e.message()));
                return out;
            }
        };
        for (name, value) in &table {
            let Some(key) = key(name) else {
                out.problems.push(format!("{FILE}: `{name}` is not a setting this TeXCraft knows; it is left as it is."));
                continue;
            };
            let value = serde_json::to_value(value).unwrap_or(Value::Null);
            match check(key, &value, project) {
                Ok(v) => {
                    out.values.insert(key.name, v);
                }
                Err(why) => out.problems.push(format!("{FILE}: {why} It is not used.")),
            }
        }
        out
    }

    /// The value the project sets for `key`, if it sets one.
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.values.get(key)
    }

    fn parse<T: serde::de::DeserializeOwned>(&self, key: &str) -> Option<T> {
        self.get(key).and_then(|v| serde_json::from_value(v.clone()).ok())
    }

    /// The main document the project names.
    pub fn main(&self) -> Option<ProjectPath> {
        self.get("main").and_then(Value::as_str).and_then(|p| ProjectPath::new(p).ok())
    }

    pub fn engine(&self) -> Option<Engine> {
        self.parse("engine")
    }

    /// The spelling language the project names: a tag, or `auto`.
    pub fn spelling_language(&self) -> Option<&str> {
        self.get("spelling_language").and_then(Value::as_str)
    }

    /// Indentation: `detect`, `tab` or `spaces`.
    pub fn indent(&self) -> Option<&str> {
        self.get("indent").and_then(Value::as_str)
    }

    pub fn indent_width(&self) -> Option<usize> {
        self.parse("indent_width")
    }

    pub fn reflow_width(&self) -> Option<usize> {
        self.parse("reflow_width")
    }

    /// The user's build options `user`, with those the project sets instead.
    pub fn apply(&self, user: Options) -> Options {
        let mut o = user;
        if let Some(engine) = self.engine() {
            o.engine = engine;
        }
        if let Some(output) = self.parse::<Output>("output") {
            o.output = output;
        }
        if let Some(pdfx) = self.parse::<PdfX>("pdfx") {
            o.pdfx = pdfx;
        }
        if let Some(mm) = self.get("bleed_mm").and_then(Value::as_f64) {
            o.bleed_mm = mm as f32;
        }
        if let Some(on) = self.get("crop_marks").and_then(Value::as_bool) {
            o.crop_marks = on;
        }
        o
    }

    /// The values set, by key.
    pub fn values(&self) -> &BTreeMap<&'static str, Value> {
        &self.values
    }
}

/// `value` written as TOML.
fn literal(value: &Value) -> String {
    match value {
        Value::String(s) => {
            let mut out = String::from("\"");
            for c in s.chars() {
                match c {
                    '"' => out.push_str("\\\""),
                    '\\' => out.push_str("\\\\"),
                    '\n' => out.push_str("\\n"),
                    '\t' => out.push_str("\\t"),
                    c if c.is_control() => out.push_str(&format!("\\u{:04X}", c as u32)),
                    c => out.push(c),
                }
            }
            out.push('"');
            out
        }
        other => other.to_string(),
    }
}

/// The key a line of TOML sets at its top level, if it sets one.
fn key_of(line: &str) -> Option<&str> {
    let line = line.trim_start();
    if line.starts_with('#') || line.starts_with('[') {
        return None;
    }
    let (name, _) = line.split_once('=')?;
    Some(name.trim().trim_matches('"'))
}

/// `text` with the top-level line of `name` set to `value` (added, before any table, when there is
/// none), or taken out with `None`.
fn edited(text: &str, name: &str, value: Option<&Value>) -> String {
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    let tables = lines.iter().position(|l| l.trim_start().starts_with('[')).unwrap_or(lines.len());
    let at = lines[..tables].iter().position(|l| key_of(l) == Some(name));
    match (at, value) {
        (Some(i), Some(v)) => lines[i] = format!("{name} = {}", literal(v)),
        (Some(i), None) => {
            lines.remove(i);
        }
        (None, Some(v)) => {
            // After the last top-level line that is not blank, so a blank line before the
            // tables stays where it is.
            let after = lines[..tables].iter().rposition(|l| !l.trim().is_empty()).map_or(0, |i| i + 1);
            lines.insert(after, format!("{name} = {}", literal(v)));
        }
        (None, None) => {}
    }
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

/// Whether `text` holds nothing but comments and blank lines.
fn empty(text: &str) -> bool {
    text.lines().map(str::trim).all(|l| l.is_empty() || l.starts_with('#'))
}

/// This copy's settings file, as read or last written.
#[derive(Debug, Clone, Default)]
pub(crate) struct Local {
    /// Its text; `None` without one.
    text: Option<String>,
    /// Why it could not be read: TeXCraft then does not write it either, so nothing in it is lost.
    unreadable: Option<String>,
}

/// Where a project's settings are kept.
enum Place {
    /// In its folder on disk.
    Folder(PathBuf),
    /// With the project of this name in the library (the browser).
    Library(String),
    /// Nowhere yet: in the session, until the project is saved.
    Session,
}

/// The settings `file`, read with a limit; `None` when there is none.
fn read_file(file: &Path) -> std::result::Result<Option<String>, String> {
    use std::io::Read;
    let f = match std::fs::File::open(file) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.to_string()),
    };
    let mut bytes = Vec::new();
    f.take(MAX_BYTES + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(format!("it is larger than {} KiB", MAX_BYTES / 1024));
    }
    String::from_utf8(bytes).map(Some).map_err(|_| "it is not text (UTF-8)".to_owned())
}

/// Writes `text` as the settings file of folder `dir`, or removes the file with `None`. Like
/// retex, keeps `.retex/` out of any git repository with a `.gitignore` of its own.
fn write_file(dir: &Path, text: Option<&str>) -> Result<()> {
    let file = dir.join(FILE);
    let Some(text) = text else {
        return match std::fs::remove_file(&file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("Could not remove {}: {e}", file.display())),
            _ => Ok(()),
        };
    };
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("Could not make {}: {e}", parent.display()))?;
        let ignore = parent.join(".gitignore");
        if !ignore.exists() {
            let _ = std::fs::write(&ignore, "*\n");
        }
    }
    texcraft_project::write_file(&file, text.as_bytes()).map_err(|e| format!("Could not write {}: {e}", file.display()))
}

impl Session {
    /// Where the open project's settings are kept: its folder, its name in the library, or the
    /// session; `dir` is the session's folder (or name).
    fn settings_place(&self, dir: Option<&Path>) -> Place {
        match (dir, &self.library) {
            (Some(name), Some(_)) => Place::Library(name.display().to_string()),
            (Some(dir), None) => Place::Folder(dir.to_path_buf()),
            (None, _) => Place::Session,
        }
    }

    /// The settings kept for the project at `dir` (its folder, or its name in the library).
    pub(crate) fn read_project_settings(&self, dir: Option<&Path>) -> Local {
        match self.settings_place(dir) {
            Place::Folder(dir) => {
                let file = dir.join(FILE);
                let read = match &self.roots {
                    Some(roots) => roots.check(&file, crate::file_access::Access::Read).and_then(|f| read_file(&f)),
                    None => read_file(&file),
                };
                match read {
                    Ok(text) => Local { text, unreadable: None },
                    Err(why) => Local { text: None, unreadable: Some(why) },
                }
            }
            Place::Library(name) => Local { text: self.library.as_ref().and_then(|l| l.settings(&name)).map(str::to_owned), unreadable: None },
            Place::Session => Local::default(),
        }
    }

    /// Keeps `text` as the settings of the project where it is kept (`None`: it has none), then
    /// in the session.
    fn keep_project_settings(&mut self, text: Option<String>) -> Result<()> {
        match self.settings_place(self.dir.as_deref()) {
            Place::Folder(dir) => {
                if let Some(roots) = &self.roots {
                    roots.check(&dir.join(FILE), crate::file_access::Access::Write)?;
                }
                write_file(&dir, text.as_deref())?;
            }
            Place::Library(name) => self.library.as_mut().ok_or("no library")?.put_settings(&name, text.clone())?,
            Place::Session => {}
        }
        self.own_settings = Local { text, unreadable: None };
        Ok(())
    }

    /// The settings as the session holds them, for the library to keep with a project saved in
    /// it.
    pub(crate) fn project_settings_text(&self) -> Option<String> {
        self.own_settings.text.clone()
    }

    /// Writes the settings into the project's new folder, after it was saved there: the settings
    /// go with this copy. Nothing is read from the folder's own file, which is replaced.
    pub(crate) fn project_settings_moved(&mut self) -> Result<()> {
        if self.own_settings.unreadable.is_some() {
            return Ok(());
        }
        let text = self.own_settings.text.clone();
        self.keep_project_settings(text)
    }

    /// The open project's own settings, as this copy keeps them now.
    pub fn project_settings(&self) -> ProjectSettings {
        if let Some(why) = &self.own_settings.unreadable {
            return ProjectSettings {
                exists: true,
                problems: vec![format!("{FILE} could not be read, so none of its settings is used: {why}")],
                ..ProjectSettings::default()
            };
        }
        ProjectSettings::read(self.own_settings.text.as_deref(), &self.project)
    }

    /// The build options builds of the open project use: the user's (`settings.build`), with
    /// those the project sets instead.
    pub fn build_options(&self) -> Options {
        self.project_settings().apply(self.settings.build)
    }

    /// Makes the main document the one the project's settings name, when they name one.
    pub(crate) fn follow_project_main(&mut self) {
        let Some(main) = self.project_settings().main() else { return };
        if self.project.chosen_main() != Some(&main) {
            let _ = self.project.set_main(&main);
        }
    }

    /// Sets the project's setting `name` to `value`, or with `None` takes it out, so the user's
    /// own applies again. Writes the file at once where the project is kept (made when needed,
    /// removed once it sets nothing), as the project's hidden messages are: it is no file of the
    /// project, so the project has no unsaved change for it. A change makes the PDF stale.
    pub fn set_project_setting(&mut self, name: &str, value: Option<&Value>) -> Result<()> {
        let key = key(name)
            .ok_or_else(|| format!("`{name}` is not a project setting: they are {}.", KEYS.iter().map(|k| k.name).collect::<Vec<_>>().join(", ")))?;
        let value = value.map(|v| check(key, v, &self.project)).transpose()?;
        if let Some(why) = &self.own_settings.unreadable {
            return Err(format!("{FILE} could not be read, so TeXCraft does not change it: {why}"));
        }
        let old = self.own_settings.text.clone();
        if let Some(text) = &old
            && let Err(e) = toml::from_str::<toml::Table>(text)
        {
            return Err(format!("{FILE} is not valid TOML, so TeXCraft does not change it: {}", e.message()));
        }
        let text = edited(old.as_deref().unwrap_or(HEADER), key.name, value.as_ref());
        // What was written reads back as what was set, or nothing is written.
        let back = ProjectSettings::read(Some(&text), &self.project);
        if back.get(key.name) != value.as_ref() {
            return Err(format!("{FILE} could not be changed: its line for `{}` is not one TeXCraft can rewrite.", key.name));
        }
        self.keep_project_settings((!empty(&text)).then_some(text))?;
        if key.name == "main" {
            match back.main() {
                Some(main) => self.project.set_main(&main).map_err(|e| e.to_string())?,
                None => self.project.choose_main(),
            }
        }
        self.built_revision = None;
        Ok(())
    }

    /// Takes every setting TeXCraft knows out of the project's file, so the user's own apply
    /// again; the file goes when nothing else is left in it.
    pub fn reset_project_settings(&mut self) -> Result<()> {
        let set: Vec<&'static str> = self.project_settings().values().keys().copied().collect();
        for name in set {
            self.set_project_setting(name, None)?;
        }
        Ok(())
    }

    /// What `project.settings` says: each setting's value in the project (`null`: the user's
    /// applies), the value used, and the problems of the file.
    pub(crate) fn project_settings_info(&self) -> Value {
        let project = self.project_settings();
        let used = self.build_options();
        let user = self.settings.build;
        let mut settings = serde_json::Map::new();
        for k in KEYS {
            let (in_use, users) = match k.name {
                "main" => {
                    (json!(self.project.chosen_main().map(ProjectPath::as_str)), json!(self.project.found_main().map(|p| p.as_str().to_owned())))
                }
                "engine" => (json!(used.engine), json!(user.engine)),
                "output" => (json!(used.output), json!(user.output)),
                "pdfx" => (json!(used.pdfx), json!(user.pdfx)),
                "bleed_mm" => (json!(used.bleed_mm), json!(user.bleed_mm)),
                "crop_marks" => (json!(used.crop_marks), json!(user.crop_marks)),
                "spelling_language" => {
                    (json!(project.spelling_language().unwrap_or(&self.settings.spelling.language)), json!(self.settings.spelling.language))
                }
                // The editor's own: the window knows the user's.
                _ => (project.get(k.name).cloned().unwrap_or(Value::Null), Value::Null),
            };
            settings.insert(k.name.to_owned(), json!({"project": project.get(k.name), "used": in_use, "user": users}));
        }
        let kept = match self.settings_place(self.dir.as_deref()) {
            Place::Folder(_) => "folder",
            Place::Library(_) => "library",
            Place::Session => "session",
        };
        json!({"file": FILE, "kept": kept, "exists": project.exists, "settings": settings, "problems": project.problems})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_set_in_place_and_comments_and_tables_stay() {
        let text = "# ours\nengine = \"lualatex\"\nfuture = 1\n\n[later]\nengine = \"x\"\n";
        let set = edited(text, "engine", Some(&json!("pdflatex")));
        assert!(set.contains("# ours") && set.contains("future = 1") && set.contains("[later]\nengine = \"x\""), "{set}");
        assert_eq!(set.matches("pdflatex").count(), 1, "{set}");
        let added = edited(text, "crop_marks", Some(&json!(false)));
        let table: toml::Table = toml::from_str(&added).unwrap_or_default();
        assert_eq!(table.get("crop_marks").and_then(toml::Value::as_bool), Some(false), "{added}");
        let gone = edited(text, "engine", None);
        let table: toml::Table = toml::from_str(&gone).unwrap_or_default();
        assert!(table.get("engine").is_none() && table.get("later").is_some(), "{gone}");
    }

    #[test]
    fn strings_are_escaped() {
        let value = json!("a \"b\" \\ c");
        let text = edited("", "main", Some(&value));
        let table: toml::Table = toml::from_str(&text).unwrap_or_default();
        assert_eq!(table.get("main").and_then(toml::Value::as_str), value.as_str(), "{text}");
    }
}
