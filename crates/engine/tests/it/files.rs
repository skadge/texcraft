use serde_json::json;
use texcraft_compile::Unavailable;
use texcraft_engine::Session;

fn session() -> Session {
    Session::with_backend(Box::new(Unavailable("tests".into())))
}

#[test]
fn a_build_without_an_engine_reports_it_instead_of_succeeding() {
    let mut s = session();
    let r = s.execute("build.compile", &json!({"wait": true})).unwrap();
    assert_eq!(r["result"]["status"], "unavailable");
    assert!(s.pdf().is_none());
}

#[test]
fn closing_the_shown_tab_shows_a_neighbour() {
    let mut s = session();
    s.execute("file.new", &json!({"path": "a.tex"})).unwrap();
    s.execute("file.new", &json!({"path": "b.tex"})).unwrap();
    s.execute("file.open", &json!({"path": "a.tex"})).unwrap();
    s.execute("file.close", &json!({"path": "a.tex"})).unwrap();
    assert!(s.current().is_some());
    assert!(!s.open_files().iter().any(|p| p.as_str() == "a.tex"));
}

#[test]
fn an_edit_makes_the_last_build_stale() {
    let mut s = session();
    s.execute("build.compile", &json!({"wait": true})).unwrap();
    assert!(!s.is_stale());
    s.execute("file.write", &json!({"path": "main.tex", "text": "x"})).unwrap();
    assert!(s.is_stale());
}

#[test]
fn an_edit_counts_characters_and_refuses_ranges_past_the_end() {
    let mut s = session();
    s.execute("file.write", &json!({"path": "main.tex", "text": "é and more"})).unwrap();
    assert!(s.execute("file.edit", &json!({"path": "main.tex", "edits": [{"start": 9, "end": 12, "text": "x"}]})).is_err());
    s.execute("file.edit", &json!({"path": "main.tex", "edits": [{"start": 2, "end": 5, "text": "\\textbf{and}"}]})).unwrap();
    let text = s.execute("file.read", &json!({"path": "main.tex"})).unwrap();
    assert_eq!(text["text"], "é \\textbf{and} more");
}

#[test]
fn a_file_given_by_its_contents_is_added_without_a_disk() {
    let mut s = session();
    // "fig" in base64, then a PNG's first bytes: one text file and one binary file.
    s.execute("file.import", &json!({"path": "notes.txt", "data": "Zmln"})).unwrap();
    s.execute("file.import", &json!({"path": "figure.png", "data": "iVBORw0KGgo="})).unwrap();
    let text = s.execute("file.read", &json!({"path": "notes.txt"})).unwrap();
    assert_eq!(text["text"], "fig", "{text}");
    let listed = s.execute("project.inspect", &json!({})).unwrap().to_string();
    assert!(listed.contains("figure.png"), "the binary file is not in the project: {listed}");
    assert!(s.execute("file.import", &json!({"path": "bad.txt", "data": "not base64!"})).is_err(), "bad base64 was taken");
    assert!(s.execute("file.import", &json!({"data": "Zmln"})).is_err(), "contents without a path were taken");
}

fn tabs(s: &Session) -> Vec<String> {
    s.open_files().iter().map(|p| p.as_str().to_owned()).collect()
}

fn with_tabs(names: &[&str]) -> Session {
    let mut s = session();
    for name in names {
        assert!(s.execute("file.new", &json!({"path": name})).is_ok(), "{name} was not made");
    }
    s
}

/// Issue #120: Close Other Tabs keeps the tab given; Reopen All Closed Tabs puts the others back
/// in their order.
#[test]
fn closed_tabs_come_back_in_their_order() {
    let mut s = with_tabs(&["a.tex", "b.tex", "c.tex"]);
    let before = tabs(&s);
    s.execute("file.close_others", &json!({"path": "b.tex"})).unwrap();
    assert_eq!(tabs(&s), ["b.tex"]);
    assert_eq!(s.current().map(|p| p.as_str()), Some("b.tex"));
    s.execute("file.close", &json!({"path": "b.tex"})).unwrap();
    s.execute("file.reopen_all_closed", &json!({})).unwrap();
    let mut back = tabs(&s);
    back.sort();
    let mut all = before.clone();
    all.sort();
    assert_eq!(back, all, "a closed tab did not come back");
    assert!(s.execute("file.reopen_closed", &json!({})).is_err(), "the closed tabs were not forgotten once reopened");
}

/// Issue #120: Reopen Closed Tab brings back the latest closed first, and skips a file deleted since.
#[test]
fn reopen_closed_tab_brings_back_the_latest_still_in_the_project() {
    let mut s = with_tabs(&["a.tex", "b.tex"]);
    s.execute("file.close", &json!({"path": "a.tex"})).unwrap();
    s.execute("file.close", &json!({"path": "b.tex"})).unwrap();
    s.execute("file.delete", &json!({"path": "b.tex"})).unwrap();
    let r = s.execute("file.reopen_closed", &json!({})).unwrap();
    assert_eq!(r["path"], "a.tex");
    assert_eq!(s.current().map(|p| p.as_str()), Some("a.tex"));
}

/// Issue #228: a tab moves one place either way, or to a place given, and the tab shown stays shown.
#[test]
fn a_tab_moves_among_the_others() {
    let mut s = with_tabs(&["a.tex", "b.tex", "c.tex"]);
    s.execute("file.close", &json!({"path": "main.tex"})).unwrap();
    assert_eq!(tabs(&s), ["a.tex", "b.tex", "c.tex"]);
    s.execute("file.move_tab_left", &json!({})).unwrap();
    assert_eq!(tabs(&s), ["a.tex", "c.tex", "b.tex"], "the tab shown did not move left");
    s.execute("file.move_tab_right", &json!({"path": "a.tex"})).unwrap();
    assert_eq!(tabs(&s), ["c.tex", "a.tex", "b.tex"], "the tab named did not move right");
    assert!(s.execute("file.move_tab_left", &json!({})).is_err(), "the first tab moved left");
    assert!(s.execute("file.move_tab_right", &json!({"path": "b.tex"})).is_err(), "the last tab moved right");
    s.execute("file.move_tab", &json!({"path": "b.tex", "to": 0})).unwrap();
    assert_eq!(tabs(&s), ["b.tex", "c.tex", "a.tex"]);
    let r = s.execute("file.move_tab", &json!({"path": "b.tex", "to": 99})).unwrap();
    assert_eq!(tabs(&s), ["c.tex", "a.tex", "b.tex"], "a place past the end is not the last");
    assert_eq!(r["at"], 2);
    assert!(s.execute("file.move_tab", &json!({"path": "main.tex", "to": 0})).is_err(), "a file without a tab was moved");
    assert_eq!(s.current().map(|p| p.as_str()), Some("c.tex"), "moving tabs changed the one shown");
}

/// Issue #120: Close Tabs to the Right keeps the tab given and those before it; Close All Tabs closes
/// every tab.
#[test]
fn tabs_close_to_the_right_and_all_at_once() {
    let mut s = with_tabs(&["a.tex", "b.tex", "c.tex"]);
    let at = tabs(&s).iter().position(|t| t == "b.tex").unwrap();
    let kept = tabs(&s)[..=at].to_vec();
    s.execute("file.open", &json!({"path": "c.tex"})).unwrap();
    s.execute("file.close_to_right", &json!({"path": "b.tex"})).unwrap();
    assert_eq!(tabs(&s), kept);
    assert_eq!(s.current().map(|p| p.as_str()), Some("b.tex"), "the shown tab was closed but another was not shown");
    s.execute("file.close_all", &json!({})).unwrap();
    assert!(tabs(&s).is_empty());
    assert!(s.current().is_none());
}
