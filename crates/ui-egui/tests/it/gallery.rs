use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_ui_egui::{App, ui_cmd};

#[test]
fn searching_the_gallery_narrows_the_templates_to_those_that_match() {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    s.set_template_store(std::env::temp_dir().join(format!("texcraft-gallery-{}", std::process::id())));
    let mut harness = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 820.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), crate::support::app(s));
    harness.run();
    ui_cmd::run(harness.state_mut(), "project.from_template");
    harness.run();
    assert!(harness.query_by_label("IEEE journal article").is_some());
    assert!(harness.get_by_label("Search templates").is_focused(), "typing goes to the search");
    harness.get_by_label("Search templates").type_text("nature");
    harness.run();
    assert!(harness.query_by_label("Nature article").is_some(), "the match is shown");
    assert!(harness.query_by_label("IEEE journal article").is_none(), "the others are hidden");
    assert!(harness.query_by_label("Blank project").is_none(), "a search shows templates only");
}

#[test]
fn the_start_page_offers_each_template_without_downloading_any() {
    let dir = std::env::temp_dir().join(format!("texcraft-start-templates-{}", std::process::id()));
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    s.set_template_store(dir.clone());
    let mut app = App::new(s);
    app.show_start_page();
    let mut harness = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 1400.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    harness.run();
    assert!(harness.query_by_label("Nature article").is_some(), "a template's card is missing");
    assert!(harness.query_by_label("Blank project").is_some());
    assert!(!dir.exists(), "showing the cards downloaded something");
}

fn gallery() -> Harness<'static, App> {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    s.set_template_store(std::env::temp_dir().join(format!("texcraft-gallery-tabs-{}", std::process::id())));
    let mut harness = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 820.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), crate::support::app(s));
    harness.run();
    ui_cmd::run(harness.state_mut(), "project.from_template");
    harness.run();
    harness
}

fn selected(h: &Harness<'_, App>, tab: &str) -> bool {
    h.get_by_label(tab).accesskit_node().is_selected().unwrap_or(false)
}

#[test]
fn the_gallery_opens_on_the_articles_and_its_tabs_show_one_kind_each() {
    let mut h = gallery();
    for tab in ["Article templates", "Presentation templates", "Other documents"] {
        assert_eq!(h.get_by_label(tab).accesskit_node().role(), egui::accesskit::Role::Tab, "{tab} is not a tab");
    }
    assert!(selected(&h, "Article templates"), "the articles are shown first");
    assert!(!selected(&h, "Presentation templates"));
    assert!(h.query_by_label("IEEE journal article").is_some());
    assert!(h.query_by_label("Dark slides for a talk (beamer, 16:9)").is_none(), "a presentation among the articles");
    h.get_by_label("Presentation templates").click();
    h.run();
    assert!(selected(&h, "Presentation templates") && !selected(&h, "Article templates"));
    assert!(h.query_by_label("Dark slides for a talk (beamer, 16:9)").is_some(), "the presentations are not shown");
    assert!(h.query_by_label("IEEE journal article").is_none(), "an article among the presentations");
    h.get_by_label("Other documents").click();
    h.run();
    assert!(h.query_by_label("Letter").is_some());
    assert!(h.query_by_label("Dark slides for a talk (beamer, 16:9)").is_none());
}

#[test]
fn the_arrows_move_the_keyboard_and_the_choice_along_the_tabs() {
    let mut h = gallery();
    h.get_by_label("Article templates").focus();
    h.run();
    h.key_press(egui::Key::ArrowRight);
    h.run();
    assert!(h.get_by_label("Presentation templates").is_focused(), "Right did not move the keyboard to the next tab");
    assert!(selected(&h, "Presentation templates"), "Right did not show the next tab");
    h.key_press(egui::Key::End);
    h.run();
    assert!(h.get_by_label("Other documents").is_focused() && selected(&h, "Other documents"));
    h.key_press(egui::Key::ArrowRight);
    h.run();
    assert!(selected(&h, "Article templates"), "Right on the last tab goes round to the first");
    h.key_press(egui::Key::ArrowLeft);
    h.run();
    assert!(selected(&h, "Other documents"), "Left on the first tab goes round to the last");
}

#[test]
fn a_search_that_finds_nothing_in_this_tab_names_the_tabs_that_have_matches() {
    let mut h = gallery();
    h.get_by_label("Search templates").type_text("beamer");
    h.run();
    assert!(h.query_by_label_contains("Presentation templates (").is_some(), "the presentations' matches are not mentioned");
    h.get_by_label("Presentation templates").click();
    h.run();
    assert!(h.query_by_label("Minimal slides (beamer, 16:9)").is_some(), "the search's match is not shown in its tab");
}

/// The textures (not the font atlas) of the shapes drawn over `rect` in the last frame.
fn textures_in(h: &Harness<'_, App>, rect: egui::Rect) -> Vec<egui::TextureId> {
    h.output()
        .shapes
        .iter()
        .filter(|c| c.shape.visual_bounding_rect().intersects(rect))
        .map(|c| c.shape.texture_id())
        .filter(|id| *id != egui::TextureId::default())
        .collect()
}

#[test]
fn a_slides_card_shows_its_first_page_and_one_from_inside_and_a_papers_card_one_page() {
    // Two pages one under the other, so that a deck's card is about as tall as a paper's.
    let mut h = gallery();
    let article = h.get_by_label("Article").rect();
    let one = textures_in(&h, article);
    h.get_by_label("Presentation templates").click();
    h.run();
    let card = "Dark slides for a talk (beamer, 16:9)";
    let slides = h.get_by_label(card).rect();
    let two = textures_in(&h, slides);
    assert_eq!(one.len(), 1, "a paper's card draws one page");
    assert!(two.len() == 2 && two[0] != two[1], "a deck's card draws two different pages: {two:?}");
    // Nothing changes on hover any more.
    h.get_by_label(card).hover();
    h.run();
    assert_eq!(textures_in(&h, slides), two, "hovering the card changes its picture");
}

#[test]
fn behind_the_gallery_nothing_is_left_for_a_screen_reader() {
    let h = gallery();
    assert!(h.query_by_label("Search templates").is_some(), "the gallery is not open");
    let behind = crate::support::reachable_behind_dialog(&h);
    assert!(behind.is_empty(), "behind the gallery a screen reader still reaches {behind:?}");
}

#[test]
fn a_template_card_is_selected_or_not_never_ticked() {
    let mut h = gallery();
    h.get_by_label("Article").click();
    h.run();
    let cards: Vec<_> = h.query_all_by_role(egui::accesskit::Role::ListBoxOption).collect();
    assert!(cards.len() > 1, "the templates are not options to choose from");
    assert!(cards.iter().all(|c| c.accesskit_node().toggled().is_none()), "a card says it is checked or not");
    let chosen = cards.iter().filter(|c| c.accesskit_node().is_selected() == Some(true)).count();
    let others = cards.iter().filter(|c| c.accesskit_node().is_selected() == Some(false)).count();
    assert!(chosen == 1 && others == cards.len() - 1, "{chosen} cards selected of {}", cards.len());
}
