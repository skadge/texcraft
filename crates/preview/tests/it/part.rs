//! Parts of a page (#230): what the preview draws of a page zoomed in far.

use std::sync::Arc;

use texcraft_preview::{Document, Image};

use crate::sample;

/// How much darker than the paper pixel `(x, y)` is.
fn ink(image: &Image, x: u32, y: u32) -> u32 {
    255 - u32::from(image.rgba[((y * image.width + x) * 4) as usize])
}

#[test]
fn a_part_is_what_the_whole_page_has_there() {
    let doc = Document::open(Arc::new(sample::links_pdf())).unwrap();
    let scale = 4.0;
    let whole = doc.render(0, scale).unwrap();
    // Around "Hello world", 72 points from the left and 92 from the top; its corner cuts letters.
    let (offset, size) = ([300, 330], [170, 60]);
    let part = doc.render_part(0, scale, offset, size).unwrap();
    assert_eq!([part.width, part.height], size);
    let (mut inked, mut worst) = (0, 0);
    for y in 0..size[1] {
        for x in 0..size[0] {
            let (a, b) = (ink(&part, x, y), ink(&whole, offset[0] + x, offset[1] + y));
            inked += u32::from(b > 128);
            worst = worst.max(a.abs_diff(b));
        }
    }
    assert!(inked > 100, "no text there to compare");
    assert!(worst <= 8, "a pixel of the part differs by {worst} from the page's");
}

/// At 10000 % on a dense screen, a part of the last line of the page: the letters are where the
/// page has them, with edges as sharp as at any scale (hardly any pixel between ink and paper).
#[test]
fn a_part_at_the_largest_zoom_is_sharp_and_in_place() {
    let doc = Document::open(Arc::new(sample::links_pdf())).unwrap();
    let whole = doc.render(0, 4.0).unwrap();
    let (scale, k) = (200.0, 50);
    let (offset, size) = ([290, 355], [20, 20]);
    let part = doc.render_part(0, scale, offset.map(|o| o * k), size.map(|s| s * k)).unwrap();
    let mut grey = 0;
    let mut inked = 0;
    for y in 0..size[1] {
        for x in 0..size[0] {
            let mut sum = 0;
            for py in 0..k {
                for px in 0..k {
                    let v = ink(&part, x * k + px, y * k + py);
                    grey += u32::from(v > 8 && v < 247);
                    sum += v;
                }
            }
            inked += u32::from(sum > 0);
            let (mean, coarse) = (sum / (k * k), ink(&whole, offset[0] + x, offset[1] + y));
            assert!(mean.abs_diff(coarse) < 40, "at ({x}, {y}): {mean} for {coarse} in the coarse page");
        }
    }
    assert!(inked > 20, "no text there to compare");
    assert!(grey * 50 < part.width * part.height, "{grey} pixels are neither ink nor paper: not sharp");
}
