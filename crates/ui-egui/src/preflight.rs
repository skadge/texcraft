//! Pre-flight Checks: every check of the last print or accessible build, by category, each with
//! a mark that says how it ended in its shape as well as its colour (✓ passed, ✗ failed, ⚠
//! warning, ℹ note, – not checked), and the places of what it found: a click (or Enter) opens the
//! source line, Page N shows the place on the page. The list is `pdf.checks`'s, which agents read.
//!
//! Categories with something to fix are open, the others closed; Run Checks builds the print or
//! accessible PDF again with the current settings, or with the kind chosen here when the
//! settings build for the screen.

use egui::{RichText, Sense, vec2};
use serde_json::json;
use texcraft_engine::checks::{Category, Check, CheckStatus, Checks, Finding};
use texcraft_engine::project::ProjectPath;
use texcraft_engine::{Output, PageRect, PdfX};

use crate::App;
use crate::dialogs::{Dialog, title};
use crate::theme::Tokens;
use crate::{icons, widgets};

/// What can be checked, for Run Checks when the settings build for the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Print(PdfX),
    Accessible,
}

/// The open dialog's state.
pub(crate) struct Form {
    /// The open categories, by id; `None` until the first checks shown set them.
    open: Option<Vec<&'static str>>,
    /// The build whose checks set `open`: a new build opens its own problems.
    job: Option<u64>,
    /// What Run Checks builds when the settings build for the screen.
    kind: Kind,
    /// The first control takes the keyboard when the dialog opens.
    focus: bool,
}

/// Opens Pre-flight Checks (`view.checks`).
pub(crate) fn open(app: &mut App) {
    let options = app.session.build_options();
    let kind = match options.output {
        Output::Accessible => Kind::Accessible,
        _ => Kind::Print(options.pdfx),
    };
    app.view.dialog = Some(Dialog::Checks(Box::new(Form { open: None, job: None, kind, focus: true })));
}

/// A status's mark, colour and word.
pub(crate) fn mark(t: &Tokens, status: CheckStatus) -> (&'static str, egui::Color32, &'static str) {
    match status {
        CheckStatus::Passed => ("check", t.success, tl!("Passed")),
        CheckStatus::Failed => ("x", t.error, tl!("Failed")),
        CheckStatus::Warning => ("triangle-exclamation-point", t.warning, tl!("Warning")),
        CheckStatus::Note => ("info", t.note, tl!("Note")),
        CheckStatus::Unchecked => ("minus", t.text_muted, tl!("Not checked")),
    }
}

/// The counts of all the checks, in words: "27 checks: 25 passed, 1 warning, 1 failed".
pub(crate) fn summary(checks: &Checks) -> String {
    let c = checks.counts;
    let mut parts = vec![tf!("{n} passed", n = c.passed)];
    if c.failed > 0 {
        parts.push(tf!("{n} failed", n = c.failed));
    }
    if c.warnings > 0 {
        parts.push(crate::i18n::trn(c.warnings, "{n} warning", "{n} warnings"));
    }
    if c.notes > 0 {
        parts.push(crate::i18n::trn(c.notes, "{n} note", "{n} notes"));
    }
    if c.unchecked > 0 {
        parts.push(tf!("{n} not checked", n = c.unchecked));
    }
    tf!("{checks}: {results}", checks = crate::i18n::trn(c.checks, "{n} check", "{n} checks"), results = parts.join(", "))
}

/// A category's counts, as its header says them: "6 of 6 passed", "1 failed, 2 of 3 passed".
fn category_counts(c: &Category) -> String {
    let n = c.checks.len();
    let mut parts = Vec::new();
    let failed = c.count(CheckStatus::Failed);
    let warnings = c.count(CheckStatus::Warning);
    if failed > 0 {
        parts.push(tf!("{n} failed", n = failed));
    }
    if warnings > 0 {
        parts.push(crate::i18n::trn(warnings, "{n} warning", "{n} warnings"));
    }
    let unchecked = c.count(CheckStatus::Unchecked);
    if unchecked > 0 {
        parts.push(tf!("{n} not checked", n = unchecked));
    }
    parts.push(tf!("{passed} of {n} passed", passed = c.count(CheckStatus::Passed), n = n));
    parts.join(", ")
}

/// A category's name, translated.
fn category_name(c: &Category) -> &'static str {
    crate::i18n::t(match c.id {
        "structure" => tn!("Identification and structure"),
        "page-boxes" => tn!("Page boxes"),
        "fonts" => tn!("Fonts"),
        "colour" => tn!("Colour spaces and images"),
        "transparency" => tn!("Transparency and layers"),
        "interactive" => tn!("Interactive content"),
        "other-rules" => tn!("Other rules of the standard"),
        "images" => tn!("Image resolution"),
        "ink" => tn!("Total ink and registration colour"),
        "text" => tn!("Small text"),
        "overprint" => tn!("Overprint"),
        "lines" => tn!("Thin lines"),
        "trim" => tn!("Safety margin and bleed"),
        "print-fonts" => tn!("Bitmap fonts"),
        "other-print" => tn!("Other print checks"),
        "document" => tn!("Structure, title and language"),
        "alternative-text" => tn!("Alternative text"),
        "formulas" => tn!("Formulas and other tagging"),
        "other-accessibility" => tn!("Other accessibility checks"),
        _ => c.name,
    })
}

/// A section's heading.
fn section_name(section: &str, checks: &Checks) -> String {
    match section {
        "standard" => tf!("The {standard} standard", standard = checks.standard),
        "print" => tl!("Print checks (GWG 2022)").to_owned(),
        _ => tl!("Accessibility (PDF/UA)").to_owned(),
    }
}

/// What a click in the dialog asks for.
enum Act {
    Toggle(&'static str),
    ExpandAll(bool),
    Source(String, Option<u32>),
    Page(PageRect),
    Run,
    Choose(Kind),
}

/// What the dialog shows this pass: the last build's checks, and what it needs to say about them.
struct Shown<'a> {
    checks: Option<&'a Checks>,
    /// The build's number, for opening a new build's problems.
    job: Option<u64>,
    /// The file checked (`main-print.pdf`).
    file: String,
    /// The sources changed since the checks.
    stale: bool,
    building: bool,
    /// The kind of PDF the settings build.
    output: Output,
    /// Why there are no checks.
    reason: &'static str,
}

pub(crate) fn dialog(app: &mut App, ctx: &egui::Context) {
    let t = app.tokens;
    let checks = app.session.last_outcome().and_then(texcraft_engine::checks::checks);
    let kind = if checks.as_ref().is_some_and(|c| c.output == Output::Print) { "pdfx" } else { "pdf" };
    let file = app.session.outputs().into_iter().find(|o| o.kind == kind).map(|o| o.name).unwrap_or_default();
    let reason = match app.session.last_outcome() {
        None => tl!("Nothing has been built yet: build the project for print or as an accessible PDF to check it."),
        Some(_) => tl!("The last build was for the screen, which is not checked: build for print (PDF/X) or as an accessible PDF (PDF/UA)."),
    };
    let shown = Shown {
        checks: checks.as_ref(),
        job: app.session.last_outcome().map(|o| o.job),
        file,
        stale: app.session.is_stale(),
        building: app.session.is_building(),
        output: app.session.build_options().output,
        reason,
    };
    let mut act = None;
    let modal = crate::sheet::show(ctx, &t, "texcraft-preflight", 640.0, crate::sheet::Leave::Close, |ui| {
        if let Some(Dialog::Checks(form)) = app.view.dialog.as_mut() {
            act = body(ui, &t, form, &shown);
        }
    });
    if modal.close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.view.dialog = None;
        return;
    }
    let Some(act) = act else { return };
    let output = shown.output;
    let all: Vec<&'static str> = checks.as_ref().map(|c| c.categories.iter().map(|c| c.id).collect()).unwrap_or_default();
    let Some(Dialog::Checks(form)) = app.view.dialog.as_mut() else { return };
    match act {
        Act::Toggle(id) => {
            let open = form.open.get_or_insert_with(Vec::new);
            if let Some(i) = open.iter().position(|o| *o == id) {
                open.remove(i);
            } else {
                open.push(id);
            }
        }
        Act::ExpandAll(on) => form.open = Some(if on { all } else { Vec::new() }),
        Act::Choose(kind) => form.kind = kind,
        Act::Run => {
            let kind = form.kind;
            form.job = None;
            form.open = None;
            // The settings' kind of PDF, when it is checked; otherwise the one chosen here, which
            // later builds make too (the dialog says so).
            if output == Output::Screen {
                let params = match kind {
                    Kind::Print(pdfx) => json!({"output": "print", "pdfx": pdfx}),
                    Kind::Accessible => json!({"output": "accessible"}),
                };
                if app.run("build.options", params).is_none() {
                    return;
                }
                app.prefs_changed = true;
            }
            app.run("build.compile", json!({}));
        }
        Act::Source(file, line) => {
            app.view.dialog = None;
            if let Ok(path) = ProjectPath::new(&file) {
                app.run("file.open", json!({"path": path.as_str()}));
                if let Some(line) = line {
                    app.view.goto = Some((path, line));
                }
                app.editor.focus = true;
            }
        }
        Act::Page(rect) => {
            app.view.dialog = None;
            crate::preview::show_on_page(app, rect);
        }
    }
}

fn body(ui: &mut egui::Ui, t: &Tokens, form: &mut Form, shown: &Shown<'_>) -> Option<Act> {
    let mut act = None;
    title(ui, t, tl!("Pre-flight Checks"));
    let focus = std::mem::take(&mut form.focus);
    let building = shown.building;
    // A new build's checks open the categories with problems.
    if let Some(p) = shown.checks
        && (form.open.is_none() || form.job != shown.job)
    {
        form.open = Some(p.categories.iter().filter(|c| c.has_problems()).map(|c| c.id).collect());
        form.job = shown.job;
    }
    let mut first = None;
    match shown.checks {
        Some(p) => {
            let headline = if shown.file.is_empty() { p.standard.to_owned() } else { format!("{} · {}", p.standard, shown.file) };
            ui.label(RichText::new(headline).font(t.strong()));
            let said = summary(p);
            let color = if p.counts.failed > 0 {
                t.error
            } else if p.counts.warnings > 0 {
                t.warning
            } else {
                t.text
            };
            let r = ui.label(RichText::new(&said).color(color));
            crate::status::announce(ui, &r, &said);
            if !p.written {
                let why = match p.output {
                    Output::Print => {
                        tf!("No {standard} was written, so its checks could not run: the conversion's messages below say why.", standard = p.standard)
                    }
                    _ => tl!("No PDF was written, so its checks could not run: the build log says why.").to_owned(),
                };
                ui.label(RichText::new(why).color(t.error));
            }
            if shown.stale && !building {
                ui.label(RichText::new(tl!("The project changed since these checks: run them again to check it as it is now.")).color(t.text_muted));
            }
        }
        None => {
            ui.label(RichText::new(shown.reason).color(t.text_muted));
        }
    }
    if building {
        crate::dialogs::progress(ui, t, tl!("Compiling…"));
    }
    // With the settings building for the screen, Run Checks needs a kind of PDF to make.
    if shown.output == Output::Screen {
        ui.add_space(t.unit * 2.0);
        ui.label(RichText::new(tl!("Check the PDF as:")).font(t.strong()));
        let kinds = [
            (Kind::Print(PdfX::X4), tl!("PDF for print (PDF/X-4)")),
            (Kind::Print(PdfX::X1a), tl!("PDF for print (PDF/X-1a)")),
            (Kind::Accessible, tl!("Accessible PDF (PDF/UA)")),
        ];
        for (kind, label) in kinds {
            let r = ui.radio(form.kind == kind, label);
            if first.is_none() {
                first = Some(r.id);
            }
            if r.clicked() {
                act = Some(Act::Choose(kind));
            }
        }
        let later = tl!("Later builds make the same kind of PDF; the Compile button's menu changes it back.");
        ui.label(RichText::new(later).font(t.small()).color(t.text_muted));
    }
    ui.add_space(t.unit * 2.0);
    ui.horizontal(|ui| {
        let label = if shown.checks.is_some() { tl!("Run Checks Again") } else { tl!("Run Checks") };
        let r = crate::dialogs::primary(ui, t, label, !building, false);
        let r = r.on_hover_text(tl!("Build the PDF again with the current settings and check it"));
        if first.is_none() {
            first = Some(r.id);
        }
        if r.clicked() {
            act = Some(Act::Run);
        }
        if let Some(p) = shown.checks {
            let all_open = form.open.as_ref().is_some_and(|o| p.categories.iter().all(|c| o.contains(&c.id)));
            let (label, on) = if all_open { (tl!("Collapse All"), false) } else { (tl!("Expand All"), true) };
            if crate::dialogs::secondary(ui, label, true).clicked() {
                act = Some(Act::ExpandAll(on));
            }
        }
    });
    if focus && let Some(id) = first {
        ui.memory_mut(|m| m.request_focus(id));
    }
    ui.add_space(t.unit * 2.0);
    if let Some(p) = shown.checks {
        let max = (ui.ctx().content_rect().height() * 0.6).max(200.0);
        egui::ScrollArea::vertical().max_height(max).min_scrolled_height(max).auto_shrink([false, true]).show(ui, |ui| {
            let mut section = "";
            for c in &p.categories {
                if c.section != section {
                    section = c.section;
                    ui.add_space(t.unit * 2.0);
                    widgets::section_title(ui, t, &section_name(section, p));
                }
                let open = form.open.as_ref().is_some_and(|o| o.contains(&c.id));
                if let Some(a) = category(ui, t, c, open) {
                    act = Some(a);
                }
            }
            if !p.conversion.is_empty() {
                ui.add_space(t.unit * 2.0);
                widgets::section_title(ui, t, tl!("What the conversion did"));
                for (i, f) in p.conversion.iter().enumerate() {
                    if let Some(a) = finding(ui, t, f, egui::Id::unique(("preflight-conversion", i))) {
                        act = Some(a);
                    }
                }
            }
        });
    }
    act
}

/// A category: its header (a disclosure button with its counts), and its checks when open.
fn category(ui: &mut egui::Ui, t: &Tokens, c: &Category, open: bool) -> Option<Act> {
    let mut act = None;
    let name = category_name(c);
    let counts = category_counts(c);
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), t.row_height + t.unit), Sense::click());
    let label = format!("{name}, {counts}");
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
    ui.ctx().accesskit_node_builder(r.id, |node| node.set_expanded(open));
    if ui.is_rect_visible(rect) {
        let fill = widgets::state_fill(t, &r, t.surface);
        ui.painter().rect_filled(rect, t.corner(), fill);
        let chevron = egui::Rect::from_min_size(rect.min + vec2(t.unit, 0.0), vec2(t.icon_size, rect.height()));
        icons::paint(ui, chevron, if open { "chevron-down" } else { "chevron-right" }, t.icon_size - 2.0, t.text_muted);
        // The category's worst result, as a mark of its own.
        let worst = c.checks.iter().map(|k| k.status).filter(|s| *s != CheckStatus::Unchecked).max().unwrap_or(CheckStatus::Unchecked);
        let (icon, color, _) = mark(t, worst);
        let at = egui::Rect::from_min_size(egui::pos2(chevron.right() + t.unit, rect.top()), vec2(t.icon_size, rect.height()));
        icons::paint(ui, at, icon, t.icon_size, color);
        let x = at.right() + 2.0 * t.unit;
        let galley = ui.painter().layout_no_wrap(name.to_owned(), t.strong(), t.text);
        ui.painter().galley(egui::pos2(x, rect.center().y - galley.size().y / 2.0), galley, t.text);
        ui.painter().text(egui::pos2(rect.right() - 2.0 * t.unit, rect.center().y), egui::Align2::RIGHT_CENTER, &counts, t.small(), t.text_muted);
        widgets::focus_ring(ui, t, &r, rect, t.corner());
    }
    if r.clicked() {
        act = Some(Act::Toggle(c.id));
    }
    if open {
        for (i, check) in c.checks.iter().enumerate() {
            if let Some(a) = check_row(ui, t, check, egui::Id::unique(("preflight-check", c.id, i))) {
                act = Some(a);
            }
        }
    }
    ui.add_space(t.unit);
    act
}

/// One check: its mark, its name and what passes (for one that did not run, why not, as retex
/// says); for one that did not pass, its findings.
fn check_row(ui: &mut egui::Ui, t: &Tokens, c: &Check, id: egui::Id) -> Option<Act> {
    let mut act = None;
    let (icon, color, word) = mark(t, c.status);
    let name = crate::i18n::msg(&c.name);
    let rule = match (&c.reason, c.status) {
        (Some(reason), CheckStatus::Unchecked) => tf!("Not checked: {reason}", reason = crate::i18n::msg(reason)),
        _ => crate::i18n::msg(&c.rule),
    };
    let indent = t.unit * 6.0;
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), t.row_height), Sense::focusable_noninteractive());
    let label = format!("{name}: {word}");
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ListItem, true, &label));
    let _ = ui.ctx().accesskit_node_builder(r.id, |node| node.set_description(rule.as_str()));
    if ui.is_rect_visible(rect) {
        let at = egui::Rect::from_min_size(rect.min + vec2(indent, 0.0), vec2(t.icon_size, rect.height()));
        icons::paint(ui, at, icon, t.icon_size, color);
        let x = at.right() + 2.0 * t.unit;
        let name_galley = ui.painter().layout_no_wrap(name.clone(), t.body(), t.text);
        let name_width = name_galley.size().x;
        ui.painter().galley(egui::pos2(x, rect.center().y - name_galley.size().y / 2.0), name_galley, t.text);
        // What passes, after the name, cut short where the row ends.
        let room = rect.right() - (x + name_width + 3.0 * t.unit) - t.unit * 2.0;
        if room > 40.0 {
            let mut job = egui::text::LayoutJob::simple_singleline(rule.clone(), t.small(), t.text_muted);
            job.wrap = egui::text::TextWrapping::truncate_at_width(room);
            let g = ui.painter().layout_job(job);
            ui.painter().galley(egui::pos2(x + name_width + 3.0 * t.unit, rect.center().y - g.size().y / 2.0), g, t.text_muted);
        }
        widgets::focus_ring(ui, t, &r, rect, t.corner());
    }
    if c.status != CheckStatus::Passed && !c.findings.is_empty() {
        for (i, f) in c.findings.iter().enumerate() {
            if let Some(a) = finding(ui, t, f, id.with(i)) {
                act = Some(a);
            }
        }
    }
    act
}

/// A finding: its message and how to fix it, a button for the whole (Enter or a click opens its
/// source line, or shows it on its page), and its page as a link of its own.
fn finding(ui: &mut egui::Ui, t: &Tokens, f: &Finding, id: egui::Id) -> Option<Act> {
    let mut act = None;
    let indent = t.unit * 6.0 + t.icon_size + 2.0 * t.unit;
    let page = f.page.zip(f.area).map(|(p, a)| PageRect { page: p.saturating_sub(1), x: a[0], y: a[1], width: a[2], height: a[3] });
    let source = f.file.clone().map(|file| (file, f.line));
    ui.horizontal(|ui| {
        ui.add_space(indent);
        let frame = egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 6)).corner_radius(t.corner()).stroke(t.hairline());
        let inner = frame.show(ui, |ui| {
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = t.unit;
                ui.add(egui::Label::new(RichText::new(crate::i18n::msg(&f.message)).color(t.text)).wrap());
                for h in &f.help {
                    ui.add(
                        egui::Label::new(RichText::new(tf!("How to fix: {help}", help = crate::i18n::msg(h))).font(t.small()).color(t.text_muted))
                            .wrap(),
                    );
                }
                ui.horizontal_wrapped(|ui| {
                    if let Some((file, line)) = &source {
                        let text = line.map_or_else(|| file.clone(), |l| format!("{file}:{l}"));
                        let link = ui.add(egui::Link::new(RichText::new(text).font(t.small()).color(t.accent)));
                        if link.on_hover_text(tl!("Open in the editor")).clicked() {
                            act = Some(Act::Source(file.clone(), *line));
                        }
                    }
                    if let Some(rect) = page {
                        let text = tf!("Page {n}", n = rect.page + 1);
                        let link = ui.add(egui::Link::new(RichText::new(text).font(t.small()).color(t.accent)));
                        if link.on_hover_text(tl!("Show it on the page")).clicked() {
                            act = Some(Act::Page(rect));
                        }
                    }
                });
            })
        });
        // The whole finding takes the keyboard: Enter goes to its source line, else its page. The
        // mouse has the links (a click sense over them would take their clicks).
        let whole = ui.interact(inner.response.rect, id, Sense::focusable_noninteractive());
        let name = match (&source, page) {
            (Some((file, line)), _) => tf!(
                "{message}, at {place}",
                message = crate::i18n::msg(&f.message),
                place = line.map_or_else(|| file.clone(), |l| format!("{file}:{l}"))
            ),
            (None, Some(rect)) => tf!("{message}, on page {n}", message = crate::i18n::msg(&f.message), n = rect.page + 1),
            (None, None) => crate::i18n::msg(&f.message),
        };
        whole.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, source.is_some() || page.is_some(), &name));
        widgets::focus_ring(ui, t, &whole, inner.response.rect, t.corner());
        if whole.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && act.is_none() {
            act = match (&source, page) {
                (Some((file, line)), _) => Some(Act::Source(file.clone(), *line)),
                (None, Some(rect)) => Some(Act::Page(rect)),
                (None, None) => None,
            };
        }
    });
    act
}

/// The status bar's and the build log's way in: the checks' counts in a few words ("PDF/X-4:
/// 25 of 27 passed"), when the last build has checks.
pub(crate) fn short(app: &App) -> Option<(String, CheckStatus)> {
    let o = app.session.last_outcome()?;
    let checks = texcraft_engine::checks::checks(o)?;
    let worst = checks.categories.iter().flat_map(|c| &c.checks).map(|c| c.status).filter(|s| *s != CheckStatus::Unchecked).max()?;
    let text = tf!("{standard}: {passed} of {n} passed", standard = checks.standard, passed = checks.counts.passed, n = checks.counts.checks);
    Some((text, worst))
}

/// A button that opens the dialog, with the checks' counts ([`short`]): in the status bar and
/// the build log. Whether it was clicked.
pub(crate) fn button(ui: &mut egui::Ui, t: &Tokens, short: Option<&(String, CheckStatus)>) -> bool {
    let Some((text, worst)) = short else { return false };
    let (icon, color, word) = mark(t, *worst);
    let size = t.icon_size - 2.0;
    let r = ui
        .horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = t.unit;
            let (at, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
            icons::paint(ui, at, icon, size, color);
            ui.add(egui::Button::new(RichText::new(text).font(t.small()).color(t.text)).frame_when_inactive(false))
        })
        .inner;
    let name = tf!("{text} ({word}): Pre-flight Checks", text = text, word = word);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
    r.on_hover_text(tl!("Every check of the last build, by category")).clicked()
}
