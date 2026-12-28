//! Issue #76: the presenter view. The harness has no second window, so egui shows the slides' as a
//! window inside the main one; the screens are told as the desktop app tells them. What the window
//! system does with the windows is not checked here.

use egui::ViewportCommand;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use texcraft_ui_egui::{App, Screen};

use super::slide_steps::shown;

fn screen(index: usize, x: i32, current: bool) -> Screen {
    Screen { index, opens_at: index, name: format!("DP-{}", index + 1), position: [x, 0], size: [1920, 1080], current }
}

fn two() -> Vec<Screen> {
    vec![screen(0, 0, true), screen(1, 1920, false)]
}

/// Steps a few frames; the commands sent to the main window meanwhile.
fn settle(h: &mut Harness<'_, App>) -> Vec<ViewportCommand> {
    let mut sent = Vec::new();
    for _ in 0..4 {
        h.step();
        if let Some(root) = h.output().viewport_output.get(&egui::ViewportId::ROOT) {
            sent.extend(root.commands.iter().cloned());
        }
    }
    sent
}

/// Plugs in a second screen, and waits: it is taken once the desktop had time to arrange the two.
fn plug_in(h: &mut Harness<'_, App>) {
    h.state_mut().set_screens(two());
    for _ in 0..3 {
        settle(h);
    }
}

fn execute(h: &mut Harness<'_, App>, id: &str, params: &Value) -> Value {
    h.state_mut().control("engine.execute", &json!({"command": id, "params": params}))
}

fn presentation(h: &mut Harness<'_, App>) -> Value {
    h.state_mut().control("ui.inspect", &json!({}))["result"]["presentation"].clone()
}

/// The three-slide talk (its second slide has three steps) presented from its first slide, with
/// `screens`; and what the main window was asked.
fn presented(screens: Vec<Screen>) -> (Harness<'static, App>, Vec<ViewportCommand>) {
    let mut h = shown();
    h.state_mut().set_desktop_window(true);
    h.state_mut().set_screens(screens);
    settle(&mut h);
    assert_eq!(execute(&mut h, "view.present_start", &json!({}))["ok"], true);
    let sent = settle(&mut h);
    (h, sent)
}

fn has(h: &Harness<'_, App>, label: &str) -> bool {
    h.query_by_label(label).is_some()
}

#[test]
fn with_two_screens_the_window_shows_the_slide_the_next_step_and_the_number_and_escape_ends_both() {
    let (mut h, sent) = presented(two());
    assert!(sent.contains(&ViewportCommand::SetMonitor(0)), "the presenter's window is not full screen on its own screen: {sent:?}");
    assert!(h.state().slides_window().is_some(), "the slides have no window");
    assert!(has(&h, "Current slide, page 1 of 5") && has(&h, "Next slide, page 2 of 5") && has(&h, "Slide 1 of 3"));

    // Into the second slide: the next page is a step of it, until its last.
    h.key_press(egui::Key::ArrowRight);
    settle(&mut h);
    assert!(has(&h, "Next step, page 3 of 5") && has(&h, "Slide 2 of 3, step 1 of 3"));
    h.key_press(egui::Key::PageDown);
    h.key_press(egui::Key::Space);
    settle(&mut h);
    assert!(has(&h, "Next slide, page 5 of 5") && has(&h, "Slide 2 of 3, step 3 of 3"));

    // Past the last slide, it stays.
    h.key_press(egui::Key::ArrowRight);
    h.key_press(egui::Key::ArrowRight);
    settle(&mut h);
    assert!(has(&h, "Slide 3 of 3") && has(&h, "This is the last slide."));

    h.key_press(egui::Key::Escape);
    let sent = settle(&mut h);
    assert!(sent.contains(&ViewportCommand::Fullscreen(false)), "the window was not put back: {sent:?}");
    assert!(h.state().slides_window().is_none() && presentation(&mut h).is_null(), "the slides' window stayed");
    assert!(has(&h, "main.tex source"), "the editor did not come back");
}

/// In the light theme too; the editor has its own back afterwards, and the preference is kept.
#[test]
fn the_presenter_view_is_dark_and_the_editor_is_as_it_was_afterwards() {
    let mut h = shown();
    let dark = |h: &Harness<'_, App>| h.ctx.global_style().visuals.dark_mode;
    assert!(!dark(&h));
    h.state_mut().set_desktop_window(true);
    h.state_mut().set_screens(two());
    execute(&mut h, "view.present_start", &json!({}));
    settle(&mut h);
    assert!(dark(&h));
    h.key_press(egui::Key::Escape);
    settle(&mut h);
    assert!(!dark(&h) && h.state_mut().take_changed_prefs().is_none());
}

#[test]
fn a_screen_unplugged_brings_the_slides_to_the_window_and_one_plugged_in_takes_them() {
    let (mut h, _) = presented(two());
    h.key_press(egui::Key::ArrowRight);
    settle(&mut h);
    // The presenter's own screen goes: the window is sent to the one left.
    h.state_mut().set_screens(vec![Screen { index: 0, ..screen(1, 1920, false) }]);
    let sent = settle(&mut h);
    assert!(sent.contains(&ViewportCommand::SetMonitor(0)), "the window was not sent to the screen left: {sent:?}");
    assert!(has(&h, "Page 2 of 5") && !has(&h, "Current slide, page 2 of 5"), "the slides are not in the window");
    let p = presentation(&mut h);
    assert!(p["notice"].as_str().is_some_and(|n| n.contains("no longer connected")), "nothing said: {p}");

    plug_in(&mut h);
    let p = presentation(&mut h);
    assert_eq!((p["presenter_view"].as_bool(), p["page"].as_u64()), (Some(true), Some(2)), "{p}");
    assert!(has(&h, "Current slide, page 2 of 5"));
}

#[test]
fn swapping_exchanges_the_screens_and_a_third_can_take_the_slides() {
    let of = |p: &Value, who: &str| p["screens"].as_array().and_then(|s| s.iter().position(|s| s[who] == true));
    let mut three = two();
    three.push(screen(2, 3840, false));
    let (mut h, _) = presented(three);
    let p = presentation(&mut h);
    assert_eq!((of(&p, "slides"), of(&p, "presenter")), (Some(1), Some(0)), "{p}");

    assert_eq!(execute(&mut h, "view.present.swap_screens", &json!({}))["ok"], true);
    let sent = settle(&mut h);
    assert!(sent.contains(&ViewportCommand::SetMonitor(1)), "the presenter's window did not move: {sent:?}");
    let p = presentation(&mut h);
    assert_eq!((of(&p, "slides"), of(&p, "presenter")), (Some(0), Some(1)), "{p}");

    assert_eq!(execute(&mut h, "view.present.swap_screens", &json!({"slides": 3}))["ok"], true);
    settle(&mut h);
    let p = presentation(&mut h);
    assert_eq!((of(&p, "slides"), of(&p, "presenter")), (Some(2), Some(1)), "{p}");
    assert_eq!(execute(&mut h, "view.present.swap_screens", &json!({"slides": 4}))["ok"], false, "a screen that is not there was taken");
}

#[test]
fn one_screen_a_mirrored_one_or_the_view_turned_off_keep_the_slides_in_the_window() {
    let mirrored = vec![screen(0, 0, true), screen(1, 0, false)];
    let (mut h, sent) = presented(mirrored);
    assert!(sent.contains(&ViewportCommand::Fullscreen(true)));
    assert!(h.state().slides_window().is_none() && has(&h, "Page 1 of 5"));
    let said = execute(&mut h, "view.present.swap_screens", &json!({}));
    assert!(said["error"].as_str().is_some_and(|e| e.contains("one screen")), "{said}");

    plug_in(&mut h);
    assert!(h.state().slides_window().is_some());
    assert_eq!(execute(&mut h, "view.presenter_view", &json!({"on": false}))["ok"], true);
    settle(&mut h);
    assert!(h.state().slides_window().is_none(), "turned off, the view stayed");
    assert!(h.state_mut().take_changed_prefs().is_some_and(|p| !p.presenter_view), "the choice is not kept");
}

/// A control reached with Tab is worked with Space, as everywhere: it does not turn the slide.
#[test]
fn space_on_a_button_presses_it_and_the_arrows_still_turn_the_slides() {
    let (mut h, _) = presented(two());
    h.get_by_label("Pause Timer").focus();
    settle(&mut h);
    h.key_press(egui::Key::Space);
    settle(&mut h);
    let p = presentation(&mut h);
    assert_eq!((p["paused"].as_bool(), p["page"].as_u64()), (Some(true), Some(1)), "{p}");
    assert!(has(&h, "Resume Timer") && has(&h, "Paused"));
    h.key_press(egui::Key::ArrowRight);
    settle(&mut h);
    assert_eq!(presentation(&mut h)["page"], 2);
}

/// Three slides, the second with three steps on pages 2 to 4.
#[test]
fn tab_opens_the_overview_whose_choice_goes_to_the_slides_first_step() {
    let (mut h, _) = presented(two());
    h.key_press(egui::Key::PageDown);
    h.key_press(egui::Key::PageDown);
    h.key_press(egui::Key::Tab);
    settle(&mut h);
    let chosen = |h: &Harness<'_, App>| {
        let options: Vec<_> = h.query_all_by_role(egui::accesskit::Role::ListBoxOption).collect();
        let labels: Vec<String> = options.iter().filter(|n| n.is_focused()).filter_map(|n| n.accesskit_node().label()).collect();
        (options.len(), labels)
    };
    assert_eq!(chosen(&h), (3, vec!["Slide 2, 3 steps, now shown".to_owned()]));
    // Neither the audience's page nor the presentation moves until a slide is chosen; Escape and Tab
    // only put it away.
    for close in [egui::Key::Escape, egui::Key::Tab] {
        h.key_press(egui::Key::Home);
        settle(&mut h);
        assert_eq!((presentation(&mut h)["page"].as_u64(), chosen(&h).1), (Some(3), vec!["Slide 1".to_owned()]));
        h.key_press(close);
        settle(&mut h);
        assert!(has(&h, "Current slide, page 3 of 5") && presentation(&mut h)["overview"].is_null(), "{close:?}");
        assert!(h.ctx.memory(|m| m.focused()).is_none(), "{close:?} left the keyboard on a control");
        h.key_press(egui::Key::Tab);
        settle(&mut h);
    }
    h.key_press(egui::Key::End);
    h.key_press(egui::Key::ArrowLeft);
    h.key_press(egui::Key::Enter);
    settle(&mut h);
    assert!(has(&h, "Current slide, page 2 of 5"));
    // With the pointer.
    h.key_press(egui::Key::Tab);
    settle(&mut h);
    h.get_by_label("Slide 3").click();
    settle(&mut h);
    assert!(has(&h, "Current slide, page 5 of 5"));
    assert_eq!(execute(&mut h, "view.present.go_to", &json!({"page": 4}))["ok"], true);
    assert_eq!(presentation(&mut h)["page"], 4);
    assert_eq!(execute(&mut h, "view.present.go_to", &json!({"slide": 4}))["ok"], false);
}

#[test]
fn shift_tab_reaches_every_control_and_leaves_them_again() {
    let (mut h, _) = presented(two());
    let mut reached = Vec::new();
    for _ in 0..30 {
        h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::Tab);
        settle(&mut h);
        let label = h.query_all_by(|n| n.is_focused()).next().and_then(|n| n.accesskit_node().label());
        assert!(presentation(&mut h)["overview"].is_null());
        reached.extend(label);
    }
    for control in ["Leave Presentation", "Swap Screens", "Reset Timer", "Pause Timer", "Overview (Tab)", "Next", "Current slide, page 1 of 5"] {
        let times = reached.iter().filter(|l| *l == control).count();
        assert!(times >= 2, "{control} was reached {times} times: {reached:?}");
    }
}

#[test]
fn one_screen_has_no_overview() {
    let (mut h, _) = presented(vec![screen(0, 0, true)]);
    let said = execute(&mut h, "view.present.overview", &json!({}));
    assert!(said["error"].as_str().is_some_and(|e| e.contains("audience")), "{said}");
    h.key_press(egui::Key::Tab);
    settle(&mut h);
    assert!(has(&h, "Page 1 of 5") && h.query_all_by_role(egui::accesskit::Role::ListBoxOption).next().is_none());
}
