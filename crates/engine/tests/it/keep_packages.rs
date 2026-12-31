//! Issue #273: the classes and packages a document uses, kept in its project, are those its builds
//! use from then on, whatever becomes of TeX Live's.

use std::path::PathBuf;

use serde_json::{Value, json};
use texcraft_engine::Session;
use texcraft_engine::file_access::AutomationRoots;

type R<T = ()> = Result<T, Box<dyn std::error::Error>>;

const MAIN: &str = "\\documentclass{article}\n\\usepackage{microtype}\n\\begin{document}\nSome \\textls{spaced} text.\n\\end{document}\n";
const STYLE: &str = "packages/latex/microtype/microtype.sty";
const LUA: &str = "packages/latex/microtype/microtype.lua";

/// A session on the document `main`, a folder deep, built by retex.
fn session(name: &str) -> R<(Session, PathBuf)> {
    let dir = std::env::temp_dir().join(format!("texcraft-keep-{name}-{}", std::process::id()));
    let mut s = Session::with_backend(Box::new(texcraft_compile::retex_backend::Retex::new(Some(dir.clone()))));
    s.execute("file.new", &json!({"path": "book/main.tex", "text": MAIN}))?;
    s.execute("file.set_main", &json!({"path": "book/main.tex"}))?;
    s.execute("file.delete", &json!({"path": "main.tex"}))?;
    Ok((s, dir))
}

/// The log of a build, which must succeed, on one line.
fn build(s: &mut Session) -> R<String> {
    let built = s.execute("build.compile", &json!({"wait": true}))?;
    assert_eq!(built["result"]["status"], "built", "{built}");
    Ok(s.last_outcome().ok_or("no build")?.log.replace('\n', ""))
}

fn text(s: &mut Session, path: &str) -> R<String> {
    Ok(s.execute("file.read", &json!({"path": path}))?["text"].as_str().ok_or("no text")?.to_owned())
}

fn has(list: &Value, path: &str) -> bool {
    list.as_array().is_some_and(|l| l.iter().any(|p| p == path))
}

#[test]
fn a_build_uses_the_packages_kept_with_the_project_until_they_are_updated() -> R {
    let (mut s, dir) = session("used")?;
    assert!(s.execute("build.keep_packages", &json!({})).is_err(), "packages were kept before a build said which");
    build(&mut s)?;
    let kept = s.execute("build.keep_packages", &json!({}))?;
    for file in [STYLE, LUA, "packages/latex/base/article.cls"] {
        assert!(has(&kept["added"], file), "{file} is not kept: {kept}");
    }
    // The kernel's own files must match the format, which is made from TeX Live's.
    let paths: Vec<String> = s.project().paths().map(|p| p.as_str().to_owned()).collect();
    assert!(!paths.iter().any(|p| p.contains("l3kernel") || p.contains("l3backend")), "{paths:?}");

    // Another version than TeX Live's, of the package and of its Lua module.
    let (style, lua) = (text(&mut s, STYLE)?, text(&mut s, LUA)?);
    s.execute("file.write", &json!({"path": STYLE, "text": style.replacen("\\ProvidesPackage", "\\typeout{KEPT STYLE}\\ProvidesPackage", 1)}))?;
    s.execute("file.write", &json!({"path": LUA, "text": format!("texio.write_nl('log', 'KEPT LUA')\n{lua}")}))?;
    let log = build(&mut s)?;
    assert!(log.contains("KEPT STYLE"), "the build used TeX Live's package");
    let said: Vec<&str> = s.last_outcome().ok_or("no build")?.diagnostics.iter().map(|d| d.message.as_str()).collect();
    assert!(said.is_empty(), "what a kept package says as it loads is shown as about the document: {said:?}");
    assert!(log.contains("KEPT LUA"), "the build used TeX Live's Lua module with the project's package");

    // A package the document uses since is added, and those there stay as they are.
    s.execute("file.write", &json!({"path": "book/main.tex", "text": MAIN.replacen("{microtype}", "{microtype,booktabs}", 1)}))?;
    build(&mut s)?;
    let more = s.execute("build.keep_packages", &json!({"update": false}))?;
    assert!(has(&more["added"], "packages/latex/booktabs/booktabs.sty") && more["updated"] == json!([]), "{more}");
    assert!(text(&mut s, STYLE)?.contains("KEPT STYLE"), "a kept package was replaced unasked");

    build(&mut s)?;
    let updated = s.execute("build.keep_packages", &json!({}))?;
    assert!(has(&updated["updated"], STYLE) && has(&updated["updated"], LUA) && updated["left"] == json!([]), "{updated}");
    assert_eq!((text(&mut s, STYLE)?, text(&mut s, LUA)?), (style, lua), "not TeX Live's again");

    // Taken out of the search folders, the copies are not used.
    s.execute("build.remove_search_folder", &json!({"folder": "packages"}))?;
    assert!(!text(&mut s, "book/latexmkrc")?.contains("packages//"), "latexmk still looks in the folder");
    let _ = std::fs::remove_dir_all(dir);
    Ok(())
}

/// AGENTS.md rule 18: an agent's session copies nothing from outside its roots into the project.
#[test]
fn an_agent_confined_to_its_roots_does_not_copy_tex_lives_files() -> R {
    let (mut s, dir) = session("confined")?;
    build(&mut s)?;
    let root = std::env::temp_dir().join(format!("texcraft-keep-root-{}", std::process::id()));
    std::fs::create_dir_all(&root)?;
    s.confine(AutomationRoots::new(std::slice::from_ref(&root), std::slice::from_ref(&root))?);
    let refused = s.execute("build.keep_packages", &json!({}));
    assert!(refused.as_ref().is_err_and(|e| e.contains("outside the roots")), "{refused:?}");
    assert!(s.project().paths().all(|p| !p.as_str().starts_with("packages/")), "the project changed");
    let _ = (std::fs::remove_dir_all(dir), std::fs::remove_dir_all(root));
    Ok(())
}
