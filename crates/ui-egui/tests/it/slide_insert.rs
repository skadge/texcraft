//! Issue #65: a table or a figure inserted on a slide of the formatted view (from the Insert menu,
//! or an image dropped on the window) goes in the slide, never after its `\end{frame}`.

use std::sync::Arc;

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_engine::project::ProjectPath;
use texcraft_ui_egui::App;
use texcraft_ui_egui::prefs::Prefs;

const TALK: &str = "\\documentclass{beamer}\n\\begin{document}\n\n\\begin{frame}{Alpha}\nOne line.\n\\end{frame}\n\n\\begin{frame}{Beta}\n\n\\end{frame}\n\n\\begin{frame}{Gamma}\nLast line.\n\\end{frame}\n\n\\end{document}\n";

fn text(h: &mut Harness<'_, App>) -> String {
    let path = ProjectPath::new("main.tex").ok();
    path.and_then(|p| h.state_mut().session().project().text(&p).ok().map(str::to_owned)).unwrap_or_default()
}

/// The title of the slide holding `needle` in `text`, `None` when it is outside every slide.
fn slide_of(text: &str, needle: &str) -> Option<String> {
    let at = text.find(needle)?;
    let before = text.get(..at)?;
    let begin = before.rfind("\\begin{frame}{")?;
    if before.rfind("\\end{frame}").is_some_and(|end| end > begin) {
        return None;
    }
    let title = text.get(begin + "\\begin{frame}{".len()..)?;
    Some(title.get(..title.find('}')?)?.to_owned())
}

fn formatted() -> Harness<'static, App> {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    assert!(s.execute("file.write", &json!({"path": "main.tex", "text": TALK})).is_ok());
    assert!(s.execute("file.import", &json!({"path": "kiln.png", "data": "iVBORw0KGgo="})).is_ok());
    assert!(s.execute("file.open", &json!({"path": "main.tex"})).is_ok());
    let app = App::with_prefs(s, Prefs { auto_compile: false, ..Prefs::default() });
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 1600.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    h.run();
    h.get_by_label("Formatted").click();
    h.run();
    h
}

#[test]
fn a_table_and_a_figure_from_the_insert_menu_go_in_the_slide_holding_the_caret() {
    let mut h = formatted();
    // The caret in the first slide's text.
    h.get_by_label("One line.").click();
    h.run();
    texcraft_ui_egui::ui_cmd::run(h.state_mut(), "edit.table");
    h.run();
    let after = text(&mut h);
    assert_eq!(slide_of(&after, "\\begin{table}").as_deref(), Some("Alpha"), "the table is not in the slide: {after}");
    assert!(after.find("One line.") < after.find("\\begin{table}"), "the table is not after the text holding the caret: {after}");
    // The caret in the empty slide's title, by its handle: the figure goes in that slide.
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Slide 2: Beta").click();
    h.run();
    texcraft_ui_egui::ui_cmd::run_with(h.state_mut(), "edit.figure", &json!({"image": "kiln.png"}));
    h.run();
    let after = text(&mut h);
    assert_eq!(slide_of(&after, "\\begin{figure}").as_deref(), Some("Beta"), "the figure is not in the slide: {after}");
}

#[derive(Debug)]
struct Dropped(std::path::PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &std::path::Path {
        &self.0
    }
    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

#[test]
fn an_image_dropped_on_a_slide_goes_in_that_slide() -> Result<(), String> {
    let dir = std::env::temp_dir().join(format!("texcraft-slide-drop-{}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let image = dir.join("plot.png");
    std::fs::write(&image, b"\x89PNG\r\n\x1a\n").map_err(|e| e.to_string())?;
    let mut h = formatted();
    // The caret in the first slide; the image let go over the last one's text.
    h.get_by_label("One line.").click();
    h.run();
    let target = h.get_by_label("Last line.").rect().center();
    h.hover_at(target);
    h.run();
    h.input_mut().dropped_files.push(Arc::new(Dropped(image)));
    h.run();
    let after = text(&mut h);
    assert!(after.contains("plot.png"), "the image made no figure: {after}");
    assert_eq!(slide_of(&after, "\\begin{figure}").as_deref(), Some("Gamma"), "the figure is not in the slide it was dropped on: {after}");
    std::fs::remove_dir_all(&dir).ok();
    Ok(())
}
