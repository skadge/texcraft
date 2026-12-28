//! The shell escape (#195): a document runs programs only when its job says it may.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use texcraft_compile::retex_backend::Retex;
use texcraft_compile::{Backend, Engine, Export, Job, Outcome, programs};
use texcraft_project::ProjectPath;

/// A folder of the test's own, gone with it.
struct Temp(PathBuf);

impl Temp {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("texcraft-programs-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        Self(dir)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A document that asks, in every way it could, to run a program that makes `file`, after `first`
/// (its first lines).
fn document(first: &str, file: &Path) -> String {
    let file = file.display().to_string().replace('\\', "/");
    format!(
        "{first}\\documentclass{{article}}\n\\begin{{document}}\n\\ifdefined\\directlua\\directlua{{os.execute([[echo made > \"{file}\"]])}}\\fi\n\\ifdefined\\immediate\\immediate\\write18{{echo made > \"\\detokenize{{{file}}}\"}}\\fi\nHello.\n\\end{{document}}\n"
    )
}

fn job(text: &str, programs: bool) -> Result<Job, String> {
    let main = ProjectPath::new("main.tex").map_err(|e| e.to_string())?;
    Ok(Job {
        files: vec![(main.clone(), Arc::from(text.as_bytes()))],
        main,
        id: 1,
        options: Default::default(),
        project: None,
        packages: Default::default(),
        missing_packages: Default::default(),
        programs,
        folder: None,
    })
}

#[test]
fn a_document_runs_a_program_only_when_the_job_allows_it() -> Result<(), String> {
    let temp = Temp::new("build");
    let made = temp.0.join("made.txt");
    let mut backend = Retex::new(Some(temp.0.join("build")));
    let text = document("", &made);
    // LuaLaTeX runs a program from Lua, pdfLaTeX with `\write18`.
    for engine in [Engine::LuaLatex, Engine::PdfLatex] {
        let build = |programs| -> Result<Job, String> {
            let mut job = job(&text, programs)?;
            job.options.engine = engine;
            Ok(job)
        };
        let first = backend.compile(&build(false)?);
        assert!(first.pdf.is_some(), "{engine:?}: the document does not build: {:?}", first.diagnostics);
        assert!(!made.exists(), "{engine:?}: the document ran a program that was not allowed");
        let allowed = backend.compile(&build(true)?);
        assert!(allowed.pdf.is_some(), "{engine:?}: {:?}", allowed.diagnostics);
        assert!(made.exists(), "{engine:?}: the document could not run a program that was allowed");
        std::fs::remove_file(&made).map_err(|e| e.to_string())?;
        backend.compile(&build(false)?);
        assert!(!made.exists(), "{engine:?}: the permission outlived the job that had it");
    }
    Ok(())
}

#[test]
fn the_document_cannot_allow_itself() -> Result<(), String> {
    let temp = Temp::new("comments");
    let made = temp.0.join("made.txt");
    let mut backend = Retex::new(Some(temp.0.join("build")));
    for first in [
        "% !TEX program = lualatex -shell-escape\n",
        "% !TeX options = -shell-escape\n% !TEX TS-options = --shell-escape\n",
        "% arara: lualatex: { shell: yes }\n",
        "%& -shell-escape\n",
    ] {
        let mut job = job(&document(first, &made), false)?;
        // The project's own latexmkrc too.
        let rc = ProjectPath::new("latexmkrc").map_err(|e| e.to_string())?;
        job.files.push((rc, Arc::from(&b"$lualatex = 'lualatex -shell-escape %O %S';\n"[..])));
        job.choose_engine();
        backend.compile(&job);
        assert!(!made.exists(), "the document allowed itself to run programs with {first:?}");
    }
    Ok(())
}

#[test]
fn what_a_program_left_in_the_build_goes_with_the_permission() -> Result<(), String> {
    let temp = Temp::new("left");
    let mut backend = Retex::new(Some(temp.0.join("build")));
    let text = "\\documentclass{article}\n\\usepackage{shellesc}\n\\begin{document}\n\\ShellEscape{echo Shelled > left.tex}\n\\IfFileExists{left.tex}{\\typeout{LEFT-THERE}}{\\typeout{LEFT-ABSENT}}\n\\end{document}\n";
    let allowed = backend.compile(&job(text, true)?);
    assert!(allowed.log.contains("LEFT-THERE"), "the program's file is not read: {}", allowed.log);
    let denied = backend.compile(&job(text, false)?);
    assert!(denied.log.contains("LEFT-ABSENT"), "a build without the permission reads what a program made");
    Ok(())
}

#[test]
fn an_export_follows_the_permission() -> Result<(), String> {
    let temp = Temp::new("export");
    let made = temp.0.join("made.txt");
    let export = Retex::new(Some(temp.0.join("build"))).exporter().ok_or("retex has no exporter")?;
    let text = document("", &made);
    export(&job(&text, false)?, Export::Html, None, "media")?;
    assert!(!made.exists(), "an export ran a program that was not allowed");
    export(&job(&text, true)?, Export::Html, None, "media")?;
    assert!(made.exists(), "an export could not run a program that was allowed");
    Ok(())
}

fn advised(o: &Outcome) -> bool {
    o.diagnostics.iter().any(|d| d.help.iter().any(|h| h == "ADVICE"))
}

#[test]
fn a_build_that_lacked_the_permission_says_so_and_others_do_not() -> Result<(), String> {
    let temp = Temp::new("advice");
    let mut backend = Retex::new(Some(temp.0.join("build")));
    let body = |preamble: &str, text: &str| format!("\\documentclass{{article}}\n{preamble}\\begin{{document}}\n{text}\n\\end{{document}}\n");
    // As packages that need it complain (pyluatex's words).
    let package = body("\\makeatletter\\PackageError{PyLuaTeX}{Shell escape is required (add --shell-escape option)}{}\n", "Hello.");
    let mut o = backend.compile(&job(&package, false)?);
    assert!(programs::advise(&mut o, "ADVICE") && advised(&o), "{:?}", o.diagnostics);
    assert!(
        !o.diagnostics.iter().any(|d| d.help.iter().any(|h| h.contains("--shell-escape"))),
        "retex's command line is advised: {:?}",
        o.diagnostics
    );
    // A file only the refused program would have made.
    let lacking = body("\\usepackage{shellesc}\n", "\\ShellEscape{makethefile now}\\input{thefile}");
    let mut o = backend.compile(&job(&lacking, false)?);
    assert!(programs::advise(&mut o, "ADVICE") && advised(&o), "{:?}\n{}", o.diagnostics, o.log);
    assert!(o.diagnostics.iter().any(|d| d.message.contains("makethefile now")), "the program is not named: {:?}", o.diagnostics);
    let mut lacking = job(&body("", "\\immediate\\write18{makethefile now}\\input{thefile}"), false)?;
    lacking.options.engine = Engine::PdfLatex;
    let mut o = backend.compile(&lacking);
    assert!(programs::advise(&mut o, "ADVICE") && advised(&o), "pdfLaTeX: {:?}\n{}", o.diagnostics, o.log);
    // An error of another kind.
    let mut o = backend.compile(&job(&body("", "\\nosuchmacro"), false)?);
    assert!(!programs::advise(&mut o, "ADVICE") && !advised(&o), "{:?}", o.diagnostics);
    Ok(())
}
