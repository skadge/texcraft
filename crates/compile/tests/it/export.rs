//! Exports through retex itself.

use std::sync::Arc;

use texcraft_compile::{Backend, Export, ExportLayout, Job};
use texcraft_project::ProjectPath;

#[test]
fn retex_exports_a_document_to_html_with_its_text() -> Result<(), String> {
    let dir = std::env::temp_dir().join(format!("texcraft-export-{}", std::process::id()));
    let backend = texcraft_compile::retex_backend::Retex::new(Some(dir.clone()));
    let export = backend.exporter().ok_or("retex has no exporter")?;
    let source = "\\documentclass{article}\n\\begin{document}\nHello exported world.\n\\end{document}\n";
    let main = ProjectPath::new("main.tex").map_err(|e| e.to_string())?;
    let job = Job {
        files: vec![(main.clone(), Arc::from(source.as_bytes()))],
        main,
        id: 1,
        options: Default::default(),
        project: None,
        packages: Default::default(),
        missing_packages: Default::default(),
        programs: false,
        folder: None,
    };
    let html = |layout| export(&job, Export::Html, Some(layout), "media").map(|html| String::from_utf8_lossy(&html.data).into_owned());
    let (simple, accurate) = (html(ExportLayout::Simple), html(ExportLayout::Accurate));
    let _ = std::fs::remove_dir_all(&dir);
    let (simple, accurate) = (simple?, accurate?);
    assert!(simple.contains("exported") && accurate.contains("exported"), "the text is not in the HTML");
    // The document's fonts are in the faithful page only.
    assert!(accurate.contains("@font-face") && !simple.contains("@font-face"), "both layouts give the same page");
    Ok(())
}

/// The files of the book are compressed; their names in the archive are not.
#[test]
fn retex_exports_a_document_to_an_epub_book() -> Result<(), String> {
    let dir = std::env::temp_dir().join(format!("texcraft-export-epub-{}", std::process::id()));
    let backend = texcraft_compile::retex_backend::Retex::new(Some(dir.clone()));
    let export = backend.exporter().ok_or("retex has no exporter")?;
    let source = "\\documentclass{article}\n\\begin{document}\n\\section{One}\nA formula, $x^2$.\n\\end{document}\n";
    let main = ProjectPath::new("main.tex").map_err(|e| e.to_string())?;
    let job = Job {
        files: vec![(main.clone(), Arc::from(source.as_bytes()))],
        main,
        id: 1,
        options: Default::default(),
        project: None,
        packages: Default::default(),
        missing_packages: Default::default(),
        programs: false,
        folder: None,
    };
    let book = export(&job, Export::Epub, None, "media");
    let _ = std::fs::remove_dir_all(&dir);
    let book = book?.data;
    let has = |what: &[u8]| book.windows(what.len()).any(|w| w == what);
    assert!(book.starts_with(b"PK") && has(b"application/epub+zip"), "not an EPUB file");
    assert!(has(b"META-INF/container.xml"), "the book has no container");
    Ok(())
}

#[test]
fn a_document_that_does_not_build_is_not_exported() -> Result<(), String> {
    let dir = std::env::temp_dir().join(format!("texcraft-export-bad-{}", std::process::id()));
    let backend = texcraft_compile::retex_backend::Retex::new(Some(dir.clone()));
    let export = backend.exporter().ok_or("retex has no exporter")?;
    let main = ProjectPath::new("main.tex").map_err(|e| e.to_string())?;
    let job = Job {
        files: vec![(main.clone(), Arc::from(&b"\\documentclass{article}\n\\begin{document}\n\\nosuchmacro\n\\end{document}\n"[..]))],
        main,
        id: 1,
        options: Default::default(),
        project: None,
        packages: Default::default(),
        missing_packages: Default::default(),
        programs: false,
        folder: None,
    };
    let result = export(&job, Export::Odt, None, "media");
    let _ = std::fs::remove_dir_all(&dir);
    assert!(result.is_err(), "a failed build was exported");
    Ok(())
}

/// Set in the process that [`an_export_after_the_warm_up_uses_the_same_tex_live`] starts.
const FRESH: &str = "TEXCRAFT_TEST_FRESH_PROCESS";

/// retex chooses the TeX Live of a process at its first build and refuses a later build with
/// other options (#99): an export after the warm-up failed with retex's "needs another process"
/// when the warm-up gave retex other download options than the export. The warm-up must be the process's first build,
/// so the steps run in a process of their own.
#[test]
fn an_export_after_the_warm_up_uses_the_same_tex_live() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let out = std::process::Command::new(exe)
        .args(["--exact", "export::warm_up_then_export", "--nocapture"])
        .env(FRESH, "1")
        .output()
        .map_err(|e| e.to_string())?;
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{said}{}", String::from_utf8_lossy(&out.stderr));
    assert!(said.contains("1 passed"), "the steps did not run: {said}");
    Ok(())
}

/// The steps of [`an_export_after_the_warm_up_uses_the_same_tex_live`]; nothing in a shared
/// process, where another test's build came first.
#[test]
fn warm_up_then_export() -> Result<(), String> {
    if std::env::var_os(FRESH).is_none() {
        return Ok(());
    }
    let preparing = texcraft_compile::prepare_in_background(texcraft_compile::Engine::PdfLatex);
    let started = std::time::Instant::now();
    while preparing.stage().is_some() && started.elapsed() < std::time::Duration::from_secs(600) {
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let dir = std::env::temp_dir().join(format!("texcraft-export-warm-{}", std::process::id()));
    let backend = texcraft_compile::retex_backend::Retex::new(Some(dir.clone()));
    let export = backend.exporter().ok_or("retex has no exporter")?;
    let main = ProjectPath::new("main.tex").map_err(|e| e.to_string())?;
    let job = Job {
        files: vec![(main.clone(), Arc::from(&b"\\documentclass{article}\n\\begin{document}\nWarm.\n\\end{document}\n"[..]))],
        main,
        id: 1,
        options: Default::default(),
        project: None,
        packages: Default::default(),
        missing_packages: texcraft_compile::missing::MissingPackages::Auto,
        programs: false,
        folder: None,
    };
    let result = export(&job, Export::Pptx, None, "media");
    let _ = std::fs::remove_dir_all(&dir);
    result.map(|_| ())
}

/// In the browser, the exports of a visit are written in one folder: a second one was downloaded
/// with the first.
#[test]
fn an_export_goes_with_its_own_files_only() {
    let goes = |ext, path| texcraft_compile::goes_with_export("paper", ext, path);
    assert!(goes("md", "paper_files/picture1.png"), "Markdown's pictures are left behind");
    for other in ["paper.odt", "paper.html", "paper.idx", "paper-notes.txt", "paper_files.txt"] {
        assert!(!goes("md", other), "{other} goes with the Markdown document");
    }
    assert!(!goes("html", "paper_files/picture1.png"), "Markdown's pictures go with the HTML document");
}
