//! #101: a problem marker in the gutter opens the popup of every problem on its line, most
//! severe first, as Quick Fix does; each fix there applies to its own problem; a right-click on
//! a problem's text shows the context menu and no problem popup over it.

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use texcraft_compile::{Backend, Diagnostic, DiagnosticFix, Job, Outcome, Severity, Status};
use texcraft_engine::Session;
use texcraft_engine::project::ProjectPath;
use texcraft_ui_egui::prefs::Prefs;
use texcraft_ui_egui::{App, ui_cmd};

/// Line 3 holds an error on "Some", a hint on `{\bf bold}` and a warning on "here", in that
/// order in the text.
const TEXT: &str = "\\documentclass{article}\n\\begin{document}\nSome words {\\bf bold} here.\n\\end{document}\n";
const ERROR: &str = "Something is wrong with Some.";
const WARNING: &str = "Something is odd here.";

/// An error and a warning on line 3, each with its own fix.
struct Messages;

impl Backend for Messages {
    fn name(&self) -> String {
        "test".into()
    }
    fn compile(&mut self, job: &Job) -> Outcome {
        let message = |severity, message: &str, (column, end): (u32, u32), replacement: &str| Diagnostic {
            severity,
            message: message.into(),
            origin: None,
            file: Some("main.tex".into()),
            line: Some(3),
            column: Some(column),
            end_column: Some(end),
            help: Vec::new(),
            fixes: vec![DiagnosticFix { column, end_column: end, replacement: replacement.into(), title: None }],
            noticed: None,
            category: None,
        };
        let diagnostics = vec![message(Severity::Error, ERROR, (1, 5), "Same"), message(Severity::Warning, WARNING, (23, 27), "there")];
        Outcome { status: Status::Failed, diagnostics, ..Outcome::unavailable(job.id, "") }
    }
}

/// The editor on [`TEXT`], built or not, and the language server's message on `{\bf bold}`.
fn harness(build: bool) -> Result<(Harness<'static, App>, String), String> {
    harness_on(TEXT, build)
}

/// As [`harness`], on `text`, whose line 3 has a hint.
fn harness_on(text: &str, build: bool) -> Result<(Harness<'static, App>, String), String> {
    let mut s = Session::with_backend(Box::new(Messages));
    s.execute("file.write", &json!({"path": "main.tex", "text": text}))?;
    let main = ProjectPath::new("main.tex").map_err(|e| e.to_string())?;
    let hint = s.lint(&main).into_iter().find(|l| l.line == 2 && l.severity < Severity::Warning).map(|l| l.message);
    let hint = hint.ok_or("the language server found no hint on line 3")?;
    if build {
        s.execute("build.compile", &json!({}))?;
    }
    let prefs = Prefs { auto_compile: false, layout: "editor".to_owned(), ..Prefs::default() };
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1400.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), App::with_prefs(s, prefs));
    h.run();
    Ok((h, hint))
}

fn text(h: &mut Harness<'_, App>) -> String {
    let main = ProjectPath::new("main.tex").ok();
    main.and_then(|p| h.state_mut().session().project().text(&p).ok().map(str::to_owned)).unwrap_or_default()
}

/// Where a message shows in the popup, top to bottom.
fn top(h: &Harness<'_, App>, message: &str) -> Option<f32> {
    h.query_by_label(message).map(|n| n.rect().top())
}

#[test]
fn a_markers_click_lists_every_problem_of_its_line_most_severe_first() -> Result<(), String> {
    let (mut h, hint) = harness(true)?;
    assert!(top(&h, ERROR).is_none(), "a popup is open before the click");
    let marker = |h: &Harness<'_, App>| {
        h.query_all_by_role(Role::Button).find(|n| n.accesskit_node().label().is_some_and(|l| l.starts_with("Error: "))).map(|n| n.rect())
    };
    let at = marker(&h).ok_or("line 3's marker is no button named for its error")?.center();
    let click = |h: &mut Harness<'_, App>| {
        h.event(egui::Event::PointerMoved(at));
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
        }
        h.run();
    };
    click(&mut h);
    let (Some(error), Some(warning), Some(info)) = (top(&h, ERROR), top(&h, WARNING), top(&h, &hint)) else {
        return Err("the popup does not list every problem of the line".into());
    };
    assert!(error < warning && warning < info, "not errors, then warnings, then hints: {error}, {warning}, {info}");
    click(&mut h);
    assert!(top(&h, ERROR).is_none(), "a second click on the marker left the popup open");
    Ok(())
}

#[test]
fn a_fix_in_a_popup_of_several_problems_applies_to_its_own_problem() -> Result<(), String> {
    let (mut h, _) = harness(true)?;
    // The caret at the line's start, on the error: Quick Fix lists the line's problems.
    h.get_by_label("main.tex source").focus();
    h.run();
    for _ in 0..2 {
        h.key_press(egui::Key::ArrowDown);
    }
    h.key_press(egui::Key::Home);
    h.run();
    ui_cmd::run(h.state_mut(), "edit.quick_fix");
    h.run();
    assert!(top(&h, ERROR).is_some(), "Quick Fix did not open the line's popup");
    h.query_by_label("Change to “there”").ok_or("the warning's fix is not listed with the error's")?.click();
    h.run();
    let text = text(&mut h);
    assert!(text.contains("bold} there."), "the warning's fix was not applied: {text}");
    assert!(text.contains("Some words"), "the error's fix was applied instead: {text}");
    Ok(())
}

#[test]
fn a_right_click_on_a_problem_shows_the_context_menu_and_no_problem_popup() -> Result<(), String> {
    let (mut h, hint) = harness(true)?;
    let line = h
        .query_all_by_role(Role::TextRun)
        .find(|n| n.accesskit_node().value().is_some_and(|v| v.starts_with("Some words")))
        .map(|n| n.rect())
        .ok_or("line 3 is not shown")?;
    // On `\bf` (columns 12 to 15 of 27): the pointer rests there until its hint's popup opens.
    let at = line.left_center() + egui::vec2(line.width() * 13.5 / 27.0, 0.0);
    h.event(egui::Event::PointerMoved(at));
    h.run_steps(8);
    assert!(h.query_by_label(&hint).is_some(), "resting on the hint did not open its popup");
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Secondary, pressed, modifiers: egui::Modifiers::NONE });
        h.step();
    }
    h.run_steps(6);
    let entries: Vec<String> = h.query_all_by_label_contains("").filter_map(|n| n.accesskit_node().label()).collect();
    assert!(entries.iter().any(|l| l.starts_with("Paste")), "the context menu did not open");
    assert!(h.query_by_label(&hint).is_none(), "the problem's popup shows over the context menu");
    Ok(())
}

/// Issue #278: two hints of one kind on a line each have their own fix, and not the other's.
#[test]
fn a_hints_popup_has_its_own_fix_and_not_that_of_the_same_hint_further_on() -> Result<(), String> {
    const LINE: &str = "As section \\ref{a} and section \\ref{b} say.";
    for (column, tied) in [(6.0, "As section~\\ref{a} and section \\ref{b} say."), (27.0, "As section \\ref{a} and section~\\ref{b} say.")] {
        let (mut h, hint) = harness_on(&format!("\\documentclass{{article}}\n\\begin{{document}}\n{LINE}\n\\end{{document}}\n"), false)?;
        let line = h
            .query_all_by_role(Role::TextRun)
            .find(|n| n.accesskit_node().value().is_some_and(|v| v.starts_with("As section")))
            .map(|n| n.rect())
            .ok_or("line 3 is not shown")?;
        h.event(egui::Event::PointerMoved(line.left_center() + egui::vec2(line.width() * column / LINE.len() as f32, 0.0)));
        h.run_steps(8);
        assert!(h.query_by_label_contains(hint.lines().next().unwrap_or_default()).is_some(), "resting on the hint did not open its popup");
        let fixes: Vec<_> = h.query_all_by_role(Role::Button).filter(|n| n.accesskit_node().label().is_some_and(|l| l == "Tie them")).collect();
        assert_eq!(fixes.len(), 1, "not one fix for one hint");
        fixes[0].click();
        drop(fixes);
        h.run_steps(4);
        let text = text(&mut h);
        assert!(text.contains(tied), "the other hint was fixed: {text}");
    }
    Ok(())
}
