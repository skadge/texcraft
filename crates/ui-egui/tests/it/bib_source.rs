//! A `.bib` file's Source view colours its entries (#100), the LaTeX of its values as a `.tex`
//! file's, while a `.tex` file keeps the LaTeX colours; its toolbar has the `.bib` tools, not the
//! LaTeX ones, and they act at the caret (#113).

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_ui_egui::App;
use texcraft_ui_egui::prefs::Prefs;

const BIB: &str = "@book{knuth1984,\n  author = {Donald Knuth},\n  title = {The {\\TeX}book},\n}\n";
const TEX: &str = "\\documentclass{article}\n\\begin{document}\nbook \\TeX{} here\n\\end{document}\n";

fn showing(path: &str) -> Result<Harness<'static, App>, String> {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    s.execute("file.write", &json!({"path": "main.tex", "text": TEX}))?;
    s.execute("file.new", &json!({"path": "refs.bib", "text": BIB}))?;
    s.execute("file.open", &json!({"path": path}))?;
    let app = App::with_prefs(s, Prefs { auto_compile: false, ..Prefs::default() });
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1400.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    h.run();
    h.run();
    if h.query_by_label(&format!("{path} source")).is_none() {
        return Err(format!("{path}'s source is not shown"));
    }
    Ok(h)
}

/// The colour `needle` is painted in, in the first painted line that has it.
fn colour_of(h: &Harness<'_, App>, needle: &str) -> Option<egui::Color32> {
    fn find(shape: &egui::Shape, needle: &str) -> Option<egui::Color32> {
        match shape {
            egui::Shape::Vec(shapes) => shapes.iter().find_map(|s| find(s, needle)),
            egui::Shape::Text(t) => {
                let job = &t.galley.job;
                let at = job.text.find(needle)?;
                job.sections.iter().find(|s| s.byte_range.contains(&egui::epaint::text::ByteIndex(at))).map(|s| s.format.color)
            }
            _ => None,
        }
    }
    h.output().shapes.iter().find_map(|c| find(&c.shape, needle))
}

#[test]
fn a_bib_entrys_type_is_coloured_apart_from_its_text_and_its_latex_as_latex() -> Result<(), String> {
    let h = showing("refs.bib")?;
    let t = h.state().tokens();
    let plain = colour_of(&h, "Donald").ok_or("the value is not painted")?;
    let ty = colour_of(&h, "@book").ok_or("the entry type is not painted")?;
    let key = colour_of(&h, "knuth1984").ok_or("the key is not painted")?;
    assert_eq!(plain, t.text, "a value's words are not plain text");
    assert!(ty != plain && key != plain && ty != key, "the type, key and text are not told apart: {ty:?} {key:?} {plain:?}");
    assert_eq!(colour_of(&h, "\\TeX"), Some(t.syntax_command), "the LaTeX in a value is not coloured as LaTeX");
    Ok(())
}

#[test]
fn a_tex_file_keeps_its_latex_colours() -> Result<(), String> {
    let h = showing("main.tex")?;
    let t = h.state().tokens();
    assert_eq!(colour_of(&h, "\\documentclass"), Some(t.syntax_command));
    assert_eq!(colour_of(&h, "book"), Some(t.text));
    Ok(())
}

#[test]
fn a_bib_files_source_has_the_bib_tools_and_a_new_reference_goes_after_the_carets() -> Result<(), String> {
    let two = format!("{BIB}\n@misc{{last,\n  title = {{Last}},\n}}\n");
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    s.execute("file.new", &json!({"path": "refs.bib", "text": two}))?;
    s.execute("file.open", &json!({"path": "refs.bib"}))?;
    let app = App::with_prefs(s, Prefs { auto_compile: false, ..Prefs::default() });
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1400.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    h.run();
    h.run();
    for latex in ["Heading", "Bold", "Formula", "Figure"] {
        assert!(h.query_by_label(latex).is_none(), "the LaTeX tool {latex} is in a .bib file's toolbar");
    }
    assert!(h.query_by_label("Regenerate Keys…").is_some() && h.query_by_label("Add from DOI or arXiv…").is_some(), "the .bib tools are missing");
    // The caret in the first reference.
    h.get_by_label("refs.bib source").focus();
    h.run();
    h.key_press(egui::Key::ArrowDown);
    h.run();
    h.get_by_label("New Reference").click();
    h.run();
    h.get_by_label("Article").click();
    h.run_steps(10);
    let text = texcraft_engine::project::ProjectPath::new("refs.bib")
        .ok()
        .and_then(|p| h.state().session().project().text(&p).ok().map(str::to_owned))
        .unwrap_or_default();
    let (new, last) = (text.find("@article{").ok_or(format!("no new reference: {text}"))?, text.find("@misc{last").ok_or("no last")?);
    assert!(text.find("@book{knuth1984").is_some_and(|k| k < new) && new < last, "not added after the caret's reference: {text}");
    assert!(h.query_by_label("refs.bib source").is_some(), "the source is no longer shown");
    Ok(())
}
