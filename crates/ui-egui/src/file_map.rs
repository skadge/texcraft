//! The file map (#156): a narrow strip at the source editor's right edge that draws the whole
//! file small, as blocks of colour, with the part in view as a band, and marks where the problems,
//! the find bar's matches, the caret and the comments are. A click centres the line clicked;
//! dragging the band scrolls.
//!
//! This module is the strip's geometry, without egui: where a point of the text is on the strip
//! and back, the band, the strip's own scrolling when the file drawn small is taller than the
//! strip, and the blocks a line's glyphs make. The source editor ([`crate::source`]) draws it.
//! It lives in the app, not in craft-libs, because craft-libs has no code editor for it to belong
//! to: the strip reads the editor's own layout (wrapped rows, folds).

/// Where the text is on the strip. Lengths are in points; `content`, `view` and `offset` are the
/// editor's (the scrolled content's height, the view's height and how far it is scrolled), `strip`
/// is the strip's height, `scale` is how many strip points one point of text takes, and
/// `scrolled` is how far the strip's own drawing is scrolled (its state, kept by [`Self::follow`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Geometry {
    pub content: f32,
    pub view: f32,
    pub offset: f32,
    pub strip: f32,
    pub scale: f32,
    pub scrolled: f32,
}

impl Geometry {
    /// How far the editor scrolls at most.
    fn max_offset(&self) -> f32 {
        (self.content - self.view).max(0.0)
    }

    /// How much taller than the strip the content drawn small is (0 when it fits).
    fn over(&self) -> f32 {
        (self.content * self.scale - self.strip).max(0.0)
    }

    /// How far the strip's own drawing is scrolled, within what it can scroll (none when the file
    /// drawn small fits).
    pub fn strip_offset(&self) -> f32 {
        self.scrolled.clamp(0.0, self.over())
    }

    /// The strip's scroll that keeps the band in the strip, moving as little as it can: the
    /// drawing stays still while the band moves within it, so a click moves the band to the point
    /// clicked, under the pointer, and the drawing does not slide away (#159); it follows when the
    /// band would leave the strip (the text scrolled by other means).
    pub fn follow(&self) -> f32 {
        let top = self.offset * self.scale;
        let height = self.view.min(self.content).max(0.0) * self.scale;
        let lowest = if height >= self.strip { top } else { top + height - self.strip };
        self.scrolled.clamp(lowest, top).clamp(0.0, self.over())
    }

    /// The strip's y (from its top) of the content's `y`.
    pub fn strip_y(&self, y: f32) -> f32 {
        y * self.scale - self.strip_offset()
    }

    /// The content's y under the strip's `y`, within the content.
    pub fn content_y(&self, y: f32) -> f32 {
        if self.scale <= 0.0 {
            return 0.0;
        }
        ((y + self.strip_offset()) / self.scale).clamp(0.0, self.content.max(0.0))
    }

    /// The band of the part in view: its top and bottom on the strip.
    pub fn band(&self) -> (f32, f32) {
        let top = self.strip_y(self.offset);
        (top, top + self.view.min(self.content).max(0.0) * self.scale)
    }

    /// The editor's offset that centres the content's `y` in the view, as far as it scrolls.
    pub fn centre_on(&self, y: f32) -> f32 {
        (y - self.view / 2.0).clamp(0.0, self.max_offset())
    }

    /// The editor's offset that puts the band's top at the strip's `top` (dragging the band), the
    /// strip scrolled as it is.
    pub fn offset_for_band_top(&self, top: f32) -> f32 {
        if self.scale <= 0.0 {
            return self.offset.clamp(0.0, self.max_offset());
        }
        ((top + self.strip_offset()) / self.scale).clamp(0.0, self.max_offset())
    }
}

/// The text beside the strip keeps at least this many times the strip's width; a narrower pane
/// shows no strip.
const TEXT_PER_MAP: f32 = 4.0;

/// Whether the strip, `map` wide, fits beside text that is `text` wide without it.
pub(crate) fn fits(text: f32, map: f32) -> bool {
    text - map >= map * TEXT_PER_MAP
}

/// A block of the strip: glyphs side by side on one row, of one colour, in the text's points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Run<C> {
    /// The row's top and height.
    pub y: f32,
    pub height: f32,
    pub x0: f32,
    pub x1: f32,
    pub color: C,
}

/// Adds to `out` the blocks of one row at `y`, `height` tall, from its glyphs in order: each
/// glyph's left, width, whether it is blank (spaces and tabs break a block) and colour.
pub(crate) fn add_runs<C: Copy + PartialEq>(out: &mut Vec<Run<C>>, y: f32, height: f32, glyphs: impl IntoIterator<Item = (f32, f32, bool, C)>) {
    let mut open: Option<Run<C>> = None;
    for (x, width, blank, color) in glyphs {
        match &mut open {
            Some(run) if !blank && run.color == color => run.x1 = x + width,
            _ => {
                out.extend(open.take());
                if !blank {
                    open = Some(Run { y, height, x0: x, x1: x + width, color });
                }
            }
        }
    }
    out.extend(open);
}

/// The blocks of `runs` (in order down the text) with rows between the content's `from` and `to`.
pub(crate) fn runs_between<C>(runs: &[Run<C>], from: f32, to: f32) -> &[Run<C>] {
    let start = runs.partition_point(|r| r.y + r.height < from);
    let end = start + runs[start..].partition_point(|r| r.y <= to);
    &runs[start..end]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn geometry(content: f32, view: f32, offset: f32) -> Geometry {
        Geometry { content, view, offset, strip: view, scale: 0.1, scrolled: 0.0 }.followed()
    }

    impl Geometry {
        /// As drawn: the strip scrolled to keep the band in it.
        fn followed(self) -> Self {
            Self { scrolled: self.follow(), ..self }
        }
    }

    #[test]
    fn a_long_file_scrolls_the_strip_so_both_ends_are_reached() {
        // 100 screens: drawn small, ten times the strip.
        let top = geometry(40_000.0, 400.0, 0.0);
        let end = geometry(40_000.0, 400.0, 39_600.0);
        assert!(top.band().0.abs() < 0.01, "at the top, the band is not at the strip's top");
        assert!((end.band().1 - end.strip).abs() < 0.01, "at the end, the band is not at the strip's bottom");
        assert!(end.strip_y(end.content) <= end.strip + 0.01, "the file's end is below the strip");
        // A point of the strip and back lands where it was, scrolled anywhere.
        for offset in [0.0, 12_345.0, 39_600.0] {
            let g = geometry(40_000.0, 400.0, offset);
            for y in [0.0, 100.0, 399.0] {
                assert!((g.strip_y(g.content_y(y)) - y).abs() < 0.01, "strip {y} at offset {offset} does not come back");
            }
            // Dragging the band to where it is keeps the offset.
            assert!((g.offset_for_band_top(g.band().0) - offset).abs() < 0.5, "the band's own top moves the view from {offset}");
        }
    }

    /// #159: a click centres the point clicked; the drawing stays where it is, so the band comes
    /// under the pointer, and the pointer stays over the same part of the file.
    #[test]
    fn a_click_moves_the_band_under_the_pointer_not_the_drawing() {
        let before = Geometry { scrolled: 1_000.0, ..geometry(40_000.0, 400.0, 10_000.0) }.followed();
        let clicked = 300.0;
        let target = before.content_y(clicked);
        let after = Geometry { offset: before.centre_on(target), ..before }.followed();
        assert_eq!(after.strip_offset(), before.strip_offset(), "the drawing slid under the pointer");
        let (top, bottom) = after.band();
        assert!(top <= clicked && clicked <= bottom, "the band is not under the pointer: {top}..{bottom}");
        assert!((after.content_y(clicked) - target).abs() < 0.01, "the pointer is over another part of the file");

        // The text scrolled far by other means: the drawing follows, the band stays in the strip.
        let far = Geometry { offset: 30_000.0, ..after }.followed();
        let (top, bottom) = far.band();
        assert!(top >= -0.01 && bottom <= far.strip + 0.01, "the band left the strip: {top}..{bottom}");
    }

    #[test]
    fn a_short_file_does_not_scroll_and_a_click_below_its_end_stays_in_it() {
        let g = geometry(150.0, 400.0, 0.0);
        assert_eq!(g.strip_offset(), 0.0);
        assert!(g.content_y(390.0) <= g.content, "a click below the text maps past its end");
        assert_eq!(g.centre_on(g.content_y(390.0)), 0.0, "a file shorter than the view scrolled");
        assert_eq!(g.offset_for_band_top(30.0), 0.0, "dragging scrolled a file that fits");
        let (top, bottom) = g.band();
        assert!(top == 0.0 && bottom <= g.strip_y(g.content) + 0.01, "the band is taller than the file drawn small");
    }

    #[test]
    fn exactly_one_screen_and_no_room_at_all_stay_finite() {
        let one = geometry(400.0, 400.0, 0.0);
        assert_eq!(one.centre_on(400.0), 0.0, "a file of one screen scrolled");
        for g in [geometry(400.0, 0.0, 0.0), geometry(0.0, 0.0, 0.0), Geometry { scale: 0.0, ..geometry(900.0, 400.0, 50.0) }] {
            let (top, bottom) = g.band();
            for v in [g.strip_offset(), g.strip_y(10.0), g.content_y(10.0), top, bottom, g.centre_on(10.0), g.offset_for_band_top(10.0)] {
                assert!(v.is_finite(), "{g:?} gave {v}");
            }
        }
    }

    #[test]
    fn blocks_break_at_blanks_and_colour_changes() {
        let mut out = Vec::new();
        let glyphs = [(0.0, 1.0, false, 'a'), (1.0, 1.0, false, 'a'), (2.0, 1.0, true, 'a'), (3.0, 1.0, false, 'a'), (4.0, 1.0, false, 'b')];
        add_runs(&mut out, 0.0, 2.0, glyphs);
        let spans: Vec<(f32, f32, char)> = out.iter().map(|r| (r.x0, r.x1, r.color)).collect();
        assert_eq!(spans, [(0.0, 2.0, 'a'), (3.0, 4.0, 'a'), (4.0, 5.0, 'b')]);
        add_runs(&mut out, 2.0, 2.0, [(0.0, 1.0, true, 'a')]);
        assert_eq!(out.len(), 3, "a blank row made a block");
    }
}
