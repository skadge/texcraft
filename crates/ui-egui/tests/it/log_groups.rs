//! The Build Log's messages by category (#208): each group with its count, the errors' first and
//! open, the others folded until unfolded, with the mouse or the keyboard.

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable};
use serde_json::json;
use texcraft_compile::{Backend, Diagnostic, Job, Outcome, Severity, Status};
use texcraft_engine::Session;
use texcraft_ui_egui::{App, ui_cmd};

/// A build with three overfull boxes, an undefined reference and an undefined command.
struct Messages;

fn message(severity: Severity, category: &str, text: &str, line: u32) -> Diagnostic {
    Diagnostic {
        severity,
        message: text.into(),
        origin: None,
        file: Some("main.tex".into()),
        line: Some(line),
        column: None,
        end_column: None,
        help: Vec::new(),
        fixes: Vec::new(),
        noticed: None,
        category: Some(category.to_owned()),
    }
}

impl Backend for Messages {
    fn name(&self) -> String {
        "messages".into()
    }
    fn compile(&mut self, job: &Job) -> Outcome {
        let mut outcome = Outcome::unavailable(job.id, "");
        outcome.status = Status::Failed;
        outcome.diagnostics = vec![
            message(Severity::Warning, "layout", "Overfull \\hbox (1.5pt too wide) in paragraph at lines 1--2", 1),
            Diagnostic {
                origin: Some("LaTeX".into()),
                ..message(Severity::Warning, "references", "Reference `fig:a' on page 1 undefined on input line 2", 2)
            },
            message(Severity::Warning, "layout", "Overfull \\hbox (12.0pt too wide) in paragraph at lines 3--4", 3),
            message(Severity::Error, "commands", "Undefined control sequence", 2),
            message(Severity::Warning, "layout", "Underfull \\hbox (badness 10000) in paragraph at lines 3--4", 3),
        ];
        outcome
    }
}

fn harness() -> Harness<'static, App> {
    let mut s = Session::with_backend(Box::new(Messages));
    let ok = s.execute("file.write", &json!({"path": "main.tex", "text": "One.\nTwo.\nThree.\n"})).is_ok()
        && s.execute("build.compile", &json!({})).is_ok();
    assert!(ok);
    s.wait();
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1400.0, 900.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), crate::support::app(s));
    ui_cmd::run(h.state_mut(), "view.logs");
    h.run();
    h
}

/// The group named `name`: whether it is open, and what it says of its count.
fn group(h: &Harness<'_, App>, name: &str) -> (Option<bool>, String) {
    let node = h.get_by_role_and_label(Role::TreeItem, name);
    let a = node.accesskit_node();
    (a.data().is_expanded(), a.description().unwrap_or_default())
}

/// The cards of warnings shown: each offers to hide its kind (an error's does not).
fn warnings_shown(h: &Harness<'_, App>) -> usize {
    h.query_all_by_label("Hide Like This").count()
}

#[test]
fn messages_are_grouped_by_category_with_counts_errors_first_and_open() {
    let h = harness();
    assert_eq!(group(&h, "Undefined commands"), (Some(true), "1 message".to_owned()), "the error's group is not open");
    assert_eq!(group(&h, "Layout issues"), (Some(false), "3 messages".to_owned()));
    assert_eq!(group(&h, "References and labels"), (Some(false), "1 message".to_owned()));
    assert_eq!(warnings_shown(&h), 0, "the warnings' groups are not folded");
    assert!(h.query_by_label_contains("Undefined control sequence").is_some(), "the error is not shown");
    // Errors first, then the larger group.
    let top = |name: &str| h.get_by_role_and_label(Role::TreeItem, name).rect().top();
    assert!(top("Undefined commands") < top("Layout issues"));
    assert!(top("Layout issues") < top("References and labels"));
}

#[test]
fn the_keyboard_unfolds_and_folds_a_group() {
    let mut h = harness();
    h.get_by_role_and_label(Role::TreeItem, "Layout issues").focus();
    h.run();
    h.key_press(egui::Key::ArrowRight);
    h.run();
    assert_eq!(group(&h, "Layout issues").0, Some(true));
    assert_eq!(warnings_shown(&h), 3, "the group's messages are not shown");
    assert!(h.get_by_role_and_label(Role::TreeItem, "Layout issues").is_focused(), "the focus left the group");
    h.key_press(egui::Key::ArrowLeft);
    h.run();
    assert_eq!(group(&h, "Layout issues").0, Some(false));
    assert_eq!(warnings_shown(&h), 0);
    // Enter, as a click does, unfolds it too.
    h.key_press(egui::Key::Enter);
    h.run();
    assert_eq!(warnings_shown(&h), 3);
}

#[test]
fn agents_read_each_message_s_category_and_the_groups() {
    let mut h = harness();
    let result = h.state_mut().control("engine.execute", &json!({"command": "build.result"}))["result"].clone();
    let categories: Vec<&str> = result["diagnostics"].as_array().into_iter().flatten().filter_map(|d| d["category"].as_str()).collect();
    assert_eq!(categories, ["layout", "references", "layout", "commands", "layout"]);
    assert_eq!(result["groups"][0]["category"], "commands");
    assert_eq!(result["groups"][1]["count"], 3);
}
