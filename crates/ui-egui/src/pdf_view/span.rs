//! Scrolling pages that are very tall together (#230). The scroll area counts in `f32`, which far
//! down a long document at a large zoom steps by several points: the pages would jump instead of
//! scrolling, and the point under the pointer would move as the zoom changes. So past [`SPAN`]
//! the scroll area holds only that much of the pages around the view, from an origin moved along
//! as the view nears either end, and where things are in the whole document is kept in `f64`.

/// The most the scroll area holds, in points: below it `f32` steps by a sixteenth of a point at
/// most.
pub(super) const SPAN: f64 = (1 << 20) as f64;

/// Where to scroll to: from the left, and from the top of the whole document.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Goal {
    pub x: Option<f32>,
    pub y: Option<f64>,
}

/// The top of what the scroll area holds of pages `height` tall in all, for a view `view` tall
/// that starts at `top`: `now`, unless the view is near an end of it that is not the pages' own.
pub(super) fn origin(now: f64, top: f64, view: f64, height: f64) -> f64 {
    if height <= SPAN {
        return 0.0;
    }
    let near = SPAN / 4.0;
    let above = now <= 0.0 || top - now >= near;
    let below = now + SPAN >= height || top + view - now <= SPAN - near;
    if above && below && now >= 0.0 && now + SPAN <= height && top >= now && top + view <= now + SPAN {
        now
    } else {
        // Whole points: the pages stay on the same pixels.
        (top + view / 2.0 - SPAN / 2.0).floor().clamp(0.0, (height - SPAN).floor())
    }
}

/// The scroll bars of the whole document, over a scroll area at `rect` that holds a part of it
/// with its own bars hidden: egui's bars, of an area without content whose height stands for the
/// pages' `height`. The view is at `x`, `top`; where the bars were dragged to, if they were.
pub(super) fn bars(ui: &mut egui::Ui, rect: egui::Rect, width: f32, height: f64, x: f32, top: f64) -> Option<Goal> {
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(rect).id_salt("pdf-scroll-bars"));
    let view = rect.height();
    // The bar's way for the document's.
    let ratio = (height - f64::from(view)).max(1.0) / (SPAN - f64::from(view)).max(1.0);
    let at = egui::vec2(x, (top / ratio) as f32);
    let out = egui::ScrollArea::both()
        .auto_shrink([false, false])
        .scroll_source(egui::scroll_area::ScrollSource::SCROLL_BAR)
        .scroll_offset(at)
        .show(&mut ui, |ui| ui.set_min_size(egui::vec2(width, SPAN as f32)));
    let moved = out.state.clamped_offset() - at;
    let goal = Goal {
        x: (moved.x.abs() > 0.5).then(|| out.state.clamped_offset().x),
        y: (moved.y.abs() > 0.5).then(|| f64::from(out.state.clamped_offset().y) * ratio),
    };
    (goal.x.is_some() || goal.y.is_some()).then_some(goal)
}

#[cfg(test)]
mod tests {
    use super::{SPAN, origin};

    /// Scrolled through from end to end, the view is always inside what the scroll area holds,
    /// with room to scroll on unless the document ends there, and the origin moves seldom.
    #[test]
    fn the_view_stays_inside_the_part_held_which_moves_seldom() {
        let (height, view, step) = (84_000_000.0, 900.0, 1000.0);
        let (mut now, mut moves, mut steps) = (0.0, 0, 0);
        let last = height - view;
        let down = std::iter::successors(Some(0.0), |t| (*t < last).then_some(f64::min(t + step, last)));
        let up = std::iter::successors(Some(last), |t| (*t > 0.0).then_some(f64::max(t - step, 0.0)));
        for top in down.chain(up) {
            let next = origin(now, top, view, height);
            moves += u32::from(next != now);
            steps += 1;
            now = next;
            assert!(now >= 0.0 && now + SPAN <= height + 1.0);
            assert!(top - now >= step || now == 0.0, "no room above {top} from {now}");
            assert!(now + SPAN - top - view >= step || now + SPAN >= height - 1.0, "no room below {top} from {now}");
        }
        assert!(moves > 0 && moves * 100 < steps, "{moves} moves in {steps} steps");
        assert_eq!(origin(now, 500.0, view, SPAN), 0.0, "a document that fits is held whole");
    }
}
