//! Reviewing with AI (docs/ROADMAP.md, AI5): Review This Section (`edit.ai_review`, in the Edit
//! menu and the AI Chat panel's quick actions) sends the section at the caret, and the remarks
//! arrive as comments, through `ai.review`; and an answer's `path:line` places drawn as links, for
//! the AI Chat panel ([`crate::ai_chat`], which took the place of the Ask panel, issue #60).

use egui::RichText;
use serde_json::json;
use texcraft_engine::ai::Link;

use crate::App;
use crate::ai::Kind;
use crate::theme::Tokens;

/// Why the section at the caret cannot be reviewed now, if it cannot.
pub(crate) fn can_review(app: &App) -> Result<(), String> {
    crate::ai_make::can_make(app, Kind::Review)
}

/// `edit.ai_review`: sends the section at the caret for review.
pub(crate) fn review(app: &mut App) {
    if let Err(why) = can_review(app) {
        app.view.status = Some((why, true));
        return;
    }
    crate::editor::send_edits(app);
    let Some(path) = app.session.current().cloned() else { return };
    let at = crate::suggest::to_source(app, &path, app.editor.source.caret());
    let Ok(text) = app.session.project().text(&path) else { return };
    let (start, end) = texcraft_engine::ai::section_at(text, at);
    crate::ai::request(app, Kind::Review, json!({"path": path.as_str(), "start": start, "end": end}), None);
}

/// `answer` with its links as links; the response of the whole.
pub(crate) fn linked(ui: &mut egui::Ui, t: &Tokens, answer: &str, links: &[Link], goto: &mut Option<(String, u32)>) -> egui::Response {
    let chars: Vec<char> = answer.chars().collect();
    let part = |a: usize, b: usize| chars.get(a..b).unwrap_or_default().iter().collect::<String>();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let mut at = 0;
        for l in links {
            if l.start > at {
                ui.add(egui::Label::new(RichText::new(part(at, l.start)).color(t.text)).selectable(true));
            }
            let text = part(l.start, l.end);
            let r = ui.link(&text).on_hover_text(tl!("Go to this line"));
            if r.clicked() {
                *goto = Some((l.path.clone(), l.line));
            }
            at = l.end;
        }
        if at < chars.len() {
            ui.add(egui::Label::new(RichText::new(part(at, chars.len())).color(t.text)).selectable(true));
        }
    })
    .response
}
