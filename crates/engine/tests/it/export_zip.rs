//! `build.export` with `zip`: the project's sources, for someone else to compile. The zip that
//! compiles elsewhere, styles from the person's own folders included, is tested in texcraft-cli.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_engine::file_access::AutomationRoots;

type R = Result<(), Box<dyn std::error::Error>>;

/// A folder with a project in it, `paper`.
fn folder(name: &str, files: &[(&str, &str)]) -> std::io::Result<(PathBuf, PathBuf)> {
    let top = std::env::temp_dir().join(format!("texcraft-it-{}-zip-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&top);
    let paper = top.join("paper");
    for (path, text) in files {
        let path = paper.join(path);
        std::fs::create_dir_all(path.parent().unwrap_or(&paper))?;
        std::fs::write(path, text)?;
    }
    Ok((top, paper))
}

fn open(paper: &Path) -> Result<Session, String> {
    let mut s = Session::with_backend(Box::new(Unavailable("no engine".to_owned())));
    s.execute("project.open", &json!({"path": paper.display().to_string()}))?;
    Ok(s)
}

/// Exports to `to`: the command's answer, and the zip's files.
fn export(s: &mut Session, to: &Path) -> Result<(Value, BTreeMap<String, String>), Box<dyn std::error::Error>> {
    let done = s.execute("build.export", &json!({"format": "zip", "path": to.display().to_string()}))?;
    let bytes = std::fs::read(to)?;
    let mut zip = craft_zip::Archive::open(&bytes, craft_zip::Limits { max_entries: 1000, max_total_bytes: 1 << 20 }).map_err(|e| e.to_string())?;
    let mut files = BTreeMap::new();
    for i in 0..zip.len() {
        let name = zip.entry_name(i).map_err(|e| e.to_string())?.ok_or("a name that leaves the folder")?;
        let data = zip.read_index(i, 1 << 20).map_err(|e| e.to_string())?.ok_or("an unreadable file")?;
        files.insert(name, String::from_utf8_lossy(&data).into_owned());
    }
    Ok((done, files))
}

fn names(done: &Value, list: &str, name: &str) -> Vec<String> {
    done[list].as_array().into_iter().flatten().filter_map(|m| m[name].as_str().map(str::to_owned)).collect()
}

#[test]
fn the_zip_has_the_sources_as_the_editor_shows_them_and_not_what_builds_wrote() -> R {
    let main =
        "\\documentclass{house}\n\\begin{document}\n\\input{chapters/one}\\includegraphics{one}\n\\lstinputlisting{data/main.log}\n\\end{document}\n";
    let (top, paper) = folder(
        "sources",
        &[
            ("main.tex", main),
            ("house.cls", "\\LoadClass{article}"),
            ("chapters/one.tex", "Old."),
            // A figure built from its own document, a figure nothing names, and data that ends
            // like a build's file.
            ("one.tex", "\\documentclass{standalone}"),
            ("one.pdf", "%PDF one"),
            ("figures/spare.pdf", "%PDF spare"),
            ("data/run.log", "3 4"),
            ("data/main.log", "5 6"),
            ("refs.bib", "@book{a}"),
            ("main.pdf", "%PDF main"),
            ("main.log", "This is TeX"),
            ("main.synctex.gz", "x"),
            ("chapters/one.aux", "\\relax"),
            (".git/config", "[core]"),
            (".env", "TOKEN=1"),
        ],
    )?;
    let mut s = open(&paper)?;
    s.execute("file.write", &json!({"path": "chapters/one.tex", "text": "New."}))?;
    // In the project's folder, twice: the second zip does not hold the first.
    let to = paper.join("paper.zip");
    let (done, files) = export(&mut s, &to)?;
    let first = std::fs::read(&to)?;
    s.execute("file.import", &json!({"source": to.display().to_string()}))?;
    let (_, again) = export(&mut s, &to)?;
    let same = std::fs::read(&to)? == first;
    std::fs::remove_dir_all(&top)?;
    let have: Vec<&str> = files.keys().map(String::as_str).collect();
    assert_eq!(
        have,
        ["chapters/one.tex", "data/main.log", "data/run.log", "figures/spare.pdf", "house.cls", "main.tex", "one.pdf", "one.tex", "refs.bib"]
    );
    assert_eq!(files["chapters/one.tex"], "New.", "the zip has the file as last saved");
    let left_out = names(&done, "left_out", "path");
    assert_eq!(left_out, ["chapters/one.aux", "main.log", "main.pdf", "main.synctex.gz"], "left out without a word: {done}");
    assert!(names(&done, "missing", "file").is_empty(), "{done}");
    assert!(done["self_contained"].is_null(), "complete, with no build to tell the fonts: {done}");
    assert!(same && !again.contains_key("paper.zip"), "the same project gives another zip");
    Ok(())
}

#[test]
fn what_the_document_needs_from_outside_the_project_is_named_and_not_taken() -> R {
    let (top, paper) = folder("outside", &[("text/main.tex", ""), ("figures/in.png", "in")])?;
    std::fs::write(top.join("logo.png"), "secret logo")?;
    let logo = top.join("logo.png").display().to_string().replace('\\', "/");
    std::fs::write(
        paper.join("text/main.tex"),
        format!(
            "\\documentclass{{article}}\n\\usepackage{{graphicx}}\n\\begin{{document}}\n\\includegraphics{{../figures/in}}\n\
             \\includegraphics{{{logo}}}\n\\includegraphics{{../../logo}}\n% \\includegraphics{{commented}}\n\\includegraphics{{gone}}\n\\end{{document}}\n"
        ),
    )?;
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(top.join("logo.png"), paper.join("figures/linked.png"))?;
        std::os::unix::fs::symlink(paper.join("figures/in.png"), paper.join("figures/same.png"))?;
    }
    let (done, files) = export(&mut open(&paper)?, &top.join("out.zip"))?;
    std::fs::remove_dir_all(&top)?;
    let mut want = vec![logo.as_str(), "../../logo", "gone"];
    if cfg!(unix) {
        want.push("figures/linked.png");
        assert_eq!(files.get("figures/same.png").map(String::as_str), Some("in"), "a link inside the project");
    }
    let mut missing = names(&done, "missing", "file");
    missing.sort();
    want.sort();
    assert_eq!(missing, want, "{done}");
    assert_eq!(done["self_contained"], false);
    assert!(!files.values().any(|t| t.contains("secret logo")), "a file outside the project was taken");
    Ok(())
}

#[test]
fn an_agent_writes_the_zip_only_under_its_write_root() -> R {
    let (top, paper) = folder("agent", &[("main.tex", "\\documentclass{article}")])?;
    let mut s = Session::with_backend(Box::new(Unavailable("no engine".to_owned())));
    s.confine(AutomationRoots::new(std::slice::from_ref(&paper), std::slice::from_ref(&paper))?);
    s.execute("project.open", &json!({"path": paper.display().to_string()}))?;
    let refused = export(&mut s, &top.join("out.zip")).is_err() && !top.join("out.zip").exists();
    let allowed = export(&mut s, &paper.join("out.zip")).map(|(_, files)| files.len());
    std::fs::remove_dir_all(&top)?;
    assert!(refused, "written outside the root");
    assert_eq!(allowed?, 1);
    Ok(())
}
