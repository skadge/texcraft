//! Issue #60 in the window: the text's context menu offers Make with AI… without a selection and
//! Edit with AI… on one; Edit with AI… opens the AI Chat panel with the selection attached; a
//! message sent from the keyboard (Enter) is answered in the panel and announced; a change the
//! model proposes applies as one undoable edit or is dismissed; the quick actions send their
//! request; the switches refuse as before. A fake model answers; nothing reaches a network.

use std::sync::{Arc, Mutex};

use craft_ai::{AiError, GenOpts, Provider, ProviderInfo};
use egui::accesskit::{Live, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use texcraft_engine::Session;
use texcraft_engine::ai::Target;
use texcraft_engine::project::ProjectPath;
use texcraft_ui_egui::prefs::{Identity, Prefs};
use texcraft_ui_egui::{App, ui_cmd};

use crate::ai::settle;

const DOC: &str = "\\documentclass{article}\n\\begin{document}\n\\section{Results}\nThe values grow fast.\nWe stop here.\n\\end{document}\n";

/// A model that answers each prompt with `reply`, and keeps the prompts.
struct Answers(String, Arc<Mutex<Vec<String>>>);

impl Provider for Answers {
    fn name(&self) -> String {
        "fake".into()
    }
    fn complete(&mut self, prompt: &str, _: &GenOpts) -> Result<String, AiError> {
        if let Ok(mut p) = self.1.lock() {
            p.push(prompt.to_owned());
        }
        Ok(self.0.clone())
    }
    fn test(&mut self) -> Result<ProviderInfo, AiError> {
        Ok(ProviderInfo { label: "fake".into(), models: vec!["small".into()] })
    }
    fn is_local(&self) -> bool {
        false
    }
}

type Sent = Arc<Mutex<Vec<String>>>;

/// The editor on [`DOC`], connected to a model that answers `reply`, with a name for the review.
fn window(reply: &str) -> Result<(Harness<'static, App>, Sent), String> {
    let sent: Sent = Arc::default();
    let mut s = Session::with_backend(Box::new(texcraft_compile::Unavailable("tests".into())));
    let (reply, kept) = (reply.to_owned(), sent.clone());
    s.set_ai_connect(Arc::new(move |_: &Target| Ok(Box::new(Answers(reply.clone(), kept.clone())) as Box<dyn Provider>)));
    s.execute("file.write", &json!({"path": "main.tex", "text": DOC}))?;
    s.execute("ai.connect", &json!({"endpoint": "https://api.example.com/v1", "token": "sk-chat-test", "model": "small"}))?;
    let prefs = Prefs {
        auto_compile: false,
        layout: "editor".to_owned(),
        ai: s.ai_saved().0.clone(),
        identity: Some(Identity::new("Ada")?),
        ..Prefs::default()
    };
    let h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1500.0, 900.0))
        .with_max_steps(60)
        .build_ui_state(|ui, app: &mut App| app.frame(ui), App::with_prefs(s, prefs));
    Ok((h, sent))
}

fn sent(s: &Sent) -> Vec<String> {
    s.lock().map(|p| p.clone()).unwrap_or_default()
}

fn main_text(h: &Harness<'_, App>) -> String {
    ProjectPath::new("main.tex").ok().and_then(|p| h.state().session().project().text(&p).ok().map(str::to_owned)).unwrap_or_default()
}

fn inspect(h: &mut Harness<'_, App>) -> serde_json::Value {
    h.state_mut().control("ui.inspect", &json!({}))["result"].clone()
}

/// The caret on line 4 ("The values grow fast."), its words selected with Shift+End.
fn select_line_4(h: &mut Harness<'_, App>) {
    h.run();
    h.get_by_label("main.tex source").focus();
    h.run();
    for _ in 0..3 {
        h.key_press(egui::Key::ArrowDown);
    }
    h.key_press(egui::Key::Home);
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::End);
    h.run();
}

fn context_menu(h: &mut Harness<'_, App>) {
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::F10);
    h.run();
    h.run();
}

#[test]
fn the_context_menu_offers_make_with_ai_without_a_selection_and_edit_with_ai_on_one() -> Result<(), String> {
    let (mut h, _) = window("NONE")?;
    h.run();
    h.get_by_label("main.tex source").focus();
    h.run();
    context_menu(&mut h);
    assert!(h.query_by_label("Make with AI…").is_some(), "no Make with AI… without a selection");
    assert!(h.query_by_label("Edit with AI…").is_none(), "Edit with AI… without a selection");
    h.key_press(egui::Key::Escape);
    h.run();
    select_line_4(&mut h);
    context_menu(&mut h);
    assert!(h.query_by_label("Edit with AI…").is_some(), "no Edit with AI… on a selection");
    assert!(h.query_by_label("Rewrite with AI").is_none(), "the context menu still has the Rewrite with AI submenu");
    assert!(h.query_by_label("Make with AI…").is_none(), "Make with AI… on a selection");
    Ok(())
}

/// Edit with AI… opens the panel with the selection's chip and the keyboard in the message; Enter
/// sends it with the selection, the answer shows and is announced; Shift+Enter is a new line.
#[test]
fn edit_with_ai_attaches_the_selection_and_enter_sends_the_message() -> Result<(), String> {
    let (mut h, prompts) = window("It says the values increase quickly.")?;
    select_line_4(&mut h);
    context_menu(&mut h);
    h.get_by_label("Edit with AI…").click();
    h.run();
    h.run();
    assert_eq!(inspect(&mut h)["side"], "ask", "the AI Chat panel did not open");
    assert!(h.query_by_label_contains("This selection: main.tex, line 4").is_some(), "no chip for the selection");
    let message = h.get_by_label("Message to the model");
    assert!(message.is_focused(), "the keyboard is not in the message");
    message.type_text("What does this say?");
    h.run();
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::Enter);
    h.run();
    h.get_by_label("Message to the model").type_text("Briefly.");
    h.run();
    assert!(sent(&prompts).is_empty(), "Shift+Enter sent the message");
    h.key_press(egui::Key::Enter);
    h.run();
    assert!(settle(&mut h), "no answer");
    h.run();
    let p = sent(&prompts);
    assert_eq!(p.len(), 1);
    assert!(p[0].contains("What does this say?\nBriefly."), "the message with its new line was not sent: {}", p[0]);
    assert!(p[0].contains("<<<SELECTION\nThe values grow fast.\nSELECTION>>>"), "the selection was not sent: {}", p[0]);
    let announced = h.query_all_by_label_contains("the values increase quickly").any(|n| n.accesskit_node().live() != Live::Off);
    assert!(announced, "the answer is not announced");
    assert!(h.get_by_label("Message to the model").is_focused(), "the keyboard left the message");
    // The next message carries the conversation.
    h.get_by_label("Message to the model").type_text("And then?");
    h.key_press(egui::Key::Enter);
    h.run();
    assert!(settle(&mut h), "no second answer");
    let p = sent(&prompts);
    assert!(p.get(1).is_some_and(|p| p.contains("<<<CONVERSATION") && p.contains("What does this say?")), "the conversation was not sent");
    Ok(())
}

const CHANGE: &str = "A shorter sentence:\n\n<<<CHANGE main.tex\nThe values grow fast.\n=====\nValues grow.\nCHANGE>>>\n";

/// Sends `message` about the open file from the panel.
fn ask(h: &mut Harness<'_, App>, message: &str) {
    ui_cmd::run(h.state_mut(), "view.side.ask");
    h.run();
    h.get_by_label("Message to the model").click();
    h.run();
    h.get_by_label("Message to the model").type_text(message);
    h.run();
    h.get_by_role_and_label(Role::Button, "Send").click();
    h.run();
}

#[test]
fn a_proposed_change_applies_as_one_undoable_edit() -> Result<(), String> {
    let (mut h, _) = window(CHANGE)?;
    ask(&mut h, "Shorten the second sentence.");
    assert!(settle(&mut h), "no answer");
    h.run();
    assert_eq!(main_text(&h), DOC, "the change was made before it was applied");
    assert!(h.query_by_label_contains("Proposed change in main.tex").is_some(), "the change is not shown");
    h.get_by_label("Apply: proposed change in main.tex").click();
    h.run();
    assert!(main_text(&h).contains("Values grow.\n") && !main_text(&h).contains("grow fast"), "Apply did not make it: {}", main_text(&h));
    assert!(h.query_all_by_label_contains("Applied").count() > 0, "the panel does not say it was applied");
    ui_cmd::run(h.state_mut(), "edit.undo");
    h.run();
    assert_eq!(main_text(&h), DOC, "Undo did not take it out");
    Ok(())
}

#[test]
fn dismissing_a_proposed_change_leaves_the_text() -> Result<(), String> {
    let (mut h, _) = window(CHANGE)?;
    ask(&mut h, "Shorten the second sentence.");
    assert!(settle(&mut h), "no answer");
    h.run();
    h.get_by_label("Dismiss: proposed change in main.tex").click();
    h.run();
    assert_eq!(main_text(&h), DOC, "Dismiss changed the text");
    assert!(h.query_all_by_label_contains("Dismissed").count() > 0, "the panel does not say it was dismissed");
    let open = h.state_mut().control("engine.execute", &json!({"command": "review.list", "params": {"kind": "suggestion"}}));
    assert_eq!(open["result"]["openSuggestions"], 0, "the suggestion is still open");
    Ok(())
}

/// A quick action on the selection sends its own request (a rewrite), not a chat message.
#[test]
fn a_quick_action_sends_its_request() -> Result<(), String> {
    let (mut h, prompts) = window("<<<TEXT\nValues grow.\nTEXT>>>")?;
    select_line_4(&mut h);
    ui_cmd::run(h.state_mut(), "edit.ai_edit");
    h.run();
    h.run();
    h.get_by_label("Quick Actions").click();
    h.run();
    h.get_by_role_and_label(Role::Button, "Shorter").click();
    h.run();
    assert!(settle(&mut h), "the rewrite did not end");
    let p = sent(&prompts);
    assert_eq!(p.len(), 1);
    assert!(p[0].contains("Make it shorter") && p[0].contains("<<<PASSAGE\nThe values grow fast."), "not the rewrite's prompt: {}", p[0]);
    Ok(())
}

/// Chat switched off in Settings › AI: the panel says so and Send is off, with the reason.
#[test]
fn chat_switched_off_refuses_and_says_where_to_switch_it_on() -> Result<(), String> {
    let (mut h, prompts) = window("NONE")?;
    h.state_mut().control("engine.execute", &json!({"command": "ai.switch", "params": {"request": "chat", "on": false}}));
    ui_cmd::run(h.state_mut(), "view.side.ask");
    h.run();
    h.get_by_label("Message to the model").click();
    h.get_by_label("Message to the model").type_text("Hello");
    h.run();
    assert!(h.query_by_label_contains("Chat is switched off").is_some(), "the panel does not say why");
    assert!(h.get_by_role_and_label(Role::Button, "Send").accesskit_node().is_disabled(), "Send is on");
    h.key_press(egui::Key::Enter);
    h.run();
    assert!(sent(&prompts).is_empty(), "a kind switched off was sent");
    Ok(())
}

/// Make with AI… makes text, chosen first.
#[test]
fn make_with_ai_offers_text_first() -> Result<(), String> {
    let (mut h, _) = window("NONE")?;
    h.run();
    ui_cmd::run(h.state_mut(), "edit.ai_make");
    h.run();
    let text = h.get_by_role_and_label(Role::RadioButton, "Text");
    assert!(
        text.accesskit_node().is_selected().unwrap_or(false) || text.accesskit_node().toggled().is_some_and(|t| t == egui::accesskit::Toggled::True),
        "Text is not chosen"
    );
    let table = h.get_by_role_and_label(Role::RadioButton, "Table");
    assert!(text.rect().left() < table.rect().left() || text.rect().top() < table.rect().top(), "Text is not first");
    Ok(())
}

/// On a phone the panel is a drawer that gives the keyboard to its first control as it opens:
/// Edit with AI… still leaves it in the message.
#[test]
fn on_a_phone_edit_with_ai_leaves_the_keyboard_in_the_message() -> Result<(), String> {
    let (mut h, _) = window("NONE")?;
    h.set_size(egui::vec2(390.0, 800.0));
    select_line_4(&mut h);
    ui_cmd::run(h.state_mut(), "edit.ai_edit");
    for _ in 0..6 {
        h.step();
    }
    h.run();
    assert!(h.get_by_label("Message to the model").is_focused(), "the drawer took the keyboard away from the message");
    Ok(())
}
