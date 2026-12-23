use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_engine::project::ProjectPath;
use texcraft_ui_egui::prefs::Prefs;
use texcraft_ui_egui::{App, ui_cmd};

fn project() -> Result<Session, String> {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    s.execute("file.write", &json!({"path": "main.tex", "text": "\\input{chapters/intro}\n"}))?;
    s.execute("file.new", &json!({"path": "chapters/intro.tex", "text": "First line\nThe needle is here.\nA needle again."}))?;
    s.execute("file.open", &json!({"path": "main.tex"}))?;
    Ok(s)
}

fn harness(s: Session) -> Harness<'static, App> {
    let app = App::with_prefs(s, Prefs { auto_compile: false, ..Prefs::default() });
    let mut harness = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    harness.run();
    harness
}

fn cursor_line(h: &mut Harness<'_, App>) -> Option<u64> {
    h.state_mut().control("ui.inspect", &json!({}))["result"]["cursor"]["line"].as_u64()
}

#[test]
fn a_search_result_opens_its_file_at_its_line_from_the_keyboard() {
    let mut harness = harness(project().unwrap());
    ui_cmd::run(harness.state_mut(), "view.find_in_project");
    harness.run();
    harness.get_by_label("Search in the project").type_text("needle");
    harness.run();
    assert!(harness.query_by_label("2 matches in 1 file").is_some(), "the summary is missing");
    // Enter goes to the first result, Enter again opens it.
    harness.key_press(egui::Key::Enter);
    harness.run();
    harness.key_press(egui::Key::Enter);
    // The line flashes as it is reached.
    harness.run_steps(4);
    let current = harness.state().session().current().map(|p| p.as_str().to_owned());
    assert_eq!(current.as_deref(), Some("chapters/intro.tex"));
    assert_eq!(cursor_line(&mut harness), Some(2), "the editor is not at the match's line");
}

#[test]
fn replace_all_in_the_project_asks_first_then_replaces_in_every_file() {
    let mut harness = harness(project().unwrap());
    ui_cmd::run(harness.state_mut(), "view.find_in_project");
    harness.run();
    harness.get_by_label("Search in the project").type_text("in");
    harness.run();
    harness.get_by_label("Show Replace").click();
    harness.run();
    harness.get_by_label("Replace with").click();
    harness.run();
    harness.get_by_label("Replace with").type_text("IN");
    harness.run();
    harness.get_by_label("Replace All").click();
    harness.run();
    let intro = ProjectPath::new("chapters/intro.tex").unwrap();
    let text = |h: &Harness<'_, App>| h.state().session().project().text(&intro).map(str::to_owned).unwrap_or_default();
    assert!(!text(&harness).contains("IN"), "replaced before the confirmation");
    assert!(harness.query_all_by_label_contains("in 2 files?").next().is_some(), "the confirmation does not say how many files");
    // The dialog's button (the panel's is behind it).
    harness.get_all_by_label("Replace All").last().unwrap().click();
    harness.run();
    assert!(text(&harness).contains("First lINe"), "intro.tex was not replaced");
    let main = harness.state().session().project().text(&ProjectPath::new("main.tex").unwrap()).unwrap().to_owned();
    assert!(main.contains("\\INput"), "main.tex was not replaced");
}

/// Edit › Replace in Project opens Search with Replace shown; the files and matches unticked are
/// left out of Replace All, and the confirmation counts only the others (#88).
#[test]
fn replace_in_project_leaves_out_what_is_unticked() {
    let mut harness = harness(project().unwrap());
    ui_cmd::run(harness.state_mut(), "view.replace_in_project");
    harness.run();
    harness.get_by_label("Search in the project").type_text("needle");
    harness.run();
    harness.get_by_label("Replace with").click();
    harness.run();
    harness.get_by_label("Replace with").type_text("pin");
    harness.run();
    // The second match (line 3) unticked: only the first is replaced.
    harness.get_by_label("Replace the match at line 3").click();
    harness.run();
    harness.get_by_label("Replace All").click();
    harness.run();
    assert!(harness.query_all_by_label_contains("Replace 1 match in 1 file?").next().is_some(), "the confirmation counts the unticked match");
    harness.get_all_by_label("Replace All").last().unwrap().click();
    harness.run();
    let intro = ProjectPath::new("chapters/intro.tex").unwrap();
    let text = harness.state().session().project().text(&intro).map(str::to_owned).unwrap_or_default();
    assert_eq!(text, "First line\nThe pin is here.\nA needle again.");

    // A whole file unticked: nothing left to replace.
    let mut harness = self::harness(project().unwrap());
    ui_cmd::run(harness.state_mut(), "view.replace_in_project");
    harness.run();
    harness.get_by_label("Search in the project").type_text("needle");
    harness.run();
    harness.get_by_label("Replace in chapters/intro.tex").click();
    harness.run();
    assert!(harness.get_by_label("Replace All").accesskit_node().is_disabled(), "Replace All with nothing ticked");
}

/// Only Open Files (#125), an advanced tool: the search covers the editor's tabs, and follows them
/// as they open.
#[test]
fn only_open_files_searches_the_tabs_and_follows_them() {
    let mut plain = harness(project().unwrap());
    ui_cmd::run(plain.state_mut(), "view.find_in_project");
    plain.run();
    assert!(plain.query_by_label("Only Open Files").is_none(), "offered with the advanced tools hidden");

    // The chapter's tab closed: only main.tex is open.
    let mut s = project().unwrap();
    s.execute("file.close", &json!({"path": "chapters/intro.tex"})).unwrap();
    assert_eq!(s.open_files().len(), 1);
    let app = App::with_prefs(s, Prefs { auto_compile: false, advanced: true, ..Prefs::default() });
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    h.run();
    ui_cmd::run(h.state_mut(), "view.find_in_project");
    h.run();
    h.get_by_label("Search in the project").type_text("in");
    h.run();
    assert!(h.query_by_label_contains("in 2 files").is_some(), "the whole project is not searched at first");
    h.get_by_label("Only Open Files").click();
    h.run();
    assert!(h.query_by_label_contains("in 1 file").is_some(), "the closed chapter is still searched");
    assert!(h.query_by_label("Search in the open files").is_some(), "the field does not say where it searches");
    let opened = h.state_mut().control("engine.execute", &json!({"command": "file.open", "params": {"path": "chapters/intro.tex"}}));
    assert!(opened.get("error").is_none(), "{opened}");
    h.run();
    assert!(h.query_by_label_contains("in 2 files").is_some(), "the newly opened tab is not searched");
}

/// Issue #226: one button folds and unfolds the matches of every file found, as do its commands.
#[test]
fn collapse_all_and_expand_all_fold_the_matches_of_every_file() {
    use egui::accesskit::Role;
    let mut h = harness(project().unwrap());
    ui_cmd::run(h.state_mut(), "view.find_in_project");
    h.run();
    assert!(h.query_by_label("Collapse All Results").is_none(), "offered with nothing found");
    h.get_by_label("Search in the project").type_text("in");
    h.run();
    let open = |h: &Harness<'_, App>| {
        let rows = h.query_all_by_role(Role::TreeItem).filter_map(|n| n.accesskit_node().data().is_expanded());
        rows.collect::<Vec<_>>()
    };
    let folded = |h: &Harness<'_, App>| open(h).iter().filter(|o| !**o).count();
    assert!(folded(&h) == 0 && open(&h).len() >= 2, "{:?}", open(&h));
    h.get_by_label("Collapse All Results").click();
    h.run();
    assert!(folded(&h) >= 2, "a file's matches still show: {:?}", open(&h));
    h.get_by_label("Expand All Results").click();
    h.run();
    assert_eq!(folded(&h), 0, "a file's matches are still folded");
    ui_cmd::run(h.state_mut(), "search.collapse_all");
    h.run();
    assert!(folded(&h) >= 2, "the command did not fold the files");
}

/// Issue #227: in an unticked file one match can be ticked alone; the file's box says whether all,
/// some or none of its matches are, and ticks them all again.
#[test]
fn a_match_of_an_unticked_file_is_ticked_alone_and_the_file_s_box_is_mixed() {
    use egui::accesskit::Toggled;
    let mut h = harness(project().unwrap());
    ui_cmd::run(h.state_mut(), "view.replace_in_project");
    h.run();
    h.get_by_label("Search in the project").type_text("needle");
    h.run();
    h.get_by_label("Replace with").click();
    h.run();
    h.get_by_label("Replace with").type_text("pin");
    h.run();
    let (file, second, third) = ("Replace in chapters/intro.tex", "Replace the match at line 2", "Replace the match at line 3");
    let click = |h: &mut Harness<'_, App>, name: &str| {
        h.get_by_label(name).click();
        h.run();
    };
    let states = |h: &Harness<'_, App>| [file, second, third].map(|n| h.get_by_label(n).accesskit_node().toggled());
    let (on, off, mixed) = (Some(Toggled::True), Some(Toggled::False), Some(Toggled::Mixed));
    assert_eq!(states(&h), [on, on, on]);
    click(&mut h, file);
    assert_eq!(states(&h), [off, off, off], "the file's box did not untick its matches");
    click(&mut h, third);
    assert_eq!(states(&h), [mixed, off, on], "the match was not ticked alone");
    click(&mut h, file);
    assert_eq!(states(&h), [on, on, on], "the mixed box did not tick every match");
    click(&mut h, second);
    click(&mut h, third);
    assert_eq!(states(&h), [off, off, off], "the last match unticked does not untick the file");
    click(&mut h, third);
    click(&mut h, "Replace All");
    assert!(h.query_all_by_label_contains("Replace 1 match in 1 file?").next().is_some(), "the confirmation counts other matches");
    h.get_all_by_label("Replace All").last().unwrap().click();
    h.run();
    let intro = ProjectPath::new("chapters/intro.tex").unwrap();
    let text = h.state().session().project().text(&intro).map(str::to_owned).unwrap_or_default();
    assert_eq!(text, "First line\nThe needle is here.\nA pin again.");
}
