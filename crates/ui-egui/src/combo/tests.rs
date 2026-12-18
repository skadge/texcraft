//! The combo box's tests, copied with it from craft-libs (see the module's documentation), less
//! those of what TeXCraft does not use (labels, footers, row lists, the close and tooltip
//! settings) and the pixel comparison with egui's combo box, which needs a GPU.

#![cfg(test)]

use egui::IntoAtoms as _;
use egui_kittest::{
    Harness,
    kittest::{NodeT as _, Queryable as _},
};

use super::{ComboBox, Menu};

struct Filtered {
    filter: String,
    button: Option<egui::Id>,
}

fn popup(h: &Harness<'_, Filtered>) -> egui::Id {
    super::popup_id(h.state().button.unwrap_or(egui::Id::NULL))
}

/// The menu's height as egui keeps it between passes.
fn area_height(ctx: &egui::Context, popup: egui::Id) -> f32 {
    egui::AreaState::load(ctx, popup).and_then(|s| s.size).map_or(0.0, |s| s.y)
}

#[test]
fn a_filtered_menu_grows_back_when_the_filter_is_cleared() {
    let mut h = Harness::builder().with_size(egui::vec2(600.0, 800.0)).with_accessibility_check(false).build_ui_state(
        |ui, m: &mut Filtered| {
            let inner = ComboBox::from_id_salt("language").selected_text("Any language").width(200.0).height(380.0).show_ui(ui, |ui| {
                let name = ui.label("Find a language").id;
                ui.text_edit_singleline(&mut m.filter).labelled_by(name);
                let rows = if m.filter.is_empty() { 60 } else { 0 };
                let row = ui.spacing().interact_size.y;
                egui::ScrollArea::vertical().max_height(300.0).auto_shrink([false, true]).show_rows(ui, row, rows, |ui, range| {
                    for n in range {
                        let _ = ui.selectable_label(false, format!("Language {n}"));
                    }
                });
            });
            m.button = Some(inner.response.id);
        },
        Filtered { filter: String::new(), button: None },
    );
    h.run();
    egui::Popup::open_id(&h.ctx, popup(&h));
    h.run();
    let full = area_height(&h.ctx, popup(&h));
    assert!(full > 300.0, "the open menu shows the list: {full}");

    h.state_mut().filter = "xxxx".into();
    h.run();
    let none = area_height(&h.ctx, popup(&h));
    assert!(none < 100.0, "no matches shrink the menu: {none}");

    h.state_mut().filter.clear();
    h.run();
    let again = area_height(&h.ctx, popup(&h));
    assert!((again - full).abs() < 1.0, "cleared, the menu is {again} tall, not {full} as when it opened");
}

struct Search {
    filter: String,
    open: bool,
    scroll: bool,
    header: egui::Rect,
    first_row: Option<egui::Rect>,
    popup: egui::Id,
}

/// A button whose menu has a header and a list of 60 rows, none while filtered.
fn search_menu() -> Harness<'static, Search> {
    Harness::builder().with_size(egui::vec2(600.0, 800.0)).build_ui_state(
        |ui, m: &mut Search| {
            let field = ui.button("Language");
            m.open |= field.clicked();
            m.popup = egui::Popup::default_response_id(&field);
            let (filtered, scroll) = (!m.filter.is_empty(), std::mem::take(&mut m.scroll));
            let (mut header, mut first) = (m.header, None);
            let _ = Menu::new(ui, &field).height(380.0).open(&mut m.open).show_ui_with_header(
                |ui| header = ui.label("Languages").rect,
                |ui, ()| {
                    if scroll {
                        ui.scroll_with_delta(egui::vec2(0.0, -200.0));
                    }
                    let rows = if filtered { 0 } else { 60 };
                    for n in 0..rows {
                        let rect = ui.selectable_label(false, format!("Language {n}")).rect;
                        first.get_or_insert(rect);
                    }
                },
            );
            (m.header, m.first_row) = (header, first);
        },
        Search { filter: String::new(), open: false, scroll: false, header: egui::Rect::NOTHING, first_row: None, popup: egui::Id::NULL },
    )
}

#[test]
fn a_menu_header_stays_put_while_the_list_scrolls_and_the_menu_grows_back() {
    let mut h = search_menu();
    h.run();
    h.get_by_label("Language").click();
    h.run();
    let (header, full) = (h.state().header, area_height(&h.ctx, h.state().popup));
    assert!(full > 300.0, "the open menu shows the list: {full}");
    assert!(full < 400.0, "the menu's contents keep to its height of 380, inside its frame: {full}");
    let first = h.state().first_row;

    h.state_mut().scroll = true;
    h.run();
    assert!(h.state().first_row.zip(first).is_some_and(|(now, before)| now.top() < before.top()), "the list scrolled");
    assert_eq!(h.state().header, header, "the header stays put");

    h.state_mut().filter = "xxxx".into();
    h.run();
    let none = area_height(&h.ctx, h.state().popup);
    assert!(none < 100.0, "no matches shrink the menu: {none}");

    h.state_mut().filter.clear();
    h.run();
    let again = area_height(&h.ctx, h.state().popup);
    assert!((again - full).abs() < 1.0, "cleared, the menu is {again} tall, not {full} as when it opened");
}

const LONG_NAME: &str = "Artboard 12, back cover with the bleed and the fold marks";

/// A combo box with `selected()` selected, in room `width` wide, its `Ui` truncating.
fn long_name_with(width: f32, selected: impl Fn() -> egui::Atoms<'static> + 'static) -> Harness<'static> {
    let mut h = Harness::builder().with_size(egui::vec2(600.0, 200.0)).with_accessibility_check(false).build_ui(move |ui| {
        ui.set_max_width(width);
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
        let _ = ComboBox::from_id_salt("board").selected_text(selected()).width(100.0).show_ui(ui, |ui| ui.label(LONG_NAME));
    });
    h.ctx.all_styles_mut(|style| style.interaction.tooltip_delay = 0.0);
    h.run();
    h
}

fn long_name(width: f32) -> Harness<'static> {
    long_name_with(width, || LONG_NAME.into_atoms())
}

/// Whether a tooltip shows `text` in full.
fn shows_in_full(h: &Harness<'_>, text: &str) -> bool {
    h.query_all_by_role(egui::Role::Label).any(|node| node.accesskit_node().value().as_deref() == Some(text))
}

#[test]
fn a_selected_text_cut_short_shows_in_full_on_hover() {
    for (width, cut) in [(200.0, true), (600.0, false)] {
        let mut h = long_name(width);
        assert!(!shows_in_full(&h, LONG_NAME), "{width}: no tooltip before the hover");
        h.get_by_role(egui::Role::ComboBox).hover();
        h.run();
        assert_eq!(shows_in_full(&h, LONG_NAME), cut, "{width}: a tooltip shows the full text only when it is cut short");
        let node = h.get_by_role(egui::Role::ComboBox);
        let node = node.accesskit_node();
        assert_eq!(node.value().as_deref(), Some(LONG_NAME), "{width}: screen readers receive the full text");
        assert_eq!(node.description(), None, "{width}: the tooltip does not describe the combo box");
        assert_eq!(node.label(), None, "{width}: the tooltip does not name the combo box");
    }
}

#[test]
fn a_callers_tooltip_still_names_and_describes_a_cut_combo_box() {
    let mut h = Harness::builder().with_size(egui::vec2(600.0, 200.0)).with_accessibility_check(false).build_ui(|ui| {
        ui.set_max_width(200.0);
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
        let combo = ComboBox::from_id_salt("board").selected_text(LONG_NAME).width(100.0).show_ui(ui, |ui| ui.label(LONG_NAME));
        let _ = combo.response.on_hover_text("Artboard");
    });
    h.ctx.all_styles_mut(|style| style.interaction.tooltip_delay = 0.0);
    h.run();
    h.get_by_role(egui::Role::ComboBox).hover();
    h.run();
    let node = h.get_by_role(egui::Role::ComboBox);
    let node = node.accesskit_node();
    assert_eq!(node.label().as_deref(), Some("Artboard"), "the caller's tooltip names the combo box");
    assert_eq!(node.description().as_deref(), Some("Artboard"), "the caller's tooltip describes the combo box");
}

#[test]
fn a_selected_text_of_several_atoms_shows_all_of_them_on_hover() {
    let mut h = long_name_with(200.0, || ("12", LONG_NAME).into_atoms());
    h.get_by_role(egui::Role::ComboBox).hover();
    h.run();
    let full = format!("12 {LONG_NAME}");
    assert!(shows_in_full(&h, &full), "the tooltip shows {full:?}");
}

/// A combo box at `top` in a window `screen` tall, with `rows` rows (none while filtered).
struct Long {
    rows: usize,
    filtered: bool,
    to_end: bool,
    last_row: egui::Rect,
    button: egui::Rect,
    popup: egui::Id,
}

fn long_menu(top: f32, screen: f32, height: f32, rows: usize) -> Harness<'static, Long> {
    Harness::builder().with_size(egui::vec2(400.0, screen)).with_accessibility_check(false).build_ui_state(
        move |ui, m: &mut Long| {
            ui.add_space(top);
            let inner = ComboBox::from_id_salt("long").selected_text("Row 0").height(height).show_ui(ui, |ui| {
                let shown = if m.filtered { 2 } else { m.rows };
                for n in 0..shown {
                    m.last_row = ui.selectable_label(false, format!("Row {n}")).rect;
                }
                if std::mem::take(&mut m.to_end) {
                    ui.scroll_to_cursor(Some(egui::Align::BOTTOM));
                }
            });
            m.button = inner.response.rect;
            m.popup = super::popup_id(inner.response.id);
        },
        Long { rows, filtered: false, to_end: false, last_row: egui::Rect::NOTHING, button: egui::Rect::NOTHING, popup: egui::Id::NULL },
    )
}

fn menu_rect(h: &Harness<'_, Long>) -> egui::Rect {
    h.ctx.memory(|m| m.area_rect(h.state().popup)).unwrap_or(egui::Rect::NOTHING)
}

#[test]
fn an_unbounded_menu_fits_on_screen_and_scrolls_to_its_last_row() {
    let mut h = long_menu(0.0, 300.0, f32::INFINITY, 100);
    h.run();
    h.get_by_role(egui::Role::ComboBox).click();
    h.run();
    let menu = menu_rect(&h);
    assert!(menu.bottom() <= 300.0 + 0.5, "the menu ends on screen: {menu:?}");
    h.state_mut().to_end = true;
    h.run();
    let last = h.state().last_row;
    assert!(last.bottom() <= menu_rect(&h).bottom() && last.top() >= menu_rect(&h).top(), "the last row {last:?} scrolls into the menu {menu:?}");
}

#[test]
fn a_menu_that_shrinks_and_grows_while_open_stays_on_its_side() {
    // Too little room below for the full list: the menu opens above. Filtered, it would fit
    // below too.
    let mut h = long_menu(480.0, 600.0, 380.0, 60);
    h.run();
    h.get_by_role(egui::Role::ComboBox).click();
    h.run();
    let above = |h: &Harness<'_, Long>| menu_rect(h).bottom() <= h.state().button.top() + 0.5;
    assert!(above(&h), "opens above: {:?}", menu_rect(&h));
    h.state_mut().filtered = true;
    h.run();
    assert!(above(&h), "stays above when it shrinks: {:?}", menu_rect(&h));
    h.state_mut().filtered = false;
    h.run();
    assert!(above(&h), "and when it grows back: {:?}", menu_rect(&h));
    assert!(menu_rect(&h).top() >= -0.5, "keeping to the room there: {:?}", menu_rect(&h));
}

#[test]
fn a_menu_opened_by_the_app_settles_its_side_once_measured() {
    // Opened with `Popup::open_id`, so it is open on the pass it is first shown.
    let mut h = long_menu(480.0, 600.0, 380.0, 60);
    h.run();
    egui::Popup::open_id(&h.ctx, h.state().popup);
    h.run();
    let menu = menu_rect(&h);
    assert!(menu.bottom() <= h.state().button.top() + 0.5, "opens above, where there is room: {menu:?}");
    assert!(menu.height() > 300.0, "with the whole list: {menu:?}");
}

struct Typed {
    text: String,
    open: bool,
    picked: Option<usize>,
}

/// A text field that searches its menu: the menu shows while `open`, which the field sets.
fn font_field() -> Harness<'static, Typed> {
    Harness::new_ui_state(
        |ui, t: &mut Typed| {
            let name = ui.label("Font").id;
            let field = ui.text_edit_singleline(&mut t.text).labelled_by(name);
            t.open |= field.gained_focus() || field.changed();
            let text = t.text.clone();
            let menu = Menu::new(ui, &field).open(&mut t.open);
            let picked = menu.show_ui_with_header(|_| (), |ui, ()| (0..3).find(|n| ui.selectable_label(false, format!("{text} {n}")).clicked()));
            if let Some(Some(n)) = picked {
                t.picked = Some(n);
            }
        },
        Typed { text: String::new(), open: false, picked: None },
    )
}

#[test]
fn a_menu_under_a_text_field_leaves_it_the_focus_and_takes_a_pick() {
    let mut h = font_field();
    h.run();
    h.get_by_role_and_label(egui::Role::TextInput, "Font").click();
    h.run();
    assert!(h.state().open, "focusing the field opens the menu");
    h.get_by_role_and_label(egui::Role::TextInput, "Font").type_text("ar");
    h.run();
    assert_eq!(h.state().text, "ar");
    assert!(h.get_by_role_and_label(egui::Role::TextInput, "Font").is_focused(), "the field keeps the focus");
    assert!(h.query_by_label("ar 1").is_some(), "the menu follows the text");

    h.get_by_role_and_label(egui::Role::TextInput, "Font").click();
    h.run();
    assert!(h.state().open, "a click in the field leaves the menu open");

    h.get_by_label("ar 1").click();
    h.run();
    assert_eq!(h.state().picked, Some(1), "a click on a row picks it");
    assert!(!h.state().open && h.query_by_label("ar 1").is_none(), "and closes the menu");

    h.get_by_role_and_label(egui::Role::TextInput, "Font").click();
    h.run();
    assert!(h.state().open && h.query_by_label("ar 1").is_some(), "focusing the field opens it again");
    h.key_press(egui::Key::Escape);
    h.run();
    assert!(!h.state().open && h.query_by_label("ar 1").is_none(), "Escape closes it");
}

#[test]
fn a_menu_under_a_text_field_closes_when_the_focus_leaves_it() {
    for mouse_over_menu in [false, true] {
        let mut h = Harness::new_ui_state(
            |ui, t: &mut Typed| {
                let name = ui.label("Font").id;
                let field = ui.text_edit_singleline(&mut t.text).labelled_by(name);
                t.open |= field.gained_focus() || field.changed();
                let _ = ui.button("Other");
                let menu = Menu::new(ui, &field).open(&mut t.open);
                let _ = menu.show_ui_with_header(|_| (), |ui, ()| ui.label("Fonts"));
            },
            Typed { text: String::new(), open: false, picked: None },
        );
        h.run();
        h.get_by_role_and_label(egui::Role::TextInput, "Font").click();
        h.run();
        assert!(h.state().open);
        if mouse_over_menu {
            h.get_by_label("Fonts").hover();
            h.run();
            assert!(h.state().open, "hovering the menu keeps it open");
        }
        h.key_press(egui::Key::Tab);
        h.run();
        h.run();
        assert!(!h.state().open, "Tab to another widget closes the menu (mouse over menu {mouse_over_menu})");
    }
}

#[test]
fn a_click_on_the_canvas_closes_a_menu_under_a_text_field() {
    let mut h = font_field();
    h.run();
    h.get_by_role_and_label(egui::Role::TextInput, "Font").click();
    h.run();
    assert!(h.state().open);
    h.hover_at(egui::pos2(380.0, 280.0));
    h.run();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: egui::pos2(380.0, 280.0),
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.run();
    }
    h.run();
    h.run();
    assert!(!h.state().open, "a click elsewhere closes the menu");
}
