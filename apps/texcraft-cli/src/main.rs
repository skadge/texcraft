//! TeXCraft without a window.
//!
//! - `texcraft-cli compile FOLDER|FILE.tex [--output FILE.pdf] [--missing-packages auto|manual|off] [--shell-escape]`:
//!   builds the project in FOLDER, or FILE.tex as the main document of the folder it is in.
//! - `texcraft-cli mcp --automation-read-root DIR --automation-write-root DIR`: the agent tools
//!   over stdio; it refuses to start without both roots (AGENTS.md rule 18).

use std::path::PathBuf;
use std::process::ExitCode;

use serde_json::json;
use texcraft_engine::Session;
use texcraft_engine::file_access::AutomationRoots;

const USAGE: &str = "usage:
  texcraft-cli compile FOLDER|FILE.tex [--output FILE.pdf] [--missing-packages auto|manual|off] [--shell-escape]
  texcraft-cli mcp --automation-read-root DIR --automation-write-root DIR
  texcraft-cli --version

compile builds a project: FOLDER is the project's folder, built from its main document (the PDF
goes to FOLDER/output.pdf); FILE.tex is built as the main document of the folder it is in (the
PDF goes beside it, FILE.pdf). TeX Live packages that are not installed are not downloaded unless
--missing-packages auto says so; they come from TeX Live's repository.
--shell-escape lets the document run any program on this computer, as you, during this build:
only for documents you trust. Without it none is run, whatever was allowed in the window.";

fn main() -> ExitCode {
    // In a Flatpak, the host's TeX Live (#197): first, since it may start this program again
    // with TEXMFCNF set, which the build worker and its builds then inherit.
    texcraft_compile::host_texlive::use_host_texlive();
    // Started again as the build worker (retex's `worker`): run that, and nothing else.
    if let Some(code) = texcraft_compile::worker_entry() {
        return code;
    }
    // Builds go to a worker running this program, as in the window: only it downloads missing
    // packages (`--missing-packages auto`); a build in this process never does.
    texcraft_compile::use_this_program_as_worker();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("compile") => compile(&args[1..]),
        Some("mcp") => mcp(&args[1..]),
        Some("--version") => {
            println!("texcraft-cli {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Some("--help" | "-h") => {
            println!("{USAGE}");
            Ok(())
        }
        _ => Err(USAGE.to_owned()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

/// `--name VALUE` or `--name=VALUE`, repeatable.
fn values(args: &[String], name: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if let Some(v) = a.strip_prefix(&format!("{name}=")) {
            out.push(v.to_owned());
        } else if a == name {
            let v = args.get(i + 1).ok_or_else(|| format!("{name} needs a value"))?;
            out.push(v.clone());
            i += 1;
        }
        i += 1;
    }
    Ok(out)
}

fn mcp(args: &[String]) -> Result<(), String> {
    for a in args {
        let known = ["--automation-read-root", "--automation-write-root"].iter().any(|k| a == k || a.starts_with(&format!("{k}=")));
        if a.starts_with('-') && !known {
            return Err(format!("unknown option {a}\n{USAGE}"));
        }
    }
    let read: Vec<PathBuf> = values(args, "--automation-read-root")?.into_iter().map(PathBuf::from).collect();
    let write: Vec<PathBuf> = values(args, "--automation-write-root")?.into_iter().map(PathBuf::from).collect();
    let roots = AutomationRoots::new(&read, &write)?;
    let templates = dirs::data_dir().map(|d| d.join("TeXCraft").join("templates"));
    texcraft_mcp::serve(roots, templates).map_err(|e| format!("mcp: {e}"))
}

fn compile(args: &[String]) -> Result<(), String> {
    let given = args.first().filter(|a| !a.starts_with('-')).ok_or_else(|| USAGE.to_owned())?;
    let output = values(args, "--output")?.pop();
    let missing = values(args, "--missing-packages")?.pop();
    // A .tex file: its folder, with it as the main document.
    let given = PathBuf::from(given);
    let (folder, main, default_output) = if given.is_file() {
        if given.extension().is_none_or(|e| e != "tex") {
            return Err(format!("{}: give the project's folder or a .tex file", given.display()));
        }
        let folder = given.parent().filter(|p| !p.as_os_str().is_empty()).map_or_else(|| PathBuf::from("."), PathBuf::from);
        let name = given.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        (folder, Some(name), given.with_extension("pdf"))
    } else {
        let out = given.join("output.pdf");
        (given, None, out)
    };
    // Without the TeX Live packages shipped beside the program, builds fall back to an installed
    // TeX Live and downloads: said before the build, with where the file was looked for.
    if let Some(note) = texcraft_compile::texlive_bundle::missing_note() {
        eprintln!("note: {note}");
    }
    let mut session = Session::new();
    if let Some(missing) = &missing {
        if missing == "ask" {
            return Err("--missing-packages takes auto, manual or off: without a window nothing can ask".to_owned());
        }
        session.execute("build.missing_packages", &json!({"value": missing}))?;
    }
    // Typed for this build: what the window allowed for a project is not used here.
    if args.iter().any(|a| a == "--shell-escape") {
        session.allow_programs_this_run()?;
    }
    session.execute("project.open", &json!({"path": folder.display().to_string()}))?;
    if let Some(main) = main {
        // Also the file shown, since a build follows the document shown when it is one.
        session.execute("file.set_main", &json!({"path": main}))?;
        session.execute("file.open", &json!({"path": main}))?;
    }
    let result = session.execute("build.compile", &json!({"wait": true}))?;
    if let Some(diagnostics) = result.get("diagnostics").and_then(|d| d.as_array()) {
        for d in diagnostics {
            let place = match (d["file"].as_str(), d["line"].as_u64()) {
                (Some(f), Some(l)) => format!("{f}:{l}: "),
                (Some(f), None) => format!("{f}: "),
                _ => String::new(),
            };
            eprintln!("{place}{}: {}", d["severity"].as_str().unwrap_or("note"), d["message"].as_str().unwrap_or_default());
        }
    }
    // Without a window nothing asks about missing packages: the setting says what was done.
    if let Some(lacked) = result["missingPackages"]["lacked"].as_array() {
        let names: Vec<&str> = lacked.iter().map(|l| l["package"].as_str().or(l["file"].as_str()).unwrap_or("TeX Live")).collect();
        eprintln!("missing TeX Live packages: {}", names.join(", "));
        if result["missingPackages"]["downloads"].as_bool() == Some(true) {
            eprintln!("{}", result["missingPackages"]["how"].as_str().unwrap_or_default());
        } else {
            eprintln!("Nothing was downloaded: --missing-packages auto downloads them from TeX Live's repository.");
        }
    }
    if result["lackedPrograms"].as_bool() == Some(true) {
        eprintln!("The document asked to run programs, and none was run: --shell-escape lets it. Only for documents you trust.");
    }
    let status = result["result"]["status"].as_str().unwrap_or("none");
    if status == "unavailable" {
        return Err(result["result"]["reason"].as_str().unwrap_or("no engine").to_owned());
    }
    let pdf = session.pdf().ok_or("the build wrote no PDF")?;
    let target = output.map_or(default_output, PathBuf::from);
    texcraft_engine::project::write_file(&target, pdf.as_slice()).map_err(|e| format!("writing {}: {e}", target.display()))?;
    eprintln!("wrote {} ({} pages, {:.1} s)", target.display(), result["pages"], result["seconds"].as_f64().unwrap_or(0.0));
    Ok(())
}
