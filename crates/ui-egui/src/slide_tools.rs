//! What the presenter points at on a slide: the laser pointer, a red dot in the place of the
//! mouse's cursor. It is seen in every window that shows the slide, at the same place on it,
//! whatever their sizes: places are kept as fractions of the slide.

use std::sync::{Arc, Mutex, PoisonError};

use egui::{Rect, Stroke, ViewportId, vec2};
use serde_json::{Value, json};

use crate::App;
use crate::theme::Tokens;

/// The pointer's radius, of the slide's width, and the least it is, in points.
const DOT: f32 = 0.007;
const DOT_LEAST: f32 = 4.0;

/// A place on the slide, from 0 to 1 across and down.
pub(crate) type Place = [f32; 2];

/// What the mouse does on the slide. One at a time.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Tool {
    /// What it always does.
    #[default]
    None,
    Pointer,
}

/// Who put the pointer where it is: the mouse over the slide of a window, or a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hand {
    Mouse(ViewportId, egui::Id),
    Command,
}

/// The tools' state, shared by the presentation's windows.
#[derive(Default)]
pub(crate) struct Tools {
    tool: Tool,
    pointer: Option<(Place, Hand)>,
    /// The windows that show the slide.
    windows: Vec<ViewportId>,
}

pub(crate) type Shared = Arc<Mutex<Tools>>;

pub(crate) fn lock(tools: &Shared) -> std::sync::MutexGuard<'_, Tools> {
    tools.lock().unwrap_or_else(PoisonError::into_inner)
}

fn place_on(slide: Rect, at: egui::Pos2) -> Place {
    let at = slide.clamp(at) - slide.min;
    [at.x / slide.width().max(1.0), at.y / slide.height().max(1.0)]
}

fn on_slide(slide: Rect, [x, y]: Place) -> egui::Pos2 {
    slide.min + vec2(x * slide.width(), y * slide.height())
}

impl Tools {
    pub fn tool(&self) -> Tool {
        self.tool
    }

    pub fn choose(&mut self, tool: Tool) {
        self.tool = tool;
        self.pointer = None;
    }

    /// The slide is no longer drawn where the mouse was over it.
    pub fn leave(&mut self) {
        self.pointer = None;
    }

    /// Draws every window that shows the slide again.
    fn repaint(&self, ctx: &egui::Context) {
        for window in &self.windows {
            ctx.request_repaint_of(*window);
        }
    }

    /// The tool in use on the slide drawn at `slide`, over all that is on it.
    pub fn show(&mut self, ui: &egui::Ui, t: &Tokens, slide: Rect) {
        let window = ui.ctx().viewport_id();
        if !self.windows.contains(&window) {
            self.windows.push(window);
        }
        if self.tool == Tool::Pointer {
            self.point(ui, t, slide);
        }
    }

    fn point(&mut self, ui: &egui::Ui, t: &Tokens, slide: Rect) {
        let hand = Hand::Mouse(ui.ctx().viewport_id(), ui.scope_id());
        let ours = self.pointer.is_some_and(|(_, by)| by == hand);
        let (at, moves) = ui.input(|i| (i.pointer.latest_pos(), i.pointer.delta() != egui::Vec2::ZERO));
        let over = at.filter(|at| slide.contains(*at) && ui.ctx().layer_id_at(*at).is_none_or(|l| l == ui.layer_id()));
        // A mouse that rests over a slide does not take the pointer from the one that moves it.
        let now = match over {
            Some(at) if ours || moves || self.pointer.is_none() => Some((place_on(slide, at), hand)),
            None if ours => None,
            _ => self.pointer,
        };
        if now != self.pointer {
            self.pointer = now;
            self.repaint(ui.ctx());
        }
        if over.is_some() && self.pointer.is_some_and(|(_, by)| by == hand) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::None);
        }
        if let Some((place, _)) = self.pointer {
            // Light around it, for a dark or a red slide, and a dark line around that, for a light one.
            let (at, radius) = (on_slide(slide, place), (DOT * slide.width()).max(DOT_LEAST));
            let painter = ui.painter().with_clip_rect(slide);
            painter.circle_filled(at, radius * 1.45, t.laser_edge);
            painter.circle_stroke(at, radius * 1.45, Stroke::new(1.0, t.page_mark));
            painter.circle_filled(at, radius, t.laser);
        }
    }
}

fn place(params: &Value) -> Option<Place> {
    let number = |key: &str| params.get(key).and_then(Value::as_f64).map(|v| v.clamp(0.0, 1.0) as f32);
    Some([number("x")?, number("y")?])
}

/// `view.present.pointer` (`{on}`, or switched; `{x, y}` puts it there, from 0 to 1 across and down
/// the slide).
pub(crate) fn command(app: &mut App, params: &Value) {
    let on = params.get("on").and_then(Value::as_bool);
    let mut tools = lock(&app.pdf.tools);
    let at = place(params);
    let on = on.unwrap_or(at.is_some() || tools.tool != Tool::Pointer);
    if on != (tools.tool == Tool::Pointer) {
        tools.choose(if on { Tool::Pointer } else { Tool::None });
    }
    if let Some(at) = at.filter(|_| on) {
        tools.pointer = Some((at, Hand::Command));
    }
    drop(tools);
    say(app);
}

/// With one screen there are no buttons to see the tool by: it is said on the slide, for a moment.
fn say(app: &mut App) {
    if app.presenter.on_two_screens() {
        return;
    }
    let text = match lock(&app.pdf.tools).tool {
        Tool::Pointer => tl!("Laser pointer on: L puts it away."),
        Tool::None => tl!("The pointer and the marker are put away."),
    };
    app.presenter.say(text.to_owned());
}

/// Puts away the tool in use. Whether there was one.
pub(crate) fn put_away(app: &mut App) -> bool {
    let used = lock(&app.pdf.tools).tool != Tool::None;
    if used {
        lock(&app.pdf.tools).choose(Tool::None);
        say(app);
    }
    used
}

/// For `ui.inspect`.
pub(crate) fn inspect(app: &App) -> Value {
    let tools = lock(&app.pdf.tools);
    let tool = match tools.tool {
        Tool::None => None,
        Tool::Pointer => Some("pointer"),
    };
    json!({"tool": tool, "pointer": tools.pointer.map(|(at, _)| at)})
}

#[cfg(test)]
mod tests {
    use egui::pos2;

    use super::*;

    #[test]
    fn a_place_is_the_same_on_a_slide_of_any_size() {
        let small = Rect::from_min_size(pos2(10.0, 20.0), vec2(160.0, 90.0));
        let large = Rect::from_min_size(pos2(0.0, 0.0), vec2(1920.0, 1080.0));
        let place = place_on(small, pos2(50.0, 65.0));
        assert_eq!(on_slide(large, place), pos2(480.0, 540.0));
        assert_eq!(place_on(small, pos2(-500.0, 5000.0)), [0.0, 1.0], "a stroke leaves the slide");
    }
}
