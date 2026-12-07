//! The Tabular view of a `.bib` file (docs/design/bibliography-view.md, #98): the references as
//! rows, sorted by a header and filtered by the search, the selected one's citations, a key cited
//! in no `.bib` file, and back to the source at the entry.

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
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    s.execute("file.write", &json!({"path": "main.tex", "text": TEX}))?;
    s.execute("file.new", &json!({"path": "refs.bib", "text": BIB}))?;
    s.execute("file.open", &json!({"path": "refs.bib"}))?;
    let app = App::with_prefs(s, Prefs { auto_compile: false, ..Prefs::default() });
    let mut h = Harness::builder().with_size(egui::vec2(1400.0, 800.0)).build_ui_state(|ui, app: &mut App| app.frame(ui), app);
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
    let mut h = tabular()?;
    h.get_by_label("New Reference").click();
    h.run();
    h.get_by_label("Misc").click();
    h.run();
    h.run();
    assert!(bib(&h).contains("@misc{ref,"), "{}", bib(&h));
    // In a narrow pane its details show in the table's place.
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
    h.get_by_label("Tools").click();
    h.run();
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
