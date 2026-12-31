//! The preview pane (docs/design.md, Regions): the build toolbar and either the PDF or the build
//! log, which takes the PDF's place until "Back to PDF".

use egui::{Align, Layout, RichText, Sense, vec2};
use serde_json::json;
use texcraft_engine::Engine;
use texcraft_engine::engine_choice::{Chosen, Why};
use texcraft_engine::message_groups::{Category, Group};
use texcraft_engine::project::ProjectPath;
use texcraft_engine::search::Kind as SearchKind;
use texcraft_engine::{Diagnostic, Outcome, Output, PageRect, Severity, Status};
use texcraft_engine::{Export, ExportLayout};

use crate::pdf_view::Fit;
use crate::prefs::Pages;
use crate::theme::Tokens;
use crate::{App, icons, top_bar, ui_cmd, widgets};

pub(crate) fn show(app: &mut App, ui: &mut egui::Ui) {
    let t = app.tokens;
    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
    toolbar(app, ui);
    widgets::hairline(ui, &t);
    let building = app.session.is_building().then(|| {
        let progress = app.view.progress.as_ref();
        crate::pdf_view::Building {
            now: progress.map_or_else(|| tl!("Compiling…").to_owned(), |(p, _)| crate::status::progress_now(p)),
            detail: progress.map(|(p, s)| crate::status::progress_detail(p, *s)).unwrap_or_default(),
            ratio: progress.and_then(|(p, _)| crate::status::progress_ratio(p)),
            // The project's first build of the session: say why it takes longer.
            first: app.session.last_outcome().is_none(),
            draft: app.view.draft.as_ref().map(|d| d.pass),
        }
    });
    // A build over a PDF already shown: a thin bar along the pane's top, full as far as the pass
    // is (or a moving segment when that is not known).
    if let Some(crate::pdf_view::Building { ratio, .. }) = &building {
        let top = ui.available_rect_before_wrap();
        let line = egui::Rect::from_min_size(top.min, vec2(top.width(), 2.0));
        let fill = match ratio {
            Some(r) => egui::Rect::from_min_size(line.min, vec2(line.width() * r, 2.0)),
            None => {
                let phase = (ui.input(|i| i.time) * 0.6).fract() as f32;
                let w = line.width() * 0.25;
                egui::Rect::from_min_size(egui::pos2(line.left() + (line.width() + w) * phase - w, line.top()), vec2(w, 2.0)).intersect(line)
            }
        };
        ui.painter().rect_filled(fill, 0.0, t.accent);
    }
    if app.view.logs {
        logs(app, ui);
    } else {
        // While a build's later passes run, its draft; otherwise the last PDF a build wrote, so a
        // draft never outlives its build (finished, failed or stopped).
        sync(app);
        app.pdf.paper = if app.prefs.dim_pdf { t.page_dim } else { egui::Color32::WHITE };
        app.pdf.notes = crate::review::pdf_notes(app);
        crate::pdf_find::show(app, ui);
        if app.pdf.thumbnails() && app.pdf.has_pdf() {
            // The miniatures in a strip of their own on the left, the pages beside them.
            let width = t.thumbnail_width + 6.0 * t.unit + ui.spacing().scroll.bar_width;
            egui::Panel::left("pdf-thumbnails")
                .resizable(false)
                .exact_size(width)
                .frame(egui::Frame::new().fill(t.frame))
                .show(ui, |ui| app.pdf.show_thumbnails(ui, &t));
            egui::CentralPanel::default().frame(egui::Frame::new()).show(ui, |ui| app.pdf.show(ui, &t, building.as_ref()));
        } else {
            app.pdf.show(ui, &t, building.as_ref());
        }
        // A page clicked once: in a presentation shown formatted, its slide (issue #66).
        if let Some((page, point)) = app.pdf.picked.take() {
            crate::formatted::from_pdf_page(app, page, point);
        }
        if let Some((page, x, y)) = app.pdf.clicked.take() {
            go_to_source(app, page, x, y);
        }
        if let Some(id) = app.pdf.note_clicked.take() {
            crate::review::open_from_pdf(app, id);
        }
        if let Some(place) = app.pdf.comment_at.take() {
            crate::review::start_on_pdf(app, place);
        }
        if let Some(text) = app.pdf.copied.take() {
            let message = if text.trim().is_empty() {
                tl!("The selected part of the PDF has no text to copy: its font does not say which characters it draws.").to_owned()
            } else {
                tl!("Copied {n} characters from the PDF.").replace("{n}", &text.chars().count().to_string())
            };
            app.view.status = Some((message, false));
        }
        match app.pdf.followed.take() {
            Some(crate::pdf_view::Followed::Opened(uri)) => {
                app.view.status = Some((tl!("Opening {address} in your browser.").replace("{address}", uri.trim()), false));
            }
            Some(crate::pdf_view::Followed::Refused(uri)) => {
                let text = tl!("Not opened: {address} is not a web or mail address. Links from the PDF open only those.");
                app.view.status = Some((text.replace("{address}", uri.trim()), true));
            }
            None => {}
        }
    }
}

/// The PDF's own window, while the PDF is out of the main one.
pub(crate) const WINDOW: &str = "texcraft-pdf";

/// The PDF pane in its own window (`view.pdf_window`): an immediate viewport on the desktop, a
/// floating window inside the main one where the shell cannot open another (tests). The window's
/// keys run the same shortcuts; closing it puts the PDF back in the main window. Its frame is the
/// main window's (issue #58): the system's title bar when the preferences ask for it, otherwise
/// none, the toolbar then moving the window and holding its buttons, its edges resizing it.
pub(crate) fn window(app: &mut App, ctx: &egui::Context) {
    let title = tl!("{project}: PDF").replace("{project}", &app.project_name());
    let builder = egui::ViewportBuilder::default().with_title(title).with_inner_size([720.0, 900.0]).with_min_inner_size([320.0, 240.0]);
    let builder = craft_window::policy::apply(builder, &app.window_frame());
    let closed = ctx.show_viewport_immediate(egui::ViewportId::from_hash_of(WINDOW), builder, |ui, _class| {
        // None while a shortcut is being chosen (#160).
        let ids = if app.choosing_shortcuts() { Vec::new() } else { app.keys.dispatch(ui.ctx()) };
        for id in ids {
            // This window has no source: Find is the PDF's, whatever has the keyboard.
            ui_cmd::run(app, if id == "edit.find" { "view.find_in_pdf" } else { &id });
        }
        let frame = egui::Frame::new().fill(app.tokens.frame);
        egui::CentralPanel::default().frame(frame).show(ui, |ui| show(app, ui));
        crate::window::edges(app, ui.ctx());
        ui.input(|i| i.viewport().close_requested())
    });
    if closed && app.view.pdf_window {
        ui_cmd::run(app, "view.pdf_window");
    }
}

/// Shows the PDF to show: the running build's draft, or the last build's.
pub(crate) fn sync(app: &mut App) {
    let draft = app.view.draft.is_some();
    if !app.pdf.sync(app.view.draft.as_ref().map(|d| &d.pdf).or(app.session.pdf())) {
        return;
    }
    if draft {
        // Its slides are not known yet; where the notes are is, and the audience never sees them.
        app.pdf.set_deck(app.session.slide_notes(), &[]);
    } else {
        let (steps, whole) = slide_steps(app);
        app.pdf.set_steps(steps, whole);
        app.pdf.set_deck(app.session.slide_notes(), app.session.slide_frames());
    }
}

/// The pages of each slide of the presentation built (issue #71), by SyncTeX: from the page a
/// slide starts on to the page the next part of the document (a slide, a section) starts on.
/// None for an article, a presentation whose slides are in other files, or when SyncTeX does not
/// place the parts in the document's order. And whether they are all of them, every slide found,
/// so that the pages tell the slides' numbers.
fn slide_steps(app: &App) -> (Vec<std::ops::Range<usize>>, bool) {
    let unknown = (Vec::new(), false);
    if !app.session.is_presentation() {
        return unknown;
    }
    let project = app.session.project();
    let Some(main) = project.main().cloned() else { return unknown };
    let Ok(text) = project.text(&main) else { return unknown };
    let body = text.split_once("\\begin{document}").map_or("", |(_, b)| b);
    if ["\\input", "\\include", "\\subfile", "\\import"].iter().any(|c| body.contains(c)) {
        return unknown;
    }
    let line = |at: usize| text.get(..at).map_or(0, |s| s.matches('\n').count()) as u32 + 1;
    let mut starts: Vec<(usize, bool)> = Vec::new();
    let mut whole = true;
    for u in texcraft_latex::slides::units(text).iter().filter(|u| !u.hidden) {
        let (first, last) = (line(u.range.start), line(u.range.end));
        let Some(page) = (first..=last.min(first + 6)).find_map(|l| app.session.locate(&main, l).first().map(|r| r.page as usize)) else {
            whole = false;
            continue;
        };
        if starts.last().is_some_and(|(p, _)| *p > page) {
            return unknown;
        }
        starts.push((page, u.frame));
    }
    let count = app.pdf.page_count();
    let mut steps = Vec::new();
    for (k, (page, frame)) in starts.iter().enumerate() {
        let end = starts.get(k + 1).map_or(count, |(p, _)| *p);
        if *frame && end > page + 1 {
            steps.push(*page..end);
        }
    }
    (steps, whole && !starts.is_empty())
}

/// Presentation mode in one window: the page presented takes all of it.
pub(crate) fn present(app: &mut App, ui: &mut egui::Ui) {
    let t = app.tokens;
    sync(app);
    crate::presenter::keys(app, ui.ctx());
    if app.pdf.presenting().is_none() {
        return;
    }
    crate::slide_videos::follow(app, ui.ctx());
    app.pdf.show_slide(ui, &t);
    crate::presenter::video_clicked(app);
    // Where it is, and how to leave, said once the page changes; shown for a moment at the start.
    let Some(page) = app.pdf.presenting() else { return };
    let text = tl!("Page {n} of {count}. Escape leaves the presentation.")
        .replace("{n}", &(app.pdf.deck().position(page) + 1).to_string())
        .replace("{count}", &app.pdf.deck().len().to_string());
    let now = ui.input(|i| i.time);
    // A screen unplugged, or a window the system did not open: said here too.
    let notice = app.presenter.notice().map(|n| format!("{n} {text}"));
    let shown = notice.is_some() || now - app.pdf.presented_since(now) < 3.0;
    let text = notice.unwrap_or(text);
    let strip = egui::Rect::from_min_max(egui::pos2(ui.max_rect().left(), ui.max_rect().bottom() - t.unit * 14.0), ui.max_rect().max);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(strip).layout(egui::Layout::bottom_up(egui::Align::Center)));
    child.add_space(t.unit * 3.0);
    let chip = egui::Frame::new()
        .fill(if shown { t.raised } else { egui::Color32::TRANSPARENT })
        .corner_radius(t.corner())
        .inner_margin(egui::Margin::symmetric(10, 4))
        .show(&mut child, |ui| {
            let color = if shown { t.text } else { egui::Color32::TRANSPARENT };
            ui.add(egui::Label::new(RichText::new(&text).font(t.small()).color(color)).sense(Sense::hover()))
        })
        .inner;
    crate::status::announce(ui, &chip, &text);
    if shown {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
    }
}

fn toolbar(app: &mut App, ui: &mut egui::Ui) {
    let t = app.tokens;
    // Whether the pages and the zoom go on a second row: in a narrow window, or when the buttons
    // before them leave no room (longer languages).
    // Whether Play is on the first row (else it goes beside the pages, on the second).
    let mut play_placed = false;
    let second_row = ui.allocate_ui_with_layout(vec2(ui.available_width(), t.toolbar_height), Layout::left_to_right(Align::Center), |ui| {
        ui.painter().rect_filled(ui.max_rect(), 0.0, t.frame);
        // In the PDF's own window, the toolbar is its title bar: its empty space moves the window.
        if app.view.pdf_window {
            crate::window::bar_space(app, ui, ui.max_rect());
        }
        ui.spacing_mut().item_spacing.x = 2.0;
        ui.add_space(t.unit * 2.0);
        if app.view.pdf_window {
            ui.add_space(app.inset_leading());
            crate::window::controls_at_start(app, ui, "view.pdf_window");
        }
        let building = app.session.is_building();
        let auto = app.session.settings.auto_compile;
        // The button reads Compile either way (#210). Compiling automatically, it is in a neutral
        // shade, with the turning arrows of the automatic build (a spinner while it runs): the
        // accent is for the action to take, and here the build happens by itself. Clicking it
        // still compiles now. Its name and tooltip say whether builds are automatic, so that is
        // not told by the icon alone.
        let (label, name, tip) = match (building, auto) {
            (true, _) => (tl!("Compiling…"), tl!("Compiling…"), tl!("Compiling…")),
            (false, true) => (tl!("Compile"), tl!("Compile, automatic builds on"), tl!("Compiles as you type; click to compile now")),
            (false, false) => (tl!("Compile"), tl!("Compile"), tl!("Compile now; automatic builds are off")),
        };
        let (icon, tone) = if auto { ("refresh-cw", widgets::Tone::Neutral) } else { ("play", widgets::Tone::Accent) };
        let (main, menu) = widgets::primary_split(ui, &t, icon, label, name, building, tone);
        app.region(crate::Region::Preview, main.id);
        if main.clicked() {
            ui_cmd::run(app, "build.compile");
        }
        let tip = app.keys.shortcut_text("build.compile").map_or_else(|| tip.to_owned(), |k| format!("{tip} ({k})"));
        let _ = main.on_hover_text(tip);
        crate::widgets::keyboard_menu(ui, &menu);
        egui::Popup::menu(&menu).show(|ui| compile_menu(app, ui));
        ui.add_space(t.unit * 2.0);
        // While the log is in the PDF's place, the way back is a button that says so (#284); without
        // room for its words, the log's own button, held down.
        let back = tl!("Back to PDF");
        let back_width = widgets::framed_button_width(&t, ui.painter().layout_no_wrap(back.to_owned(), t.body(), t.text).size().x, true);
        let back_in_words = app.view.logs && ui.available_width() > back_width + 40.0 * t.unit;
        if back_in_words && widgets::framed_button(ui, &t, Some("arrow-left"), back, back, true).clicked() {
            app.view.logs = false;
        }
        let (errors, warnings) = app.session.last_outcome().map_or((0, 0), |o| (o.errors(), app.session.warnings_shown()));
        // The count the badge draws is said in the button's name too.
        let log_label = match (app.view.logs, errors, warnings) {
            (true, _, _) => back.to_owned(),
            (false, 0, 0) => tl!("Build Log").to_owned(),
            (false, 0, n) => crate::i18n::trn(n, "Build Log, {n} warning", "Build Log, {n} warnings"),
            (false, n, _) => crate::i18n::trn(n, "Build Log, {n} error", "Build Log, {n} errors"),
        };
        if !back_in_words {
            let log = widgets::icon_toggle(ui, &t, "scroll-text", &log_label, app.view.logs);
            let badge = if errors > 0 { (errors, t.error) } else { (warnings, t.warning) };
            widgets::badge(ui, &t, log.rect.right_top() + vec2(-4.0, 6.0), badge.0, badge.1);
            if log.clicked() {
                app.view.logs = !app.view.logs;
            }
        }
        ui.add_space(t.unit * 2.0);
        // The PDF is the Export menu's first entry (Save PDF As…, Download PDF in the browser),
        // so the pill is on while either the PDF or a conversion can be had.
        let save_pdf = cmd_enabled(app, "build.save_pdf");
        let ready = save_pdf.or_else(|_| cmd_enabled(app, "build.export"));
        // While a file is exported, the pill turns and says so; the status line says when it is done.
        let exporting = app.session.exporting();
        let label = if exporting { tl!("Exporting…") } else { tl!("Export") };
        let save = widgets::pill_menu(ui, &t, "upload", label, exporting, ready.is_ok());
        match &ready {
            Err(reason) => {
                let _ = save.on_hover_text(reason.as_str());
            }
            Ok(()) if exporting => {}
            Ok(()) => {
                let save = save.on_hover_text(tl!("Export the document as PDF or another format, or its sources"));
                crate::widgets::keyboard_menu(ui, &save);
                egui::Popup::menu(&save).show(|ui| export_menu(app, ui));
            }
        }
        // What the build does now, dim, in the room the buttons leave: beside the PDF it builds.
        // The status bar announces it, so it is not announced here too.
        let progress = building.then(|| app.view.progress.as_ref().map(|(p, _)| crate::status::progress_line(p))).flatten();
        // Without a PDF yet, the pane's middle says it (`pdf_view::Building`).
        let progress = progress.filter(|_| app.view.logs || app.pdf.has_pdf());
        let show_progress = |ui: &mut egui::Ui| {
            if let Some(text) = &progress
                && ui.available_width() > 4.0 * t.unit
            {
                ui.add_space(t.unit * 2.0);
                ui.add(egui::Label::new(RichText::new(text).font(t.small()).color(t.text_muted)).truncate());
            }
        };
        // The pages and the zoom at the bar's end, made in the order they read, and after them,
        // at the very end, the button that moves the PDF to its own window; that button alone
        // when the pages are not shown here.
        let fits = widgets::fits_before_right(ui, "pdf-tools");
        let here = !app.view.logs && app.pdf.has_pdf() && !app.view.narrow && fits;
        let key = if here { "pdf-tools" } else { "pdf-window" };
        let room = widgets::room_before_right(ui, key);
        ui.allocate_ui_with_layout(vec2(room, ui.available_height()), Layout::left_to_right(Align::Center), |ui| {
            ui.set_width(room);
            // With the pages on a row of their own, Play goes beside them when it fits better there.
            let below = (app.view.narrow || !fits) && !app.view.logs && app.pdf.has_pdf();
            if !below || play_fits(app, ui, room) {
                play_placed = play_in(app, ui, room, !below);
            }
            show_progress(ui);
        });
        widgets::right_aligned(ui, key, |ui| {
            if here {
                page_tools(app, ui);
            }
            window_button(app, ui);
            // The PDF's own window's buttons, as the main window has them on its top bar.
            if app.view.pdf_window && crate::window::has_end_controls(app) {
                ui.add_space(t.unit);
                ui.add(egui::Separator::default().vertical().shrink(t.unit * 3.0));
                ui.add_space(t.unit);
                crate::window::controls_closing(app, ui, "view.pdf_window");
            }
            // The margin at the bar's end, counted in the controls' width.
            ui.allocate_space(vec2(t.unit * 2.0 - ui.spacing().item_spacing.x, 1.0));
        });
        !fits
    });
    // A narrow window has no room for them on the bar: they are a second row.
    if (app.view.narrow || second_row.inner) && !app.view.logs && app.pdf.has_pdf() {
        ui.allocate_ui_with_layout(vec2(ui.available_width(), t.toolbar_height), Layout::left_to_right(Align::Center), |ui| {
            ui.painter().rect_filled(ui.max_rect(), 0.0, t.frame);
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.add_space(t.unit * 2.0);
            page_tools(app, ui);
            let room = ui.available_width() - 2.0 * t.unit;
            if !play_placed {
                play_in(app, ui, room, true);
            }
        });
    }
}

/// Play and Play from Here, centred in the room the toolbar leaves, for a presentation whose PDF
/// is shown (issue #70): the presentation from its first slide, or from the slide in view. With
/// less room, one Play button whose menu has both; with less still, Play alone, as an icon.
/// `icon_ok`: as an icon when nothing else fits. Whether it was shown.
fn play_in(app: &mut App, ui: &mut egui::Ui, room: f32, icon_ok: bool) -> bool {
    if app.view.logs || !app.pdf.has_pdf() || !app.session.is_presentation() {
        return false;
    }
    let t = app.tokens;
    let (play, here) = (tl!("Play"), tl!("Play from Here"));
    let text_w = |text: &str, font: egui::FontId| ui.painter().layout_no_wrap(text.to_owned(), font, t.text).size().x;
    let both = widgets::framed_button_width(&t, text_w(play, t.body()), true)
        + widgets::framed_button_width(&t, text_w(here, t.body()), true)
        + t.unit * 2.0;
    let split = 8.0 * t.unit + t.icon_size + text_w(play, t.strong()) + 7.0 * t.unit;
    let icon = t.icon_size + 4.0 * t.unit;
    let name = |label: &str, cmd: &str| app.keys.shortcut_text(cmd).map_or_else(|| label.to_owned(), |k| format!("{label} ({k})"));
    let (start_name, here_name) =
        (name(tl!("Play from the first slide"), "view.present_start"), name(tl!("Play from the slide in view"), "view.present"));
    let margin = 2.0 * t.unit;
    let mut run = None;
    if room >= both + 2.0 * margin {
        ui.add_space((room - both) / 2.0);
        if widgets::framed_button(ui, &t, Some("play"), play, &start_name, true).clicked() {
            run = Some("view.present_start");
        }
        ui.add_space(t.unit * 2.0);
        if widgets::framed_button(ui, &t, Some("play"), here, &here_name, true).clicked() {
            run = Some("view.present");
        }
    } else if room >= split + 2.0 * margin {
        ui.add_space((room - split) / 2.0);
        let (main, menu) = widgets::primary_split(ui, &t, "play", play, &start_name, false, widgets::Tone::Neutral);
        if main.clicked() {
            run = Some("view.present_start");
        }
        let _ = main.on_hover_text(&start_name);
        widgets::keyboard_menu(ui, &menu);
        egui::Popup::menu(&menu).show(|ui| {
            for (label, cmd) in [(tl!("Play from the First Slide"), "view.present_start"), (tl!("Play from Here"), "view.present")] {
                let mut b = egui::Button::new(label);
                if let Some(k) = app.keys.shortcut_text(cmd) {
                    b = b.shortcut_text(k);
                }
                if ui.add(b).clicked() {
                    ui.close();
                    run = Some(cmd);
                }
            }
        });
    } else if icon_ok && room >= icon + margin {
        ui.add_space((room - icon) / 2.0);
        if widgets::icon_button(ui, &t, "play", &start_name, true).clicked() {
            run = Some("view.present_start");
        }
    } else {
        return false;
    }
    if let Some(cmd) = run {
        ui_cmd::run(app, cmd);
    }
    true
}

/// Whether the labelled Play control fits in `room` ([`play_in`] without its icon form).
fn play_fits(app: &App, ui: &egui::Ui, room: f32) -> bool {
    let t = app.tokens;
    let w = ui.painter().layout_no_wrap(tl!("Play").to_owned(), t.strong(), t.text).size().x;
    room >= 8.0 * t.unit + t.icon_size + w + 7.0 * t.unit + 4.0 * t.unit
}

/// The button that opens the PDF in its own window, or puts it back. The browser cannot open a
/// second window of the app: no button there (the command says why).
fn window_button(app: &mut App, ui: &mut egui::Ui) {
    if ui_cmd::enabled(app, "view.pdf_window").is_err() {
        return;
    }
    let t = app.tokens;
    ui.add_space(t.unit * 2.0);
    let label = if app.view.pdf_window { tl!("Put the PDF back in the main window") } else { tl!("Open the PDF in its own window") };
    if widgets::icon_toggle(ui, &t, "window-out", label, app.view.pdf_window).clicked() {
        ui_cmd::run(app, "view.pdf_window");
    }
}

/// The pages and the zoom of the PDF's toolbar, after the Page Layout menu.
fn page_tools(app: &mut App, ui: &mut egui::Ui) {
    let t = app.tokens;
    layout_menu(app, ui);
    ui.add_space(t.unit * 2.0);
    let (page, count) = (app.pdf.page, app.pdf.page_count());
    // A slide's folded steps are skipped.
    let (previous, next) = (app.pdf.neighbour(-1), app.pdf.neighbour(1));
    if widgets::icon_button(ui, &t, "chevron-left", tl!("Previous Page"), previous != page).clicked() {
        app.pdf.go_to_page(previous);
    }
    ui.label(RichText::new(format!("{} / {count}", page + 1)).font(t.small()).color(t.text_muted));
    if widgets::icon_button(ui, &t, "chevron-right", tl!("Next Page"), next != page).clicked() {
        app.pdf.go_to_page(next);
    }
    ui.add_space(t.unit * 2.0);
    if widgets::icon_button(ui, &t, "zoom-out", tl!("Zoom Out"), true).clicked() {
        ui_cmd::run(app, "view.zoom_out");
    }
    zoom_menu(app, ui);
    if widgets::icon_button(ui, &t, "zoom-in", tl!("Zoom In"), true).clicked() {
        ui_cmd::run(app, "view.zoom_in");
    }
    // Back to the last fit chosen, named after it; at that fit already, there is nothing to do.
    let (label, id) = match app.pdf.last_fit() {
        Fit::Page => (tl!("Back to Fit Page"), "view.fit_page"),
        _ => (tl!("Back to Fit Width"), "view.fit_width"),
    };
    if widgets::icon_button(ui, &t, "fit-width", label, app.pdf.fit() != app.pdf.last_fit()).clicked() {
        ui_cmd::run(app, id);
    }
}

fn cmd_enabled(app: &App, id: &str) -> Result<(), String> {
    ui_cmd::command_enabled(app, id)
}

/// The engine a build runs, and why: the settings name it, the document asks for it (its comment
/// line, a pdfTeX primitive and where it is first used), or nothing asks and retex chooses.
pub(crate) fn engine_said(setting: Engine, chosen: Option<&Chosen>) -> String {
    let name = |e: Engine| match e {
        Engine::PdfLatex => "pdfLaTeX",
        Engine::LuaLatex | Engine::Auto => "LuaLaTeX",
    };
    match (setting, chosen) {
        (Engine::Auto, Some(Chosen { engine, why: Why::Asked { comment, .. } })) => {
            tl!("{engine}: the main file asks for it ({comment})").replace("{engine}", name(*engine)).replace("{comment}", comment)
        }
        (Engine::Auto, Some(Chosen { engine, why: Why::Primitive { command, file, line } })) => {
            tl!("{engine}: the document uses {command} ({place})")
                .replace("{engine}", name(*engine))
                .replace("{command}", command)
                .replace("{place}", &format!("{file}:{line}"))
        }
        (Engine::Auto, None) => tl!("LuaLaTeX: nothing in the document asks for pdfLaTeX").to_owned(),
        (e, _) => tl!("{engine}: chosen in Settings › Building").replace("{engine}", name(e)),
    }
}

/// What failed in a build that failed without an error message, for the Build Log.
fn silent_failure_said(step: texcraft_engine::SilentFailure) -> &'static str {
    use texcraft_engine::SilentFailure::{NoLog, NoPdf, PdfNotReceived};
    match step {
        NoLog => tl!("The engine stopped before it wrote its log: while it started, or while it built its format."),
        PdfNotReceived => {
            tl!("The engine's log says it wrote the PDF, but TeXCraft did not receive it: the hand-over from the engine failed.")
        }
        NoPdf => tl!("The engine wrote no PDF and reported no error; the end of its log may say why."),
    }
}

fn compile_menu(app: &mut App, ui: &mut egui::Ui) {
    let t = app.tokens;
    ui.set_min_width(260.0);
    // The engine the next build runs, and why.
    let engine = engine_said(app.session.build_options().engine, app.session.engine_choice().as_ref());
    ui.label(RichText::new(engine).font(t.small()).color(t.text_muted));
    ui.separator();
    let mut auto = app.session.settings.auto_compile;
    if ui.checkbox(&mut auto, tl!("Compile automatically")).changed() {
        app.run("build.auto", json!({"on": auto}));
    }
    ui.separator();
    let options = app.session.settings.build;
    let mut draft = options.draft_images;
    if ui.checkbox(&mut draft, tl!("Draft images (framed boxes)")).changed() {
        app.run("build.options", json!({"draft_images": draft}));
    }
    let mut halt = options.halt_on_error;
    if ui.checkbox(&mut halt, tl!("Stop at the first error")).changed() {
        app.run("build.options", json!({"halt_on_error": halt}));
    }
    ui.separator();
    // The kind of PDF; Settings › Building has the print options.
    let kinds = [
        (Output::Screen, tl!("PDF for the screen")),
        (Output::Accessible, tl!("Accessible PDF (PDF/UA)")),
        (Output::Print, tl!("PDF for print (PDF/X)")),
    ];
    for (kind, label) in kinds {
        if ui.radio(options.output == kind, label).clicked() && options.output != kind {
            app.run("build.options", json!({"output": kind}));
        }
    }
    ui.separator();
    let keep = cmd_enabled(app, crate::keep_packages::COMMAND);
    if top_bar::item(ui, &t, Some("file-archive"), tl!("Keep Packages with the Project"), None, keep) {
        crate::keep_packages::start(app);
    }
    if top_bar::item(ui, &t, Some("eraser"), tl!("Delete Build Files"), None, cmd_enabled(app, "build.clean"))
        && app.run("build.clean", json!({})).is_some()
    {
        app.view.status = Some((tl!("Build files deleted: the next build starts from scratch.").to_owned(), false));
    }
    let stop = cmd_enabled(app, "build.stop");
    if top_bar::item(ui, &t, Some("x"), tl!("Stop Compiling"), None, stop) {
        app.run("build.stop", json!({}));
    }
    ui.separator();
    crate::settings::menu_link(app, ui, tl!("Build Settings…"), "building", None);
}

/// The formats the Export menus list, in their order: PDF, then the presentation formats first
/// for a beamer document and the text formats first otherwise, then HTML, EPUB, Markdown and SVG,
/// and the project's sources.
fn export_order(presentation: bool) -> [Export; 10] {
    use Export::{Docx, Epub, Html, Markdown, Odp, Odt, Pdf, Pptx, Svg, Zip};
    if presentation {
        [Pdf, Pptx, Odp, Docx, Odt, Html, Epub, Markdown, Svg, Zip]
    } else {
        [Pdf, Docx, Odt, Pptx, Odp, Html, Epub, Markdown, Svg, Zip]
    }
}

/// An entry of the Export menus.
pub(crate) struct ExportEntry {
    pub format: Export,
    pub layout: Option<ExportLayout>,
    pub label: &'static str,
    /// Whether a line is drawn above it.
    pub starts_group: bool,
    pub enabled: Result<(), String>,
}

/// The entries of the PDF pane's Export menu and of File › Export to… (the window's and the
/// system's): the one list, so the menus offer the same. The PDF only `with_pdf`: the File menu
/// has Save PDF As… itself.
pub(crate) fn export_entries(app: &App, with_pdf: bool) -> Vec<ExportEntry> {
    let convert = app
        .session
        .can_export(Export::Svg)
        .and_then(|()| if app.session.can_convert() { Ok(()) } else { Err(tl!("This typesetting engine exports only the PDF.").to_owned()) });
    let mut out = Vec::new();
    for format in export_order(app.session.is_presentation()).into_iter().filter(|f| with_pdf || *f != Export::Pdf) {
        for (i, &layout) in export_layouts(format).iter().enumerate() {
            let (label, enabled) = match format {
                Export::Pdf => (ui_cmd::menu_entry(app, "build.save_pdf").0, cmd_enabled(app, "build.save_pdf")),
                Export::Zip => (export_label(format, layout), app.session.can_export(format)),
                _ => (export_label(format, layout), convert.clone()),
            };
            // After the PDF and after the office formats, and before the sources.
            let starts_group = i == 0 && (matches!(format, Export::Html | Export::Zip) || (with_pdf && out.len() == 1));
            out.push(ExportEntry { format, layout, label, starts_group, enabled });
        }
    }
    out
}

/// The layouts the Export menu lists `format` in, an entry each: for HTML and EPUB the simple one,
/// then the accurate one.
pub(crate) fn export_layouts(format: Export) -> &'static [Option<ExportLayout>] {
    if format.has_layouts() { &[Some(ExportLayout::Simple), Some(ExportLayout::Accurate)] } else { &[None] }
}

/// A format's name in the Export menu, translated.
pub(crate) fn export_label(format: Export, layout: Option<ExportLayout>) -> &'static str {
    match format {
        Export::Html if layout == Some(ExportLayout::Accurate) => tl!("Web page (.html, faithful layout)"),
        Export::Epub if layout == Some(ExportLayout::Accurate) => tl!("E-book (.epub, faithful layout)"),
        Export::Pdf => tl!("PDF"),
        Export::Odt => tl!("OpenDocument text (.odt)"),
        Export::Docx => tl!("DOCX document (.docx)"),
        Export::Odp => tl!("OpenDocument presentation (.odp)"),
        Export::Pptx => tl!("PPTX presentation (.pptx)"),
        Export::Html => tl!("Web page (.html)"),
        Export::Epub => tl!("E-book (.epub)"),
        Export::Markdown => tl!("Markdown (.md)"),
        Export::Svg => tl!("SVG image (.svg)"),
        Export::Zip => tl!("Project sources (.zip)"),
    }
}

/// Draws [`export_entries`]; the one chosen is exported to.
pub(crate) fn export_items(app: &mut App, ui: &mut egui::Ui, with_pdf: bool) {
    let t = app.tokens;
    ui.set_min_width(260.0);
    for e in export_entries(app, with_pdf) {
        if e.starts_group {
            ui.separator();
        }
        let shortcut = if e.format == Export::Pdf { app.keys.shortcut_text("build.save_pdf") } else { None };
        if top_bar::item(ui, &t, None, e.label, shortcut, e.enabled) {
            ui.close();
            ui_cmd::export(app, e.format, e.layout);
        }
    }
}

fn export_menu(app: &mut App, ui: &mut egui::Ui) {
    export_items(app, ui, true);
    let t = app.tokens;
    ui.separator();
    if top_bar::item(ui, &t, None, ui_cmd::menu_entry(app, "view.checks").0, None, Ok(())) {
        ui.close();
        ui_cmd::run(app, "view.checks");
    }
}

/// The Page Layout menu (issue #59): the thumbnails beside the pages, in advanced mode whether
/// they are continuous (#163), and how the pages go (one across, facing pairs, or an overview),
/// each a command. What is chosen is kept for where the PDF is: beside the editor, or in its
/// own window.
fn layout_menu(app: &mut App, ui: &mut egui::Ui) {
    let t = app.tokens;
    let r = widgets::icon_menu_button(ui, &t, "columns-2", tl!("Page Layout"));
    crate::widgets::keyboard_menu(ui, &r);
    // Open while the tick box changes; a choice of the pages closes it.
    egui::Popup::menu(&r).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        ui.set_min_width(200.0);
        // Kept for where the PDF is, which needs no saying (issue #63).
        let layout = app.pdf_layout();
        let thumbnails = ui_cmd::menu_entry(app, "view.thumbnails").0;
        // A switch, so a tick box; the menu stays open to see it change.
        let mut on = layout.thumbnails;
        if ui.checkbox(&mut on, thumbnails).changed() {
            ui_cmd::run_with(app, "view.thumbnails", &json!({"on": on}));
        }
        // An advanced tool (#163): the pages one after the other, or one page (or spread) at a time.
        if app.prefs.advanced {
            let label = ui_cmd::menu_entry(app, "view.continuous").0;
            let enabled = ui_cmd::command_enabled(app, "view.continuous");
            let mut on = layout.continuous;
            let r = ui.add_enabled(enabled.is_ok(), egui::Checkbox::new(&mut on, label));
            if r.changed() {
                ui_cmd::run_with(app, "view.continuous", &json!({"on": on}));
            }
            if let Err(why) = enabled {
                let _ = r.on_disabled_hover_text(why);
            }
        }
        ui.separator();
        // How the pages go, one choice of four (issue #131): chosen like a radio button, the menu
        // closed after.
        for (id, pages) in [
            ("view.pages.single", Pages::Single),
            ("view.pages.facing", Pages::Facing),
            ("view.pages.facing_even_right", Pages::FacingEvenRight),
            ("view.pages.overview", Pages::Overview),
        ] {
            let label = ui_cmd::menu_entry(app, id).0;
            if ui.radio(layout.pages == pages, label).clicked() {
                ui_cmd::run(app, id);
                ui.close();
            }
        }
    });
}

/// The zoom menu: the zoom now, and the fits and fixed zooms, each a command.
fn zoom_menu(app: &mut App, ui: &mut egui::Ui) {
    let t = app.tokens;
    let label = match app.pdf.fit() {
        Fit::Width => tl!("Fit Width").to_owned(),
        Fit::Page => tl!("Fit Page").to_owned(),
        Fit::Zoom(_) => format!("{:.0} %", app.pdf.zoom() * 100.0),
    };
    let r = widgets::text_button(ui, &t, &label, true);
    let _ = r.clone().on_hover_text(tl!("Zoom"));
    crate::widgets::keyboard_menu(ui, &r);
    egui::Popup::menu(&r).show(|ui| {
        ui.set_min_width(140.0);
        let mut choose = |ui: &mut egui::Ui, text: &str, fit: Fit, id: &str, params: serde_json::Value| {
            let mut button = egui::Button::selectable(app.pdf.fit() == fit, text);
            if let Some(k) = app.keys.shortcut_text(id).filter(|_| params.is_null()) {
                button = button.shortcut_text(k);
            }
            if ui.add(button).clicked() {
                ui_cmd::run_with(app, id, &params);
                ui.close();
            }
        };
        choose(ui, tl!("Fit Width"), Fit::Width, "view.fit_width", serde_json::Value::Null);
        choose(ui, tl!("Fit Page"), Fit::Page, "view.fit_page", serde_json::Value::Null);
        ui.separator();
        for z in [50, 75, 100, 125, 150, 200, 300, 400, 800, 1600, 2500, 5000, 10000] {
            let text = format!("{z} %");
            if z == 100 {
                choose(ui, &text, Fit::Zoom(1.0), "view.actual_size", serde_json::Value::Null);
            } else {
                choose(ui, &text, Fit::Zoom(z as f32 / 100.0), "view.zoom", json!({"percent": z}));
            }
        }
        ui.separator();
        let mut present = egui::Button::new(tl!("Present"));
        if let Some(k) = app.keys.shortcut_text("view.present") {
            present = present.shortcut_text(k);
        }
        if ui
            .add(present)
            .on_hover_text(tl!("Show the PDF a page at a time, on the whole screen; with a second screen, the slides go there."))
            .clicked()
        {
            ui.close();
            ui_cmd::run(app, "view.present");
        }
    });
}

/// Which diagnostics the log lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Filter {
    #[default]
    All,
    Errors,
    Warnings,
    Notes,
    /// The accessibility checks' findings.
    Accessibility,
    /// The print checks and the PDF/X's messages.
    Print,
}

impl Filter {
    fn keeps(self, d: &Diagnostic) -> bool {
        let s = d.severity;
        match self {
            Filter::All => true,
            Filter::Errors => s == Severity::Error,
            Filter::Warnings => s == Severity::Warning,
            Filter::Notes => s <= Severity::Note,
            Filter::Accessibility => d.is_accessibility(),
            Filter::Print => d.is_print(),
        }
    }

    fn label(self) -> &'static str {
        match self {
            Filter::All => tl!("All"),
            Filter::Errors => tl!("Errors"),
            Filter::Warnings => tl!("Warnings"),
            Filter::Notes => tl!("Notes"),
            Filter::Accessibility => tl!("Accessibility"),
            Filter::Print => crate::i18n::tc("messages", "Print"),
        }
    }
}

/// The filters the log offers for `outcome`: by severity, then Accessibility and Print for a
/// build of that kind or one with such findings.
pub(crate) fn filters(outcome: &Outcome) -> Vec<Filter> {
    let mut filters = vec![Filter::All, Filter::Errors, Filter::Warnings, Filter::Notes];
    if outcome.output == Output::Accessible || outcome.accessibility().next().is_some() {
        filters.push(Filter::Accessibility);
    }
    if outcome.preflight.is_some() || outcome.diagnostics.iter().any(Diagnostic::is_print) {
        filters.push(Filter::Print);
    }
    filters
}

/// Whether a group of the Build Log's messages is open until the user folds or unfolds it: one
/// with an error is, so that what stopped the build shows, and so is a group listed alone (a
/// filter of one category, Print or Accessibility); the others are folded (#208).
pub(crate) fn group_open_by_default(group: &Group, alone: bool) -> bool {
    alone || group.severity == Severity::Error
}

/// A category's name in the Build Log.
pub(crate) fn category_name(category: Category) -> &'static str {
    match category {
        Category::Layout => tl!("Layout issues"),
        Category::References => tl!("References and labels"),
        Category::Citations => tl!("Citations and bibliography"),
        Category::Files => tl!("Missing files and packages"),
        Category::Fonts => tl!("Fonts"),
        Category::Commands => tl!("Undefined commands"),
        Category::Structure => tl!("Braces, math and environments"),
        Category::Accessibility => tl!("Accessibility"),
        Category::Print => crate::i18n::tc("messages", "Print"),
        Category::Other => tl!("Other messages"),
    }
}

/// A group's header: a tree item with its chevron, its worst message's mark, its name and its
/// count; a click, Enter or Space folds or unfolds it, and so do Left and Right when it has the
/// focus (as the Outline's headings). Whether it was asked to.
fn group_header(ui: &mut egui::Ui, t: &Tokens, group: &Group, open: bool) -> bool {
    let (icon, color) = match group.severity {
        Severity::Error => ("circle-exclamation-point", t.error),
        Severity::Warning => ("triangle-exclamation-point", t.warning),
        Severity::Note => ("info", t.note),
        Severity::Hint => ("info", t.text_muted),
    };
    let name = category_name(group.category);
    let count = group.messages.len().to_string();
    let row = widgets::Row {
        depth: 0,
        icon,
        label: name,
        selected: false,
        disclosure: Some(open),
        tag: Some(&count),
        icon_color: Some(color),
        muted: false,
        italic: false,
    };
    let r = widgets::row(ui, t, &row);
    let said = crate::i18n::trn(group.messages.len(), "{n} message", "{n} messages");
    ui.ctx().accesskit_node_builder(r.id, |node| node.set_description(said));
    let mut toggle = r.clicked();
    if r.has_focus() {
        // Left and Right reach the row instead of moving the keyboard to its neighbours.
        ui.memory_mut(|m| m.set_focus_lock_filter(r.id, egui::EventFilter { horizontal_arrows: true, ..Default::default() }));
        let (left, right) = ui
            .input_mut(|i| (i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft), i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight)));
        toggle |= (left && open) || (right && !open);
    }
    toggle
}

/// A print build's summary, at the top of the log: ready for print, or how many problems.
fn print_summary(ui: &mut egui::Ui, t: &Tokens, outcome: &Outcome) -> CardAction {
    let (Some(preflight), Some(problems)) = (&outcome.preflight, outcome.print_problems()) else { return CardAction::None };
    let standard = preflight.standard.name();
    let (icon, color, title, message) = if problems == 0 {
        let message = tl!("The {standard} meets its standard's rules, and the print checks found nothing to fix.").replace("{standard}", standard);
        ("circle-check", t.success, tl!("Ready for print").to_owned(), message)
    } else {
        let title = crate::i18n::trn(problems, "{n} problem", "{n} problems");
        let message = if preflight.pdfx.is_none() {
            tl!("No {standard} was written: see the Print messages.").replace("{standard}", standard)
        } else {
            tl!("Fix them before sending the {standard} to the printer: the Print filter lists them.").replace("{standard}", standard)
        };
        ("triangle-exclamation-point", t.warning, title, message)
    };
    card(
        ui,
        t,
        Card { icon, color, title: &title, message: &message, help: "", ai: None, noticed: None, hide: None, search: None, clean: None },
        None,
        None,
    )
}

fn logs(app: &mut App, ui: &mut egui::Ui) {
    let t = app.tokens;
    let rect = ui.available_rect_before_wrap();
    ui.painter().rect_filled(rect, 0.0, t.canvas);
    let Some(outcome) = app.session.last_outcome().cloned() else {
        ui.add_space(t.unit * 6.0);
        ui.vertical_centered(|ui| ui.label(RichText::new(tl!("Nothing has been compiled yet.")).color(t.text_muted)));
        return;
    };
    // Messages of a kind the user hid are left out, unless asked for (to show them again).
    let hidden_count = app.session.hidden_count();
    let with_hidden = app.view.log_hidden && hidden_count > 0;
    let listed = |d: &Diagnostic| with_hidden || !app.session.is_hidden(d);
    let count = |f: Filter| outcome.diagnostics.iter().filter(|d| f.keeps(d) && listed(d)).count();
    let filters = filters(&outcome);
    if !filters.contains(&app.view.log_filter) {
        app.view.log_filter = Filter::All;
    }
    let labels: Vec<String> = filters.iter().map(|f| format!("{} {}", f.label(), count(*f))).collect();
    let mut goto = None;
    // A print check's area, to show on its page.
    let mut on_page = None;
    // Text to put on the clipboard, and what the status line says then.
    let mut copied: Option<(String, &str)> = None;
    // A message to explain (its index in the build's messages), or the explanation to cancel.
    let mut explain = None;
    let mut cancel_ai = false;
    let ai_offered = crate::ai::offered(app);
    let ai_blocked = crate::ai::explain_blocked(app);
    let outputs = app.session.outputs();
    let browser = app.session.library().is_some();
    let file_manager = ui_cmd::enabled(app, "view.show_output").is_ok();
    let mut output_action = None;
    // Hide the messages of this one's kind (its index in the build's messages), or show them again.
    let mut hide_kind: Option<(usize, &str)> = None;
    let mut show_again: Option<String> = None;
    // A folder to add to the project's search folders (a missing file's fix).
    let mut add_search: Option<(String, SearchKind)> = None;
    let mut search_settings = false;
    let mut toggle_hidden = false;
    // A group of messages folded or unfolded, and how it is now.
    let mut toggle_group = None;
    let checks = crate::preflight::short(app);
    let mut open_checks = false;
    // Errors in the build's own files (an earlier build's `.aux`, #115): delete them and compile.
    let stale = outcome.errors_in_build_files().then(|| cmd_enabled(app, "build.clean"));
    let mut clean = false;
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        egui::Frame::new().inner_margin(egui::Margin::same(12)).show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(t.unit * 2.0, t.unit * 2.0);
            let shown: Vec<&Diagnostic> = outcome.diagnostics.iter().filter(|d| app.view.log_filter.keeps(d) && listed(d)).collect();
            ui.horizontal(|ui| {
                let options: Vec<(&str, Option<&str>)> = labels.iter().map(|l| (l.as_str(), None)).collect();
                let selected = filters.iter().position(|f| *f == app.view.log_filter).unwrap_or(0);
                if let Some(i) = widgets::segmented(ui, &t, "log-filter", &options, selected) {
                    app.view.log_filter = filters.get(i).copied().unwrap_or_default();
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if widgets::icon_button(ui, &t, "copy", tl!("Copy the messages shown"), !shown.is_empty()).clicked() {
                        let text: Vec<String> = shown.iter().copied().map(diagnostic_text).collect();
                        copied = Some((text.join("\n"), tl!("The messages are copied.")));
                    }
                });
            });
            // Which engine typeset it, and why (the document's choice, or the settings').
            let engine = engine_said(app.session.build_options().engine, app.session.built_engine());
            ui.label(RichText::new(engine).font(t.small()).color(t.text_muted));
            if hidden_count > 0 {
                ui.horizontal(|ui| {
                    let said = crate::i18n::trn(hidden_count, "{n} hidden message", "{n} hidden messages");
                    ui.label(RichText::new(&said).font(t.small()).color(t.text_muted));
                    let label = if with_hidden { tl!("Hide Them") } else { tl!("Show") };
                    let r = widgets::text_button(ui, &t, label, true);
                    let r = r.on_hover_text(tl!("Messages of the kinds hidden in Settings › Building"));
                    if r.clicked() {
                        toggle_hidden = true;
                    }
                });
            }
            if let CardAction::Copy = print_summary(ui, &t, &outcome) {
                copied = Some((print_summary_text(&outcome), tl!("The message is copied.")));
            }
            // Every check of a print or accessible build, by category.
            open_checks = crate::preflight::button(ui, &t, checks.as_ref());
            if let Status::Unavailable(reason) = &outcome.status {
                let c = Card {
                    icon: "circle-exclamation-point",
                    color: t.error,
                    title: tl!("Not compiled"),
                    message: reason,
                    help: "",
                    ai: None,
                    noticed: None,
                    hide: None,
                    search: None,
                    clean: None,
                };
                if let CardAction::Copy = card(ui, &t, c, None, None) {
                    copied = Some((reason.clone(), tl!("The message is copied.")));
                }
            }
            // A failed build without an error: which step failed, and the end of the engine's log.
            if let Some(step) = outcome.silent_failure() {
                let message = silent_failure_said(step);
                let tail = outcome.log_tail(texcraft_engine::LOG_TAIL).join("\n");
                let help = if tail.is_empty() { String::new() } else { tf!("The end of the engine's log:\n{tail}", tail = tail) };
                let c = Card {
                    icon: "circle-exclamation-point",
                    color: t.error,
                    title: tl!("The build failed without an error message"),
                    message,
                    help: &help,
                    ai: None,
                    noticed: None,
                    hide: None,
                    search: None,
                    clean: None,
                };
                if let CardAction::Copy = card(ui, &t, c, None, None) {
                    copied = Some((format!("{message}\n{help}"), tl!("The message is copied.")));
                }
            } else if shown.is_empty() && !matches!(outcome.status, Status::Unavailable(_)) {
                let message = tl!("The last build reported no messages of this kind.");
                card(
                    ui,
                    &t,
                    Card {
                        icon: "circle-check",
                        color: t.success,
                        title: tl!("Nothing to report"),
                        message,
                        help: "",
                        ai: None,
                        noticed: None,
                        hide: None,
                        search: None,
                        clean: None,
                    },
                    None,
                    None,
                );
            }
            if let Some(enabled) = stale.clone() {
                let message = tl!(
                    "Some errors are in the build's own files (in .retex/), not in the project's: an earlier build wrote them, and the document no longer fits them. Delete them and compile again."
                );
                let c = Card {
                    icon: "eraser",
                    color: t.warning,
                    title: tl!("The build files may be stale"),
                    message,
                    help: "",
                    ai: None,
                    noticed: None,
                    hide: None,
                    search: None,
                    clean: Some(enabled),
                };
                match card(ui, &t, c, None, None) {
                    CardAction::Copy => copied = Some((message.to_owned(), tl!("The message is copied."))),
                    CardAction::Clean => clean = true,
                    _ => {}
                }
            }
            // By category (#208), each group's messages under its header: a group with an
            // error, or alone, starts open, the others folded.
            let listed_here = shown.iter().filter_map(|d| outcome.diagnostics.iter().position(|x| std::ptr::eq(x, *d)).map(|i| (i, *d)));
            let groups = texcraft_engine::message_groups::groups(listed_here);
            let alone = groups.len() == 1;
            for group in groups {
                let open = app.view.log_groups.get(&group.category).copied().unwrap_or_else(|| group_open_by_default(&group, alone));
                if group_header(ui, &t, &group, open) {
                    toggle_group = Some((group.category, !open));
                }
                if !open {
                    continue;
                }
                for d in group.messages.iter().filter_map(|i| outcome.diagnostics.get(*i)) {
                    let (icon, color, word) = match d.severity {
                        Severity::Error => ("circle-exclamation-point", t.error, tl!("Error")),
                        Severity::Warning => ("triangle-exclamation-point", t.warning, tl!("Warning")),
                        Severity::Note => ("info", t.note, tl!("Note")),
                        Severity::Hint => ("info", t.text_muted, crate::i18n::tc("severity", "Hint")),
                    };
                    let place = d.file.as_ref().map(|f| (f.clone(), d.line));
                    let help = d.help.join("\n");
                    let title = match &d.origin {
                        Some(o) => format!("{word} · {o}"),
                        None => word.to_owned(),
                    };
                    let page = outcome.place_on_page(d).map(|c| PageRect { page: c.page, x: c.x, y: c.y, width: c.width, height: c.height });
                    // Errors and warnings can be explained, when a model is connected.
                    let ai = (ai_offered && d.severity >= Severity::Warning).then(|| (app.session.ai_explanation(d), ai_blocked.clone()));
                    let noticed = d.noticed.as_ref().map(|p| (p.file.clone(), p.line));
                    // Errors are never hidden.
                    let hide = (d.severity < Severity::Error).then(|| app.session.is_hidden(d));
                    let search = outcome.diagnostics.iter().position(|x| std::ptr::eq(x, d)).and_then(|i| app.session.search_folder_offered(i));
                    match card(
                        ui,
                        &t,
                        Card { icon, color, title: &title, message: &d.message, help: &help, ai, noticed: noticed.as_ref(), hide, search, clean: None },
                        place.as_ref(),
                        page,
                    ) {
                        CardAction::Hide(scope) => hide_kind = outcome.diagnostics.iter().position(|x| std::ptr::eq(x, d)).map(|i| (i, scope)),
                        CardAction::ShowAgain => show_again = Some(texcraft_engine::hidden::kind(d)),
                        CardAction::Explain => explain = outcome.diagnostics.iter().position(|x| std::ptr::eq(x, d)),
                        CardAction::CancelAi => cancel_ai = true,
                        CardAction::Open(target) => goto = Some(target),
                        CardAction::ShowOnPage(rect) => on_page = Some(rect),
                        CardAction::Copy => copied = Some((diagnostic_text(d), tl!("The message is copied."))),
                        CardAction::AddSearchFolder(folder, kind) => add_search = Some((folder, kind)),
                        CardAction::SearchFolderSettings => search_settings = true,
                        CardAction::Clean | CardAction::None => {}
                    }
                }
            }
            if !outputs.is_empty() {
                egui::CollapsingHeader::new(RichText::new(tl!("Output files")).font(t.strong())).default_open(true).show(ui, |ui| {
                    output_action = output_files(ui, &t, &outputs, browser, file_manager);
                });
            }
            egui::CollapsingHeader::new(RichText::new(tl!("Raw log")).font(t.strong())).show(ui, |ui| {
                if raw_log(ui, &t, &mut app.view.log_search, &outcome.log) {
                    copied = Some((outcome.log.clone(), tl!("The raw log is copied.")));
                }
            });
        });
    });
    if toggle_hidden {
        app.view.log_hidden = !app.view.log_hidden;
    }
    if let Some((category, open)) = toggle_group {
        app.view.log_groups.insert(category, open);
    }
    if clean && app.run("build.clean", json!({})).is_some() {
        app.view.status = Some((tl!("Build files deleted: the next build starts from scratch.").to_owned(), false));
        app.run("build.compile", json!({}));
    }
    if let Some((folder, kind)) = add_search {
        add_search_folder(app, &folder, kind);
    }
    if search_settings {
        // "Search folder" finds Add a search folder and each folder listed ("Searched with its subfolders").
        ui_cmd::run_with(app, "app.settings", &json!({"tab": "building", "search": tl!("Search folder")}));
    }
    if open_checks {
        ui_cmd::run(app, "view.checks");
    }
    if let Some((index, scope)) = hide_kind
        && let Some(done) = app.run("build.hide_messages", json!({"index": index, "scope": scope}))
    {
        let said = match done["kept"].as_str() {
            Some("user") => tl!("Messages like this are hidden in all projects: Settings › Building shows them again."),
            Some("session") => tl!("Messages like this are hidden in this project until TeXCraft closes: it has no folder to keep the choice in."),
            _ => tl!("Messages like this are hidden in this project: Settings › Building shows them again."),
        };
        app.view.status = Some((said.to_owned(), false));
        app.prefs_changed |= scope == "user";
    }
    if let Some(kind) = show_again
        && app.run("build.show_messages", json!({"kind": kind})).is_some()
    {
        app.view.status = Some((tl!("Messages like this are shown again.").to_owned(), false));
        app.prefs_changed = true;
    }
    match output_action {
        Some((kind, OutputAction::Save)) => ui_cmd::run_with(app, "build.save_output", &json!({"output": kind})),
        Some((kind, OutputAction::Show)) => ui_cmd::run_with(app, "view.show_output", &json!({"output": kind})),
        None => {}
    }
    if let Some((text, said)) = copied {
        ui.ctx().copy_text(text);
        app.view.status = Some((said.to_owned(), false));
    }
    if let Some(rect) = on_page {
        show_on_page(app, rect);
    }
    if let Some(index) = explain {
        crate::ai::explain(app, json!({"index": index}));
    }
    if cancel_ai {
        app.run("ai.cancel", json!({}));
    }
    if let Some((file, line)) = goto
        && let Ok(path) = ProjectPath::new(&file)
    {
        app.run("file.open", json!({"path": path.as_str()}));
        if let Some(line) = line {
            app.view.goto = Some((path, line));
        }
    }
}

/// The raw log's search: what is looked for, the match shown, and whether to scroll to it.
#[derive(Debug, Default)]
pub(crate) struct LogSearch {
    pub query: String,
    /// The match shown, from 0.
    pub current: usize,
    /// Scroll the match shown into view when the log is next drawn.
    pub scroll: bool,
}

/// At most this many matches are marked in the raw log.
const MAX_LOG_MATCHES: usize = 10_000;

/// Where `needle` is in `log`, in smart case (#216): ignoring the case of ASCII letters when it has
/// no capital letter, matching its case when it has one. Byte ranges, in order, not overlapping, at
/// most [`MAX_LOG_MATCHES`].
pub(crate) fn log_matches(log: &str, needle: &str) -> Vec<std::ops::Range<usize>> {
    let (hay, pattern) = (log.as_bytes(), needle.as_bytes());
    let exact = needle.chars().any(char::is_uppercase);
    let mut found = Vec::new();
    if pattern.is_empty() {
        return found;
    }
    let mut i = 0;
    while i + pattern.len() <= hay.len() && found.len() < MAX_LOG_MATCHES {
        let end = i + pattern.len();
        if hay.get(i..end).is_some_and(|w| if exact { w == pattern } else { w.eq_ignore_ascii_case(pattern) })
            && log.is_char_boundary(i)
            && log.is_char_boundary(end)
        {
            found.push(i..end);
            i = end;
        } else {
            i += 1;
        }
    }
    found
}

/// The raw log: its search field, the count of matches and the buttons to go through them, a
/// button to copy it, and the log with the matches marked. Returns whether Copy was clicked.
fn raw_log(ui: &mut egui::Ui, t: &Tokens, search: &mut LogSearch, log: &str) -> bool {
    let matches = log_matches(log, &search.query);
    if search.current >= matches.len() {
        search.current = 0;
    }
    let mut copy = false;
    ui.horizontal(|ui| {
        let (enter, shift) = ui.input(|i| (i.key_pressed(egui::Key::Enter), i.modifiers.shift));
        let field = egui::TextEdit::singleline(&mut search.query).hint_text(tl!("Search the raw log")).desired_width(220.0).font(t.code_font());
        let r = ui.add(field).accessible_name(tl!("Search the raw log"));
        if r.changed() {
            search.current = 0;
            search.scroll = true;
        }
        let step = |search: &mut LogSearch, forward: bool| {
            let n = log_matches(log, &search.query).len();
            if n > 0 {
                search.current = if forward { (search.current + 1) % n } else { (search.current + n - 1) % n };
                search.scroll = true;
            }
        };
        // Enter goes to the next match, Shift+Enter to the one before; the field keeps the keyboard.
        if r.lost_focus() && enter {
            step(search, !shift);
            r.request_focus();
        }
        let count = match matches.len() {
            0 if search.query.is_empty() => String::new(),
            0 => tl!("No results").to_owned(),
            n => tl!("{i} of {n}").replace("{i}", &(search.current + 1).to_string()).replace("{n}", &n.to_string()),
        };
        let label = ui.add(egui::Label::new(RichText::new(&count).font(t.small()).color(t.text_muted)));
        crate::status::announce(ui, &label, &count);
        let any = !matches.is_empty();
        if widgets::icon_button(ui, t, "chevron-up", tl!("Previous Match"), any).clicked() {
            step(search, false);
        }
        if widgets::icon_button(ui, t, "chevron-down", tl!("Next Match"), any).clicked() {
            step(search, true);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            copy = widgets::text_button(ui, t, tl!("Copy the Raw Log"), !log.is_empty()).clicked();
        });
    });
    egui::Frame::new().fill(t.surface).stroke(t.hairline()).corner_radius(t.corner_large()).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
        let job = log_layout(t, log, &matches, search.current, ui.available_width());
        let galley = ui.painter().layout_job(job);
        let r = ui.add(egui::Label::new(galley.clone()).selectable(true));
        if std::mem::take(&mut search.scroll)
            && let Some(m) = matches.get(search.current)
        {
            let chars = log.get(..m.start).map_or(0, |s| s.chars().count());
            let at = galley.pos_from_cursor(egui::text::CCursor::new(chars));
            ui.scroll_to_rect(at.translate(r.rect.min.to_vec2()), Some(Align::Center));
        }
    });
    copy
}

/// The raw log laid out with its matches marked: each on the search colour, the one shown on the
/// selection colour and underlined (so it is told apart without colour).
fn log_layout(t: &Tokens, log: &str, matches: &[std::ops::Range<usize>], current: usize, width: f32) -> egui::text::LayoutJob {
    let font = egui::FontId::monospace(t.small_size);
    let plain = egui::TextFormat { font_id: font.clone(), color: t.text, ..Default::default() };
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = width;
    let mut at = 0;
    for (i, m) in matches.iter().enumerate() {
        job.append(log.get(at..m.start).unwrap_or_default(), 0.0, plain.clone());
        let marked = if i == current {
            egui::TextFormat { background: t.selection, underline: egui::Stroke::new(1.5, t.text), ..plain.clone() }
        } else {
            egui::TextFormat { background: t.search_match, ..plain.clone() }
        };
        job.append(log.get(m.clone()).unwrap_or_default(), 0.0, marked);
        at = m.end;
    }
    job.append(log.get(at..).unwrap_or_default(), 0.0, plain);
    job
}

/// What was asked of an output file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OutputAction {
    Save,
    Show,
}

/// A file size, for people: bytes, kB or MB.
fn size_text(bytes: usize) -> String {
    crate::i18n::file_size(bytes as u64)
}

/// The last build's files, each with Save As… (Download in the browser) and, on the desktop once
/// saved, Show in Folder.
fn output_files(
    ui: &mut egui::Ui,
    t: &Tokens,
    outputs: &[texcraft_engine::BuildOutput],
    browser: bool,
    file_manager: bool,
) -> Option<(&'static str, OutputAction)> {
    let mut action = None;
    for o in outputs {
        let what = match o.kind {
            "pdf" => tl!("PDF"),
            "pdfx" => tl!("PDF for print"),
            "synctex" => tl!("SyncTeX data"),
            _ => tl!("Raw log"),
        };
        ui.horizontal(|ui| {
            icons::decorative(ui, if o.kind == "log" { "scroll-text" } else { "file-text" }, t.icon_size, t.text_muted);
            ui.label(RichText::new(&o.name).font(t.code_font()));
            ui.label(RichText::new(format!("{what} · {}", size_text(o.bytes))).font(t.small()).color(t.text_muted));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if file_manager && !browser {
                    let label = tl!("Show in Folder");
                    let saved = o.saved.is_some();
                    let r = widgets::icon_button(ui, t, "folder-open", label, saved);
                    let _ = r.clone().accessible_name(format!("{label} {}", o.name));
                    if !saved {
                        let _ = r.clone().on_disabled_hover_text(tl!("Save it first: the build keeps its files in memory."));
                    }
                    if r.clicked() {
                        action = Some((o.kind, OutputAction::Show));
                    }
                }
                let label = if browser { tl!("Download") } else { tl!("Save As…") };
                let r = widgets::text_button(ui, t, label, true);
                let _ = r.clone().accessible_name(format!("{label} {}", o.name));
                if r.clicked() {
                    action = Some((o.kind, OutputAction::Save));
                }
            });
        });
    }
    action
}

/// What a log card shows.
struct Card<'a> {
    icon: &'a str,
    color: egui::Color32,
    title: &'a str,
    message: &'a str,
    /// How to fix it, muted under the message; may be empty.
    help: &'a str,
    /// For a message AI can explain: its explanation, if asked for, and whether a request is in
    /// flight.
    ai: Option<(Option<&'a texcraft_engine::ai::Explanation>, Option<String>)>,
    /// Where TeX noticed it, when it is shown where it starts: a second link.
    noticed: Option<&'a (String, Option<u32>)>,
    /// For a message that can be hidden (not an error): whether its kind is hidden now. It offers
    /// to hide its kind, or to show it again.
    hide: Option<bool>,
    /// For a file the build did not find that the project has elsewhere: the folder to add to the
    /// project's search folders.
    search: Option<(&'a str, SearchKind)>,
    /// For errors in the build's own files: Delete Build Files and Compile, or why it can't be used
    /// now.
    clean: Option<Result<(), String>>,
}

/// What was done with a log card.
enum CardAction {
    None,
    /// Its place was clicked: open it in the editor.
    Open((String, Option<u32>)),
    /// Its copy button was clicked.
    Copy,
    /// Its page was clicked: show its area there.
    ShowOnPage(PageRect),
    /// Its Explain button was clicked.
    Explain,
    /// Hide the messages of its kind: in this project (`project`) or all of them (`user`).
    Hide(&'static str),
    /// Show the messages of its kind again.
    ShowAgain,
    /// Its explanation's Cancel was clicked.
    CancelAi,
    /// Add this folder to the project's search folders.
    AddSearchFolder(String, SearchKind),
    /// Open Settings at the project's search folders, to choose another folder (#152).
    SearchFolderSettings,
    /// Delete the build files and compile again.
    Clean,
}

/// One message as a card: its text can be selected, and its button copies it.
/// `page`: the area on the PDF's page it is about, for a print check.
fn card(ui: &mut egui::Ui, t: &Tokens, c: Card<'_>, place: Option<&(String, Option<u32>)>, page: Option<PageRect>) -> CardAction {
    let Card { icon, color, title, message, help, ai, noticed, hide, search, clean } = c;
    let mut action = CardAction::None;
    egui::Frame::new().fill(t.surface).stroke(t.hairline()).corner_radius(t.corner_large()).inner_margin(egui::Margin::same(12)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_top(|ui| {
            icons::decorative(ui, icon, t.icon_size, color);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = t.unit;
                ui.horizontal(|ui| {
                    ui.add(egui::Label::new(RichText::new(title).font(t.strong()).color(color)).selectable(true));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::icon_button(ui, t, "copy", tl!("Copy the message"), true).clicked() {
                            action = CardAction::Copy;
                        }
                        match hide {
                            Some(false) => {
                                let r = widgets::text_button(ui, t, tl!("Hide Like This"), true);
                                let r = r.on_hover_text(tl!("Hide the messages of this kind, here or in all projects"));
                                crate::widgets::keyboard_menu(ui, &r);
                                egui::Popup::menu(&r).show(|ui| {
                                    if top_bar::item(ui, t, None, tl!("In This Project"), None, Ok(())) {
                                        action = CardAction::Hide("project");
                                    }
                                    if top_bar::item(ui, t, None, tl!("In All Projects"), None, Ok(())) {
                                        action = CardAction::Hide("user");
                                    }
                                });
                            }
                            Some(true) if widgets::text_button(ui, t, tl!("Show Again"), true).clicked() => action = CardAction::ShowAgain,
                            Some(true) | None => {}
                        }
                        if let Some((file, line)) = place {
                            let text = match line {
                                Some(l) => format!("{file}:{l}"),
                                None => file.clone(),
                            };
                            let link = ui.add(egui::Link::new(RichText::new(text).font(t.small()).color(t.accent)));
                            let link = link.on_hover_text(tl!("Open in the editor"));
                            if link.clicked() {
                                action = CardAction::Open((file.clone(), *line));
                            }
                        }
                        if let Some(rect) = page {
                            let text = tl!("Page {n}").replace("{n}", &(rect.page + 1).to_string());
                            let link = ui.add(egui::Link::new(RichText::new(text).font(t.small()).color(t.accent)));
                            let link = link.on_hover_text(tl!("Show it on the page"));
                            if link.clicked() {
                                action = CardAction::ShowOnPage(rect);
                            }
                        }
                    });
                });
                ui.add(egui::Label::new(RichText::new(message).color(t.text)).selectable(true));
                if !help.is_empty() {
                    ui.add(egui::Label::new(RichText::new(help).font(t.small()).color(t.text_muted)).selectable(true));
                }
                if let Some((folder, kind)) = search {
                    let text = tf!("Add {folder}/ to Search Folders", folder = folder);
                    let name = match kind {
                        SearchKind::Files => tf!(
                            "Add {folder}/ to Search Folders: this project's builds also look there, and in its subfolders (kept in its latexmkrc)",
                            folder = folder
                        ),
                        SearchKind::Fonts => tf!(
                            "Add {folder}/ to Search Folders: this project's builds also look for fonts there, and in its subfolders (kept in its latexmkrc)",
                            folder = folder
                        ),
                    };
                    ui.horizontal_wrapped(|ui| {
                        if widgets::framed_button(ui, t, Some("folder"), &text, &name, true).clicked() {
                            action = CardAction::AddSearchFolder(folder.to_owned(), kind);
                        }
                        // The folder offered may not be the right one: Settings lists them all.
                        let open = tl!("Open Settings");
                        let name = tl!("Open Settings: Building › Search folders, to choose another of the project's folders");
                        if widgets::framed_button(ui, t, Some("settings"), open, name, true).clicked() {
                            action = CardAction::SearchFolderSettings;
                        }
                    });
                }
                if let Some(enabled) = clean {
                    let text = tl!("Delete Build Files and Compile");
                    let r = widgets::framed_button(ui, t, Some("eraser"), text, text, enabled.is_ok());
                    let r = match &enabled {
                        Err(reason) => r.on_disabled_hover_text(crate::i18n::msg(reason)),
                        Ok(()) => r,
                    };
                    if r.clicked() {
                        action = CardAction::Clean;
                    }
                }
                // Where TeX noticed it, when that is not where it starts: both are places to look.
                if let Some((file, line)) = noticed {
                    let place = line.map_or_else(|| file.clone(), |l| format!("{file}:{l}"));
                    let text = tf!("TeX noticed it at {place}", place = place);
                    let link = ui.add(egui::Link::new(RichText::new(text).font(t.small()).color(t.accent)));
                    if link.on_hover_text(tl!("Open in the editor")).clicked() {
                        action = CardAction::Open((file.clone(), *line));
                    }
                }
                if let Some((explanation, blocked)) = ai {
                    match crate::ai::explanation(ui, t, explanation, blocked.as_deref()) {
                        crate::ai::Act::Explain => action = CardAction::Explain,
                        crate::ai::Act::Cancel => action = CardAction::CancelAi,
                        crate::ai::Act::None => {}
                    }
                }
            });
        });
    });
    action
}

/// A diagnostic as one copies it, as compilers print them: `file:line: severity: message`, then
/// its help indented. The words are not translated, so tools and searches can read them.
fn diagnostic_text(d: &Diagnostic) -> String {
    let severity = match d.severity {
        Severity::Error => "error",
        Severity::Warning => "warning",
        Severity::Note => "note",
        Severity::Hint => "hint",
    };
    let place = match (&d.file, d.line) {
        (Some(f), Some(l)) => format!("{f}:{l}: "),
        (Some(f), None) => format!("{f}: "),
        (None, _) => String::new(),
    };
    let origin = d.origin.as_ref().map(|o| format!("{o}: ")).unwrap_or_default();
    let mut text = format!("{place}{severity}: {origin}{}", d.message);
    if let Some(p) = &d.noticed {
        let line = p.line.map(|l| format!(":{l}")).unwrap_or_default();
        text.push_str(&format!("\n    noticed at {}{line}", p.file));
    }
    for h in &d.help {
        text.push_str("\n    ");
        text.push_str(h);
    }
    text
}

/// The print summary as one copies it, untranslated as the messages are.
fn print_summary_text(outcome: &Outcome) -> String {
    let standard = outcome.preflight.as_ref().map_or("PDF/X", |p| p.standard.name());
    match outcome.print_problems() {
        Some(0) => format!("{standard}: ready for print"),
        Some(n) => format!("{standard}: {n} problem{}", if n == 1 { "" } else { "s" }),
        None => String::new(),
    }
}

/// Shows a print check's area on its page of the PDF, marked for a moment.
pub(crate) fn show_on_page(app: &mut App, rect: PageRect) {
    reveal(app);
    app.view.logs = false;
    let now = app.ctx.input(|i| i.time);
    app.pdf.show_place(vec![rect], now);
}

/// Brings the PDF into view: its own window forward, or the main window's split layout.
pub(crate) fn reveal(app: &mut App) {
    if app.view.pdf_window {
        app.ctx.send_viewport_cmd_to(egui::ViewportId::from_hash_of(WINDOW), egui::ViewportCommand::Focus);
    } else if app.view.narrow {
        app.view.pane = crate::Pane::Pdf;
    } else if app.view.layout == crate::Layout::EditorOnly {
        app.view.layout = crate::Layout::Split;
    }
}

/// A point of the PDF double-clicked or Ctrl+clicked: its source line, shown in the editor.
fn go_to_source(app: &mut App, page: usize, x: f32, y: f32) {
    match app.session.source_at(page as u32, x, y) {
        Some((path, line)) => {
            if app.session.current() != Some(&path) {
                let _ = app.run("file.open", json!({"path": path.as_str()}));
            }
            app.view.goto = Some((path, line));
            app.editor.focus = true;
            if app.view.pdf_window {
                app.ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
            }
        }
        None => app.view.status = Some((tl!("No source line is known for that place; compile the project first.").to_owned(), false)),
    }
}

/// Scrolls the PDF to the place of `line` (from 1) of `path`, marked for a moment, when the last
/// build put it there: an outline entry chosen shows its heading in the PDF as in the editor.
/// Before a build, or for a line not in the PDF, the PDF stays where it is, without a word.
pub(crate) fn follow_in_pdf(app: &mut App, path: &texcraft_engine::project::ProjectPath, line: u32) {
    let rects = app.session.locate(path, line);
    if !rects.is_empty() {
        let now = app.ctx.input(|i| i.time);
        app.pdf.show_place(rects, now);
    }
}

/// Shows the place of `line` (from 1) of `path` in the PDF, marked for a moment.
pub(crate) fn show_in_pdf(app: &mut App, path: &texcraft_engine::project::ProjectPath, line: u32) {
    let rects = app.session.locate(path, line);
    if rects.is_empty() {
        app.view.status = Some((tl!("This line is not in the PDF yet; compile the project first.").to_owned(), false));
        return;
    }
    reveal(app);
    app.view.logs = false;
    let now = app.ctx.input(|i| i.time);
    app.pdf.show_place(rects, now);
}

/// Adds `folder` to the project's search folders for `kind` (a missing file's or font's fix) and
/// builds again.
pub(crate) fn add_search_folder(app: &mut App, folder: &str, kind: SearchKind) {
    let Some(done) = app.run("build.add_search_folder", json!({"folder": folder, "for": kind})) else { return };
    let file = done["file"].as_str().unwrap_or("latexmkrc").to_owned();
    let said = match kind {
        SearchKind::Files => tf!("Builds of this project now also search {folder}/ (kept in {file}).", folder = folder, file = file),
        SearchKind::Fonts => tf!("Builds of this project now also look for fonts in {folder}/ (kept in {file}).", folder = folder, file = file),
    };
    app.view.status = Some((said, false));
    if ui_cmd::enabled(app, "build.compile").is_ok() {
        ui_cmd::run(app, "build.compile");
    }
}
