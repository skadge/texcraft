use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable};
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_ui_egui::App;

fn session() -> Session {
    Session::with_backend(Box::new(Unavailable("No engine in this test.".into())))
}

fn app() -> App {
    crate::support::app(session())
}

#[test]
fn compiling_without_an_engine_says_why_instead_of_showing_success() {
    let mut harness = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), App::new(session()));
    // Compiling automatically (the default), the pill's click still compiles now.
    harness.get_by_label("Compile, automatic builds on").click();
    // The build runs on a thread, and its spinner repaints until it ends: step until it has.
    for _ in 0..400 {
        harness.step();
        if harness.query_all_by_label_contains("No engine in this test.").next().is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(harness.query_all_by_label_contains("No engine in this test.").next().is_some());
    assert!(harness.query_by_label_contains("Compiled in").is_none());
}

#[test]
fn the_app_icon_goes_back_to_the_start_page() {
    let mut harness = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app());
    harness.run();
    // Section titles are shown in capitals.
    assert!(harness.query_by_label("YOUR PROJECTS").is_none(), "the start page is already shown");
    harness.get_by_label("Start Page").click();
    harness.run();
    assert!(harness.query_by_label("YOUR PROJECTS").is_some(), "the start page is not shown");
}

fn maximize_asked(harness: &Harness<'_, App>) -> bool {
    harness.output().viewport_output.values().any(|v| v.commands.iter().any(|c| matches!(c, egui::ViewportCommand::Maximized(true))))
}

#[test]
fn a_desktop_window_has_its_controls_in_the_top_bar_unless_the_system_draws_them() {
    let mut harness = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app());
    harness.run();
    assert!(harness.query_by_label("Minimize").is_none(), "the browser's page has window controls");

    let mut desktop = app();
    desktop.set_desktop_window(true);
    let mut harness = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), desktop);
    harness.run();
    for label in ["Minimize", "Maximize", "Close"] {
        assert!(harness.query_by_label(label).is_some(), "no {label} button in the top bar");
    }
    harness.get_by_label("Maximize").click();
    harness.step();
    assert!(maximize_asked(&harness), "the Maximize button did not ask the window to maximize");

    let prefs = texcraft_ui_egui::prefs::Prefs { system_title_bar: true, ..Default::default() };
    let mut framed = App::with_prefs(Session::with_backend(Box::new(Unavailable("No engine in this test.".into()))), prefs);
    framed.set_desktop_window(true);
    let mut harness = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), framed);
    harness.run();
    assert!(harness.query_by_label("Minimize").is_none(), "window controls next to the system's title bar");
}

#[test]
fn the_help_menu_opens_the_retex_manual_in_the_browser() {
    let mut harness = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app());
    harness.run();
    harness.get_by_label("Help").click();
    harness.run();
    harness.get_by_label("retex User Manual").click();
    harness.step();
    let opened = harness
        .output()
        .platform_output
        .commands
        .iter()
        .any(|c| matches!(c, egui::OutputCommand::OpenUrl(open) if open.url == texcraft_ui_egui::ui_cmd::RETEX_MANUAL));
    assert!(opened, "the manual's address was not opened");
}

fn opened(harness: &Harness<'_, App>, url: &str) -> bool {
    harness.output().platform_output.commands.iter().any(|c| matches!(c, egui::OutputCommand::OpenUrl(open) if open.url == url))
}

#[test]
fn help_user_guide_and_f1_open_the_guide_and_a_page_parameter_cannot_leave_it() {
    let mut harness = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app());
    harness.run();
    harness.get_by_label("Help").click();
    harness.run();
    // The menu's entry, with its shortcut.
    harness.get_by_label("User Guide F1").click();
    harness.step();
    assert!(opened(&harness, texcraft_ui_egui::ui_cmd::USER_GUIDE), "Help › User Guide did not open the guide");

    // From the text: F1 is a window shortcut, not a key the editor keeps.
    let mut session = Session::with_backend(Box::new(Unavailable("No engine in this test.".into())));
    session.execute("file.write", &serde_json::json!({"path": "main.tex", "text": "Hello.\n"})).unwrap();
    let prefs = texcraft_ui_egui::prefs::Prefs { auto_compile: false, layout: "split".to_owned(), ..Default::default() };
    let mut harness = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1400.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), App::with_prefs(session, prefs));
    harness.run();
    harness.get_by_label("main.tex source").focus();
    harness.run();
    // One event per step: the press opens it (the release's step would replace its output).
    harness.key_down(egui::Key::F1);
    harness.step();
    let by_key = opened(&harness, texcraft_ui_egui::ui_cmd::USER_GUIDE);
    harness.key_up(egui::Key::F1);
    harness.step();
    assert!(by_key, "F1 did not open the guide");

    // A page of the guide opens there; anything else falls back to the guide's start.
    let guide = texcraft_ui_egui::ui_cmd::guide_page;
    assert!(guide("forges.html#servers").starts_with(texcraft_ui_egui::ui_cmd::USER_GUIDE));
    assert!(guide("forges.html#servers").ends_with("forges.html#servers"));
    for hostile in ["https://example.org/", "//example.org/x.html", "../x.html", "a.html?x=1", "javascript:alert(1)"] {
        assert_eq!(guide(hostile), texcraft_ui_egui::ui_cmd::USER_GUIDE, "{hostile} left the guide");
    }
}

#[test]
fn the_compile_pill_says_when_it_compiles_automatically_and_a_click_still_compiles_now() {
    let prefs = |auto| texcraft_ui_egui::prefs::Prefs { auto_compile: auto, ..texcraft_ui_egui::prefs::Prefs::default() };
    let session = || Session::with_backend(Box::new(Unavailable("No engine in this test.".into())));
    let mut off = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), App::with_prefs(session(), prefs(false)));
    off.run();
    assert!(off.query_by_role_and_label(egui::accesskit::Role::Button, "Compile").is_some(), "no Compile pill with compiling automatically off");
    let mut on = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), App::with_prefs(session(), prefs(true)));
    on.run();
    // The pill reads Compile either way (#210); its name, starting with that, says that it
    // compiles automatically, which its icon alone would not tell.
    assert!(on.query_by_role_and_label(egui::accesskit::Role::Button, "Compile").is_none(), "the pill does not say it compiles automatically");
    let name = on
        .query_all_by_role(egui::accesskit::Role::Button)
        .filter_map(|n| n.accesskit_node().label())
        .find(|l| l.starts_with("Compile,"))
        .unwrap_or_default();
    assert!(name.contains("automatic") && !name.contains("Auto-"), "the pill's name is {name:?}");
    on.get_by_role_and_label(egui::accesskit::Role::Button, &name).click();
    for _ in 0..400 {
        on.step();
        if on.query_all_by_label_contains("No engine in this test.").next().is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(on.query_all_by_label_contains("No engine in this test.").next().is_some(), "clicking the pill did not compile");
}

#[test]
fn window_buttons_go_where_the_desktop_puts_them() {
    use craft_window::policy::{Backend, CaptionFamily, Captions, Desktop, DesktopKind, Frame, Os, Runtime, TitleBarPref, WindowKind, decide};
    // A desktop whose layout puts Close at the bar's start, the others at its end.
    let desktop = Desktop { kind: DesktopKind::Gnome, ssd: Some(false), gtk_theme: None, icon_theme: None };
    let mut decision = decide(Os::Linux, Runtime::Native, Backend::Wayland, &desktop, WindowKind::Main, TitleBarPref::Integrated, None);
    let layout =
        craft_window::Layout { left: vec![craft_window::Button::Close], right: vec![craft_window::Button::Minimize, craft_window::Button::Maximize] };
    decision.frame = Frame::Integrated(Captions { family: CaptionFamily::Adwaita, layout });
    let mut app = app();
    app.set_desktop_window(true);
    app.set_frame_decision(decision);
    let mut harness = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    harness.run();
    let x = |h: &Harness<'_, App>, label: &str| h.get_by_label(label).rect().center().x;
    assert!(x(&harness, "Close") < x(&harness, "Start Page"), "Close is not at the bar's start");
    assert!(x(&harness, "Minimize") > x(&harness, "Start Page"), "Minimize is not at the bar's end");
}

/// #198: inside a Flatpak the layout read at start can be GNOME's default (Close only), while the
/// settings portal reports the desktop's. The bar follows what the desktop reports, also when it
/// changes while TeXCraft runs.
#[cfg(target_os = "linux")]
#[test]
fn window_buttons_follow_a_layout_the_desktop_reports_later() {
    use craft_window::policy::{Backend, CaptionFamily, Captions, Desktop, DesktopKind, Frame, Os, Runtime, TitleBarPref, WindowKind, decide};
    use std::{cell::RefCell, rc::Rc};
    let desktop = Desktop { kind: DesktopKind::Gnome, ssd: Some(false), gtk_theme: None, icon_theme: None };
    let mut decision = decide(Os::Linux, Runtime::Native, Backend::Wayland, &desktop, WindowKind::Main, TitleBarPref::Integrated, None);
    let layout = craft_window::Layout { left: Vec::new(), right: vec![craft_window::Button::Close] };
    decision.frame = Frame::Integrated(Captions { family: CaptionFamily::Adwaita, layout });
    let reported: Rc<RefCell<Option<String>>> = Rc::default();
    let mut app = app();
    app.set_desktop_window(true);
    app.set_frame_decision(decision);
    let source = Rc::clone(&reported);
    app.set_button_layout(Box::new(move || source.borrow().clone()));
    let mut harness = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    harness.run();
    assert!(harness.query_by_label("Minimize").is_none(), "the layout read at start has Close only");
    *reported.borrow_mut() = Some("appmenu:minimize,maximize,close".into());
    harness.run();
    let x = |h: &Harness<'_, App>, label: &str| h.get_by_label(label).rect().center().x;
    assert!(x(&harness, "Minimize") > x(&harness, "Start Page"), "the reported Minimize is not at the bar's end");
    assert!(x(&harness, "Minimize") < x(&harness, "Close"), "the reported order is not kept");
    *reported.borrow_mut() = Some("close:".into());
    harness.run();
    assert!(x(&harness, "Close") < x(&harness, "Start Page"), "a changed layout did not move Close to the bar's start");
    assert!(harness.query_by_label("Minimize").is_none(), "a button the new layout drops stays");
}

/// The system takes a press that moves or resizes the window, and its release with it: the pointer
/// just comes back. The edges must offer the resize again then, not only after a click (#240).
#[test]
fn the_edges_resize_again_after_the_system_moved_or_resized_the_window() {
    let mut desktop = app();
    desktop.set_desktop_window(true);
    let mut harness = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), desktop);
    harness.run();
    let sent = |harness: &Harness<'_, App>, what: fn(&egui::ViewportCommand) -> bool| {
        harness.output().viewport_output.values().any(|v| v.commands.iter().any(what))
    };
    let press = |harness: &mut Harness<'_, App>, pos| {
        harness.event(egui::Event::PointerMoved(pos));
        harness.step();
        harness.event(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE });
        harness.step();
    };
    // The pointer comes back over the right edge with no button held.
    let back_on_the_edge = |harness: &mut Harness<'_, App>, after: &str| {
        harness.event(egui::Event::PointerGone);
        harness.step();
        harness.event(egui::Event::PointerMoved(egui::pos2(600.0, 400.0)));
        harness.step();
        harness.event(egui::Event::PointerMoved(egui::pos2(1198.0, 400.0)));
        harness.step();
        assert_eq!(harness.output().platform_output.cursor_icon, egui::CursorIcon::ResizeHorizontal, "no resize cursor after {after}");
    };

    press(&mut harness, egui::pos2(1198.0, 400.0));
    assert!(sent(&harness, |c| matches!(c, egui::ViewportCommand::BeginResize(_))), "a press on the edge did not resize");
    back_on_the_edge(&mut harness, "a resize");

    let minimize = harness.get_by_label("Minimize").rect();
    let bar = egui::pos2(400.0, minimize.center().y);
    press(&mut harness, bar);
    let mut moved = false;
    for step in 1..=5 {
        harness.event(egui::Event::PointerMoved(bar + egui::vec2(10.0, 4.0) * step as f32));
        harness.step();
        moved |= sent(&harness, |c| matches!(c, egui::ViewportCommand::StartDrag));
    }
    assert!(moved, "a drag of the bar did not move the window");
    back_on_the_edge(&mut harness, "a move");
}
