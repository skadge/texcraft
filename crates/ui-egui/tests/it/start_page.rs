//! The start page at a phone's width and a desktop's: its buttons whole and in reading order, and
//! no build reported while no project is open.

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable};
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_ui_egui::App;
use texcraft_ui_egui::prefs::Prefs;

/// A phone held upright, in points.
const PHONE: egui::Vec2 = egui::vec2(400.0, 820.0);

fn harness(size: egui::Vec2) -> Result<Harness<'static, App>, String> {
    let s = Session::with_backend(Box::new(Unavailable("tests".into())));
    let prefs = Prefs { auto_compile: false, ..Prefs::default() };
    let mut app = App::with_prefs(s, prefs);
    // A fixed day: which tip of the day shows must not decide what these tests find.
    app.set_today(chrono::NaiveDate::from_ymd_opt(2026, 11, 26).unwrap_or_default());
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(size)
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    h.state_mut().show_start_page();
    run(&mut h);
    Ok(h)
}

fn run(h: &mut Harness<'_, App>) {
    for _ in 0..4 {
        h.run();
    }
}

/// The accessible name of `n`.
fn name(n: &egui_kittest::Node<'_>) -> String {
    n.accesskit_node().label().unwrap_or_default()
}

#[test]
fn a_phone_s_start_page_shows_its_buttons_whole_the_main_one_first() {
    let h = harness(PHONE).unwrap();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, PHONE);
    let mut tops = Vec::new();
    for label in ["New Project", "Open Folder…", "Import…"] {
        // The first one met: with no projects, Open Folder… is offered again beside the example.
        let rect = h.get_all_by_role_and_label(Role::Button, label).next().map(|n| n.rect()).unwrap_or(egui::Rect::NOTHING);
        assert!(screen.contains_rect(rect), "{label} is cut off at the window's edge: {rect:?}");
        tops.push(rect.top());
    }
    assert!(tops.windows(2).all(|w| w[0] < w[1]), "the buttons are not one under the other, the main one first");
    // The keyboard meets them in that order too.
    let order: Vec<String> =
        h.query_all_by_role(Role::Button).map(|n| name(&n)).filter(|n| n == "New Project" || n == "Import…" || n.starts_with("Open ")).collect();
    assert_eq!(order.first().map(String::as_str), Some("New Project"), "the main button is not first in reading order: {order:?}");
}

#[test]
fn a_wide_start_page_reads_its_buttons_in_order_and_reports_no_build() {
    let h = harness(egui::vec2(1400.0, 900.0)).unwrap();
    // The start page's buttons, in reading order: New Project, the Open Folder… beside it (with no
    // projects, another is offered beside the example), then Import…, on that row or the next.
    let all: Vec<(String, egui::Rect)> = h.query_all_by_role(Role::Button).map(|n| (name(&n), n.rect())).collect();
    let new = all.iter().position(|(n, _)| n == "New Project").expect("no New Project");
    let row = all[new].1;
    let open =
        all.iter().position(|(n, r)| n == "Open Folder…" && (r.center().y - row.center().y).abs() < 2.0).expect("no Open Folder… beside New Project");
    let import = all.iter().position(|(n, _)| n == "Import…").expect("no Import…");
    assert!(new < open && open < import, "the reading order is not New Project, Open Folder…, Import…: {all:?}");
    let (o, i) = (all[open].1, all[import].1);
    assert!(o.left() > row.right(), "Open Folder… is not after New Project: {all:?}");
    assert!(
        i.top() >= o.bottom() || ((i.center().y - o.center().y).abs() < 2.0 && i.left() > o.right()),
        "Import… is not after Open Folder…: {all:?}"
    );
    // No project, no build: the status bar does not speak of one.
    assert!(h.query_by_label_contains("compiled").is_none() && h.query_by_label_contains("Compiled").is_none(), "the start page reports a build");
}

/// A project shared live says so on the start page, as a card and as a row, and the others do not
/// (#257).
#[test]
fn projects_shared_live_are_told_apart() {
    let dir = std::env::temp_dir().join(format!("texcraft-start-live-{}", std::process::id()));
    let folder = |name: &str| dir.join(name).display().to_string();
    for name in ["shared", "alone"] {
        std::fs::create_dir_all(dir.join(name)).unwrap();
    }
    let prefs =
        Prefs { auto_compile: false, recent: vec![folder("shared"), folder("alone")], live_projects: [folder("shared")].into(), ..Prefs::default() };
    let mut app = App::with_prefs(Session::with_backend(Box::new(Unavailable("tests".into()))), prefs);
    app.show_start_page();
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1400.0, 900.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    for view in ["grid", "list"] {
        texcraft_ui_egui::ui_cmd::run_with(h.state_mut(), "start.view", &serde_json::json!({"view": view}));
        run(&mut h);
        let live = |project: &str| h.query_all_by(|n| n.label().is_some_and(|l| l.starts_with(project) && l.contains("shared live"))).count();
        assert!(live("shared") > 0, "the shared project is not said to be, as {view}");
        assert_eq!(live("alone"), 0, "a project of one's own is said to be shared, as {view}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
