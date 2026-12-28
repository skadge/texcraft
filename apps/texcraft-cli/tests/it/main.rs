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

/// Runs `commands` through `texcraft-cli mcp`, in order: the last one's answer.
fn agent(root: &std::path::Path, texinputs: &str, commands: &[(&str, serde_json::Value)]) -> Result<serde_json::Value, Box<dyn std::error::Error>> {
    use std::io::{BufRead, Write};
    let mut child = Command::new(env!("CARGO_BIN_EXE_texcraft-cli"))
        .arg("mcp")
        .args(["--automation-read-root", &root.to_string_lossy(), "--automation-write-root", &root.to_string_lossy()])
        .env("TEXINPUTS", texinputs)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()?;
    let mut to = child.stdin.take().ok_or("no stdin")?;
    let mut from = std::io::BufReader::new(child.stdout.take().ok_or("no stdout")?).lines();
    let mut ask = |id: usize, method: &str, params: serde_json::Value| -> Result<serde_json::Value, Box<dyn std::error::Error>> {
        writeln!(to, "{}", serde_json::json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))?;
        to.flush()?;
        Ok(serde_json::from_str(&from.next().ok_or("no answer")??)?)
    };
    ask(0, "initialize", serde_json::json!({"protocolVersion": "2024-11-05", "capabilities": {}, "clientInfo": {"name": "test", "version": "1"}}))?;
    let mut answers = Vec::new();
    for (i, (command, params)) in commands.iter().enumerate() {
        answers.push(ask(i + 1, "tools/call", serde_json::json!({"name": "command_run", "arguments": {"command": command, "params": params}}))?);
    }
    drop(to);
    child.wait()?;
    Ok(answers.into())
}

/// The zip of a project's sources compiles in a folder of its own, without the person's
/// `TEXINPUTS`: the style found there, and the one it loads, are in it.
#[test]
fn a_project_exported_as_a_zip_compiles_elsewhere() -> Result<(), Box<dyn std::error::Error>> {
    let top = std::env::temp_dir().join(format!("texcraft-cli-zip-{}", std::process::id()));
    let project = top.join("paper");
    for folder in ["paper/text", "paper/chapters", "styles/lab"] {
        std::fs::create_dir_all(top.join(folder))?;
    }
    std::fs::write(
        project.join("text/main.tex"),
        "\\documentclass{article}\n\\usepackage{lab}\n\\begin{document}\n\\labword \\input{../chapters/one}\n\\end{document}\n",
    )?;
    std::fs::write(project.join("chapters/one.tex"), "One.\n")?;
    std::fs::write(top.join("styles/lab/lab.sty"), "\\ProvidesPackage{lab}\n\\RequirePackage{labwords}\n")?;
    std::fs::write(top.join("styles/lab/labwords.sty"), "\\ProvidesPackage{labwords}\n\\newcommand\\labword{Found.}\n")?;
    let sep = if cfg!(windows) { ";" } else { ":" };
    let at = |path: &str| serde_json::json!({"path": top.join(path).to_string_lossy()});
    let zip = top.join("paper.zip");
    let said = agent(
        &top,
        &format!("../../styles//{sep}"),
        &[
            ("project.open", at("paper")),
            ("build.export", serde_json::json!({"format": "zip", "path": zip.to_string_lossy()})),
            // Unzipped into a new folder.
            ("project.import", serde_json::json!({"source": zip.to_string_lossy()})),
            ("project.save_as", at("elsewhere")),
        ],
    )?;
    let out = Command::new(env!("CARGO_BIN_EXE_texcraft-cli")).args(["compile", "elsewhere", "--missing-packages", "off"]).current_dir(&top).output();
    let made = top.join("elsewhere/output.pdf").is_file();
    std::fs::remove_dir_all(&top)?;
    assert!(made, "{said}\n{out:?}");
    Ok(())
}
