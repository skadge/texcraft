//! Settings › Appearance › Accent colour: the desktop's, TeXCraft's or one of the palette, chosen
//! from a row of swatches or with `view.accent`, kept in the preferences, and the tokens follow.

use egui::accesskit::{Role, Toggled};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use texcraft_engine::Session;
use texcraft_ui_egui::prefs::{Prefs, ThemePref};
use texcraft_ui_egui::theme::Tokens;
use texcraft_ui_egui::{App, ui_cmd};

fn harness(theme: ThemePref) -> Harness<'static, App> {
    let s = Session::with_backend(Box::new(texcraft_compile::Unavailable("tests".into())));
    let prefs = Prefs { auto_compile: false, language: "en".to_owned(), theme, ..Prefs::default() };
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), App::with_prefs(s, prefs));
    h.run();
    h
}

fn frames(h: &mut Harness<'_, App>) {
    for _ in 0..3 {
        h.step();
    }
}

fn chosen(h: &Harness<'_, App>, name: &str) -> bool {
    h.get_by_role_and_label(Role::RadioButton, name).accesskit_node().data().toggled() == Some(Toggled::True)
}

fn disabled(h: &Harness<'_, App>, name: &str) -> bool {
    h.get_by_role_and_label(Role::RadioButton, name).accesskit_node().is_disabled()
}

fn focused(h: &Harness<'_, App>, name: &str) -> bool {
    h.get_by_role_and_label(Role::RadioButton, name).is_focused()
}

const PURPLE: egui::Color32 = egui::Color32::from_rgb(0x91, 0x41, 0xAC);

#[test]
fn view_accent_switches_the_tokens_and_keeps_the_choice() {
    let mut h = harness(ThemePref::Light);
    let own = h.state().tokens().accent;
    assert_eq!(own, Tokens::light().accent, "TeXCraft's accent is not the default without a desktop one");
    let answer = h.state_mut().control("engine.execute", &json!({"command": "view.accent", "params": {"source": "teal"}}));
    assert_eq!(answer["ok"], json!(true), "{answer}");
    frames(&mut h);
    let teal = h.state().tokens().accent;
    assert_ne!(teal, own, "the accent did not change");
    assert!(teal.g() > teal.r(), "teal came out as {teal:?}");
    assert_eq!(h.state_mut().take_changed_prefs().map(|p| p.accent), Some("teal".to_owned()), "the choice is not kept");
    // In the dark theme too, lighter there.
    ui_cmd::run(h.state_mut(), "view.theme");
    frames(&mut h);
    let dark = h.state().tokens().accent;
    assert_ne!(dark, Tokens::dark().accent, "the dark theme dropped the choice");
    assert!(texcraft_ui_egui::theme::contrast(dark, egui::Color32::BLACK) > texcraft_ui_egui::theme::contrast(teal, egui::Color32::BLACK));

    let answer = h.state_mut().control("engine.execute", &json!({"command": "view.accent", "params": {"source": "texcraft"}}));
    assert_eq!(answer["ok"], json!(true), "{answer}");
    assert_eq!(h.state().tokens().accent, Tokens::dark().accent, "TeXCraft's accent did not come back");
    let unknown = h.state_mut().control("engine.execute", &json!({"command": "view.accent", "params": {"source": "chartreuse"}}));
    assert_eq!(unknown["ok"], json!(false), "an unknown colour is taken: {unknown}");
}

#[test]
fn the_desktop_s_accent_is_followed_and_disabled_with_its_reason_when_there_is_none() {
    let mut h = harness(ThemePref::Light);
    let refused = h.state_mut().control("engine.execute", &json!({"command": "view.accent", "params": {"source": "desktop"}}));
    assert_eq!(refused["ok"], json!(false), "the desktop's accent is chosen without one: {refused}");
    ui_cmd::run_with(h.state_mut(), "app.settings", &json!({"tab": "appearance"}));
    frames(&mut h);
    assert!(disabled(&h, "Desktop"), "the Desktop swatch is enabled with no desktop accent");
    assert!(h.query_by_label_contains("does not share an accent colour").is_some(), "the reason is not given");
    assert!(chosen(&h, "TeXCraft"), "TeXCraft's is not shown as chosen");

    // The desktop shares one (the default choice follows it), and changes it.
    h.state_mut().set_desktop_accent(Some(PURPLE));
    frames(&mut h);
    let purple = h.state().tokens().accent;
    assert_ne!(purple, Tokens::light().accent, "the desktop's accent is not followed");
    assert!(!disabled(&h, "Desktop"), "the Desktop swatch stays disabled");
    assert!(chosen(&h, "Desktop") && !chosen(&h, "TeXCraft"), "the Desktop swatch is not the one chosen");
    h.state_mut().set_desktop_accent(Some(egui::Color32::from_rgb(0xE0, 0x6C, 0x00)));
    frames(&mut h);
    assert_ne!(h.state().tokens().accent, purple, "a change of the desktop's accent is not followed");
    // Gone again: TeXCraft's.
    h.state_mut().set_desktop_accent(None);
    frames(&mut h);
    assert_eq!(h.state().tokens().accent, Tokens::light().accent);
}

#[test]
fn the_swatches_are_reached_by_the_arrows_and_chosen_with_enter() {
    let mut h = harness(ThemePref::Dark);
    ui_cmd::run_with(h.state_mut(), "app.settings", &json!({"tab": "appearance"}));
    frames(&mut h);
    let names = ["TeXCraft", "Blue", "Teal", "Green", "Yellow", "Orange", "Red", "Pink", "Purple", "Slate", "Brown"];
    for name in names {
        assert!(h.query_by_role_and_label(Role::RadioButton, name).is_some(), "no swatch named {name}");
    }
    h.get_by_role_and_label(Role::RadioButton, "TeXCraft").focus();
    frames(&mut h);
    // Left: the Desktop swatch is disabled, so the keyboard stays.
    h.key_press(egui::Key::ArrowLeft);
    frames(&mut h);
    assert!(focused(&h, "TeXCraft"), "Left left the row's first swatch that can be chosen");
    h.key_press(egui::Key::ArrowRight);
    frames(&mut h);
    assert!(focused(&h, "Blue"), "Right does not reach the next swatch");
    assert!(chosen(&h, "TeXCraft"), "moving the keyboard chose a colour");
    h.key_press(egui::Key::End);
    frames(&mut h);
    assert!(focused(&h, "Brown"), "End does not reach the last swatch");
    h.key_press(egui::Key::ArrowUp);
    frames(&mut h);
    assert!(focused(&h, "Slate"), "Up does not go back one");
    h.key_press(egui::Key::Enter);
    frames(&mut h);
    assert!(chosen(&h, "Slate") && !chosen(&h, "TeXCraft"), "Enter does not choose the swatch");
    assert_ne!(h.state().tokens().accent, Tokens::dark().accent, "the tokens did not follow");
    h.key_press(egui::Key::Home);
    frames(&mut h);
    h.key_press(egui::Key::Space);
    frames(&mut h);
    assert!(chosen(&h, "TeXCraft"), "Home and Space do not choose TeXCraft's");
    assert_eq!(h.state_mut().take_changed_prefs().map(|p| p.accent), Some("texcraft".to_owned()));
}
