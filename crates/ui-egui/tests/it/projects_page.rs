//! The start page's projects (issues #62, #63): two columns on a wide screen and one on a narrow
//! one, the templates whole, the projects as cards or as a list sorted by their last change, a
//! search over both, the choice kept, and the list's keyboard.

use std::path::PathBuf;

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable};
use serde_json::json;
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_ui_egui::App;
use texcraft_ui_egui::prefs::{Prefs, ProjectsView};

const HOUR_MS: i64 = 3_600_000;

/// Project folders with a `main.tex` each, removed when dropped.
struct Folders(PathBuf);

impl Drop for Folders {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// `names` as project folders, each changed the given number of hours ago, kept in the recent
/// projects in the order given (not the order of their changes).
fn projects(tag: &str, names: &[(&str, i64)], view: ProjectsView) -> (Prefs, Folders) {
    let base = std::env::temp_dir().join(format!("texcraft-projects-page-{tag}-{}", std::process::id()));
    let now = chrono::Utc::now().timestamp_millis();
    let mut prefs = Prefs { auto_compile: false, show_tips: false, projects_view: view, ..Prefs::default() };
    for (name, hours) in names {
        let dir = base.join(name);
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(dir.join("main.tex"), "\\documentclass{article}\\begin{document}Hi\\end{document}");
        let path = dir.display().to_string();
        prefs.recent_times.insert(path.clone(), now - hours * HOUR_MS);
        prefs.recent.push(path);
    }
    (prefs, Folders(base))
}

fn harness(prefs: Prefs, size: egui::Vec2) -> Harness<'static, App> {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    s.set_template_store(std::env::temp_dir().join(format!("texcraft-projects-page-templates-{}", std::process::id())));
    let mut app = App::with_prefs(s, prefs);
    app.show_start_page();
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(size)
        .with_max_steps(40)
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    run(&mut h);
    h
}

fn run(h: &mut Harness<'_, App>) {
    for _ in 0..4 {
        h.run();
    }
}

fn name(n: &egui_kittest::Node<'_>) -> String {
    n.accesskit_node().label().unwrap_or_default()
}

/// The list's rows, in the order the tree has them.
fn rows(h: &Harness<'_, App>) -> Vec<String> {
    h.query_all_by_role(Role::ListBoxOption).map(|n| name(&n)).collect()
}

/// The projects shown as cards: buttons named after a project of `names`.
fn cards(h: &Harness<'_, App>, names: &[&str]) -> Vec<String> {
    h.query_all_by_role(Role::Button).map(|n| name(&n)).filter(|n| names.contains(&n.as_str())).collect()
}

fn focused(h: &Harness<'_, App>) -> String {
    h.root().children_recursive().map(|n| n.accesskit_node()).find(|n| n.is_focused()).and_then(|n| n.label()).unwrap_or_default()
}

const PAPERS: &[(&str, i64)] =
    &[("lens-design-notes", 50), ("thesis-chapter-3", 2), ("grant-proposal-2027", 400), ("conference-talk-slides", 26), ("thesis-appendix", 9)];

#[test]
fn a_wide_window_has_two_columns_and_a_narrower_one_has_one() {
    let (prefs, _folders) = projects("columns", PAPERS, ProjectsView::Grid);
    let wide = harness(prefs.clone(), egui::vec2(1920.0, 1080.0));
    let search = wide.get_by_label("Search projects").rect();
    let blank = wide.get_by_role_and_label(Role::Button, "Blank project").rect();
    assert!(blank.left() > search.right(), "the templates are not beside the projects: {blank:?} {search:?}");
    let card = wide.get_by_role_and_label(Role::Button, "thesis-chapter-3").rect();
    assert!(blank.left() > card.right(), "a project's card reaches into the templates' column");
    // The column of templates starts beside the projects, not under them.
    assert!(blank.top() < card.bottom(), "the templates start below the projects: {blank:?} {card:?}");

    let narrow = harness(prefs, egui::vec2(900.0, 800.0));
    let search = narrow.get_by_label("Search projects").rect();
    let blank = narrow.get_by_role_and_label(Role::Button, "Blank project").rect();
    let card = narrow.get_by_role_and_label(Role::Button, "thesis-chapter-3").rect();
    assert!(blank.top() > card.bottom() && blank.top() > search.bottom(), "the templates are not under the projects: {blank:?} {card:?}");
}

#[test]
fn every_template_card_is_whole_across_and_the_first_whole_in_the_first_view() {
    let (prefs, _folders) = projects("templates", PAPERS, ProjectsView::Grid);
    for size in [egui::vec2(1920.0, 1080.0), egui::vec2(1280.0, 800.0), egui::vec2(900.0, 800.0)] {
        let h = harness(prefs.clone(), size);
        let window = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
        let catalog = texcraft_templates::Catalog::builtin().unwrap_or_else(|e| panic!("{e}"));
        let titles: Vec<&str> = catalog.templates().iter().filter(|t| !t.is_example()).map(|t| t.title.as_str()).collect();
        let found: Vec<egui::Rect> = h.query_all_by_role(Role::Button).filter(|n| titles.contains(&name(n).as_str())).map(|n| n.rect()).collect();
        assert_eq!(found.len(), titles.len(), "at {size:?} some templates are missing");
        for rect in &found {
            assert!(rect.left() >= window.left() && rect.right() <= window.right(), "at {size:?} a template card is cut at the side: {rect:?}");
        }
        if size.x >= 1100.0 {
            let first = found.iter().fold(egui::Rect::NOTHING, |a, r| if a.is_negative() || r.top() < a.top() { *r } else { a });
            assert!(window.contains_rect(first), "at {size:?} the first template card is not whole in the first view: {first:?}");
        }
    }
}

#[test]
fn the_list_has_the_last_changed_first_each_row_saying_where_and_when() {
    let (prefs, _folders) = projects("sorted", PAPERS, ProjectsView::List);
    let h = harness(prefs, egui::vec2(1280.0, 800.0));
    let shown = rows(&h);
    let mut by_change: Vec<(&str, i64)> = PAPERS.to_vec();
    by_change.sort_by_key(|(_, hours)| *hours);
    let expected: Vec<&str> = by_change.iter().map(|(n, _)| *n).collect();
    let names: Vec<&str> = shown.iter().map(|r| r.split(',').next().unwrap_or_default()).collect();
    assert_eq!(names, expected, "the rows are not the last changed first: {shown:?}");
    let first = shown.first().cloned().unwrap_or_default();
    assert!(first.contains("changed") && first.contains("hour"), "the row does not say when it changed: {first}");
    assert!(first.contains("texcraft-projects-page-sorted"), "the row does not say where it is: {first}");
    assert!(h.query_by_role_and_label(Role::ListBox, "Projects").is_some(), "the rows are not in a list box");
}

#[test]
fn many_projects_show_as_a_list_until_cards_are_chosen_and_the_choice_is_kept() {
    let many: Vec<(String, i64)> = (0..60).map(|i| (format!("paper-{i:02}"), i)).collect();
    let named: Vec<(&str, i64)> = many.iter().map(|(n, h)| (n.as_str(), *h)).collect();
    let (prefs, _folders) = projects("many", &named, ProjectsView::Auto);
    let mut h = harness(prefs, egui::vec2(1920.0, 1080.0));
    assert!(h.query_by_role_and_label(Role::ListBox, "Projects").is_some(), "sixty projects are not a list");
    // Only the rows in view are drawn, but every one is in the tree, for screen readers.
    assert_eq!(rows(&h).len(), 60);
    h.get_by_role_and_label(Role::RadioButton, "Grid").click();
    run(&mut h);
    assert!(h.query_by_role_and_label(Role::ListBox, "Projects").is_none(), "Grid did not show cards");
    let kept = h.state_mut().take_changed_prefs().unwrap_or_default();
    assert_eq!(kept.projects_view, ProjectsView::Grid, "the choice is not kept");
    let again = harness(kept, egui::vec2(1920.0, 1080.0));
    assert!(again.query_by_role_and_label(Role::ListBox, "Projects").is_none(), "the next start forgot the choice");
}

#[test]
fn a_few_projects_show_as_cards_by_default() {
    let (prefs, _folders) = projects("few", PAPERS, ProjectsView::Auto);
    let h = harness(prefs, egui::vec2(1920.0, 1080.0));
    assert!(h.query_by_role_and_label(Role::ListBox, "Projects").is_none(), "five projects are a list");
    assert_eq!(cards(&h, &PAPERS.iter().map(|(n, _)| *n).collect::<Vec<_>>()).len(), PAPERS.len());
}

#[test]
fn the_search_narrows_the_cards_and_the_list_alike_and_says_when_none_match() {
    let names: Vec<&str> = PAPERS.iter().map(|(n, _)| *n).collect();
    let (prefs, _folders) = projects("search", PAPERS, ProjectsView::Grid);
    let mut h = harness(prefs, egui::vec2(1920.0, 1080.0));
    // As Ctrl+F does on the start page.
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::F);
    run(&mut h);
    assert!(h.get_by_label("Search projects").is_focused(), "Ctrl+F does not go to the projects' search");
    h.get_by_label("Search projects").type_text("thesis");
    run(&mut h);
    let mut shown = cards(&h, &names);
    shown.sort();
    assert_eq!(shown, ["thesis-appendix", "thesis-chapter-3"], "the cards are not narrowed");
    h.state_mut().control("engine.execute", &json!({"command": "start.view", "params": {"view": "list"}}));
    run(&mut h);
    let mut listed: Vec<String> = rows(&h).iter().map(|r| r.split(',').next().unwrap_or_default().to_owned()).collect();
    listed.sort();
    assert_eq!(listed, ["thesis-appendix", "thesis-chapter-3"], "the list is not narrowed");
    h.state_mut().control("engine.execute", &json!({"command": "start.search", "params": {"text": "zebra"}}));
    run(&mut h);
    assert!(rows(&h).is_empty(), "a search that matches nothing still lists projects");
    assert!(h.query_by_label_contains("No project matches").is_some(), "it does not say nothing matches");
    h.get_by_role_and_label(Role::Button, "Clear Search").click();
    run(&mut h);
    assert_eq!(rows(&h).len(), PAPERS.len(), "Clear Search did not bring every project back");
}

#[test]
fn the_arrows_move_among_the_rows_and_enter_opens_one() {
    let (prefs, _folders) = projects("keys", PAPERS, ProjectsView::List);
    let mut h = harness(prefs, egui::vec2(1280.0, 800.0));
    let order = rows(&h);
    // Down from the search goes to the first row.
    h.get_by_label("Search projects").focus();
    run(&mut h);
    h.key_press(egui::Key::ArrowDown);
    run(&mut h);
    assert_eq!(focused(&h), order[0], "Down from the search did not go to the first project");
    h.key_press(egui::Key::ArrowDown);
    run(&mut h);
    assert_eq!(focused(&h), order[1], "Down did not go to the next project");
    let selected: Vec<String> =
        h.query_all_by_role(Role::ListBoxOption).filter(|n| n.accesskit_node().is_selected() == Some(true)).map(|n| name(&n)).collect();
    assert_eq!(selected, [order[1].clone()], "the row with the keyboard is not the one selected");
    h.key_press(egui::Key::End);
    run(&mut h);
    assert_eq!(focused(&h), order[order.len() - 1], "End did not go to the last project");
    h.key_press(egui::Key::ArrowUp);
    run(&mut h);
    let target = order[order.len() - 2].split(',').next().unwrap_or_default().to_owned();
    h.key_press(egui::Key::Enter);
    run(&mut h);
    let opened = h.state().session().dir().map(|d| d.file_name().unwrap_or_default().to_string_lossy().into_owned());
    assert_eq!(opened.as_deref(), Some(target.as_str()), "Enter did not open the selected project");
}

#[test]
fn delete_on_a_row_forgets_the_project() {
    let (prefs, _folders) = projects("delete", PAPERS, ProjectsView::List);
    let mut h = harness(prefs, egui::vec2(1280.0, 800.0));
    let first = rows(&h)[0].clone();
    h.get_by_label("Search projects").focus();
    run(&mut h);
    h.key_press(egui::Key::ArrowDown);
    run(&mut h);
    h.key_press(egui::Key::Delete);
    run(&mut h);
    assert!(!rows(&h).contains(&first), "Delete did not take the project out of the list");
    assert_eq!(rows(&h).len(), PAPERS.len() - 1);
}

/// Opened over a project, the start page goes back to it as it was: with its button, and with
/// Escape, which the search field and a dialog take first.
#[test]
fn the_start_page_goes_back_to_the_project_it_was_opened_over() {
    for size in [egui::vec2(400.0, 820.0), egui::vec2(1400.0, 900.0)] {
        // Started on, it has no project to go back to.
        let (prefs, _folders) = projects("back", &[("thesis", 1)], ProjectsView::List);
        let thesis = prefs.recent[0].clone();
        let mut h = harness(prefs, size);
        let shown = |h: &Harness<'_, App>| h.query_all_by_role_and_label(Role::Button, "New Project").next().is_some();
        assert!(h.query_by_label_contains("Back to ").is_none(), "a way back to no project");
        h.key_press(egui::Key::Escape);
        run(&mut h);
        assert!(shown(&h), "Escape left the page for no project");

        h.state_mut().open_project(&thesis);
        run(&mut h);
        let file = h.state().session().current().cloned();
        assert!(file.is_some());
        let open = |h: &mut Harness<'_, App>| {
            texcraft_ui_egui::ui_cmd::run(h.state_mut(), "app.start");
            run(h);
            assert!(shown(h), "the start page is not shown");
        };

        open(&mut h);
        h.get_by_role_and_label(Role::Button, "Back to thesis").click();
        run(&mut h);
        assert!(!shown(&h), "the button did not go back");

        open(&mut h);
        h.key_press(egui::Key::Escape);
        run(&mut h);
        assert!(!shown(&h), "Escape did not go back");
        assert_eq!(h.state().session().current().cloned(), file);

        // From the search field, the first Escape leaves the field.
        open(&mut h);
        texcraft_ui_egui::ui_cmd::run(h.state_mut(), "start.search");
        run(&mut h);
        h.key_press(egui::Key::Escape);
        run(&mut h);
        assert!(shown(&h), "Escape in the search left the page");
        h.key_press(egui::Key::Escape);
        run(&mut h);
        assert!(!shown(&h));

        // A dialog over the page is what Escape closes.
        open(&mut h);
        texcraft_ui_egui::ui_cmd::run(h.state_mut(), "project.import_dialog");
        run(&mut h);
        h.key_press(egui::Key::Escape);
        run(&mut h);
        assert!(shown(&h), "Escape closed the dialog and the page");
    }
}
