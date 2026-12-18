//! The Tabular view of a `.bib` file (docs/design/bibliography-view.md, #98): the references as
//! rows, sorted by a header and filtered by the search, the selected one's citations, a key cited
//! in no `.bib` file, and back to the source at the entry; the form below the table (#102), its
//! sections (#103) and its type picker (#104); the tools and the search in the toolbar (#113).

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_ui_egui::App;
use texcraft_ui_egui::prefs::Prefs;

const BIB: &str = "@book{knuth1984,\n  author = {Donald E. Knuth},\n  title = {The {\\TeX}book},\n  year = 1984\n}\n\n@article{lamport1978,\n  author = {Leslie Lamport},\n  title = {Time, Clocks, and the Ordering of Events},\n  year = 1978\n}\n";
const TEX: &str =
    "\\documentclass{article}\n\\begin{document}\nAs \\cite{lamport1978} and \\cite{ghost} say.\n\\bibliography{refs}\n\\end{document}\n";

fn tabular() -> Result<Harness<'static, App>, String> {
    tabular_with(BIB, egui::vec2(1400.0, 800.0))
}

/// `bib` as refs.bib in its Tabular view, in a window of `size`.
fn tabular_with(bib: &str, size: egui::Vec2) -> Result<Harness<'static, App>, String> {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    s.execute("file.write", &json!({"path": "main.tex", "text": TEX}))?;
    s.execute("file.new", &json!({"path": "refs.bib", "text": bib}))?;
    s.execute("file.open", &json!({"path": "refs.bib"}))?;
    let app = App::with_prefs(s, Prefs { auto_compile: false, ..Prefs::default() });
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(size)
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    h.run();
    h.get_by_label("Tabular").click();
    h.run();
    h.run();
    Ok(h)
}

/// The rows' keys, top to bottom.
fn keys(h: &Harness<'_, App>) -> Vec<String> {
    let mut rows: Vec<(f32, String)> = h
        .query_all_by_role(Role::Row)
        .filter_map(|n| n.accesskit_node().label().map(|l| (n.rect().top(), l.split(',').next().unwrap_or_default().to_owned())))
        .collect();
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    rows.into_iter().map(|(_, k)| k).collect()
}

#[test]
fn the_references_are_rows_in_the_files_order_until_a_header_sorts_them() -> Result<(), String> {
    let mut h = tabular()?;
    assert_eq!(keys(&h), ["knuth1984", "lamport1978"], "not in the file's order");
    h.get_by_label("Sort by Year").click();
    h.run();
    assert_eq!(keys(&h), ["lamport1978", "knuth1984"], "Year did not sort them");
    h.get_by_label_contains("Sort by Year").click();
    h.run();
    assert_eq!(keys(&h), ["knuth1984", "lamport1978"], "a second click did not reverse the order");
    Ok(())
}

#[test]
fn the_tools_and_the_search_are_in_the_toolbar_beside_the_views_switch() -> Result<(), String> {
    let mut h = tabular()?;
    let switch = h.get_by_label("Tabular").rect();
    let header = h.get_by_label("Sort by Key").rect();
    for tool in ["New Reference", "Add from DOI or arXiv…", "Regenerate Keys…", "Search references"] {
        let r = h.query_all_by_label(tool).next().ok_or(format!("no {tool}"))?.rect();
        assert!(
            r.top() < switch.center().y && switch.center().y < r.bottom() && r.left() > switch.right(),
            "{tool} is not in the toolbar after the switch: {r:?}, the switch {switch:?}"
        );
        assert!(r.bottom() < header.top(), "{tool} is not above the table");
    }
    assert!(h.query_by_label("Tools").is_none(), "the tools are still in a menu");
    // Find in the table is its search.
    texcraft_ui_egui::ui_cmd::run(h.state_mut(), "edit.find");
    h.run();
    h.run();
    assert!(h.get_by_label("Search references").is_focused(), "Find did not give the search the keyboard");
    Ok(())
}

#[test]
fn the_search_keeps_the_references_it_matches_as_they_read() -> Result<(), String> {
    let mut h = tabular()?;
    h.get_by_label("Search references").focus();
    h.run();
    h.get_by_label("Search references").type_text("texbook");
    h.run();
    h.run();
    assert_eq!(keys(&h), ["knuth1984"]);
    Ok(())
}

#[test]
fn a_reference_shows_where_it_is_cited_and_goes_back_to_its_source() -> Result<(), String> {
    let mut h = tabular()?;
    // A key the document cites that no .bib file has.
    assert!(h.query_by_label_contains("ghost, cited in main.tex:3").is_some(), "the missing key is not shown");
    let row = h.query_all_by_role(Role::Row).find(|n| n.accesskit_node().label().is_some_and(|l| l.starts_with("lamport1978"))).ok_or("no row")?;
    assert!(row.accesskit_node().label().is_some_and(|l| l.contains("cited 1 time")), "the row does not say it is cited");
    row.click();
    h.run();
    assert!(h.query_by_label("main.tex:3").is_some(), "the citation's place is not listed");
    h.get_by_label("Show in Source").click();
    h.run_steps(10);
    assert!(h.query_all_by_role(Role::Row).next().is_none(), "the table is still shown");
    assert!(h.query_by_label("refs.bib source").is_some(), "the source is not shown");
    Ok(())
}

fn bib(h: &Harness<'_, App>) -> String {
    texcraft_engine::project::ProjectPath::new("refs.bib")
        .ok()
        .and_then(|p| h.state().session().project().text(&p).ok().map(str::to_owned))
        .unwrap_or_default()
}

fn select(h: &mut Harness<'_, App>, key: &str) -> Result<(), String> {
    let row = h.query_all_by_role(Role::Row).find(|n| n.accesskit_node().label().is_some_and(|l| l.starts_with(key))).ok_or("no row")?;
    row.click();
    h.run();
    Ok(())
}

#[test]
fn a_field_typed_in_the_form_is_written_when_its_box_loses_the_keyboard() -> Result<(), String> {
    let mut h = tabular()?;
    select(&mut h, "lamport1978")?;
    h.get_by_label("year (needed)").focus();
    h.run();
    h.get_by_label("year (needed)").type_text("9");
    h.run();
    assert!(bib(&h).contains("year = 1978\n"), "written while typing");
    h.key_press(egui::Key::Tab);
    h.run();
    h.run();
    assert!(bib(&h).contains("year = 19789\n"), "not written when the box lost the keyboard: {}", bib(&h));
    // Undo takes it back, the table shown.
    texcraft_ui_egui::ui_cmd::run(h.state_mut(), "edit.undo");
    h.run();
    assert!(bib(&h).contains("year = 1978\n"), "undo did not take it back: {}", bib(&h));
    Ok(())
}

#[test]
fn a_new_key_in_the_form_renames_its_citations() -> Result<(), String> {
    let mut h = tabular()?;
    select(&mut h, "lamport1978")?;
    let key = h.query_all_by_label("Key").find(|n| n.accesskit_node().role() == Role::TextInput).ok_or("no key box")?;
    key.focus();
    h.run();
    h.query_all_by_label("Key").find(|n| n.accesskit_node().role() == Role::TextInput).ok_or("no key box")?.type_text("x");
    h.run();
    h.key_press(egui::Key::Enter);
    h.run();
    h.run();
    let tex = texcraft_engine::project::ProjectPath::new("main.tex")
        .ok()
        .and_then(|p| h.state().session().project().text(&p).ok().map(str::to_owned))
        .unwrap_or_default();
    assert!(bib(&h).contains("@article{lamport1978x,"), "{}", bib(&h));
    assert!(tex.contains("\\cite{lamport1978x}"), "{tex}");
    Ok(())
}

#[test]
fn new_delete_and_pasted_text_add_and_remove_references() -> Result<(), String> {
    // A window too short for the table and the form at once.
    let mut h = tabular_with(BIB, egui::vec2(1400.0, 420.0))?;
    h.get_by_label("New Reference").click();
    h.run();
    h.get_by_label("Misc").click();
    h.run();
    h.run();
    assert!(bib(&h).contains("@misc{ref,"), "{}", bib(&h));
    // In a pane too short for both, its details show in the table's place.
    h.get_by_label("Back to the references").click();
    h.run();
    assert!(keys(&h).contains(&"ref".to_owned()), "the new reference is not a row: {:?}", keys(&h));
    select(&mut h, "ref")?;
    h.get_by_label("Delete Reference").click();
    h.run();
    assert!(!bib(&h).contains("@misc{ref"), "{}", bib(&h));
    h.event(egui::Event::Paste("@book{pasted, title = {Pasted}}".to_owned()));
    h.run();
    h.run();
    assert!(bib(&h).contains("@book{pasted, title = {Pasted}}"), "{}", bib(&h));
    Ok(())
}

#[test]
fn regenerate_keys_shows_the_new_keys_and_renames_only_the_ticked_ones() -> Result<(), String> {
    let mut h = tabular()?;
    h.get_by_label("Regenerate Keys…").click();
    h.run();
    h.run();
    h.get_by_label("Key pattern").focus();
    h.run();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run();
    h.get_by_label("Key pattern").type_text("{author:lower}{yy}");
    h.run();
    h.run();
    assert!(h.query_by_label("knuth1984 → knuth84").is_some(), "the preview shows the new key");
    assert_eq!(bib(&h), BIB, "the preview changed the file");
    // Unticked, a row keeps its key.
    h.get_by_label("lamport1978 → lamport78").click();
    h.run();
    h.run();
    h.get_by_label("Regenerate").click();
    h.run();
    let now = bib(&h);
    assert!(now.contains("@book{knuth84,") && now.contains("@article{lamport1978,"), "{now}");
    assert!(h.state().session().settings.key_patterns.first().is_some_and(|p| p == "{author:lower}{yy}"), "the pattern is kept for new references");
    Ok(())
}

/// The splitter between the table and the form.
const DIVIDER: &str = "Resize the references and the details";

/// The form's key box.
fn key_box(h: &Harness<'_, App>) -> Result<egui::Rect, String> {
    Ok(h.query_all_by_label("Key").find(|n| n.accesskit_node().role() == Role::TextInput).ok_or("no key box")?.rect())
}

fn drag(h: &mut Harness<'_, App>, from: egui::Pos2, by: f32) {
    h.hover_at(from);
    h.run();
    h.drag_at(from);
    h.run();
    for step in 1..=4 {
        h.hover_at(from + egui::vec2(0.0, by * step as f32 / 4.0));
        h.run();
    }
    h.drop_at(from + egui::vec2(0.0, by));
    h.run();
    h.run();
}

#[test]
fn the_form_is_below_the_table_and_the_divider_sets_their_heights() -> Result<(), String> {
    let mut h = tabular()?;
    select(&mut h, "lamport1978")?;
    let header = h.get_by_label("Sort by Key").rect();
    let divider = h.get_by_label(DIVIDER).rect();
    let key = key_box(&h)?;
    assert!(
        header.bottom() < divider.center().y && divider.center().y < key.top(),
        "the form is not below the table: {header:?} {divider:?} {key:?}"
    );
    assert!(key.width() > header.width() * 0.5, "the form does not have the pane's width");
    drag(&mut h, divider.center(), 120.0);
    let moved = key_box(&h)?;
    assert!(moved.top() > key.top() + 60.0, "dragging the divider down did not give the table more height: {key:?} → {moved:?}");
    Ok(())
}

#[test]
fn the_selected_row_stays_in_view_when_the_table_gets_shorter() -> Result<(), String> {
    let many: String = (0..40).map(|i| format!("@misc{{ref{i:02},\n  title = {{Reference {i}}},\n  year = 2000\n}}\n\n")).collect();
    let mut h = tabular_with(&many, egui::vec2(1400.0, 800.0))?;
    // A row near the bottom of the table as it is, then the table made shorter.
    let divider = h.get_by_label(DIVIDER).rect();
    let near_end = h
        .query_all_by_role(Role::Row)
        .filter(|n| n.rect().bottom() < divider.top())
        .max_by(|a, b| a.rect().top().total_cmp(&b.rect().top()))
        .and_then(|n| n.accesskit_node().label().map(|l| l.split(',').next().unwrap_or_default().to_owned()))
        .ok_or("no row in view")?;
    select(&mut h, &near_end)?;
    drag(&mut h, divider.center(), -200.0);
    let before = divider;
    let divider = h.get_by_label(DIVIDER).rect();
    let header = h.get_by_label("Sort by Key").rect();
    let row = h.query_all_by_role(Role::Row).find(|n| n.accesskit_node().label().is_some_and(|l| l.starts_with(&near_end))).ok_or("no row")?.rect();
    assert!(divider.center().y < before.center().y - 100.0, "the divider did not move up: {before:?} → {divider:?}");
    assert!(
        row.top() >= header.bottom() - 1.0 && row.bottom() <= divider.center().y,
        "the selected row is hidden: {row:?} between {header:?} and {divider:?}"
    );
    Ok(())
}

/// The rect of the first node named `label` with `role`.
fn rect_of(h: &Harness<'_, App>, role: Role, label: &str) -> Result<egui::Rect, String> {
    Ok(h.query_all_by_label(label).find(|n| n.accesskit_node().role() == role).ok_or(format!("no {role:?} {label}"))?.rect())
}

#[test]
fn the_fields_its_type_needs_are_under_their_own_heading_before_the_others() -> Result<(), String> {
    let bib = "@article{lamport1978,\n  author = {Leslie Lamport},\n  title = {Time, Clocks},\n  year = 1978,\n  doi = {10.1145/359545.359563}\n}\n";
    let mut h = tabular_with(bib, egui::vec2(1400.0, 900.0))?;
    select(&mut h, "lamport1978")?;
    let needed = rect_of(&h, Role::Heading, "Needed fields")?;
    let year = rect_of(&h, Role::TextInput, "year (needed)")?;
    let journal = rect_of(&h, Role::TextInput, "journal (needed)")?;
    let others = rect_of(&h, Role::Heading, "Other fields")?;
    let doi = rect_of(&h, Role::TextInput, "doi")?;
    assert!(needed.bottom() <= year.top() && needed.bottom() <= journal.top(), "a needed field is above its heading");
    assert!(year.bottom() <= others.top() && journal.bottom() <= others.top(), "a needed field is under Other fields");
    assert!(others.bottom() <= doi.top(), "doi is not under Other fields");
    Ok(())
}

/// The type picker's entries, top to bottom.
fn type_entries(h: &mut Harness<'_, App>) -> Vec<String> {
    if let Some(picker) = h.query_all_by_label("Type").find(|n| n.accesskit_node().role() == Role::ComboBox) {
        picker.click();
    }
    h.run();
    h.run();
    fn walk(n: &egui_kittest::Node<'_>, out: &mut Vec<(f32, String)>) {
        for c in n.children() {
            if let Some(l) = c.accesskit_node().label() {
                out.push((c.rect().top(), l.to_owned()));
            }
            walk(&c, out);
        }
    }
    let mut entries = Vec::new();
    for list in h.query_all_by_role(Role::ListBox) {
        walk(&list, &mut entries);
    }
    entries.sort_by(|a, b| a.0.total_cmp(&b.0));
    entries.into_iter().map(|(_, l)| l).collect()
}

#[test]
fn the_type_picker_lists_the_common_types_first_and_still_sets_a_rare_one() -> Result<(), String> {
    // Tall enough for the whole list below the picker: the harness clicks where an entry is.
    let mut h = tabular_with(BIB, egui::vec2(1400.0, 1300.0))?;
    select(&mut h, "lamport1978")?;
    let entries = type_entries(&mut h);
    let first = ["Article", "In Proceedings (inproceedings)", "Book", "In Collection"];
    assert!(entries.len() > first.len() && entries[..first.len()] == first, "the common types are not first: {entries:?}");
    let booklet = entries.iter().position(|e| e == "Booklet").ok_or("no Booklet")?;
    let misc = entries.iter().position(|e| e == "Misc").ok_or("no Misc")?;
    assert!(misc < booklet, "a rare type is before a common one: {entries:?}");
    assert_eq!(entries.iter().filter(|e| *e == "Article").count(), 1, "a type is listed twice: {entries:?}");
    // Chosen from the keyboard.
    h.get_by_label("Booklet").focus();
    h.run();
    h.key_press(egui::Key::Enter);
    h.run();
    h.run();
    assert!(bib(&h).contains("@booklet{lamport1978,"), "{}", bib(&h));
    let value = h.query_all_by_label("Type").find(|n| n.accesskit_node().role() == Role::ComboBox).and_then(|n| n.accesskit_node().value());
    assert_eq!(value.as_deref(), Some("Booklet"), "the rare type is not shown as the reference's");
    Ok(())
}

/// #145: a row's context menu, by the pointer or the keyboard, deletes its reference.
#[test]
fn a_rows_context_menu_deletes_its_reference() -> Result<(), String> {
    let mut h = tabular()?;
    let row =
        |h: &Harness<'static, App>, key: &str| h.query_all_by_role(Role::Row).any(|n| n.accesskit_node().label().is_some_and(|l| l.starts_with(key)));
    let knuth = h.query_all_by_role(Role::Row).find(|n| n.accesskit_node().label().is_some_and(|l| l.starts_with("knuth1984"))).ok_or("no row")?;
    knuth.click_secondary();
    h.run();
    h.get_by_label("Delete Reference").click();
    h.run();
    h.run();
    assert!(!bib(&h).contains("knuth1984") && !row(&h, "knuth1984"), "the pointer's menu did not delete it");

    let lamport =
        h.query_all_by_role(Role::Row).find(|n| n.accesskit_node().label().is_some_and(|l| l.starts_with("lamport1978"))).ok_or("no row")?;
    lamport.focus();
    h.run();
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::F10);
    h.run();
    h.get_by_label("Delete Reference").click();
    h.run();
    h.run();
    assert!(!bib(&h).contains("lamport1978"), "the keyboard's menu did not delete it");
    Ok(())
}
