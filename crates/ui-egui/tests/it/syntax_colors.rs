//! Settings › Appearance › Syntax colours (#222): a colour for each kind of the source's text, in
//! each theme, set there or with `view.syntax_color`, kept in the preferences and used at once.

use egui::Color32;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use texcraft_engine::Session;
use texcraft_ui_egui::prefs::{Prefs, ThemePref};
use texcraft_ui_egui::syntax_colors::{COLORS, CONTRAST_MIN};
use texcraft_ui_egui::syntax_schemes::SCHEMES;
use texcraft_ui_egui::theme::Tokens;
use texcraft_ui_egui::{App, ui_cmd};

const TEX: &str = "\\documentclass{article}\n\\begin{document}\nbook % note\n\\end{document}\n";

fn harness(prefs: Prefs) -> Harness<'static, App> {
    let mut s = Session::with_backend(Box::new(texcraft_compile::Unavailable("tests".into())));
    let written = s.execute("file.write", &json!({"path": "main.tex", "text": TEX}));
    assert!(written.is_ok(), "{written:?}");
    let prefs = Prefs { auto_compile: false, language: "en".to_owned(), ..prefs };
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1400.0, 1800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), App::with_prefs(s, prefs));
    frames(&mut h);
    h
}

fn light() -> Harness<'static, App> {
    harness(Prefs { theme: ThemePref::Light, ..Prefs::default() })
}

fn frames(h: &mut Harness<'_, App>) {
    for _ in 0..4 {
        h.step();
    }
}

fn run(h: &mut Harness<'_, App>, command: &str, params: &Value) -> Value {
    let answer = h.state_mut().control("engine.execute", &json!({"command": command, "params": params}));
    frames(h);
    answer
}

fn colors(h: &mut Harness<'_, App>) -> Value {
    h.state_mut().control("ui.inspect", &json!({}))["result"]["syntax_colors"].clone()
}

/// The colour the source paints `needle` in.
fn painted(h: &Harness<'_, App>, needle: &str) -> Option<Color32> {
    fn find(shape: &egui::Shape, needle: &str) -> Option<Color32> {
        match shape {
            egui::Shape::Vec(shapes) => shapes.iter().find_map(|s| find(s, needle)),
            egui::Shape::Text(t) => {
                let at = t.galley.job.text.find(needle)?;
                t.galley.job.sections.iter().find(|s| s.byte_range.contains(&egui::epaint::text::ByteIndex(at))).map(|s| s.format.color)
            }
            _ => None,
        }
    }
    h.output().shapes.iter().find_map(|c| find(&c.shape, needle))
}

#[test]
fn a_colour_set_shows_in_the_open_source_at_once_in_its_theme_only_and_is_kept() {
    let mut h = light();
    let own = painted(&h, "\\documentclass").expect("the source is painted");
    let red = Color32::from_rgb(0xA0, 0x10, 0x10);
    let answer = run(&mut h, "view.syntax_color", &json!({"kind": "command", "color": "#a01010"}));
    assert_eq!(answer["ok"], json!(true), "{answer}");
    assert_eq!(painted(&h, "\\documentclass"), Some(red), "the open source keeps the old colour");
    assert_eq!(painted(&h, "% note"), Some(Tokens::light().syntax_comment), "another kind changed too");

    // Kept, and read back.
    let kept = h.state_mut().take_changed_prefs().expect("the preferences changed");
    let read: Prefs = serde_json::from_value(serde_json::to_value(&kept).expect("written")).expect("read");
    assert_eq!(painted(&harness(read), "\\documentclass"), Some(red), "the colour is lost at the next start");

    run(&mut h, "view.theme", &json!({}));
    assert_eq!(h.state().tokens().syntax_command, Tokens::dark().syntax_command, "the light theme's colour is used in the dark one");
    // The dark theme's, set from the light one.
    run(&mut h, "view.theme", &json!({}));
    run(&mut h, "view.syntax_color", &json!({"kind": "command", "color": "#ffffff", "theme": "dark"}));
    assert_eq!(h.state().tokens().syntax_command, red);

    run(&mut h, "view.syntax_color.reset", &json!({"kind": "command", "theme": "light"}));
    assert_eq!(painted(&h, "\\documentclass"), Some(own), "Reset does not bring the theme's colour back");
    assert_eq!(colors(&mut h)["dark"]["command"]["changed"], json!(true), "the reset of one theme reached the other");
    run(&mut h, "view.syntax_color.reset", &json!({}));
    assert_eq!(colors(&mut h)["dark"]["command"]["changed"], json!(false), "Reset without a theme left one");
}

#[test]
fn what_is_no_colour_kind_or_theme_is_refused_and_changes_nothing() {
    let mut h = light();
    let before = colors(&mut h);
    for params in [
        json!({"kind": "command", "color": "red"}),
        json!({"kind": "command", "color": "#12345"}),
        json!({"kind": "command", "color": "#é1é1"}),
        json!({"kind": "command"}),
        json!({"kind": "verse", "color": "#123456"}),
        json!({"color": "#123456"}),
        json!({"kind": "command", "color": "#123456", "theme": "sepia"}),
    ] {
        let answer = run(&mut h, "view.syntax_color", &params);
        assert_eq!(answer["ok"], json!(false), "{params} is taken: {answer}");
    }
    assert_eq!(colors(&mut h), before);
}

#[test]
fn unreadable_stored_colours_fall_back_to_the_theme_and_spare_the_other_preferences() {
    let saved =
        [json!({"light": {"command": "chartreuse", "math": 12, "comment": "#a01010"}, "dark": "none"}), json!("blue"), json!({"light": ["#a01010"]})];
    for (i, colors) in saved.into_iter().enumerate() {
        let prefs: Prefs =
            serde_json::from_value(json!({"theme": "light", "reflow_width": 91, "syntax_colors": colors})).expect("the preferences are read");
        assert_eq!(prefs.reflow_width, 91);
        let t = prefs.syntax_colors.apply(Tokens::light());
        assert_eq!((t.syntax_command, t.syntax_math), (Tokens::light().syntax_command, Tokens::light().syntax_math));
        assert_eq!(t.syntax_comment != Tokens::light().syntax_comment, i == 0, "the readable colour beside them");
    }
}

/// Each entry of the table reaches a token of its own, which TeXCraft's themes keep readable.
#[test]
fn every_kind_changes_and_is_flagged_only_when_hard_to_read() {
    let mut h = light();
    for c in &COLORS {
        let before = colors(&mut h);
        for theme in ["light", "dark"] {
            assert_eq!(before[theme][c.key]["low_contrast"], json!(false), "{} in the {theme} theme", c.key);
        }
        // As pale as the light theme's background, or for the shade behind the text as dark as text.
        let unreadable = if c.key == "bracket_span" { "#202020" } else { "#fafafa" };
        run(&mut h, "view.syntax_color", &json!({"kind": c.key, "color": unreadable}));
        let after = colors(&mut h);
        assert_eq!(after["light"][c.key]["low_contrast"], json!(true), "{}", c.key);
        assert!(after["light"][c.key]["contrast"].as_f64().is_some_and(|r| r < f64::from(CONTRAST_MIN)));
        let changed = COLORS.iter().filter(|o| after["light"][o.key]["color"] != before["light"][o.key]["color"]).count();
        assert_eq!(changed, 1, "{} changed another kind", c.key);
        run(&mut h, "view.syntax_color.reset", &json!({"kind": c.key}));
    }
}

#[test]
fn a_colour_is_typed_flagged_in_words_and_reset_in_settings_from_the_keyboard() {
    let mut h = light();
    ui_cmd::run_with(h.state_mut(), "app.settings", &json!({"tab": "appearance"}));
    frames(&mut h);
    let digits = "Commands: colour in hexadecimal";
    let reset_off = |h: &Harness<'_, App>| h.get_by_role_and_label(Role::Button, "Reset: Commands").accesskit_node().is_disabled();
    assert!(reset_off(&h), "there is something to reset at first");
    assert!(h.query_by_label_contains("hard to read").is_none());
    let type_color = |h: &mut Harness<'_, App>, text: &str| {
        h.get_by_label(digits).focus();
        frames(h);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        frames(h);
        h.get_by_label(digits).type_text(text);
        frames(h);
        h.key_press(egui::Key::Enter);
        frames(h);
    };
    type_color(&mut h, "f0e0a0");
    assert_eq!(h.state().tokens().syntax_command, Color32::from_rgb(0xF0, 0xE0, 0xA0), "the colour typed is not used");
    assert!(h.query_by_label_contains("Commands: hard to read").is_some(), "a pale colour on white is not flagged in words");
    type_color(&mut h, "verse");
    assert_eq!(h.state().tokens().syntax_command, Color32::from_rgb(0xF0, 0xE0, 0xA0), "what is no colour changed it");
    type_color(&mut h, "#811");
    assert!(h.query_by_label_contains("hard to read").is_none(), "a dark colour on white is flagged");
    assert!(!reset_off(&h));
    h.get_by_role_and_label(Role::Button, "Reset: Commands").focus();
    frames(&mut h);
    h.key_press(egui::Key::Enter);
    frames(&mut h);
    assert_eq!(h.state().tokens().syntax_command, Tokens::light().syntax_command, "Reset does not work from the keyboard");

    // The other theme's colours, without switching to it.
    h.get_by_role_and_label(Role::RadioButton, "Dark theme").click();
    frames(&mut h);
    type_color(&mut h, "202020");
    assert_eq!(h.state().tokens().syntax_command, Tokens::light().syntax_command, "the dark theme's colour is used in the light one");
    assert!(h.query_by_label_contains("Commands: hard to read").is_some(), "the dark theme's colour is not judged on its own background");
    h.get_by_role_and_label(Role::Button, "Reset All").click();
    frames(&mut h);
    assert_eq!(colors(&mut h)["dark"]["command"]["changed"], json!(false), "Reset All left a colour");
}

#[test]
fn the_picker_opens_from_its_well_and_escape_closes_it_before_settings() {
    let mut h = light();
    ui_cmd::run_with(h.state_mut(), "app.settings", &json!({"search": "syntax"}));
    frames(&mut h);
    assert!(h.query_by_role_and_label(Role::ColorWell, "Comments").is_some(), "the search does not find the syntax colours");
    assert!(h.query_by_role_and_label(Role::ComboBox, "Syntax colour scheme").is_some(), "the search does not find the scheme");
    assert!(h.query_by_role_and_label(Role::ColorWell, "Between matching brackets").is_some(), "the search does not find the shade");
    let boxes = |h: &Harness<'_, App>| h.query_all_by_role(Role::SpinButton).count();
    let before = boxes(&h);
    h.get_by_role_and_label(Role::ColorWell, "Commands").focus();
    frames(&mut h);
    h.key_press(egui::Key::Enter);
    frames(&mut h);
    assert!(boxes(&h) > before, "Enter on the well does not open the picker");
    h.key_press(egui::Key::Escape);
    frames(&mut h);
    assert_eq!(boxes(&h), before, "Escape does not close the picker");
    assert!(h.query_by_role_and_label(Role::ColorWell, "Commands").is_some(), "Escape closed Settings with the picker");
    assert!(h.query_by_label("Search Results").is_some(), "Escape cleared the search with the picker");
}

/// Every scheme reads well, in both themes, and is a set of colours of its own.
#[test]
fn every_scheme_is_readable_in_both_themes_and_unlike_the_others() {
    let mut h = light();
    let mut seen = vec![colors(&mut h)];
    for s in &SCHEMES {
        let answer = run(&mut h, "view.syntax_scheme", &json!({"scheme": s.id}));
        assert_eq!(answer["ok"], json!(true), "{answer}");
        let now = colors(&mut h);
        for theme in ["light", "dark"] {
            for c in &COLORS {
                assert_eq!(now[theme][c.key]["low_contrast"], json!(false), "{}: {} in the {theme} theme", s.id, c.key);
                assert_eq!(now[theme][c.key]["changed"], json!(false), "the scheme's own colour counts as changed");
            }
            assert!(seen.iter().all(|other| other[theme] != now[theme]), "{} is another scheme again", s.id);
        }
        seen.push(now);
    }
}

#[test]
fn a_scheme_chosen_is_used_at_once_kept_and_has_its_own_changes() {
    let mut h = light();
    let own = painted(&h, "\\documentclass");
    ui_cmd::run_with(h.state_mut(), "app.settings", &json!({"tab": "appearance"}));
    frames(&mut h);
    let field = |h: &Harness<'_, App>| h.get_by_role_and_label(Role::ComboBox, "Syntax colour scheme").accesskit_node().value();
    assert_eq!(field(&h).as_deref(), Some("TeXCraft"));
    h.get_by_role_and_label(Role::ComboBox, "Syntax colour scheme").focus();
    frames(&mut h);
    h.key_press(egui::Key::ArrowDown);
    frames(&mut h);
    let warm = painted(&h, "\\documentclass");
    assert_ne!(warm, own, "the arrow does not choose the next scheme, or the open source keeps the old one");

    // A colour changed over a scheme stays with it.
    run(&mut h, "view.syntax_color", &json!({"kind": "command", "color": "#a01010"}));
    run(&mut h, "view.syntax_scheme", &json!({"scheme": "texcraft"}));
    assert_eq!(painted(&h, "\\documentclass"), own, "a change made over another scheme shows");
    run(&mut h, "view.syntax_scheme", &json!({"scheme": SCHEMES[0].id}));
    assert_eq!(h.state().tokens().syntax_command, Color32::from_rgb(0xA0, 0x10, 0x10), "the change is lost with its scheme");

    let kept = h.state_mut().take_changed_prefs().expect("the preferences changed");
    let read: Prefs = serde_json::from_value(serde_json::to_value(&kept).expect("written")).expect("read");
    let mut again = harness(read);
    assert_eq!(colors(&mut again), colors(&mut h), "the scheme is lost at the next start");
    run(&mut again, "view.syntax_color.reset", &json!({}));
    assert_eq!(painted(&again, "\\documentclass"), warm, "Reset leaves the scheme");

    let answer = run(&mut again, "view.syntax_scheme", &json!({"scheme": "sepia"}));
    assert_eq!(answer["ok"], json!(false), "an unknown scheme is taken: {answer}");
}
