//! The formatted view's Insert a Figure picker (#148): the project's images with thumbnails,
//! decoded a few at a time; the keyboard picks one; an image from the computer is copied into
//! the project beside the others and becomes the figure.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_engine::project::ProjectPath;
use texcraft_ui_egui::prefs::Prefs;
use texcraft_ui_egui::{App, Pick, ui_cmd};

/// A 1×1 PNG.
const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

fn text(harness: &mut Harness<'_, App>) -> String {
    let path = ProjectPath::new("main.tex").ok();
    path.and_then(|p| harness.state_mut().session().project().text(&p).ok().map(str::to_owned)).unwrap_or_default()
}

/// The formatted view of a document, with `images` in the project, its text holding the keyboard.
fn formatted(images: &[&str], pickers: bool) -> Harness<'static, App> {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    let doc = "\\documentclass{article}\n\\usepackage{graphicx}\n\\begin{document}\nText.\n\\end{document}\n";
    assert!(s.execute("file.write", &json!({"path": "main.tex", "text": doc})).is_ok());
    for image in images {
        assert!(s.execute("file.import", &json!({"path": image, "data": PNG})).is_ok());
    }
    let mut app = App::with_prefs(s, Prefs { auto_compile: false, ..Prefs::default() });
    app.set_native_pickers(pickers);
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    h.run();
    h.get_by_label("Formatted").click();
    h.run();
    h.get_by_label("main.tex formatted").focus();
    h.run();
    h.key_press(egui::Key::End);
    h.run_steps(2);
    h
}

fn thumbnails(h: &Harness<'_, App>) -> usize {
    h.ctx.tex_manager().read().allocated().filter(|(_, meta)| meta.name.starts_with("thumb:")).count()
}

#[test]
fn the_keyboard_filters_the_images_and_inserts_the_one_chosen() {
    let mut h = formatted(&["figures/kiln.png", "figures/glaze.png", "figures/wheel.png"], false);
    ui_cmd::run_with(h.state_mut(), "edit.figure", &json!({}));
    h.run_steps(3);
    assert!(h.query_by_label("Images").is_some(), "the picker did not open");
    assert!(h.query_by_label_contains("drop it on the document").is_some(), "the picker does not say images can be dropped");
    h.get_by_label("Type part of the image's name or folder").type_text("l");
    h.run_steps(2);
    // "glaze" and "kiln" hold an l, "wheel" too: the second of them is the one taken.
    h.key_press(egui::Key::ArrowDown);
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    assert!(h.query_by_label("Images").is_none(), "the picker stayed open");
    let text = text(&mut h);
    let chosen = ["kiln", "glaze", "wheel"].iter().filter(|n| text.contains(&format!("{{figures/{n}.png}}"))).count();
    assert_eq!(chosen, 1, "not one figure for the image chosen: {text}");
}

#[test]
fn thumbnails_are_decoded_a_few_at_a_time_and_kept() {
    let images = ["a.png", "b.png", "c.png", "d.png"];
    let mut h = formatted(&images, false);
    ui_cmd::run_with(h.state_mut(), "edit.figure", &json!({}));
    h.step();
    h.step();
    let early = thumbnails(&h);
    assert!(early < images.len(), "every thumbnail was decoded in the frame the picker opened");
    h.run_steps(images.len() * 2);
    assert_eq!(thumbnails(&h), images.len(), "some thumbnails were never drawn");
    // Closed and opened again: none is decoded again.
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    ui_cmd::run_with(h.state_mut(), "edit.figure", &json!({}));
    h.step();
    assert_eq!(thumbnails(&h), images.len(), "the thumbnails were not kept");
}

#[test]
fn an_image_from_the_computer_goes_beside_the_others_and_becomes_the_figure() {
    let mut h = formatted(&["figures/kiln.png", "figures/glaze.png", "logo.png"], true);
    let _ = h.state_mut().take_picks();
    ui_cmd::run_with(h.state_mut(), "edit.figure", &json!({}));
    h.run_steps(3);
    h.get_by_label("Add an Image from Your Computer…").click();
    h.run_steps(2);
    let picks = h.state_mut().take_picks();
    assert!(picks.iter().any(|p| p.pick == Pick::FigureImage), "no file chooser was asked for");
    assert!(h.query_by_label("Images").is_none(), "the picker stayed open over the file chooser");
    // What the browser's chooser hands over (the desktop's gives a path to the same end).
    h.state_mut().add_figure_file("wheel.png".to_owned(), base64_png());
    h.run_steps(3);
    let added = ProjectPath::new("figures/wheel.png").ok();
    assert!(added.is_some_and(|p| h.state_mut().session().project().get(&p).is_some()), "the image is not beside the project's others");
    let text = text(&mut h);
    assert!(text.contains("{figures/wheel.png}") && text.contains("\\begin{figure}"), "the image did not become a figure: {text}");
}

#[test]
fn a_project_without_images_still_offers_to_add_one() {
    let mut h = formatted(&[], true);
    ui_cmd::run_with(h.state_mut(), "edit.figure", &json!({}));
    h.run_steps(3);
    assert!(h.query_by_label("Add an Image from Your Computer…").is_some(), "a project without images cannot get one from the picker");
}

fn base64_png() -> Vec<u8> {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.decode(PNG).unwrap_or_default()
}
