//! Building the project and reading the results.

use serde_json::{Value, json};

use super::{CommandSpec, always, no_params};
use crate::{Result, Session};

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            id: "build.compile",
            label: "Compile",
            menu: &["Build"],
            shortcut: Some("Cmd+Enter"),
            params: wait_schema,
            enabled: has_main,
            run: compile,
            changes: true,
        },
        CommandSpec {
            id: "build.stop",
            label: "Stop Compiling",
            menu: &["Build"],
            shortcut: None,
            params: no_params,
            enabled: can_stop,
            run: stop,
            changes: true,
        },
        CommandSpec {
            id: "build.auto",
            label: "Compile Automatically",
            menu: &["Build"],
            shortcut: None,
            params: on_schema,
            enabled: always,
            run: auto,
            changes: true,
        },
        CommandSpec {
            id: "build.suggestions",
            label: "Show Suggestions in the PDF",
            menu: &[],
            shortcut: None,
            params: suggestions_schema,
            enabled: always,
            run: suggestions,
            changes: true,
        },
        CommandSpec {
            id: "build.options",
            label: "Build Options",
            menu: &[],
            shortcut: None,
            params: options_schema,
            enabled: always,
            run: options,
            changes: true,
        },
        CommandSpec {
            id: "build.package_server",
            label: "Package Server",
            menu: &[],
            shortcut: None,
            params: package_server_schema,
            enabled: always,
            run: package_server,
            changes: true,
        },
        CommandSpec {
            id: "build.missing_packages",
            label: "Missing Packages",
            menu: &[],
            shortcut: None,
            params: missing_packages_schema,
            enabled: desktop_engine,
            run: missing_packages,
            changes: true,
        },
        CommandSpec {
            id: "build.builtin_packages",
            label: "Built-in TeX Live Packages",
            menu: &[],
            shortcut: None,
            params: no_params,
            enabled: desktop_engine,
            run: builtin_packages,
            changes: false,
        },
        CommandSpec {
            id: "build.clean",
            label: "Delete Build Files",
            menu: &["Build"],
            shortcut: None,
            params: no_params,
            enabled: can_clean,
            run: clean,
            changes: true,
        },
        CommandSpec {
            id: "build.hide_messages",
            label: "Hide Messages Like This",
            menu: &[],
            shortcut: None,
            params: hide_schema,
            enabled: always,
            run: hide_messages,
            changes: true,
        },
        CommandSpec {
            id: "build.show_messages",
            label: "Show Messages Again",
            menu: &[],
            shortcut: None,
            params: show_schema,
            enabled: always,
            run: show_messages,
            changes: true,
        },
        CommandSpec {
            id: "build.hidden_messages",
            label: "Hidden Messages",
            menu: &[],
            shortcut: None,
            params: no_params,
            enabled: always,
            run: |s, _| Ok(s.hidden_info()),
            changes: false,
        },
        CommandSpec {
            id: "build.save_pdf",
            label: "Save PDF As…",
            menu: &["File"],
            shortcut: None,
            params: path_schema,
            enabled: has_pdf,
            run: save_pdf,
            changes: false,
        },
        CommandSpec {
            id: "build.export",
            label: "Export…",
            menu: &[],
            shortcut: None,
            params: export_schema,
            enabled: can_export,
            run: export,
            changes: false,
        },
        CommandSpec {
            id: "build.outputs",
            label: "Build Outputs",
            menu: &[],
            shortcut: None,
            params: no_params,
            enabled: always,
            run: outputs,
            changes: false,
        },
        CommandSpec {
            id: "build.save_output",
            label: "Save Build Output As…",
            menu: &[],
            shortcut: None,
            params: save_output_schema,
            enabled: has_outputs,
            run: save_output,
            changes: false,
        },
        CommandSpec {
            id: "build.result",
            label: "Build Result",
            menu: &[],
            shortcut: None,
            params: no_params,
            enabled: always,
            run: result,
            changes: false,
        },
    ]
}

fn wait_schema() -> Value {
    json!({"type": "object", "properties": {
        "wait": {"type": "boolean", "description": "Return only when the build has finished, with its result (default false)."}
    }, "additionalProperties": false})
}

fn on_schema() -> Value {
    json!({"type": "object", "properties": {
        "on": {"type": "boolean"},
        "delay_ms": {"type": "integer", "minimum": 200, "maximum": 10000, "description": "How long typing must pause before a build."}
    }, "required": ["on"], "additionalProperties": false})
}

fn suggestions_schema() -> Value {
    json!({"type": "object", "properties": {
        "on": {"type": "boolean", "description": "Build the sources with their open suggestions applied (the files are not changed); off, builds ignore suggestions."}
    }, "required": ["on"], "additionalProperties": false})
}

fn suggestions(s: &mut Session, p: &Value) -> Result<Value> {
    let on = p.get("on").and_then(Value::as_bool).ok_or("the parameter `on` (a boolean) is missing")?;
    s.set_with_suggestions(on);
    Ok(json!({"on": on}))
}

fn options_schema() -> Value {
    json!({"type": "object", "properties": {
        "engine": {"enum": ["auto", "lualatex", "pdflatex"], "description": "The engine the build is like: chosen from the document (auto), LuaLaTeX or pdfLaTeX."},
        "halt_on_error": {"type": "boolean", "description": "Stop at the first error instead of reporting every error."},
        "draft_images": {"type": "boolean", "description": "Draw images as framed boxes with their names, for faster builds."},
        "output": {"enum": ["screen", "accessible", "print"], "description": "The kind of PDF: for the screen; accessible (tagged, PDF/UA, checked for screen readers); or for print (a PDF/X beside the PDF, with preflight checks)."},
        "pdfx": {"enum": ["x4", "x1a"], "description": "For print: PDF/X-4 or PDF/X-1a."},
        "bleed_mm": {"type": "number", "minimum": 0, "maximum": texcraft_compile::MAX_BLEED_MM, "description": "For print: the bleed, in millimetres."},
        "crop_marks": {"type": "boolean", "description": "For print: crop marks outside the bleed."}
    }, "additionalProperties": false})
}

/// Changes the options given and returns them all; with no parameters, only returns them.
fn options(s: &mut Session, p: &Value) -> Result<Value> {
    let mut o = s.settings.build;
    if let Some(e) = p.get("engine") {
        o.engine = serde_json::from_value(e.clone()).map_err(|_| "`engine` must be auto, lualatex or pdflatex")?;
    }
    if let Some(v) = p.get("halt_on_error") {
        o.halt_on_error = v.as_bool().ok_or("`halt_on_error` must be a boolean")?;
    }
    if let Some(v) = p.get("draft_images") {
        o.draft_images = v.as_bool().ok_or("`draft_images` must be a boolean")?;
    }
    if let Some(v) = p.get("output") {
        o.output = serde_json::from_value(v.clone()).map_err(|_| "`output` must be screen, accessible or print")?;
    }
    if let Some(v) = p.get("pdfx") {
        o.pdfx = serde_json::from_value(v.clone()).map_err(|_| "`pdfx` must be x4 or x1a")?;
    }
    if let Some(v) = p.get("bleed_mm") {
        let mm = v.as_f64().filter(|mm| (0.0..=f64::from(texcraft_compile::MAX_BLEED_MM)).contains(mm));
        o.bleed_mm = mm.ok_or(format!("`bleed_mm` must be a number from 0 to {}", texcraft_compile::MAX_BLEED_MM))? as f32;
    }
    if let Some(v) = p.get("crop_marks") {
        o.crop_marks = v.as_bool().ok_or("`crop_marks` must be a boolean")?;
    }
    s.set_build_options(o);
    serde_json::to_value(o).map_err(|e| e.to_string())
}

fn package_server_schema() -> Value {
    json!({"type": "object", "properties": {
        "server": {"type": "string", "description": format!("Where the browser build downloads the TeX Live packages its own TeX files lack: `default` (the site's, when its texcraft.toml names one; else {}), `off`, or the https:// address of another mirror with the same layout (by TeX Live year, then snapshot). The desktop build uses retex's own settings.", texcraft_compile::packages::DEFAULT_SERVER)}
    }, "additionalProperties": false})
}

/// Sets the package server when given, and returns it.
fn package_server(s: &mut Session, p: &Value) -> Result<Value> {
    if let Some(v) = p.get("server") {
        let text = v.as_str().ok_or("`server` must be a string: default, off or an https:// address")?;
        let server = texcraft_compile::packages::PackageServer::parse(text)?;
        s.set_package_server(server);
    }
    let server = &s.settings.package_server;
    let used = s.package_server_used();
    let site = s.site_package_server().map(|v| String::from(v.clone()));
    Ok(json!({"server": String::from(server.clone()), "url": used.base(), "site": site}))
}

fn missing_packages_schema() -> Value {
    json!({"type": "object", "properties": {
        "value": {"type": "string", "enum": ["ask", "auto", "manual", "off"], "description": "What the desktop build does when a document needs a TeX Live package that is not installed: `auto` downloads it from TeX Live's repository of the installed year, `manual` and `off` do not download (`manual`'s message says how to install it), `ask` (until chosen) has the window ask the first time; the CLI and agents never ask, and do not download."}
    }, "additionalProperties": false})
}

/// Only the desktop's engine follows the setting: the browser's downloads from its package server.
fn desktop_engine(_: &Session) -> Result<()> {
    if cfg!(target_arch = "wasm32") {
        return Err("In the browser, missing packages come from the package server (build.package_server).".to_owned());
    }
    Ok(())
}

/// Sets what the desktop build does about missing packages when given, and returns it.
fn missing_packages(s: &mut Session, p: &Value) -> Result<Value> {
    desktop_engine(s)?;
    if let Some(v) = p.get("value") {
        let text = v.as_str().ok_or("`value` must be a string: ask, auto, manual or off")?;
        s.set_missing_packages(texcraft_compile::missing::MissingPackages::parse(text)?);
    }
    let m = s.settings.missing_packages;
    Ok(json!({"value": m.name(), "downloads": m.downloads()}))
}

/// The TeX Live packages shipped beside the program (`retex-core-2026.tar.xz`): the file builds
/// use, or that none was found and where it was looked for (AGENTS.md rule 15).
fn builtin_packages(s: &mut Session, _: &Value) -> Result<Value> {
    desktop_engine(s)?;
    let Some(b) = texcraft_compile::texlive_bundle::status() else {
        return Err("This build has no built-in TeX Live packages.".to_owned());
    };
    let mut out = serde_json::to_value(b).map_err(|e| e.to_string())?;
    out["file"] = json!(texcraft_compile::texlive_bundle::FILE_NAME);
    out["message"] = json!(b.missing_note());
    Ok(out)
}

fn can_clean(s: &Session) -> Result<()> {
    if !s.can_clean() {
        return Err("This typesetting engine keeps no build files.".to_owned());
    }
    if s.is_building() { Err("A build is running: stop it or wait for it first.".to_owned()) } else { Ok(()) }
}

fn clean(s: &mut Session, _: &Value) -> Result<Value> {
    can_clean(s)?;
    s.clean_build()?;
    Ok(json!({"deleted": true}))
}

fn path_schema() -> Value {
    json!({"type": "object", "properties": {"path": {"type": "string", "description": "Where to write the PDF."}}, "required": ["path"], "additionalProperties": false})
}

fn hide_schema() -> Value {
    json!({"type": "object", "properties": {
        "kind": {"type": "string", "description": "The kind of message: as `build.hidden_messages` lists them, its origin then its wording with what varies replaced by …"},
        "index": {"type": "integer", "minimum": 0, "description": "Instead of `kind`: the kind of this message of `build.result`'s diagnostics, from 0."},
        "scope": {"enum": ["project", "user"], "description": "This project (its .texcraft/hidden-messages.txt; for the session when it has no folder), or every project (the user's preferences). Default: project."}
    }, "additionalProperties": false})
}

fn show_schema() -> Value {
    json!({"type": "object", "properties": {
        "kind": {"type": "string"},
        "scope": {"enum": ["project", "user"], "description": "Where to show it again; both without."}
    }, "required": ["kind"], "additionalProperties": false})
}

fn scope(p: &Value) -> Result<Option<crate::hidden::Scope>> {
    match p.get("scope").and_then(Value::as_str) {
        None => Ok(None),
        Some("project") => Ok(Some(crate::hidden::Scope::Project)),
        Some("user") => Ok(Some(crate::hidden::Scope::User)),
        Some(other) => Err(format!("unknown scope `{other}`: project or user")),
    }
}

/// Hides the messages of a kind: named, or that of one of the last build's messages. Errors stay.
fn hide_messages(s: &mut Session, p: &Value) -> Result<Value> {
    let kind = match (p.get("kind").and_then(Value::as_str), p.get("index").and_then(Value::as_u64)) {
        (Some(kind), _) => kind.to_owned(),
        (None, Some(i)) => {
            let d = s.last_outcome().and_then(|o| o.diagnostics.get(i as usize)).ok_or_else(|| format!("The last build has no message {i}."))?;
            if d.severity == texcraft_compile::Severity::Error {
                return Err("Errors are not hidden: fix them instead.".to_owned());
            }
            crate::hidden::kind(d)
        }
        (None, None) => return Err("Name the kind of message, or the `index` of one of the last build's.".to_owned()),
    };
    let kept = s.hide_kind(&kind, scope(p)?.unwrap_or(crate::hidden::Scope::Project))?;
    Ok(json!({"kind": kind, "kept": kept, "hiddenNow": s.hidden_count()}))
}

fn show_messages(s: &mut Session, p: &Value) -> Result<Value> {
    let kind = super::string(p, "kind")?;
    s.show_kind(kind, scope(p)?)?;
    Ok(json!({"kind": kind, "hiddenNow": s.hidden_count()}))
}

fn has_pdf(s: &Session) -> Result<()> {
    if cfg!(target_arch = "wasm32") {
        return Err("Saving to a file is not available in the browser yet.".to_owned());
    }
    if s.pdf.is_none() {
        return Err("There is no PDF yet: compile the project first.".to_owned());
    }
    s.files_of_document_built(true)
}

fn save_pdf(s: &mut Session, p: &Value) -> Result<Value> {
    has_pdf(s)?;
    let path = std::path::PathBuf::from(p.get("path").and_then(Value::as_str).ok_or("the parameter `path` (a string) is missing")?);
    let path = match &s.roots {
        Some(roots) => roots.check(&path, crate::file_access::Access::Write)?,
        None => path,
    };
    let (pdf, kind) = s.pdf_to_save()?;
    texcraft_project::write_file(&path, pdf.as_slice()).map_err(|e| format!("writing {}: {e}", path.display()))?;
    Ok(json!({"path": path.display().to_string(), "bytes": pdf.len(), "kind": kind}))
}

fn outputs(s: &mut Session, _: &Value) -> Result<Value> {
    Ok(json!({"outputs": s.outputs()}))
}

fn save_output_schema() -> Value {
    json!({"type": "object", "properties": {
        "output": {"enum": crate::OUTPUT_KINDS, "description": "Which of the last build's files: its PDF, a print build's PDF/X, the SyncTeX data or the raw log (`build.outputs` lists them)."},
        "path": {"type": "string", "description": "Where to write it. In the browser, the name of the file to download."}
    }, "required": ["output", "path"], "additionalProperties": false})
}

fn has_outputs(s: &Session) -> Result<()> {
    if s.outputs().is_empty() {
        return Err("The last build made no files: compile the project first.".to_owned());
    }
    s.files_of_document_built(false)
}

/// Writes one of the last build's files (`build.outputs`) to `path`; in the browser, hands it to
/// the shell to download under `path`'s file name.
fn save_output(s: &mut Session, p: &Value) -> Result<Value> {
    let name = p.get("output").and_then(Value::as_str).ok_or("the parameter `output` (a string) is missing")?;
    let kind = crate::OUTPUT_KINDS.into_iter().find(|k| *k == name).ok_or_else(|| format!("unknown output `{name}`: pdf, pdfx, synctex or log"))?;
    let data = s.output_data(kind).ok_or_else(|| format!("The last build made no {} file.", s.output_name(kind)))?;
    let path = std::path::PathBuf::from(p.get("path").and_then(Value::as_str).ok_or("the parameter `path` (a string) is missing")?);
    write_output(s, kind, &data, path)
}

#[cfg(target_arch = "wasm32")]
fn write_output(s: &mut Session, kind: &'static str, data: &[u8], path: std::path::PathBuf) -> Result<Value> {
    let name = path.file_name().map_or_else(|| s.output_name(kind), |n| n.to_string_lossy().into_owned());
    s.hand_out(name.clone(), data.to_vec());
    Ok(json!({"output": kind, "path": name, "bytes": data.len(), "download": true}))
}

#[cfg(not(target_arch = "wasm32"))]
fn write_output(s: &mut Session, kind: &'static str, data: &[u8], path: std::path::PathBuf) -> Result<Value> {
    let path = match &s.roots {
        Some(roots) => roots.check(&path, crate::file_access::Access::Write)?,
        None => path,
    };
    texcraft_project::write_file(&path, data).map_err(|e| format!("writing {}: {e}", path.display()))?;
    s.output_saved(kind, path.clone());
    Ok(json!({"output": kind, "path": path.display().to_string(), "bytes": data.len()}))
}

fn export_schema() -> Value {
    json!({"type": "object", "properties": {
        "format": {"enum": texcraft_compile::Export::ALL, "description": "The format: `pdf` is the last build's; `zip` is the project's sources (documents, figures, styles, bibliographies; no build needed), its answer listing what was added from outside the project (`added`), what builds and exports wrote and is left out (`left_out`), and what the document needs that is not in the zip and why (`missing`); the others build the project again and convert it."},
        "layout": {"enum": ["simple", "accurate"], "description": "For HTML and EPUB: `simple` (the default) leaves out some of the PDF's layout for a cleaner file, `accurate` keeps as close to it as it can."},
        "path": {"type": "string", "description": "Where to write the file. Markdown's pictures go to a folder beside it, named after it with `_media`."},
        "background": {"type": "boolean", "description": "Convert on a thread and return at once; the outcome comes from `Session::poll_export` (the window's status line). Default: wait for it."}
    }, "required": ["format", "path"], "additionalProperties": false})
}

/// Whether some format can be exported: the sources can as soon as there is a file.
fn can_export(s: &Session) -> Result<()> {
    s.can_export(texcraft_compile::Export::Zip).or_else(|_| s.can_export(texcraft_compile::Export::Pdf))
}

/// Exports the project: the PDF is the last build's, a zip is of its sources, any other format is
/// a new build (in the engine's own folder, apart from the shown build) converted by retex. It
/// blocks until done, or with `background` runs on a thread (the window stays responsive;
/// `Session::poll_export`).
fn export(s: &mut Session, p: &Value) -> Result<Value> {
    can_export(s)?;
    let name = p.get("format").and_then(Value::as_str).ok_or("the parameter `format` (a string) is missing")?;
    let format = texcraft_compile::Export::parse(name)
        .ok_or_else(|| format!("unknown format `{name}`: pdf, odt, docx, odp, pptx, html, epub, markdown, svg or zip"))?;
    s.can_export(format)?;
    let layout = export_layout(p, format)?;
    let path = std::path::PathBuf::from(p.get("path").and_then(Value::as_str).ok_or("the parameter `path` (a string) is missing")?);
    export_to(s, p, format, layout, path)
}

/// The layout asked for, for a format that has one: the simple one by default.
fn export_layout(p: &Value, format: texcraft_compile::Export) -> Result<Option<texcraft_compile::ExportLayout>> {
    use texcraft_compile::ExportLayout;
    let asked = p.get("layout").filter(|l| !l.is_null());
    if !format.has_layouts() {
        return if asked.is_some() { Err("Only HTML and EPUB exports have a layout to choose.".to_owned()) } else { Ok(None) };
    }
    let Some(asked) = asked else { return Ok(Some(ExportLayout::Simple)) };
    let layout = asked.as_str().and_then(ExportLayout::parse).ok_or_else(|| format!("unknown layout {asked}: simple or accurate"))?;
    Ok(Some(layout))
}

/// In the browser: the last build's PDF is handed to the shell, the other formats are made by the
/// engine's worker; the shell downloads the files (`Session::take_exported_files`). `path` is only
/// the file's name.
#[cfg(target_arch = "wasm32")]
fn export_to(
    s: &mut Session,
    _: &Value,
    format: texcraft_compile::Export,
    layout: Option<texcraft_compile::ExportLayout>,
    path: std::path::PathBuf,
) -> Result<Value> {
    let name = path.file_name().map_or_else(|| format!("document.{}", format.extension()), |n| n.to_string_lossy().into_owned());
    if format == texcraft_compile::Export::Pdf {
        let (pdf, kind) = s.pdf_to_save()?;
        s.hand_out(name.clone(), pdf.to_vec());
        return Ok(json!({"format": "pdf", "path": name, "bytes": pdf.len(), "kind": kind}));
    }
    if format == texcraft_compile::Export::Zip {
        let zip = s.zip_sources(None).zipped()?;
        let done = zip_result(&name, &zip);
        s.hand_out(name, zip.data);
        return Ok(done);
    }
    s.start_web_export(format, layout, name)?;
    Ok(json!({"format": format, "layout": layout, "started": true}))
}

#[cfg(not(target_arch = "wasm32"))]
fn export_to(
    s: &mut Session,
    p: &Value,
    format: texcraft_compile::Export,
    layout: Option<texcraft_compile::ExportLayout>,
    path: std::path::PathBuf,
) -> Result<Value> {
    if format == texcraft_compile::Export::Pdf {
        let mut written = save_pdf(s, p)?;
        written["format"] = json!("pdf");
        return Ok(written);
    }
    if format == texcraft_compile::Export::Zip {
        let path = match &s.roots {
            Some(roots) => roots.check(&path, crate::file_access::Access::Write)?,
            None => path,
        };
        let sources = s.zip_sources(Some(path.clone()));
        return run_export(s, p, format, layout, move || {
            let zip = sources.zipped()?;
            texcraft_project::write_file(&path, &zip.data).map_err(|e| format!("writing {}: {e}", path.display()))?;
            Ok(zip_result(&path.display().to_string(), &zip))
        });
    }
    if s.roots.is_some() {
        // As build.compile: retex cannot yet confine the files a document reads (RFC-0015).
        return Err("Exporting is not available to agents yet, except the PDF and the zip of the sources: the engine cannot confine the files a document reads.".to_owned());
    }
    let exporter = s.exporter().ok_or("This typesetting engine cannot export to other formats than PDF.")?;
    let job = s.export_job()?;
    let stem = path.file_stem().map_or_else(|| "document".to_owned(), |s| s.to_string_lossy().into_owned());
    let media = format!("{stem}_media");
    run_export(s, p, format, layout, move || {
        let exported = exporter(&job, format, layout, &media).map_err(|e| format!("Export to {} failed: {e}", format.extension()))?;
        write_export(format, &path, &exported)
    })
}

/// Runs `make` and gives its result; with `background` in `p`, on a thread, for
/// `Session::poll_export`.
#[cfg(not(target_arch = "wasm32"))]
fn run_export(
    s: &mut Session,
    p: &Value,
    format: texcraft_compile::Export,
    layout: Option<texcraft_compile::ExportLayout>,
    make: impl FnOnce() -> Result<Value> + Send + 'static,
) -> Result<Value> {
    if !p.get("background").and_then(Value::as_bool).unwrap_or(false) {
        return make();
    }
    if s.exporting() {
        return Err("An export is already running.".to_owned());
    }
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("texcraft-export".to_owned())
        .spawn(move || {
            let _ = tx.send(crate::guard::catch_panic(make).and_then(|r| r));
        })
        .map_err(|e| format!("The export could not start: {e}"))?;
    s.export = Some(rx);
    Ok(json!({"format": format, "layout": layout, "started": true}))
}

/// The answer for a zip of the sources, written to `path` (in the browser, downloaded as it).
fn zip_result(path: &str, zip: &crate::export_zip::Zipped) -> Value {
    let mut done = zip.about.clone();
    done["format"] = json!("zip");
    done["path"] = json!(path);
    done["bytes"] = json!(zip.data.len());
    done["files"] = json!([path]);
    if cfg!(target_arch = "wasm32") {
        done["download"] = json!(true);
    }
    done
}

/// Writes an export's file and its media beside it; what was written, for the command's result.
#[cfg(not(target_arch = "wasm32"))]
fn write_export(format: texcraft_compile::Export, path: &std::path::Path, exported: &texcraft_compile::Exported) -> Result<Value> {
    texcraft_project::write_file(path, &exported.data).map_err(|e| format!("writing {}: {e}", path.display()))?;
    let dir = path.parent().map(std::path::Path::to_path_buf).unwrap_or_default();
    let mut files = vec![path.display().to_string()];
    for (rel, data) in &exported.media {
        let target = dir.join(rel);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("creating {}: {e}", parent.display()))?;
        }
        texcraft_project::write_file(&target, data).map_err(|e| format!("writing {}: {e}", target.display()))?;
        files.push(target.display().to_string());
    }
    Ok(json!({"format": format, "path": path.display().to_string(), "bytes": exported.data.len(), "files": files}))
}

fn has_main(s: &Session) -> Result<()> {
    if s.project.main().is_some() { Ok(()) } else { Err("The project has no main document.".to_owned()) }
}

fn can_stop(s: &Session) -> Result<()> {
    if !s.is_building() {
        return Err("Nothing is being compiled.".to_owned());
    }
    if s.can_cancel() { Ok(()) } else { Err("This typesetting engine cannot stop a build; it finishes on its own.".to_owned()) }
}

fn compile(s: &mut Session, p: &Value) -> Result<Value> {
    let id = s.start_build()?;
    if p.get("wait").and_then(Value::as_bool).unwrap_or(false) {
        s.wait();
        return result(s, &json!({}));
    }
    Ok(json!({"job": id}))
}

fn stop(s: &mut Session, _: &Value) -> Result<Value> {
    if s.stop_build() { Ok(json!({"stopping": true})) } else { Err("No build is running, or the engine cannot stop it.".to_owned()) }
}

fn auto(s: &mut Session, p: &Value) -> Result<Value> {
    s.settings.auto_compile = p.get("on").and_then(Value::as_bool).ok_or("the parameter `on` (a boolean) is missing")?;
    if let Some(delay) = p.get("delay_ms") {
        let delay = delay.as_u64().filter(|d| (200..=10_000).contains(d)).ok_or("`delay_ms` must be between 200 and 10000")?;
        s.settings.auto_compile_delay_ms = delay;
    }
    Ok(json!({"on": s.settings.auto_compile, "delay_ms": s.settings.auto_compile_delay_ms}))
}

/// The engine of the last build: the one the settings name, or the one the document chose and why
/// (`chosen: "document"`), or retex's own choice.
fn engine_of(s: &Session) -> Value {
    match (s.build_options().engine, s.built_engine()) {
        (_, Some(c)) => json!({"engine": c.engine, "chosen": "document", "why": c.why}),
        (texcraft_compile::Engine::Auto, None) => json!({"engine": "auto", "chosen": "retex"}),
        (e, None) => json!({"engine": e, "chosen": "settings"}),
    }
}

/// What the last build lacked, what the setting is and how to change it; `null` when it lacked
/// nothing.
fn missing_of(s: &Session, o: &crate::Outcome) -> Value {
    if o.missing.is_empty() {
        return Value::Null;
    }
    let m = s.settings.missing_packages;
    let how = match m {
        texcraft_compile::missing::MissingPackages::Auto => "The download did not succeed; build again later, or install the packages yourself.",
        _ => "Nothing was downloaded. Missing packages in Settings › Building, or the command build.missing_packages with auto, downloads them.",
    };
    // Without the packages shipped beside the program: that, and where they were looked for.
    let builtin = texcraft_compile::texlive_bundle::missing_note();
    json!({"lacked": o.missing, "setting": m.name(), "downloads": m.downloads(), "how": how, "builtInPackages": builtin})
}

/// For a failed build that reported no error: the step that failed, what it means, and the end of
/// the engine's log; `null` otherwise.
fn silent_failure_of(o: &crate::Outcome) -> Value {
    let Some(step) = o.silent_failure() else { return Value::Null };
    let said = match step {
        texcraft_compile::SilentFailure::NoLog => "The engine stopped before it wrote its log: while it started, or while it built its format.",
        texcraft_compile::SilentFailure::PdfNotReceived => {
            "The engine's log says it wrote the PDF, but TeXCraft did not receive it: the hand-over from the engine failed."
        }
        texcraft_compile::SilentFailure::NoPdf => "The engine wrote no PDF and reported no error; the end of its log may say why.",
    };
    json!({"step": step, "message": said, "logTail": o.log_tail(crate::LOG_TAIL)})
}

/// The build's messages, each with its category (#208, [`crate::message_groups`]).
fn with_categories(diagnostics: &[texcraft_compile::Diagnostic]) -> Vec<Value> {
    diagnostics
        .iter()
        .map(|d| {
            let mut v = json!(d);
            v["category"] = json!(crate::message_groups::Category::of(d).id());
            v
        })
        .collect()
}

fn result(s: &mut Session, _: &Value) -> Result<Value> {
    s.refresh_hidden();
    // The running build's draft PDF, while its later passes run.
    let draft = s.draft_pdf().map(|d| json!({"job": d.job, "pass": d.pass, "pdfBytes": d.pdf.len()}));
    let Some(o) = s.last_outcome() else {
        return Ok(json!({"status": "none", "building": s.is_building(), "draft": draft}));
    };
    Ok(json!({
        "job": o.job,
        "result": o.status,
        "building": s.is_building(),
        "pages": o.pages,
        "seconds": o.seconds,
        "errors": o.errors(),
        "warnings": o.warnings(),
        "hidden": s.hidden_count(),
        "pdfBytes": o.pdf.as_ref().map(|p| p.len()),
        "diagnostics": with_categories(&o.diagnostics),
        // The messages by category (#208), as the Build Log groups them: errors' groups first.
        "groups": crate::message_groups::groups(o.diagnostics.iter().enumerate()).iter().map(|g| json!({
            "category": g.category.id(),
            "severity": g.severity,
            "count": g.messages.len(),
            "messages": g.messages,
        })).collect::<Vec<_>>(),
        "draft": draft,
        "output": o.output,
        "engine": engine_of(s),
        "accessibility": o.accessibility().collect::<Vec<_>>(),
        "missingPackages": missing_of(s, o),
        // The document asked for programs it may not run (#195): `project.programs`.
        "lackedPrograms": s.programs_lacked(),
        "silentFailure": silent_failure_of(o),
        "searchFolderFixes": s.search_folder_offers(),
        // Errors in the build's own files (a stale `.aux`): `build.clean` recovers (#115).
        "staleBuildFiles": o.errors_in_build_files(),
        "print": o.preflight.as_ref().map(|p| json!({
            "standard": p.standard.name(),
            "pdfxBytes": p.pdfx.as_ref().map(|x| x.len()),
            "ready": o.print_problems() == Some(0),
            "problems": o.print_problems(),
            "checks": p.checks,
            "rules": p.rules,
        })),
    }))
}
