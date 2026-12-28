//! What the presenter points at and draws on a slide: the laser pointer, a red dot in the place of
//! the mouse's cursor, and the drawing marker. Both are seen in every window that shows the slide,
//! at the same place on it, whatever their sizes: places are kept as fractions of the slide.
//!
//! - **Drawings** belong to their slide, all its steps: what is circled stays circled when the next
//!   step appears, and is there again when the slide comes back. They last until the presentation
//!   ends, and are written nowhere.
//! - **With the marker in hand** the mouse draws, over links and videos too; the keys still turn the
//!   slides.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use egui::{Rect, Stroke, ViewportId, vec2};
use serde_json::{Value, json};

use crate::App;
use crate::theme::Tokens;

/// The pointer's radius, of the slide's width, and the least it is, in points.
const DOT: f32 = 0.007;
const DOT_LEAST: f32 = 4.0;

/// How wide the marker draws, thin and thick, of the slide's width.
const WIDTHS: [f32; 2] = [0.003, 0.009];
/// The least distance between two points of a stroke, of the slide's width.
const STEP: f32 = 0.0008;
/// The most points drawn on a slide: past it the marker is dry, until some are taken away.
const MAX_POINTS: usize = 100_000;

/// The marker's colours, by their names for commands, as [`Tokens::markers`] has them.
const COLORS: [&str; 4] = ["red", "blue", "green", "yellow"];

/// A place on the slide, from 0 to 1 across and down.
pub(crate) type Place = [f32; 2];

/// What the mouse does on the slide. One at a time.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Tool {
    /// What it always does.
    #[default]
    None,
    Pointer,
    Marker,
}

/// Who put the pointer where it is: the mouse over the slide of a window, or a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hand {
    Mouse(ViewportId, egui::Id),
    Command,
}

/// A line drawn on a slide.
#[derive(Debug, Clone, Default, PartialEq)]
struct Drawn {
    /// Of [`COLORS`], and of [`WIDTHS`].
    color: usize,
    width: usize,
    points: Vec<Place>,
}

/// What is drawn on a slide, and what was there before it was cleared.
#[derive(Debug, Default)]
struct Sheet {
    lines: Vec<Drawn>,
    cleared: Vec<Drawn>,
}

impl Sheet {
    fn room(&self) -> usize {
        MAX_POINTS.saturating_sub(self.lines.iter().map(|l| l.points.len()).sum())
    }

    /// Takes the last line away, or brings back those cleared.
    fn undo(&mut self) -> bool {
        if self.lines.pop().is_some() {
            return true;
        }
        self.lines = std::mem::take(&mut self.cleared);
        !self.lines.is_empty()
    }

    fn clear(&mut self) {
        if !self.lines.is_empty() {
            self.cleared = std::mem::take(&mut self.lines);
        }
    }
}

/// The tools' state, shared by the presentation's windows.
#[derive(Default)]
pub(crate) struct Tools {
    tool: Tool,
    pointer: Option<(Place, Hand)>,
    /// The marker's colour and width, of [`COLORS`] and [`WIDTHS`].
    color: usize,
    width: usize,
    /// By the page of the slide's first step.
    sheets: HashMap<usize, Sheet>,
    /// The window whose mouse draws the last line of the slide's sheet now.
    drawing: Option<(Hand, usize)>,
    /// Grows with each change that no window's mouse made: the windows are drawn again for it.
    pub changes: u64,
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
        self.changes += 1;
        self.pointer = None;
        self.drawing = None;
    }

    pub fn color(&self) -> usize {
        self.color
    }

    pub fn width(&self) -> usize {
        self.width
    }

    /// Whether something is drawn on `slide`, and whether something can be undone.
    pub fn drawn(&self, slide: usize) -> (bool, bool) {
        self.sheets.get(&slide).map_or((false, false), |s| (!s.lines.is_empty(), !s.lines.is_empty() || !s.cleared.is_empty()))
    }

    /// The slide is no longer drawn where the mouse was over it.
    pub fn leave(&mut self) {
        self.changes += 1;
        self.pointer = None;
        self.drawing = None;
    }

    /// Draws the other windows that show the slide again; this one is being drawn.
    fn repaint(&self, ctx: &egui::Context) {
        let this = ctx.viewport_id();
        for window in self.windows.iter().filter(|w| **w != this) {
            ctx.request_repaint_of(*window);
        }
    }

    /// What is drawn on slide `key`, and the tool in use on it, over all that is on it: it is drawn
    /// at `slide`.
    pub fn show(&mut self, ui: &egui::Ui, t: &Tokens, key: usize, slide: Rect) {
        let window = ui.ctx().viewport_id();
        if !self.windows.contains(&window) {
            self.windows.push(window);
        }
        if self.tool == Tool::Marker {
            self.draw(ui, key, slide);
        }
        let painter = ui.painter().with_clip_rect(slide);
        for line in self.sheets.get(&key).iter().flat_map(|s| &s.lines) {
            let color = t.markers.get(line.color).copied().unwrap_or(t.laser);
            let width = (WIDTHS.get(line.width).copied().unwrap_or(WIDTHS[0]) * slide.width()).max(1.5);
            let points: Vec<egui::Pos2> = line.points.iter().map(|p| on_slide(slide, *p)).collect();
            // Its ends are round, and a single point is a dot.
            for end in [points.first(), points.last()].into_iter().flatten() {
                painter.circle_filled(*end, width / 2.0, color);
            }
            if points.len() > 1 {
                painter.add(egui::Shape::line(points, Stroke::new(width, color)));
            }
        }
        if self.tool == Tool::Pointer {
            self.point(ui, t, slide);
        }
    }

    /// The mouse with the marker, on slide `key` drawn at `slide`.
    fn draw(&mut self, ui: &egui::Ui, key: usize, slide: Rect) {
        let hand = Hand::Mouse(ui.ctx().viewport_id(), ui.scope_id());
        // Over the slide, its links and its videos, for the mouse alone: it takes no keyboard focus.
        let r = ui.interact(slide, ui.scope_id().with("slide-marker"), egui::Sense::CLICK | egui::Sense::DRAG);
        if r.hovered() || r.is_pointer_button_down_on() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        }
        let ours = self.drawing.is_some_and(|(by, _)| by == hand);
        if !r.is_pointer_button_down_on() || !ui.input(|i| i.pointer.primary_down()) {
            // A click so short that it was over within a frame is a dot.
            if !ours
                && r.clicked()
                && let Some(at) = r.interact_pointer_pos()
            {
                self.start(key, vec![place_on(slide, at)]);
                self.repaint(ui.ctx());
            }
            if ours {
                self.drawing = None;
            }
            return;
        }
        // The keys turned the slide while the button is down: the line goes on there.
        if self.drawing != Some((hand, key)) {
            let Some(at) = ui.input(|i| if ours { i.pointer.latest_pos() } else { i.pointer.press_origin() }) else { return };
            if self.start(key, vec![place_on(slide, at)]) {
                self.drawing = Some((hand, key));
            }
        }
        // Every place the mouse was since the last frame, for a round line in a quick move.
        let moves: Vec<egui::Pos2> =
            ui.input(|i| i.events.iter().filter_map(|e| if let egui::Event::PointerMoved(at) = e { Some(*at) } else { None }).collect());
        let mut changed = !ours;
        if let Some(sheet) = self.sheets.get_mut(&key).filter(|_| self.drawing == Some((hand, key))) {
            let mut room = sheet.room();
            let Some(line) = sheet.lines.last_mut() else { return };
            for place in moves.into_iter().map(|at| place_on(slide, at)) {
                let far = line.points.last().is_none_or(|l| (l[0] - place[0]).abs() + (l[1] - place[1]).abs() >= STEP);
                if far && room > 0 {
                    line.points.push(place);
                    (room, changed) = (room - 1, true);
                }
            }
        }
        if changed {
            self.repaint(ui.ctx());
        }
    }

    /// Starts a line of these points, in the marker's colour and width; not on a full sheet.
    fn start(&mut self, key: usize, points: Vec<Place>) -> bool {
        let sheet = self.sheets.entry(key).or_default();
        let fits = points.len() <= sheet.room();
        if fits {
            sheet.cleared.clear();
            sheet.lines.push(Drawn { color: self.color, width: self.width, points });
        }
        fits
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

/// The page the drawings of the slide presented are kept by: its first step's.
pub(crate) fn sheet(app: &App) -> usize {
    app.pdf.presenting().map_or(0, |page| app.pdf.deck().first_step(page))
}

/// The marker's colours, in words.
pub(crate) fn color_names() -> [&'static str; 4] {
    [tl!("Red"), tl!("Blue"), tl!("Green"), tl!("Yellow")]
}

pub(crate) fn width_names() -> [&'static str; 2] {
    [tl!("Thin"), tl!("Thick")]
}

/// Which colour and width `params` ask for, `{color, width}`: by name, or by number from 1.
fn style(params: &Value, now: (usize, usize)) -> Result<(usize, usize), String> {
    let one_of = |key: &str, names: &[&str], now: usize| {
        let asked = match params.get(key) {
            None => return Ok(now),
            Some(Value::String(name)) => names.iter().position(|n| n.eq_ignore_ascii_case(name)),
            Some(n) => n.as_u64().and_then(|n| usize::try_from(n).ok()?.checked_sub(1)).filter(|n| *n < names.len()),
        };
        asked.ok_or_else(|| tf!("The marker has these: {names}.", names = names.join(", ")))
    };
    Ok((one_of("color", &COLORS, now.0)?, one_of("width", &["thin", "thick"], now.1)?))
}

/// `view.present.marker` (`{on}`, or switched; `{color, width}` chooses them), `view.present.draw`
/// (`{points: [[x, y], …], color, width}`: a line on the slide), `view.present.undo_drawing` and
/// `view.present.clear_drawing` (the slide's).
pub(crate) fn marker_command(app: &mut App, id: &str, params: &Value) {
    let sheet = sheet(app);
    let mut tools = lock(&app.pdf.tools);
    let (before, now) = (tools.tool, (tools.color, tools.width));
    let done = match id {
        "view.present.undo_drawing" => {
            tools.drawing = None;
            if tools.sheets.entry(sheet).or_default().undo() { Ok(()) } else { Err(tl!("Nothing is drawn on this slide.").to_owned()) }
        }
        "view.present.clear_drawing" => {
            tools.drawing = None;
            tools.sheets.entry(sheet).or_default().clear();
            Ok(())
        }
        "view.present.draw" => style(params, now).and_then(|asked| {
            let points = params.get("points").and_then(Value::as_array).map(|all| all.iter().map(pair).collect::<Option<Vec<Place>>>());
            let points = points.flatten().filter(|p| !p.is_empty());
            let points =
                points.ok_or_else(|| tl!("Give the line's points as pairs of numbers from 0 to 1, across and down the slide.").to_owned())?;
            (tools.color, tools.width) = asked;
            let drawn = tools.start(sheet, points);
            // The marker in hand keeps its own.
            (tools.color, tools.width) = now;
            if drawn { Ok(()) } else { Err(tl!("The slide has no room for more drawing.").to_owned()) }
        }),
        _ => style(params, now).map(|asked| {
            let chosen = params.get("color").is_some() || params.get("width").is_some();
            let on = params.get("on").and_then(Value::as_bool).unwrap_or(chosen || before != Tool::Marker);
            (tools.color, tools.width) = asked;
            if on != (before == Tool::Marker) {
                tools.choose(if on { Tool::Marker } else { Tool::None });
            }
        }),
    };
    tools.changes += 1;
    let told = tools.tool != before || (tools.color, tools.width) != now;
    drop(tools);
    if let Err(why) = done {
        app.view.status = Some((why, true));
    } else if told {
        say(app);
    }
}

fn pair(point: &Value) -> Option<Place> {
    let [x, y] = point.as_array()?.as_slice() else { return None };
    Some([x.as_f64()?.clamp(0.0, 1.0) as f32, y.as_f64()?.clamp(0.0, 1.0) as f32])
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
        tools.changes += 1;
    }
    drop(tools);
    say(app);
}

/// With one screen there are no buttons to see the tool by: it is said on the slide, for a moment.
fn say(app: &mut App) {
    if app.presenter.on_two_screens() {
        return;
    }
    let (tool, color, width) = {
        let tools = lock(&app.pdf.tools);
        (tools.tool, tools.color, tools.width)
    };
    let text = match tool {
        Tool::Pointer => tl!("Laser pointer on: L puts it away.").to_owned(),
        Tool::Marker => tf!(
            "Marker on, {color}, {width}: 1 to 4 change the colour, W the width, U undoes, C clears, D puts it away.",
            color = color_names().get(color).copied().unwrap_or_default().to_lowercase(),
            width = width_names().get(width).copied().unwrap_or_default().to_lowercase()
        ),
        Tool::None => tl!("The pointer and the marker are put away.").to_owned(),
    };
    app.presenter.say(text);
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
        Tool::Marker => Some("marker"),
    };
    let width = |w: usize| if w == 0 { "thin" } else { "thick" };
    let line = |l: &Drawn| json!({"color": COLORS.get(l.color), "width": width(l.width), "points": l.points.len(), "from": l.points.first(), "to": l.points.last()});
    let drawings: Vec<Value> = tools.sheets.get(&sheet(app)).iter().flat_map(|s| &s.lines).map(line).collect();
    json!({
        "tool": tool,
        "pointer": tools.pointer.map(|(at, _)| at),
        "color": COLORS.get(tools.color),
        "width": width(tools.width),
        "drawings": drawings,
    })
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
