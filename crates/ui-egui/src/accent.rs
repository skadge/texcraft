//! The accent colour (Settings › Appearance › Accent colour): TeXCraft's blue, the desktop's, or
//! one of a palette of our own; and every token that follows from it, in both themes
//! (docs/design.md, Colour).
//!
//! A base colour is read in OKLCH, a perceptual space: each accent token keeps the base's hue and
//! its chroma in the proportion TeXCraft's own tokens have to TeXCraft's blue, and starts at the
//! lightness they have. The lightness then moves, as little as it must, until every contrast rule
//! holds against the surfaces the token is drawn on. TeXCraft's blue comes out as the hand-tuned
//! tokens it started from; a base no lightness can serve gives no tokens, and TeXCraft's are kept.

use egui::Color32;

use crate::theme::{Tokens, contrast};

/// The preference's value for TeXCraft's own accent.
pub const TEXCRAFT: &str = "texcraft";
/// The preference's value for the desktop's accent, when it has one (the default).
pub const DESKTOP: &str = "desktop";

/// A colour of the palette: its key in the preferences, its name, and its base colour.
#[derive(Debug, Clone, Copy)]
pub struct Named {
    pub key: &'static str,
    pub label: &'static str,
    pub base: Color32,
}

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// Our own palette, in the order the row shows it. The values are ours, chosen in OKLCH at the
/// lightness of TeXCraft's blue (0.505) with a chroma that suits each hue, so that the light theme
/// takes them as they are; the dark theme lightens them as it does TeXCraft's.
pub const PALETTE: &[Named] = &[
    Named { key: "blue", label: tn!("Blue"), base: rgb(0x006AA8) },
    Named { key: "teal", label: tn!("Teal"), base: rgb(0x007373) },
    Named { key: "green", label: tn!("Green"), base: rgb(0x287630) },
    Named { key: "yellow", label: tn!("Yellow"), base: rgb(0x7D6000) },
    Named { key: "orange", label: tn!("Orange"), base: rgb(0x9E4800) },
    Named { key: "red", label: tn!("Red"), base: rgb(0xB5242A) },
    Named { key: "pink", label: tn!("Pink"), base: rgb(0xA92C69) },
    Named { key: "purple", label: tn!("Purple"), base: rgb(0x7C43B1) },
    Named { key: "slate", label: tn!("Slate"), base: rgb(0x576679) },
    Named { key: "brown", label: tn!("Brown"), base: rgb(0x865939) },
];

/// A palette colour by its key.
pub fn named(key: &str) -> Option<&'static Named> {
    PALETTE.iter().find(|n| n.key == key)
}

/// Whether `source` is a value the preference and `view.accent` take.
pub fn known(source: &str) -> bool {
    source == TEXCRAFT || source == DESKTOP || named(source).is_some()
}

/// Why the desktop's accent cannot be chosen: the browser, or a desktop that shares none.
pub fn unavailable() -> &'static str {
    if cfg!(target_arch = "wasm32") {
        tl!("A web page cannot read the desktop's accent colour.")
    } else if cfg!(target_os = "linux") {
        tl!("The desktop does not share an accent colour: this needs GNOME 47 or later, or KDE Plasma, through the desktop portal.")
    } else {
        tl!("The desktop does not share an accent colour.")
    }
}

/// The base colour `source` stands for, or `None` for TeXCraft's own tokens (TeXCraft's, the
/// desktop's while it has none, or a name this build does not know).
pub fn base_of(source: &str, desktop: Option<Color32>) -> Option<Color32> {
    match source {
        DESKTOP => desktop,
        _ => named(source).map(|n| n.base),
    }
}

/// `tokens` with their accent tokens derived from `base`, or `None` when no lightness meets every
/// contrast rule (the caller keeps TeXCraft's then).
pub fn derive(tokens: &Tokens, base: Color32) -> Option<Tokens> {
    let anchor = Lch::of(Tokens::light().accent);
    let own = Tokens::for_scheme(tokens.scheme);
    let b = Lch::of(base);
    // A token of TeXCraft's, moved from TeXCraft's blue to the base: its hue turned as far, its
    // chroma in proportion, and its lightness moved as far unless it keeps its own.
    let follow = |token: Color32, own_lightness: bool| {
        let x = Lch::of(token);
        let c = if anchor.c > 0.0 { b.c * x.c / anchor.c } else { 0.0 };
        let l = if own_lightness { x.l } else { (x.l + b.l - anchor.l).clamp(L_MIN, L_MAX) };
        Lch { l, c, h: b.h + x.h - anchor.h }
    };
    // The dark theme's text on the accent, a deep shade of it; or white.
    let shade = follow(Tokens::dark().on_accent, true).to_color();
    let on = |accent: Color32| {
        let white = Color32::WHITE;
        if contrast(white, accent) >= contrast(shade, accent) { white } else { shade }
    };
    let accent = nearest(follow(own.accent, false), |accent| {
        let mut t = *tokens;
        t.accent = accent;
        t.on_accent = on(accent);
        set_alphas(&mut t, tokens);
        accent_holds(&t)
    })?;
    let mut t = *tokens;
    t.accent = accent;
    t.on_accent = on(accent);
    set_alphas(&mut t, tokens);
    // On the surfaces as this accent makes them (a row selected in it).
    let surfaces = text_surfaces(&t);
    t.accent_muted = nearest(follow(own.accent_muted, false), |muted| surfaces.iter().all(|s| contrast(muted, *s) >= TEXT))?;
    Some(t)
}

/// The tokens for `source`: TeXCraft's `tokens` derived from its base colour, when it has one
/// that can be derived.
pub fn apply(tokens: Tokens, source: &str, desktop: Option<Color32>) -> Tokens {
    base_of(source, desktop).and_then(|base| derive(&tokens, base)).unwrap_or(tokens)
}

/// Text's contrast, and a control's or a mark's.
const TEXT: f32 = 4.5;
const CONTROL: f32 = 3.0;
/// The lightness searched, and its step.
const L_MIN: f64 = 0.05;
const L_MAX: f64 = 0.97;
const L_STEP: f64 = 0.0025;

/// The translucent tokens made from the accent, at TeXCraft's alphas.
fn set_alphas(t: &mut Tokens, from: &Tokens) {
    let with = |a: u8| Color32::from_rgba_unmultiplied(t.accent.r(), t.accent.g(), t.accent.b(), a);
    t.accent_soft = with(from.accent_soft.a());
    t.selection = with(from.selection.a());
}

/// `color` at `alpha` over the opaque `base`.
pub fn over(base: Color32, color: Color32, alpha: u8) -> Color32 {
    let a = f32::from(alpha) / 255.0;
    let mix = |b: u8, o: u8| (f32::from(b) * (1.0 - a) + f32::from(o) * a).round() as u8;
    Color32::from_rgb(mix(base.r(), color.r()), mix(base.g(), color.g()), mix(base.b(), color.b()))
}

/// The opaque accent of `t` (its translucent tokens keep it premultiplied).
fn opaque(c: Color32) -> Color32 {
    Color32::from_rgb(c.r(), c.g(), c.b())
}

/// Where text and the accent are drawn: the regions, the canvas behind the PDF, and rows that are
/// hovered or selected.
pub fn text_surfaces(t: &Tokens) -> [Color32; 7] {
    let hover = Color32::from_rgb(t.text.r(), t.text.g(), t.text.b());
    [
        t.frame,
        t.surface,
        t.raised,
        t.canvas,
        over(t.frame, hover, t.hover.a()),
        over(t.frame, opaque(t.accent), t.accent_soft.a()),
        over(t.surface, hover, t.current_line.a()),
    ]
}

/// The accent's rules: the accent as text, links and the focus ring on every surface; the text
/// on accent buttons, also hovered and pressed (darkened by 20 and 40 of black); the text on a
/// selected row, on selected text, and on the accent's badge tint.
pub fn accent_holds(t: &Tokens) -> bool {
    let accent = opaque(t.accent);
    let on_surfaces = text_surfaces(t).iter().all(|s| contrast(accent, *s) >= TEXT);
    let on_buttons = [0, 20, 40].iter().all(|black| contrast(t.on_accent, over(accent, Color32::BLACK, *black)) >= TEXT);
    let read = [over(t.frame, accent, t.accent_soft.a()), over(t.surface, accent, t.selection.a()), t.tint(accent)];
    let read_on = read.iter().all(|bg| contrast(t.text, *bg) >= TEXT);
    // The control outline beside the accent's (an active field): both seen.
    let ring = contrast(accent, t.surface) >= CONTROL;
    on_surfaces && on_buttons && read_on && ring
}

/// The colour nearest `start` in lightness, same hue and chroma (less where sRGB has not that
/// much), for which `holds`.
fn nearest(start: Lch, holds: impl Fn(Color32) -> bool) -> Option<Color32> {
    let steps = ((L_MAX - L_MIN) / L_STEP).ceil() as i32;
    for k in 0..=steps {
        for sign in [-1.0, 1.0] {
            if k == 0 && sign > 0.0 {
                continue;
            }
            let l = start.l + sign * f64::from(k) * L_STEP;
            if !(L_MIN..=L_MAX).contains(&l) {
                continue;
            }
            let color = Lch { l, ..start }.to_color();
            if holds(color) {
                return Some(color);
            }
        }
    }
    None
}

/// A colour in OKLCH: lightness 0 to 1, chroma, hue in degrees.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lch {
    pub l: f64,
    pub c: f64,
    pub h: f64,
}

fn to_linear(v: u8) -> f64 {
    let s = f64::from(v) / 255.0;
    if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
}

fn from_linear(v: f64) -> f64 {
    if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
}

impl Lch {
    /// The OKLCH of an sRGB colour (Björn Ottosson's OKLab, 2020).
    pub fn of(c: Color32) -> Self {
        let (r, g, b) = (to_linear(c.r()), to_linear(c.g()), to_linear(c.b()));
        let l = (0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_992_9 * b).cbrt();
        let m = (0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b).cbrt();
        let s = (0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b).cbrt();
        let lightness = 0.210_454_255_3 * l + 0.793_617_785 * m - 0.004_072_046_8 * s;
        let a = 1.977_998_495_1 * l - 2.428_592_205 * m + 0.450_593_709_9 * s;
        let bb = 0.025_904_037_1 * l + 0.782_771_766_2 * m - 0.808_675_766 * s;
        Self { l: lightness, c: a.hypot(bb), h: bb.atan2(a).to_degrees() }
    }

    /// The linear sRGB of this colour, unclamped.
    fn linear(self) -> [f64; 3] {
        let (sin, cos) = self.h.to_radians().sin_cos();
        let (a, b) = (self.c * cos, self.c * sin);
        let l = (self.l + 0.396_337_777_4 * a + 0.215_803_757_3 * b).powi(3);
        let m = (self.l - 0.105_561_345_8 * a - 0.063_854_172_8 * b).powi(3);
        let s = (self.l - 0.089_484_177_5 * a - 1.291_485_548 * b).powi(3);
        [
            4.076_741_662_1 * l - 3.307_711_591_3 * m + 0.230_969_929_2 * s,
            -1.268_438_004_6 * l + 2.609_757_401_1 * m - 0.341_319_396_5 * s,
            -0.004_196_086_3 * l - 0.703_418_614_7 * m + 1.707_614_701 * s,
        ]
    }

    /// The sRGB colour, with less chroma where sRGB cannot show this much at this lightness.
    pub fn to_color(self) -> Color32 {
        let inside = |c: f64| Self { c, ..self }.linear().iter().all(|v| (-1e-4..=1.0 + 1e-4).contains(v));
        let c = if inside(self.c) {
            self.c
        } else {
            let (mut lo, mut hi) = (0.0, self.c);
            for _ in 0..30 {
                let mid = f64::midpoint(lo, hi);
                if inside(mid) { lo = mid } else { hi = mid }
            }
            lo
        };
        let [r, g, b] = Self { c, ..self }.linear();
        let channel = |v: f64| (from_linear(v.clamp(0.0, 1.0)) * 255.0).round() as u8;
        Color32::from_rgb(channel(r), channel(g), channel(b))
    }
}
