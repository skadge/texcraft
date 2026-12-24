//! Letting a project's documents run programs (#195): off by default, allowed only by the window's
//! own call, for one folder on this computer, never by the project or a command.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde_json::json;
use texcraft_compile::{Backend, Job, Outcome, Status};
use texcraft_engine::Session;

/// Whether each job could run programs.
type Seen = Arc<Mutex<Vec<bool>>>;

struct Recording(Seen);

impl Backend for Recording {
    fn name(&self) -> String {
        "test".to_owned()
    }
    fn compile(&mut self, job: &Job) -> Outcome {
        if let Ok(mut seen) = self.0.lock() {
            seen.push(job.programs);
        }
        let mut o = Outcome::unavailable(job.id, "");
        o.status = Status::Failed;
        o.log = "runsystem(python3 plot.py)...disabled (restricted).\n".to_owned();
        o
    }
}

struct Temp(PathBuf);

impl Temp {
    fn new(name: &str) -> Result<Self, String> {
        let dir = std::env::temp_dir().join(format!("texcraft-programs-engine-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        Ok(Self(dir))
    }

    fn project(&self, name: &str) -> Result<PathBuf, String> {
        let dir = self.0.join(name);
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        std::fs::write(dir.join("main.tex"), "\\documentclass{article}\\begin{document}Hi\\end{document}").map_err(|e| e.to_string())?;
        Ok(dir)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn session() -> (Session, Seen) {
    let seen = Seen::default();
    (Session::with_backend(Box::new(Recording(seen.clone()))), seen)
}

fn open(s: &mut Session, dir: &Path) -> Result<(), String> {
    s.execute("project.open", &json!({"path": dir.display().to_string()})).map(drop)
}

/// What the window does once the person agreed.
fn agree(s: &mut Session) -> Result<(), String> {
    let folder = s.programs_folder().ok_or("no folder")?;
    s.allow_programs(&folder)
}

/// Builds, and says whether the build could run programs.
fn built_with(s: &mut Session, seen: &Seen) -> Result<bool, String> {
    s.execute("build.compile", &json!({"wait": true}))?;
    seen.lock().map_err(|e| e.to_string())?.last().copied().ok_or_else(|| "nothing was built".to_owned())
}

#[test]
fn builds_run_no_program_until_the_person_allows_it_and_again_once_it_is_taken_back() -> Result<(), String> {
    let temp = Temp::new("allow")?;
    let (mut s, seen) = session();
    open(&mut s, &temp.project("paper")?)?;
    assert!(!built_with(&mut s, &seen)?, "allowed by default");
    let lacked = s.execute("build.result", &json!({}))?;
    assert_eq!(lacked["lackedPrograms"], true, "{lacked}");
    assert!(lacked["diagnostics"].to_string().contains("Project Settings"), "the message does not point to the setting: {lacked}");

    agree(&mut s)?;
    assert!(s.is_stale(), "allowing it does not build again");
    assert!(built_with(&mut s, &seen)?, "the build does not have the permission given");

    let off = s.execute("project.programs", &json!({"allowed": false}))?;
    assert_eq!(off["allowed"], false, "{off}");
    assert!(s.is_stale(), "taking it back does not build again");
    assert!(!built_with(&mut s, &seen)?, "the permission outlived taking it back");
    assert!(s.program_folders().is_empty(), "the preferences would keep it");
    Ok(())
}

#[test]
fn no_command_gives_the_permission() -> Result<(), String> {
    let temp = Temp::new("commands")?;
    let (mut s, seen) = session();
    open(&mut s, &temp.project("paper")?)?;
    for allowed in [json!(true), json!("true"), json!(1)] {
        assert!(s.execute("project.programs", &json!({"allowed": allowed})).is_err(), "{allowed} was taken");
    }
    for name in ["programs", "shell_escape", "allowed"] {
        assert!(s.execute("project.settings", &json!({name: true})).is_err(), "{name} is a project setting");
        // An option `build.options` does not know is ignored.
        let _ = s.execute("build.options", &json!({name: true}));
    }
    assert!(!built_with(&mut s, &seen)?);
    Ok(())
}

#[test]
fn a_file_of_the_project_cannot_claim_the_permission() -> Result<(), String> {
    let temp = Temp::new("claims")?;
    let dir = temp.project("paper")?;
    let (mut s, seen) = session();
    open(&mut s, &dir)?;
    let folder = s.programs_folder().ok_or("no folder")?;
    std::fs::create_dir_all(dir.join(".retex")).map_err(|e| e.to_string())?;
    let claims = format!(
        "programs = true\nshell_escape = true\nengine = \"lualatex\"\n\n[[program_folders]]\nfolder = {}\n",
        serde_json::to_string(&folder).map_err(|e| e.to_string())?
    );
    std::fs::write(dir.join(texcraft_engine::project_settings::FILE), claims).map_err(|e| e.to_string())?;
    open(&mut s, &dir)?;
    assert!(s.project_settings().engine().is_some(), "the project's file is not read, so the test says nothing");
    assert!(!built_with(&mut s, &seen)?, "a file in the project allowed it");
    Ok(())
}

#[test]
fn the_permission_stays_with_the_folder_and_not_with_its_copies() -> Result<(), String> {
    let temp = Temp::new("copies")?;
    let dir = temp.project("paper")?;
    let (mut s, seen) = session();
    open(&mut s, &dir)?;
    agree(&mut s)?;
    // As a new start of TeXCraft reads it from the preferences.
    let kept = s.program_folders().to_vec();
    let (mut again, seen_again) = session();
    again.restore_program_folders(kept.clone());
    open(&mut again, &dir)?;
    assert!(built_with(&mut again, &seen_again)?, "the permission is not kept");
    // Another way to write the same folder is the same folder.
    open(&mut again, &dir.join("..").join("paper"))?;
    assert!(again.programs_allowed());

    open(&mut again, &temp.project("copy")?)?;
    assert!(!again.programs_allowed(), "another folder has it");

    // Saved elsewhere, then renamed, it is another folder.
    s.execute("project.save_as", &json!({"path": temp.0.join("elsewhere").display().to_string()}))?;
    assert!(!built_with(&mut s, &seen)?, "Save As took the permission along");
    open(&mut s, &dir)?;
    assert!(s.programs_allowed());
    s.execute("project.rename", &json!({"name": "renamed"}))?;
    assert!(!s.programs_allowed(), "a rename took the permission along");
    Ok(())
}

#[test]
fn another_project_saved_over_an_allowed_folder_does_not_get_its_permission() -> Result<(), String> {
    let temp = Temp::new("over")?;
    let dir = temp.project("paper")?;
    let (mut s, _) = session();
    open(&mut s, &dir)?;
    agree(&mut s)?;
    open(&mut s, &temp.project("other")?)?;
    s.execute("project.save_as", &json!({"path": dir.display().to_string()}))?;
    assert!(!s.programs_allowed());
    Ok(())
}

/// Where the system says when a folder was made.
#[test]
fn a_new_folder_at_the_same_place_does_not_have_it() -> Result<(), String> {
    let temp = Temp::new("again")?;
    let dir = temp.project("paper")?;
    if std::fs::metadata(&dir).and_then(|m| m.created()).is_err() || cfg!(windows) {
        // Windows gives a folder made again at once the first one's time (file tunnelling).
        return Ok(());
    }
    let (mut s, _) = session();
    open(&mut s, &dir)?;
    agree(&mut s)?;
    std::fs::remove_dir_all(&dir).map_err(|e| e.to_string())?;
    std::thread::sleep(std::time::Duration::from_millis(50));
    temp.project("paper")?;
    open(&mut s, &dir)?;
    assert!(!s.programs_allowed(), "a new download in the old one's place has its permission");
    Ok(())
}

#[test]
fn an_answer_for_another_project_or_one_with_no_folder_allows_nothing() -> Result<(), String> {
    let temp = Temp::new("answers")?;
    let (mut s, _) = session();
    s.execute("file.write", &json!({"path": "main.tex", "text": "x"}))?;
    assert!(s.programs_possible().is_err(), "offered for a project that is nowhere");
    open(&mut s, &temp.project("asked")?)?;
    let asked = s.programs_folder().ok_or("no folder")?;
    open(&mut s, &temp.project("swapped")?)?;
    assert!(s.allow_programs(&asked).is_err(), "the answer about one project was taken for another");
    assert!(!s.programs_allowed() && s.program_folders().is_empty());
    Ok(())
}

#[test]
fn confined_agents_never_have_it() -> Result<(), String> {
    let temp = Temp::new("agents")?;
    let dir = temp.project("paper")?;
    let (mut s, _) = session();
    open(&mut s, &dir)?;
    agree(&mut s)?;
    let roots = std::slice::from_ref(&temp.0);
    s.confine(texcraft_engine::file_access::AutomationRoots::new(roots, roots)?);
    assert!(!s.programs_allowed());
    assert!(agree(&mut s).is_err() && s.allow_programs_this_run().is_err());
    Ok(())
}
