//! The AI Chat panel (issue #60, docs/ROADMAP.md AI5): the side panel's conversation with the
//! connected model, the messages above and the message being written at the bottom. A message is
//! about the selection when there is one (its chip above the message, removable; Edit with AI…
//! attaches it), else the open file or the whole project (a switch). The changes the model
//! proposes are suggested changes, each with Apply (one undoable edit) and Dismiss; the existing
//! requests (rewriting, reviewing, checking grammar, making LaTeX) are the panel's quick actions.
//! Everything goes through `ai.chat`, `ai.chat_clear`, `review.accept` and `review.reject`. The
//! conversation is kept for the session only, by the engine, never in the document.

use egui::{Align, Layout, RichText};
use serde_json::json;
use texcraft_engine::ai::{ChatReply, ChatScope, Proposal, Turn};
use texcraft_engine::project::ProjectPath;
use texcraft_engine::review::{Id, State};

use crate::ai::Kind;
use crate::theme::Tokens;
use crate::{App, widgets};

/// The panel's own state: the message being written and what it is about.
#[derive(Default)]
pub(crate) struct ChatView {
    pub(crate) draft: String,
    /// Without a selection: about the whole project rather than the open file.
    pub(crate) project: bool,
    /// The selection the next message is about, until removed.
    pub(crate) attached: Option<Attached>,
    /// The editor's selection last seen: a new one attaches itself, a removed one stays removed.
    seen: Option<Attached>,
    /// The message field takes the keyboard for this many more frames: a phone's drawer takes it
    /// away as it opens, then gives it to its first control.
    pub(crate) focus: u8,
}

/// A selection a message is about, in the file's characters (from 0).
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Attached {
    path: String,
    start: usize,
    end: usize,
    lines: (usize, usize),
}

/// The editor's selection, in the file's characters, if there is one.
fn selection(app: &App) -> Option<Attached> {
    app.editor.source.selected()?;
    let path = app.session.current()?.clone();
    let r = app.editor.source.doc.selection.primary();
    let (start, end) = (crate::suggest::to_source(app, &path, r.start()), crate::suggest::to_source(app, &path, r.end()));
    let text = app.session.project().text(&path).ok()?;
    let line = |at: usize| text.chars().take(at).filter(|c| *c == '\n').count() + 1;
    Some(Attached { path: path.as_str().to_owned(), start, end, lines: (line(start), line(end.saturating_sub(1).max(start))) })
}

/// `edit.ai_edit`: Edit with AI… opens the panel with the selection attached, the keyboard in the
/// message.
pub(crate) fn edit_with_ai(app: &mut App) {
    if let Err(why) = crate::ai::can_rewrite(app, Kind::Chat) {
        app.view.status = Some((why, true));
        return;
    }
    crate::editor::send_edits(app);
    let chosen = selection(app);
    app.ai.chat.seen.clone_from(&chosen);
    app.ai.chat.attached = chosen;
    app.ai.chat.focus = FOCUS_FRAMES;
    app.view.side = Some(crate::Side::Ask);
}

/// Whether the message is to take the keyboard (the panel opened to write one).
pub(crate) fn wants_focus(app: &App) -> bool {
    app.ai.chat.focus > 0
}

/// Frames the message asks for the keyboard after the panel opened to write one.
const FOCUS_FRAMES: u8 = 4;

/// "main.tex, lines 3–5".
fn place(path: &str, lines: (usize, usize)) -> String {
    if lines.0 == lines.1 {
        tl!("{file}, line {line}").replace("{file}", path).replace("{line}", &lines.0.to_string())
    } else {
        tl!("{file}, lines {from}–{to}").replace("{file}", path).replace("{from}", &lines.0.to_string()).replace("{to}", &lines.1.to_string())
    }
}

/// Sends the message written.
fn send(app: &mut App) {
    let message = app.ai.chat.draft.trim().to_owned();
    if message.is_empty() {
        return;
    }
    crate::editor::send_edits(app);
    let mut target = json!({"message": message});
    match &app.ai.chat.attached {
        Some(a) => {
            target["scope"] = json!("selection");
            target["path"] = json!(a.path);
            target["start"] = json!(a.start);
            target["end"] = json!(a.end);
        }
        None if app.ai.chat.project => target["scope"] = json!("project"),
        None => {
            target["scope"] = json!("file");
            if let Some(p) = app.session.current() {
                target["path"] = json!(p.as_str());
            }
        }
    }
    crate::ai::request(app, Kind::Chat, target, None);
}

/// After `ai.chat` started: the message is in the conversation, the field empties.
pub(crate) fn started(app: &mut App) {
    app.ai.chat.draft.clear();
    app.ai.chat.focus = FOCUS_FRAMES;
}

/// What the panel's controls asked for this frame.
#[derive(Default)]
struct Acts {
    send: bool,
    clear: bool,
    cancel: bool,
    detach: bool,
    run: Option<(&'static str, serde_json::Value)>,
    review: Option<(&'static str, String)>,
    goto: Option<(String, u32)>,
    settings: bool,
}

/// The AI Chat section of the side panel.
pub(crate) fn panel(app: &mut App, ui: &mut egui::Ui) {
    let t = app.tokens;
    let mut acts = Acts::default();
    ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), t.toolbar_height), Layout::left_to_right(Align::Center), |ui| {
        ui.add_space(t.unit * 2.0);
        widgets::section_title(ui, &t, tl!("AI Chat"));
        widgets::right_aligned(ui, "ai-chat-header", |ui| {
            let any = !app.session.ai_chat().is_empty();
            if widgets::icon_button(ui, &t, "plus", tl!("New Chat"), any).on_hover_text(tl!("Start a new conversation")).clicked() {
                acts.clear = true;
            }
        });
    });
    if !crate::ai::offered(app) {
        widgets::panel_empty(ui, &t, &crate::ai::not_offered(app), None);
        if ui.button(tl!("Open Settings")).clicked() {
            crate::ui_cmd::run_with(app, "app.settings", &json!({"tab": "ai"}));
        }
        return;
    }
    // The editor's selection: a new one is what the next message is about.
    let now = selection(app);
    if now != app.ai.chat.seen {
        if now.is_some() {
            app.ai.chat.attached.clone_from(&now);
        } else if app.ai.chat.seen.is_some() {
            app.ai.chat.attached = None;
        }
        app.ai.chat.seen = now;
    }
    let blocked = crate::ai::allowed(app, Kind::Chat).err();
    let busy = app.session.ai_busy();
    egui::Panel::bottom("ai-chat-composer").frame(egui::Frame::new().fill(t.frame).inner_margin(egui::Margin::same(8))).show(ui, |ui| {
        composer(app, ui, &t, blocked.as_deref(), busy, &mut acts);
    });
    egui::CentralPanel::default().frame(egui::Frame::new().fill(t.frame).inner_margin(egui::Margin::symmetric(8, 0))).show(ui, |ui| {
        conversation(app, ui, &t, &mut acts);
    });
    act(app, acts);
}

fn act(app: &mut App, acts: Acts) {
    if acts.clear {
        app.run("ai.chat_clear", json!({}));
        app.view.status = Some((tl!("A new conversation: the last one is gone.").to_owned(), false));
    }
    if acts.cancel {
        app.run("ai.cancel", json!({}));
    }
    if acts.detach {
        app.ai.chat.attached = None;
        app.ai.chat.focus = FOCUS_FRAMES;
    }
    if acts.settings {
        crate::ui_cmd::run_with(app, "app.settings", &json!({"tab": "ai"}));
    }
    if let Some((id, params)) = acts.run {
        crate::ui_cmd::run_with(app, id, &params);
    }
    if let Some((command, id)) = acts.review
        && app.run(command, json!({"id": id})).is_some()
    {
        let said = if command == "review.accept" { tl!("Applied: Undo takes it out.") } else { tl!("Dismissed: the text is as it was.") };
        app.view.status = Some((said.to_owned(), false));
    }
    if let Some((path, line)) = acts.goto
        && let Ok(p) = ProjectPath::new(&path)
        && app.run("file.open", json!({"path": path})).is_some()
    {
        app.view.goto = Some((p, line));
    }
    if acts.send {
        send(app);
    }
}

/// The quick actions, what the message is about, and the message.
fn composer(app: &mut App, ui: &mut egui::Ui, t: &Tokens, blocked: Option<&str>, busy: bool, acts: &mut Acts) {
    if let Some(why) = blocked {
        ui.horizontal_wrapped(|ui| {
            let said = ui.add(egui::Label::new(RichText::new(why).font(t.small()).color(t.warning)).wrap());
            crate::status::announce(ui, &said, why);
            if widgets::text_button(ui, t, tl!("AI Settings…"), true).clicked() {
                acts.settings = true;
            }
        });
    }
    quick_actions(app, ui, t, acts);
    ui.add_space(t.unit);
    // What the message is about.
    ui.horizontal_wrapped(|ui| match &app.ai.chat.attached {
        Some(a) => {
            let said = tl!("This selection: {place}").replace("{place}", &place(&a.path, a.lines));
            egui::Frame::new().fill(t.accent_soft).corner_radius(t.corner()).inner_margin(egui::Margin::symmetric(6, 2)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&said).font(t.small()).color(t.text));
                    let remove = widgets::icon_button(ui, t, "x", tl!("Remove the selection from the message"), true);
                    if remove.clicked() {
                        acts.detach = true;
                    }
                });
            });
        }
        None => {
            let file = app.session.current().map(|p| p.as_str().to_owned());
            let this_file = match &file {
                Some(f) => tl!("This file ({file})").replace("{file}", f),
                None => tl!("This file").to_owned(),
            };
            let form = &mut app.ai.chat;
            ui.selectable_value(&mut form.project, false, RichText::new(this_file).font(t.small()));
            ui.selectable_value(&mut form.project, true, RichText::new(tl!("Whole project")).font(t.small()));
        }
    });
    ui.add_space(t.unit);
    let id = egui::Id::unique("texcraft-ai-chat-message");
    // Enter sends, Shift+Enter starts a new line (Ctrl+Enter sends too, as in a comment).
    let mut send = false;
    if ui.memory(|m| m.has_focus(id)) {
        // Not `consume_key`: it matches Shift+Enter too.
        send = ui.input_mut(|i| {
            let enter = i.events.iter().position(
                |e| matches!(e, egui::Event::Key { key: egui::Key::Enter, pressed: true, modifiers, .. } if !modifiers.shift && !modifiers.alt),
            );
            enter.map(|at| i.events.remove(at)).is_some()
        });
    }
    let form = &mut app.ai.chat;
    let edit = egui::TextEdit::multiline(&mut form.draft)
        .id(id)
        .hint_text(tl!("Ask about the document, or ask for a change"))
        .char_limit(texcraft_engine::ai::MAX_MESSAGE_CHARS)
        .desired_rows(2)
        .desired_width(f32::INFINITY)
        .margin(egui::vec2(8.0, 6.0));
    let edit = ui.add(edit);
    let _ = edit.clone().accessible_name(tl!("Message to the model"));
    if form.focus > 0 {
        edit.request_focus();
        form.focus -= 1;
        ui.ctx().request_repaint();
    }
    let ready = !form.draft.trim().is_empty() && !busy && blocked.is_none();
    ui.add(egui::Label::new(RichText::new(tl!("Enter sends; Shift+Enter starts a new line.")).font(t.small()).color(t.text_muted)).wrap());
    // What is sent, and to whom (AI1): the request log is in Settings › AI.
    if let Some((to, model)) = app.session.ai_destination() {
        ui.horizontal_wrapped(|ui| {
            let said = tl!("Messages go to {destination} ({model}).").replace("{destination}", &to).replace("{model}", &model);
            ui.label(RichText::new(said).font(t.small()).color(t.text_muted));
            if ui.link(RichText::new(tl!("Show What Was Sent")).font(t.small())).clicked() {
                acts.settings = true;
            }
        });
    }
    ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 34.0), Layout::right_to_left(Align::Center), |ui| {
        let r = crate::dialogs::primary(ui, t, tl!("Send"), ready, false);
        let r = match (blocked, busy) {
            (Some(why), _) => r.on_disabled_hover_text(why),
            (None, true) => r.on_disabled_hover_text(tl!("The model is still answering the last request.")),
            _ => r,
        };
        if r.clicked() {
            send = true;
        }
    });
    acts.send = send && ready;
    if send && !ready && busy {
        app.view.status = Some((tl!("The model is still answering the last request: wait for it or cancel it.").to_owned(), true));
    }
}

/// The existing requests, one click each: on the selection, the rewrites; at the caret, a review,
/// a grammar check, and Make with AI….
fn quick_actions(app: &App, ui: &mut egui::Ui, t: &Tokens, acts: &mut Acts) {
    let mut shown: Vec<(&'static str, &str, serde_json::Value)> = Vec::new();
    if app.ai.chat.attached.is_some() {
        for (how, label) in crate::ai::REWRITES {
            shown.push(("edit.rewrite", crate::i18n::t(label), json!({"how": how})));
        }
    }
    shown.push(("edit.ai_review", tl!("Review This Section"), json!({})));
    shown.push(("edit.ai_grammar", tl!("Check Grammar"), json!({})));
    shown.push(("edit.ai_make", tl!("Make with AI…"), json!({})));
    let group = egui::UiBuilder::new().accessibility_role(egui::accesskit::Role::Toolbar).accessibility_label(tl!("Quick actions"));
    ui.scope_builder(group, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(t.unit, t.unit);
            for (id, label, params) in shown {
                let enabled = crate::ui_cmd::enabled(app, id);
                let r = ui.add_enabled(enabled.is_ok(), egui::Button::new(RichText::new(label).font(t.small())).small().corner_radius(t.corner()));
                let r = match &enabled {
                    Err(why) => r.on_disabled_hover_text(crate::i18n::msg(why)),
                    Ok(()) => r,
                };
                if r.clicked() {
                    acts.run = Some((id, params));
                }
            }
        });
    });
}

/// The messages and their answers, the newest at the bottom.
fn conversation(app: &mut App, ui: &mut egui::Ui, t: &Tokens, acts: &mut Acts) {
    let turns: Vec<Turn> = app.session.ai_chat().to_vec();
    if turns.is_empty() {
        widgets::panel_empty(
            ui,
            t,
            tl!("No messages yet"),
            Some(tl!(
                "Ask about the document, or ask for a change: the model proposes each change as a suggestion you apply or dismiss. Select text first to ask about it."
            )),
        );
        return;
    }
    // The newest answer is a live region: read out when it arrives, away from the keyboard.
    let last = turns.len().saturating_sub(1);
    egui::ScrollArea::vertical().auto_shrink([false, false]).stick_to_bottom(true).show(ui, |ui| {
        ui.add_space(t.unit * 2.0);
        for (i, turn) in turns.iter().enumerate() {
            ui.push_id(i, |ui| show_turn(app, ui, t, turn, i == last, acts));
            ui.add_space(t.unit * 3.0);
        }
    });
}

fn about(turn: &Turn) -> String {
    let a = &turn.about;
    match turn.scope {
        ChatScope::Selection => {
            let lines = a["lines"].as_array().map(|l| (l.first().and_then(|v| v.as_u64()), l.get(1).and_then(|v| v.as_u64())));
            let lines = lines.and_then(|(f, l)| f.zip(l)).map_or((1, 1), |(f, l)| (f as usize, l as usize));
            tl!("About {place}").replace("{place}", &place(a["path"].as_str().unwrap_or_default(), lines))
        }
        ChatScope::File => tl!("About {file}").replace("{file}", a["path"].as_str().unwrap_or_default()),
        ChatScope::Project => tl!("About the whole project").to_owned(),
    }
}

fn show_turn(app: &App, ui: &mut egui::Ui, t: &Tokens, turn: &Turn, announce: bool, acts: &mut Acts) {
    // The person's message.
    ui.label(RichText::new(format!("{} · {}", tl!("You"), about(turn))).font(t.small()).color(t.text_muted));
    egui::Frame::new().fill(t.surface).stroke(t.hairline()).corner_radius(t.corner()).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.add(egui::Label::new(RichText::new(&turn.message).color(t.text)).wrap().selectable(true));
    });
    ui.add_space(t.unit);
    match &turn.reply {
        ChatReply::Running => {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(14.0));
                ui.label(RichText::new(tl!("The model is answering…")).font(t.small()).color(t.text_muted));
                if widgets::text_button(ui, t, tl!("Cancel"), true).clicked() {
                    acts.cancel = true;
                }
            });
        }
        ChatReply::Done { text, links, model, proposals, dropped } => {
            ui.label(RichText::new(tl!("AI ({model})").replace("{model}", model)).font(t.small()).color(t.text_muted));
            egui::Frame::new().fill(t.accent_soft).corner_radius(t.corner()).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let shown = if text.is_empty() && !proposals.is_empty() { tl!("Here are the changes.") } else { text.as_str() };
                let r = crate::ai_ask::linked(ui, t, shown, links, &mut acts.goto);
                if announce {
                    let mut said = shown.to_owned();
                    if !proposals.is_empty() {
                        let n = crate::i18n::trn(proposals.len(), "{n} change proposed.", "{n} changes proposed.");
                        said = format!("{said} {}", n.replace("{n}", &proposals.len().to_string()));
                    }
                    crate::status::announce(ui, &r, &said);
                }
                for (i, p) in proposals.iter().enumerate() {
                    ui.push_id(("proposal", i), |ui| proposal(app, ui, t, p, acts));
                }
                for why in dropped {
                    ui.add(egui::Label::new(RichText::new(crate::i18n::msg(why)).font(t.small()).color(t.text_muted)).wrap());
                }
            });
        }
        ChatReply::Failed(e) => {
            let said = tl!("No answer: {error}").replace("{error}", &crate::i18n::msg(e));
            let r = ui.add(egui::Label::new(RichText::new(&said).font(t.small()).color(t.error)).wrap());
            if announce {
                crate::status::announce(ui, &r, &said);
            }
        }
        ChatReply::Cancelled => {
            ui.label(RichText::new(tl!("Cancelled.")).font(t.small()).color(t.text_muted));
        }
    }
}

/// A proposed change: where, the text it replaces and its replacement, Apply and Dismiss while it
/// is open, else what became of it.
fn proposal(app: &App, ui: &mut egui::Ui, t: &Tokens, p: &Proposal, acts: &mut Acts) {
    ui.add_space(t.unit * 2.0);
    egui::Frame::new().fill(t.surface).stroke(t.hairline()).corner_radius(t.corner()).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(tl!("Proposed change in {file}").replace("{file}", &p.path)).font(t.strong()).color(t.text));
        let code = |ui: &mut egui::Ui, label: &str, text: &str, old: bool| {
            ui.label(RichText::new(label).font(t.small()).color(t.text_muted));
            let mut rich = RichText::new(text).font(t.code_font()).color(t.text);
            if old {
                rich = rich.strikethrough();
            }
            ui.add(egui::Label::new(rich).wrap().selectable(true));
        };
        code(ui, tl!("Replaces"), &p.old, true);
        code(ui, tl!("With"), &p.new, false);
        let thread = Id::parse(&p.suggestion).and_then(|id| app.session.review().get(id));
        match thread.map(|th| (th.state.clone(), th.can_accept())) {
            Some((State::Open, can)) => {
                ui.horizontal(|ui| {
                    let apply = crate::dialogs::primary(ui, t, tl!("Apply"), can, false)
                        .on_hover_text(tl!("Make this change in the file (one undoable edit)"))
                        .on_disabled_hover_text(tl!("The text changed since: this change no longer fits it."));
                    let name = tl!("Apply: proposed change in {file}").replace("{file}", &p.path);
                    apply.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, can, &name));
                    if apply.clicked() {
                        acts.review = Some(("review.accept", p.suggestion.clone()));
                    }
                    let dismiss = crate::dialogs::secondary(ui, tl!("Dismiss"), true).on_hover_text(tl!("Leave the text as it is"));
                    let name = tl!("Dismiss: proposed change in {file}").replace("{file}", &p.path);
                    dismiss.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
                    if dismiss.clicked() {
                        acts.review = Some(("review.reject", p.suggestion.clone()));
                    }
                });
            }
            Some((State::Accepted { .. }, _)) => {
                ui.label(RichText::new(tl!("Applied: Undo takes it out.")).font(t.small()).color(t.text));
            }
            Some((State::Rejected { .. } | State::Resolved { .. }, _)) => {
                ui.label(RichText::new(tl!("Dismissed: the text is as it was.")).font(t.small()).color(t.text_muted));
            }
            None => {
                ui.label(RichText::new(tl!("This suggested change is gone from the Review panel.")).font(t.small()).color(t.text_muted));
            }
        }
    });
}
