//! Issue #111: a package the project keeps in a folder of its own (`style/lab.sty`) is not found
//! by a build until that folder is one of the project's search folders. The message says so in
//! TeXCraft's words and offers the folder; the command adds it to the project's latexmkrc, the
//! build then finds the file, and the setting stays with the project.

use serde_json::{Value, json};
use texcraft_compile::missing::Lack;
use texcraft_compile::{Backend, Diagnostic, Job, Outcome, Severity, Status, search};
use texcraft_engine::Session;

type R = Result<(), Box<dyn std::error::Error>>;

/// A build that, as retex does, finds `lab.sty` next to the main document or in a search folder
/// its job's latexmkrc names; it fails with retex's message (and its command-line advice)
/// otherwise.
struct LooksNextToMain;

fn message(severity: Severity, text: &str, file: &str, help: &[&str]) -> Diagnostic {
    Diagnostic {
        severity,
        message: text.into(),
        origin: None,
        file: Some(file.into()),
        line: Some(2),
        column: None,
        end_column: None,
        help: help.iter().map(|h| (*h).to_owned()).collect(),
        fixes: Vec::new(),
        noticed: None,
        category: None,
    }
}

impl Backend for LooksNextToMain {
    fn name(&self) -> String {
        "test".to_owned()
    }
    fn compile(&mut self, job: &Job) -> Outcome {
        let mut o = Outcome::unavailable(job.id, "");
        let rc = job.files.iter().find(|(p, _)| p.as_str() == "latexmkrc").map(|(_, b)| String::from_utf8_lossy(b).into_owned());
        let folders = search::read(&job.main, rc.as_deref(), job.files.iter().map(|(p, _)| p));
        let searched: Vec<String> = folders.searched().filter_map(|f| f.folder.clone()).collect();
        let found = job.files.iter().any(|(p, _)| p.as_str() == "lab.sty" || searched.iter().any(|d| p.as_str() == format!("{d}/lab.sty")));
        if found {
            o.status = Status::Built;
            return o;
        }
        o.status = Status::Failed;
        o.diagnostics = vec![message(
            Severity::Error,
            "package `lab` not found",
            "main.tex",
            &[
                "add the directory to the search path: TEXINPUTS=./style//: retex … (`//` also searches its subdirectories; the final `:` keeps the default path)",
                "or move lab.sty next to the document",
            ],
        )];
        o.missing = vec![Lack::File { file: "lab.sty".into(), package: None }];
        o
    }
}

fn session() -> Result<Session, String> {
    let mut s = Session::with_backend(Box::new(LooksNextToMain));
    s.execute("file.write", &json!({"path": "main.tex", "text": "\\documentclass{article}\n\\usepackage{lab}\n"}))?;
    s.execute("file.new", &json!({"path": "style/lab.sty", "text": "\\ProvidesPackage{lab}\n"}))?;
    Ok(s)
}

fn build(s: &mut Session) -> Result<Value, String> {
    s.execute("build.compile", &json!({"wait": true}))
}

fn folders(s: &mut Session) -> Result<Vec<Value>, String> {
    let info = s.execute("build.search_folders", &json!({}))?;
    Ok(info["folders"].as_array().cloned().unwrap_or_default())
}

#[test]
fn a_package_in_a_folder_of_the_project_is_found_once_the_offered_folder_is_searched() -> R {
    let mut s = session()?;
    let failed = build(&mut s)?;
    assert_eq!(failed["result"]["status"], "failed", "{failed}");
    let help: Vec<&str> = failed["diagnostics"][0]["help"].as_array().ok_or("no help")?.iter().filter_map(Value::as_str).collect();
    assert!(help.iter().all(|h| !h.contains("TEXINPUTS") && !h.contains("retex …")), "retex's shell advice is shown: {help:?}");
    assert!(help.iter().any(|h| h.contains("style/") && h.contains("search folders")), "the folder is not offered: {help:?}");
    assert!(failed["missingPackages"].is_null(), "the project's own package is taken for a TeX Live one: {failed}");
    let fix = failed["searchFolderFixes"].get(0).ok_or("no search folder offered")?.clone();
    assert_eq!((fix["diagnostic"].as_u64(), fix["folder"].as_str()), (Some(0), Some("style")), "{fix}");

    // The offer, run as an agent would.
    let command = fix["command"].as_str().ok_or("no command")?;
    let added = s.execute(command, &fix["params"])?;
    assert_eq!(added["added"], true, "{added}");
    let rc = s.execute("file.read", &json!({"path": "latexmkrc"}))?;
    assert!(rc["text"].as_str().is_some_and(|t| t.contains("ensure_path('TEXINPUTS', './style//');")), "{rc}");
    assert!(!s.execute(command, &fix["params"])?["added"].as_bool().unwrap_or(true), "a folder already searched was added twice");

    let built = build(&mut s)?;
    assert_eq!(built["result"]["status"], "built", "{built}");
    assert_eq!(built["searchFolderFixes"], json!([]));

    s.execute("build.remove_search_folder", &json!({"folder": "style"}))?;
    assert!(folders(&mut s)?.is_empty(), "the folder is still searched");
    assert_eq!(build(&mut s)?["result"]["status"], "failed", "a folder taken out is still searched");
    Ok(())
}

#[test]
fn the_search_folders_are_kept_in_the_projects_own_files() -> R {
    let dir = std::env::temp_dir().join(format!("texcraft-it-{}-search-folders", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut s = session()?;
    s.execute("build.add_search_folder", &json!({"folder": "style"}))?;
    s.execute("project.save_as", &json!({"path": dir.display().to_string()}))?;
    let mut again = Session::with_backend(Box::new(LooksNextToMain));
    again.execute("project.open", &json!({"path": dir.display().to_string()}))?;
    let kept = folders(&mut again)?;
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert_eq!((kept[0]["folder"].as_str(), kept[0]["subfolders"].as_bool()), (Some("style"), Some(true)), "{kept:?}");
    assert_eq!(build(&mut again)?["result"]["status"], "built", "the reopened project does not search its folder");
    assert!(again.execute("build.add_search_folder", &json!({"folder": "nowhere"})).is_err(), "a folder the project lacks was added");
    std::fs::remove_dir_all(&dir)?;
    Ok(())
}

/// #133: a document in a subfolder that uses a class at the project's top adds that folder.
#[test]
fn the_projects_top_folder_is_a_search_folder_for_a_document_in_a_subfolder() -> R {
    let mut s = Session::with_backend(Box::new(LooksNextToMain));
    s.execute("file.new", &json!({"path": "chapters/one/main.tex", "text": "\\documentclass{book-template}\n"}))?;
    s.execute("file.set_main", &json!({"path": "chapters/one/main.tex"}))?;
    s.execute("file.new", &json!({"path": "book-template.cls", "text": "\\ProvidesClass{book-template}\n"}))?;
    s.execute("build.add_search_folder", &json!({"folder": ""}))?;
    let kept = folders(&mut s)?;
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert_eq!(kept[0]["folder"].as_str(), Some(""), "{kept:?}");
    assert!(kept[0].get("problem").is_none(), "the top folder is not searched: {kept:?}");
    assert_eq!(kept[0]["subfolders"].as_bool(), Some(false), "the whole project is searched: {kept:?}");
    s.execute("build.remove_search_folder", &json!({"folder": ""}))?;
    assert!(folders(&mut s)?.is_empty(), "the top folder could not be removed");
    Ok(())
}

#[test]
fn the_top_folder_is_not_added_beside_a_main_document_at_the_top() -> R {
    let mut s = session()?;
    assert!(s.execute("build.add_search_folder", &json!({"folder": ""})).is_err(), "the main document's own folder was added");
    Ok(())
}

/// A build that finds `Lexend-ExtraLight` only in a folder the project's latexmkrc lists for
/// fonts, as retex does.
struct LooksForAFont;

impl Backend for LooksForAFont {
    fn name(&self) -> String {
        "test".to_owned()
    }
    fn compile(&mut self, job: &Job) -> Outcome {
        let mut o = Outcome::unavailable(job.id, "");
        let rc = job.files.iter().find(|(p, _)| p.as_str() == "latexmkrc").map(|(_, b)| String::from_utf8_lossy(b).into_owned());
        let folders = search::read(&job.main, rc.as_deref(), job.files.iter().map(|(p, _)| p));
        o.status = Status::Built;
        if !folders.covers("style/fonts", search::Kind::Fonts) {
            o.diagnostics = vec![message(
                Severity::Error,
                "font `Lexend-ExtraLight` not found",
                "style/lab.sty",
                &["or add the directory to the font search path: TEXFONTS=./style/fonts//: retex … (the final `:` keeps the default path)"],
            )];
        }
        o
    }
}

/// #271: a font the project keeps in a folder of its own is offered like a class or a package:
/// its folder, for fonts.
#[test]
fn a_font_in_a_folder_of_the_project_is_found_once_the_offered_folder_is_searched() -> R {
    let mut s = Session::with_backend(Box::new(LooksForAFont));
    s.execute("file.write", &json!({"path": "main.tex", "text": "\\documentclass{article}\n\\usepackage{lab}\n"}))?;
    s.execute("file.new", &json!({"path": "style/lab.sty", "text": "\\setmainfont{Lexend-ExtraLight}\n"}))?;
    s.execute("file.new", &json!({"path": "style/fonts/Lexend-ExtraLight.ttf", "text": "a font"}))?;
    // Searching the folder for packages does not find the font.
    s.execute("build.add_search_folder", &json!({"folder": "style"}))?;
    let failed = build(&mut s)?;
    let help = failed["diagnostics"][0]["help"].to_string();
    assert!(!help.contains("TEXFONTS") && help.contains("style/fonts/"), "retex's shell advice, or no folder: {help}");
    let fix = failed["searchFolderFixes"].get(0).ok_or("no search folder offered")?.clone();
    assert_eq!(s.execute(fix["command"].as_str().ok_or("no command")?, &fix["params"])?["added"], true, "{fix}");
    let rc = s.execute("file.read", &json!({"path": "latexmkrc"}))?;
    assert!(rc["text"].as_str().is_some_and(|t| t.contains("ensure_path('TEXFONTS', './style/fonts//');")), "{rc}");
    let built = build(&mut s)?;
    assert_eq!((&built["diagnostics"], &built["searchFolderFixes"]), (&json!([]), &json!([])), "{built}");
    s.execute("build.remove_search_folder", &json!({"folder": "style/fonts", "for": "fonts"}))?;
    let left = folders(&mut s)?;
    assert_eq!((left.len(), left[0]["folder"].as_str()), (1, Some("style")), "{left:?}");
    Ok(())
}
