//! #206: a project's own settings, kept with this copy of it (`.retex/texcraft-project.toml` in its
//! folder, or with the project in the browser's library), never as one of its files. A setting the
//! project sets overrides the user's in its builds and spelling, and taken out lets the user's
//! apply again.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use texcraft_compile::{Backend, Engine, Job, Options, Outcome, Output};
use texcraft_engine::Session;
use texcraft_engine::spelling::LanguageFrom;

type R = Result<(), Box<dyn std::error::Error>>;

/// Records each job's main document and options.
struct Recording(Arc<Mutex<Vec<(String, Options)>>>);

impl Backend for Recording {
    fn name(&self) -> String {
        "test".to_owned()
    }
    fn compile(&mut self, job: &Job) -> Outcome {
        if let Ok(mut seen) = self.0.lock() {
            seen.push((job.main.as_str().to_owned(), job.options));
        }
        Outcome::unavailable(job.id, "")
    }
}

type Seen = Arc<Mutex<Vec<(String, Options)>>>;

fn session() -> Result<(Session, Seen), Box<dyn std::error::Error>> {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let mut s = Session::with_backend(Box::new(Recording(seen.clone())));
    s.execute("file.write", &json!({"path": "main.tex", "text": "\\documentclass{article}\n"}))?;
    s.execute("file.new", &json!({"path": "thesis.tex", "text": "\\documentclass{book}\n"}))?;
    Ok((s, seen))
}

/// The last build's main document and options.
fn built(s: &mut Session, seen: &Seen) -> Result<(String, Options), Box<dyn std::error::Error>> {
    s.execute("build.compile", &json!({"wait": true}))?;
    let last = seen.lock().map_err(|e| e.to_string())?.last().cloned();
    last.ok_or_else(|| "no build ran".into())
}

/// A folder of its own for test `name`, empty.
fn temp(name: &str) -> std::io::Result<PathBuf> {
    let dir = std::env::temp_dir().join(format!("texcraft-it-{}-project-settings-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// The settings file of the project folder `dir`, if it has one.
fn file_in(dir: &Path) -> Option<String> {
    std::fs::read_to_string(dir.join(".retex/texcraft-project.toml")).ok()
}

/// The paths of the open project's files.
fn paths(s: &Session) -> Vec<String> {
    s.project().paths().map(|p| p.as_str().to_owned()).collect()
}

#[test]
fn the_projects_engine_and_pdf_override_the_users_in_its_builds_until_reset() -> R {
    let (mut s, seen) = session()?;
    s.execute("build.options", &json!({"engine": "lualatex"}))?;
    let info = s.execute("project.settings", &json!({"engine": "pdflatex", "output": "print"}))?;
    assert_eq!(info["settings"]["engine"], json!({"project": "pdflatex", "used": "pdflatex", "user": "lualatex"}), "{info}");
    assert!(s.is_stale(), "a project setting changed and no new build is asked for");
    let (_, options) = built(&mut s, &seen)?;
    assert_eq!((options.engine, options.output), (Engine::PdfLatex, Output::Print));
    // The user's own setting is not changed by the project's.
    assert_eq!(s.settings.build.engine, Engine::LuaLatex);
    assert_eq!(s.execute("build.options", &json!({}))?["engine"], "lualatex");

    // One taken out: the user's applies again; the other stays.
    s.execute("project.settings", &json!({"engine": null}))?;
    let (_, options) = built(&mut s, &seen)?;
    assert_eq!((options.engine, options.output), (Engine::LuaLatex, Output::Print));
    s.execute("project.reset_settings", &json!({}))?;
    let (_, options) = built(&mut s, &seen)?;
    assert_eq!((options.engine, options.output), (Engine::LuaLatex, Output::Screen));
    assert!(!s.project_settings().exists, "the settings stay though they set nothing");
    assert!(s.execute("project.reset_settings", &json!({})).is_err(), "reset with nothing to reset said it did something");
    Ok(())
}

#[test]
fn the_settings_and_the_main_document_stay_with_the_projects_folder_but_are_none_of_its_files() -> R {
    let dir = temp("folder")?;
    let (mut s, _) = session()?;
    let files = paths(&s);
    // main.tex is the one TeXCraft finds: choosing it keeps nothing.
    s.execute("file.set_main", &json!({"path": "main.tex"}))?;
    assert!(!s.project_settings().exists, "choosing the document found by itself made settings");
    // Set before the project has a folder: kept in the session, then written with the project.
    let set = s.execute("file.set_main", &json!({"path": "thesis.tex"}))?;
    assert_eq!(set["kept"], true, "{set}");
    s.execute("project.settings", &json!({"engine": "pdflatex", "bleed_mm": 5, "crop_marks": false, "spelling_language": "fr"}))?;
    assert_eq!(paths(&s), files, "the settings became a file of the project");
    let saved = s.execute("project.save_as", &json!({"path": dir.display().to_string()}))?;
    assert!(saved["history"]["commit"].is_string(), "{saved}");
    assert!(file_in(&dir).is_some_and(|t| t.contains("engine = \"pdflatex\"")), "the settings were not written into the folder's .retex");
    assert!(!dir.join("texcraft.toml").exists());
    // Set once the project has a folder: written there at once, with no unsaved change.
    s.execute("project.settings", &json!({"reflow_width": 72}))?;
    assert!(file_in(&dir).is_some_and(|t| t.contains("reflow_width = 72")), "a change was not written at once");
    assert!(!s.is_dirty(), "a project setting made the project's files unsaved");

    let seen = Arc::new(Mutex::new(Vec::new()));
    let mut again = Session::with_backend(Box::new(Recording(seen.clone())));
    again.execute("project.open", &json!({"path": dir.display().to_string()}))?;
    assert_eq!(paths(&again), files, "the settings file was loaded as a file of the project");
    assert_eq!(again.project().chosen_main().map(|p| p.as_str()), Some("thesis.tex"), "the main document chosen was not kept");
    let (main, options) = built(&mut again, &seen)?;
    assert_eq!((main.as_str(), options.engine, options.bleed_mm, options.crop_marks), ("thesis.tex", Engine::PdfLatex, 5.0, false));
    assert_eq!(again.spelling_language(), ("fr".to_owned(), LanguageFrom::Project));
    // Versions leave them out.
    let commit = again.execute("history.list", &json!({}))?["commits"][0]["id"].as_str().map(str::to_owned).ok_or("no commit")?;
    assert!(again.execute("history.show", &json!({"commit": commit, "path": "thesis.tex"})).is_ok());
    for path in [".retex/texcraft-project.toml", "texcraft.toml"] {
        assert!(again.execute("history.show", &json!({"commit": commit, "path": path})).is_err(), "a version holds {path}");
    }
    std::fs::remove_dir_all(&dir)?;
    Ok(())
}

#[test]
fn deleting_the_build_files_keeps_the_settings() -> R {
    let dir = temp("clean")?;
    std::fs::write(dir.join("main.tex"), "\\documentclass{article}\n")?;
    // A build of retex's own in the project's folder, beside the settings.
    std::fs::create_dir_all(dir.join(".retex/main-0badcafe"))?;
    std::fs::write(dir.join(".retex/main-0badcafe/main.aux"), "\\relax\n")?;
    let cache = dir.join("cache");
    let mut s = Session::with_backend(texcraft_compile::default_backend(Some(cache.clone())));
    s.execute("project.open", &json!({"path": dir.display().to_string()}))?;
    s.execute("project.settings", &json!({"engine": "pdflatex"}))?;
    std::fs::create_dir_all(cache.join("out"))?;
    s.execute("build.clean", &json!({}))?;
    assert!(!cache.exists(), "the build files were not deleted");
    assert!(file_in(&dir).is_some_and(|t| t.contains("pdflatex")), "deleting the build files deleted the project's settings");
    assert_eq!(s.build_options().engine, Engine::PdfLatex);
    std::fs::remove_dir_all(&dir)?;
    Ok(())
}

#[test]
fn texcrafts_changes_keep_the_files_comments_and_unknown_keys_and_its_problems_are_said() -> R {
    let dir = temp("comments")?;
    std::fs::write(dir.join("main.tex"), "\\documentclass{article}\n")?;
    std::fs::create_dir_all(dir.join(".retex"))?;
    std::fs::write(dir.join(".retex/texcraft-project.toml"), "# Our lab's settings\nengine = \"xetex\"\nfrom_the_future = 1\n")?;
    let seen = Arc::new(Mutex::new(Vec::new()));
    let mut s = Session::with_backend(Box::new(Recording(seen.clone())));
    s.execute("project.open", &json!({"path": dir.display().to_string()}))?;
    let info = s.execute("project.settings", &json!({}))?;
    let problems: Vec<&str> = info["problems"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    assert!(problems.iter().any(|p| p.contains("`engine`")) && problems.iter().any(|p| p.contains("from_the_future")), "{info}");
    assert_eq!(info["settings"]["engine"]["project"], Value::Null, "a value that is not valid is used");
    assert_eq!(built(&mut s, &seen)?.1.engine, Engine::Auto);

    s.execute("project.settings", &json!({"engine": "pdflatex"}))?;
    let now = file_in(&dir).unwrap_or_default();
    assert!(now.contains("# Our lab's settings") && now.contains("from_the_future = 1") && !now.contains("xetex"), "{now}");

    for bad in [json!({"engine": "xetex"}), json!({"main": "nowhere.tex"}), json!({"bleed_mm": 100}), json!({"colour": "red"})] {
        assert!(s.execute("project.settings", &bad).is_err(), "{bad} was taken");
    }
    // A file that is not TOML is not rewritten, and none of it is used.
    std::fs::write(dir.join(".retex/texcraft-project.toml"), "engine = \n")?;
    s.execute("project.open", &json!({"path": dir.display().to_string()}))?;
    assert!(!s.execute("project.settings", &json!({}))?["problems"].as_array().is_none_or(Vec::is_empty));
    assert!(s.execute("project.settings", &json!({"engine": "lualatex"})).is_err(), "a broken file was rewritten");
    assert_eq!(file_in(&dir).as_deref(), Some("engine = \n"));
    std::fs::remove_dir_all(&dir)?;
    Ok(())
}
