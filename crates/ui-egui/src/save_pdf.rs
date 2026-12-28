//! Save PDF As… (Download PDF in the browser): the last build's PDF, and with none yet a build
//! first, like the other formats, whose exports build the document themselves.

use serde_json::json;

use crate::App;

/// A PDF to save once the document is built.
pub(crate) struct Waiting {
    /// Where to write it; none in the browser, which downloads it.
    path: Option<String>,
    /// The build it waits for.
    job: u64,
}

/// Whether there is a PDF of this document to save now, or why not. In the browser it is
/// downloaded rather than written to a file, so it needs only a PDF.
fn ready(app: &App) -> Result<(), String> {
    if app.session.library().is_some() {
        let built = app.session.outputs().iter().any(|o| o.kind == "pdf");
        return if built { Ok(()) } else { Err(tl!("There is no PDF yet: compile the project first.").to_owned()) };
    }
    texcraft_engine::cmd::find("build.save_pdf").map_or(Ok(()), |c| (c.enabled)(&app.session))
}

/// Whether the PDF can be saved, now or after a build.
pub(crate) fn enabled(app: &App) -> Result<(), String> {
    ready(app).or_else(|_| texcraft_engine::cmd::find("build.compile").map_or(Ok(()), |c| (c.enabled)(&app.session)))
}

/// Saves the PDF to `path` (none in the browser), after a build when there is none yet.
pub(crate) fn save(app: &mut App, path: Option<String>) {
    app.pdf_to_save = None;
    if ready(app).is_ok() {
        return write(app, path);
    }
    if let Some(job) = app.run("build.compile", json!({})).and_then(|v| v["job"].as_u64()) {
        app.view.status = Some((tl!("Compiling the document to save its PDF…").to_owned(), false));
        app.pdf_to_save = Some(Waiting { path, job });
    }
}

fn write(app: &mut App, path: Option<String>) {
    let Some(path) = path else {
        let kind = if app.session.outputs().iter().any(|o| o.kind == "pdfx") { "pdfx" } else { "pdf" };
        return crate::ui_cmd::save_output(app, &json!({"output": kind}));
    };
    if let Some(done) = app.run("build.save_pdf", json!({"path": path})) {
        let said = tl!("Saved to {path}.").replace("{path}", done["path"].as_str().unwrap_or_default());
        app.view.status = Some((said, false));
    }
}

/// After the build `job` ended: saves the PDF that waited for it, or says that there is none.
pub(crate) fn built(app: &mut App, job: u64) {
    let Some(waiting) = app.pdf_to_save.take_if(|w| w.job <= job) else { return };
    // Another project was opened meanwhile: this build is not of the document asked for.
    if !app.session.is_job_of_project(waiting.job) {
        return;
    }
    if ready(app).is_ok() {
        write(app, waiting.path);
    } else {
        app.view.status = Some((tl!("The PDF was not saved: the document did not compile.").to_owned(), true));
    }
}
