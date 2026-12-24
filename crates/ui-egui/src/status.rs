//! The status bar (docs/design.md, Regions): the build's state and last result on the left, the
//! caret's place and the engine on the right. Build results are also announced to screen readers.

use egui::{Align, Layout, Sense, vec2};
use texcraft_engine::Status;
use texcraft_engine::engine_load::{Load, Shown};
use texcraft_engine::warm_up::Stage;

use crate::i18n::trn;
use crate::{App, icons, widgets};

/// Makes room for the status bar at the window's bottom, and returns where its content goes. It is
/// drawn last ([`show`]), so the keyboard reaches its controls after the window's others, in the
/// order they read.
pub(crate) fn reserve(app: &App, ui: &mut egui::Ui) -> egui::Rect {
    let t = app.tokens;
    let frame = egui::Frame::new().fill(t.frame).inner_margin(egui::Margin::symmetric(12, 0));
    egui::Panel::bottom("status").exact_size(t.status_height).frame(frame).show(ui, |ui| ui.max_rect()).inner
}

/// The status bar's content, in the room [`reserve`] made.
pub(crate) fn show(app: &mut App, ui: &mut egui::Ui, room: egui::Rect) {
    let t = app.tokens;
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(room).layout(Layout::left_to_right(Align::Center)));
    let ui = &mut child;
    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = t.unit * 1.5;
        let (icon, color, text) = state(app);
        // The warm-up says its stages from another thread (or the browser's worker): read again
        // while it runs.
        let engine = app.session.engine_load();
        let loading = engine.as_ref().is_some_and(|l| matches!(l.load, Load::Starting | Load::Downloading { .. } | Load::Preparing));
        if app.session.preparing().is_some() || loading {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
        }
        // The start page has no build to speak of (nor the last project's): only messages.
        let build_state = app.view.status.is_none() && icon.is_some();
        if !(app.start && build_state) {
            let (rect, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
            match icon {
                None => widgets::spinner(ui, rect.center(), 5.5, t.accent),
                Some(name) => icons::paint(ui, rect, name, 14.0, color),
            }
            let rich = egui::RichText::new(&text).font(t.small()).color(if icon.is_some() { color } else { t.text_muted });
            // A phone's bar has the build's state alone, cut short when longer than the bar.
            let label = if app.view.narrow { ui.add(egui::Label::new(rich).truncate()) } else { ui.label(rich) };
            announce(ui, &label, &text);
            // The engine's download, as a bar once its size is known.
            if let Some(share) = engine.as_ref().filter(|l| matches!(l.load, Load::Downloading { .. })).and_then(|l| l.share) {
                download_bar(ui, &t, share);
            }
            // A print or accessible build's checks, a click from the dialog that lists them.
            if !app.start && !app.view.narrow && !app.session.is_building() {
                let t = app.tokens;
                if crate::preflight::button(ui, &t, crate::preflight::short(app).as_ref()) {
                    crate::ui_cmd::run(app, "view.checks");
                }
            }
        }
        // The browser's engine does not load: a way out (#192), on the start page too.
        if let Some(load) = engine.filter(|l| l.offer_reload) {
            reload_offer(app, ui, &load);
        }
        // At the bar's end, made in the order they read: the caret, the language, the spelling
        // language, the comments, the engine, and focus mode's way out.
        widgets::right_aligned(ui, "status-end", |ui| {
            ui.spacing_mut().item_spacing.x = t.unit * 4.0;
            if !app.view.narrow {
                crate::updates::status_item(app, ui);
            }
            let small = |s: String| egui::RichText::new(s).font(t.small()).color(t.text_muted);
            // The file's language, the comments and the caret belong to the editor, not the start
            // page; a phone has no room for them (nor for the engine's name).
            if !app.start && !app.view.narrow {
                if let Some((line, col)) = app.view.cursor {
                    ui.label(small(tl!("Ln {line}, Col {col}").replace("{line}", &line.to_string()).replace("{col}", &col.to_string())));
                }
                ui.label(small("LaTeX".to_owned()));
                crate::spell::status(app, ui);
                crate::review::status(app, ui);
            }
            // The live session: who is here and unread messages; a click opens its panel.
            if let Some(text) = crate::live::status_text(app) {
                let button = egui::Button::new(egui::RichText::new(&text).font(t.small()).color(t.text_muted)).frame_when_inactive(false);
                let r = ui.add(button);
                widgets::focus_ring(ui, &t, &r, r.rect, t.corner());
                if r.on_hover_text(tl!("Open the Live Session panel")).clicked() {
                    crate::ui_cmd::run(app, "view.side.live");
                }
            }
            if !app.start {
                crate::programs::status(app, ui);
            }
            if !app.view.narrow {
                ui.label(small(app.session.backend_name()));
            }
            if app.view.focus_mode && !app.start {
                leave_focus_mode(app, ui);
            }
        });
    });
}

/// Focus mode's way out, at the status bar's right end: a button, with its shortcut beside it.
fn leave_focus_mode(app: &mut App, ui: &mut egui::Ui) {
    let t = app.tokens;
    let button = egui::Button::new(egui::RichText::new(tl!("Leave Focus Mode")).font(t.small()).color(t.text)).frame_when_inactive(false);
    let r = ui.add(button);
    widgets::focus_ring(ui, &t, &r, r.rect, t.corner());
    let tip = tl!("Back to the menu bar, the sections and the side panel. Escape does it too when no field has the keyboard.");
    if r.on_hover_text(tip).clicked() {
        crate::ui_cmd::run(app, "view.focus_mode");
        // The button goes with focus mode: the keyboard goes to the text.
        app.editor.focus = true;
    }
    if let Some(keys) = app.keys.shortcut_text("view.focus_mode") {
        ui.label(egui::RichText::new(keys).font(t.small()).color(t.text_muted));
    }
}

/// The icon (`None` while building), its colour and the text describing the build.
fn state(app: &App) -> (Option<&'static str>, egui::Color32, String) {
    let t = &app.tokens;
    if let Some(text) = crate::forge::busy_text(app) {
        return (None, t.text_muted, text);
    }
    // The browser's engine downloading, for the warm-up or a build that waits for it (#192).
    if let Some(Shown { load: Load::Downloading { received, total }, .. }) = app.session.engine_load() {
        return (None, t.text_muted, download_text(received, total));
    }
    if let Some(stage) = app.session.preparing() {
        // The browser's build waits for the warm-up; the desktop's runs beside it, and says its own
        // progress.
        if cfg!(target_arch = "wasm32") || !app.session.is_building() {
            return (None, t.text_muted, preparing_text(&stage));
        }
    }
    if app.session.is_building() {
        let text = app.view.progress.as_ref().map_or_else(|| tl!("Compiling…").to_owned(), |(p, s)| progress_text(p, *s));
        return (None, t.text_muted, text);
    }
    // A build that ended during an export cleared its message: the export is still said.
    if app.session.exporting() && app.view.status.is_none() {
        return (None, t.text_muted, tl!("Exporting…").to_owned());
    }
    // A message from the last command (an error, or where the focus went) until the next build.
    if let Some((message, error)) = &app.view.status {
        let message = crate::i18n::msg(message);
        return if *error { (Some("circle-exclamation-point"), t.error, message) } else { (Some("info"), t.text_muted, message) };
    }
    let Some(o) = app.session.last_outcome() else {
        return (Some("circle-check"), t.text_muted, tl!("Not compiled yet").to_owned());
    };
    match &o.status {
        Status::Unavailable(reason) => (Some("circle-exclamation-point"), t.error, crate::i18n::msg(reason)),
        Status::Cancelled => (Some("info"), t.text_muted, tl!("Compiling stopped").to_owned()),
        Status::Failed => (Some("circle-exclamation-point"), t.error, failed(o)),
        Status::Built if o.errors() > 0 => {
            (Some("circle-exclamation-point"), t.error, trn(o.errors(), "Compiled with {n} error", "Compiled with {n} errors"))
        }
        // Warnings of a kind the user hid are not counted.
        Status::Built if app.session.warnings_shown() > 0 => (
            Some("triangle-exclamation-point"),
            t.warning,
            trn(app.session.warnings_shown(), "Compiled with {n} warning", "Compiled with {n} warnings") + &seconds(o.seconds),
        ),
        Status::Built => (Some("circle-check"), t.success, tl!("Compiled").to_owned() + &seconds(o.seconds)),
    }
}

/// The browser's engine downloading: how much arrived, of how much when known.
fn download_text(received: u64, total: Option<u64>) -> String {
    let mb = |bytes: u64| crate::i18n::measure(bytes as f64 / 1e6, 1, "{n} MB");
    match total {
        Some(total) => tl!("Downloading the typesetting engine… {done} of {total}")
            .replace("{done}", &crate::i18n::number(received as f64 / 1e6, 1))
            .replace("{total}", &mb(total)),
        None => tl!("Downloading the typesetting engine… {done}").replace("{done}", &mb(received)),
    }
}

/// A small bar of the download's `share`, which screen readers read as a percentage.
fn download_bar(ui: &mut egui::Ui, t: &crate::theme::Tokens, share: f32) {
    let bar = egui::ProgressBar::new(share).desired_width(t.unit * 20.0).desired_height(t.unit).fill(t.accent);
    let r = ui.add(bar);
    let name = tl!("Downloading the typesetting engine");
    ui.ctx().accesskit_node_builder(r.id, |node| node.set_label(name));
}

/// The offer to reload the page when the browser's engine did not load, or stalled: what
/// happened, and a button. Reloading first saves the project's changes, as for a new version.
fn reload_offer(app: &mut App, ui: &mut egui::Ui, load: &Shown) {
    let t = app.tokens;
    let (text, color, why) = match &load.load {
        Load::Failed(why) => (tl!("The typesetting engine did not load."), t.error, Some(crate::i18n::msg(why))),
        _ => (tl!("The typesetting engine is taking longer than usual to load."), t.warning, None),
    };
    let rich = egui::RichText::new(text).font(t.small()).color(color);
    let label = if app.view.narrow { ui.add(egui::Label::new(rich).truncate()) } else { ui.label(rich) };
    announce(ui, &label, text);
    let button = egui::Button::new(egui::RichText::new(tl!("Reload Page")).font(t.small()).color(t.text));
    let r = ui.add(button);
    widgets::focus_ring(ui, &t, &r, r.rect, t.corner());
    let kept = tl!(
        "Reloading the page often brings the engine back. Your projects stay in this browser, and changes not yet saved are saved first, or you are asked what to do with them."
    );
    let tip = match why {
        Some(why) => format!("{why}\n\n{kept}"),
        None => kept.to_owned(),
    };
    if r.on_hover_text(tip).clicked() {
        app.guard(crate::dialogs::Next::ReloadPage);
    }
}

/// What the engine's warm-up is doing (the LaTeX format made before the first build).
fn preparing_text(stage: &Stage) -> String {
    match stage {
        Stage::Starting => tl!("Preparing the typesetting engine…").to_owned(),
        Stage::DownloadingEngine => tl!("Preparing the typesetting engine… downloading the engine").to_owned(),
        Stage::LoadingTexFiles => tl!("Preparing the typesetting engine… loading the TeX files").to_owned(),
        Stage::PackageList => tl!("Preparing the typesetting engine… downloading the list of TeX Live packages").to_owned(),
        Stage::Package(name) => tl!("Preparing the typesetting engine… downloading the LaTeX package {name}").replace("{name}", name),
        Stage::Format(name) if name == "pdflatex" => tl!("Preparing the typesetting engine… building the pdfLaTeX format").to_owned(),
        Stage::Format(_) => tl!("Preparing the typesetting engine… building the LaTeX format").to_owned(),
    }
}

/// What a running build is doing now: the page being built (of how many the last pass had), the
/// file being read, or the step between passes.
pub(crate) fn progress_now(p: &texcraft_engine::Progress) -> String {
    let n = |v: u32| v.to_string();
    if let Some((name, bytes)) = &p.package {
        // The browser's engine downloads a TeX Live package its own TeX files lack.
        let size = if *bytes >= 1_000_000 {
            crate::i18n::measure(*bytes as f64 / 1e6, 1, "{n} MB")
        } else {
            crate::i18n::measure(bytes.div_ceil(1000) as f64, 0, "{n} kB")
        };
        match name {
            Some(name) if *bytes > 0 => tl!("Downloading the LaTeX package {name} ({size})…").replace("{name}", name).replace("{size}", &size),
            Some(name) => tl!("Downloading the LaTeX package {name}…").replace("{name}", name),
            None => tl!("Downloading the list of TeX Live packages…").to_owned(),
        }
    } else if let Some((done, total)) = p.fetching {
        // The browser's engine fetches the TeX files the document needs, then reads them again.
        if done >= total {
            tl!("Reading the downloaded LaTeX packages…").to_owned()
        } else {
            tl!("Downloading LaTeX packages: {done} of {files}…")
                .replace("{done}", &n(done))
                .replace("{files}", &trn(total as usize, "{n} file", "{n} files"))
        }
    } else if let Some(step) = &p.step {
        tl!("Compiling: {step}").replace("{step}", step)
    } else if p.pages > 0 {
        match p.expected {
            Some(e) if e >= p.pages => tl!("Compiling page {n} of {total}").replace("{n}", &n(p.pages)).replace("{total}", &n(e)),
            _ => tl!("Compiling page {n}").replace("{n}", &n(p.pages)),
        }
    } else if let Some(file) = &p.reading {
        tl!("Compiling: reading {file}").replace("{file}", file.rsplit('/').next().unwrap_or(file))
    } else {
        tl!("Compiling…").to_owned()
    }
}

/// Why the pass runs, shortened: retex lists the files that changed, which can be many.
fn reason(why: &str) -> String {
    let parts: Vec<&str> = why.split(", ").filter(|s| !s.is_empty()).collect();
    match parts.as_slice() {
        [] => String::new(),
        [a] => (*a).to_owned(),
        [a, b] => format!("{a}, {b}"),
        [a, b, rest @ ..] => tl!("{a}, {b} and {n} more").replace("{a}", a).replace("{b}", b).replace("{n}", &rest.len().to_string()),
    }
}

/// The pass and why it runs, and the time so far: the detail under what the build is doing.
pub(crate) fn progress_detail(p: &texcraft_engine::Progress, seconds: f64) -> String {
    let mut parts = Vec::new();
    if p.pass > 1 {
        let pass = tl!("pass {n}").replace("{n}", &p.pass.to_string());
        parts.push(match p.reason.as_deref().map(reason).filter(|r| !r.is_empty()) {
            Some(why) => format!("{pass} · {why}"),
            None => pass,
        });
    }
    if seconds >= 1.0 {
        parts.push(crate::i18n::measure(seconds, 0, "{n} s"));
    }
    parts.join(" · ")
}

/// The page being built and the pass ("Compiling page 3 of 7 · pass 2"), for the PDF pane's
/// toolbar.
pub(crate) fn progress_line(p: &texcraft_engine::Progress) -> String {
    let mut text = progress_now(p);
    if p.pass > 1 {
        text.push_str(&tl!(" · pass {n}").replace("{n}", &p.pass.to_string()));
    }
    text
}

/// A running build's progress on one line, for the status bar: [`progress_line`] and the time.
pub(crate) fn progress_text(p: &texcraft_engine::Progress, seconds: f64) -> String {
    let mut text = progress_line(p);
    if seconds >= 1.0 {
        text.push_str(" · ");
        text.push_str(&crate::i18n::measure(seconds, 0, "{n} s"));
    }
    text
}

/// How far the build is through its pass, when the last pass's page count says.
pub(crate) fn progress_ratio(p: &texcraft_engine::Progress) -> Option<f32> {
    p.expected.filter(|e| *e > 0).map(|e| (p.pages as f32 / e as f32).clamp(0.0, 1.0))
}

fn seconds(s: f64) -> String {
    format!(" · {}", crate::i18n::measure(s, 1, "{n} s"))
}

/// Announces `text` through a live region when it changes (AGENTS.md rule 21).
pub(crate) fn announce(ui: &egui::Ui, label: &egui::Response, text: &str) {
    ui.ctx().accesskit_node_builder(label.id, |node| {
        node.set_live(egui::accesskit::Live::Polite);
        node.set_label(text);
    });
}

/// A failed build's words: its errors counted, or, when no error was counted, what stopped it
/// (a missing package, named when one is known) rather than "0 errors".
fn failed(o: &texcraft_engine::Outcome) -> String {
    use texcraft_engine::missing::Lack;
    if o.errors() > 0 {
        return trn(o.errors(), "Failed with {n} error", "Failed with {n} errors");
    }
    match o.missing.first() {
        Some(Lack::TexLive) => tl!("Failed: no TeX Live is installed").to_owned(),
        Some(Lack::File { package: Some(package), .. }) => tf!("Failed: {package} is not installed", package = package),
        Some(Lack::File { file, package: None }) => tf!("Failed: {file} was not found", file = file),
        None => tl!("Failed: see the build log").to_owned(),
    }
}
