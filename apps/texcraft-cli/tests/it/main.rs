//! `texcraft-cli` run as a program: what depends on its environment.

use std::process::Command;

/// Builds run in a copy of the project; the person's `TEXINPUTS` is relative to the project.
#[test]
fn a_relative_texinputs_is_searched_from_the_project() -> Result<(), Box<dyn std::error::Error>> {
    let top = std::env::temp_dir().join(format!("texcraft-cli-texinputs-{}", std::process::id()));
    let project = top.join("paper");
    std::fs::create_dir_all(&project)?;
    std::fs::create_dir_all(top.join("styles/lab"))?;
    std::fs::write(project.join("main.tex"), "\\documentclass{article}\n\\usepackage{lab}\n\\begin{document}\n\\labword\n\\end{document}\n")?;
    std::fs::write(top.join("styles/lab/lab.sty"), "\\ProvidesPackage{lab}\n\\newcommand\\labword{Found.}\n")?;
    let sep = if cfg!(windows) { ";" } else { ":" };
    let out = Command::new(env!("CARGO_BIN_EXE_texcraft-cli"))
        .args(["compile", "main.tex", "--missing-packages", "off"])
        .current_dir(&project)
        .env("TEXINPUTS", format!("../styles//{sep}"))
        .output()?;
    let made = project.join("main.pdf").is_file();
    std::fs::remove_dir_all(&top)?;
    assert!(out.status.success() && made, "{}", String::from_utf8_lossy(&out.stderr));
    Ok(())
}
