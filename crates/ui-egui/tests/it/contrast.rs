//! Text keeps 4.5:1 against the surfaces it is drawn on; control outlines and the accent keep
//! 3:1 (standards/accessibility.md, docs/design.md).

use texcraft_ui_egui::accent;
use texcraft_ui_egui::theme::{Tokens, blend, contrast};

#[test]
fn text_and_controls_keep_their_contrast_in_both_themes() {
    for t in [Tokens::dark(), Tokens::light()] {
        // Rows and buttons are drawn on hovered and selected backgrounds too.
        let surfaces = [t.frame, t.surface, t.raised, blend(t.frame, t.hover), blend(t.frame, t.accent_soft), blend(t.surface, t.current_line)];
        for surface in surfaces {
            for (name, fg) in [
                ("text", t.text),
                ("text_muted", t.text_muted),
                ("accent_muted", t.accent_muted),
                ("error", t.error),
                ("warning", t.warning),
                ("success", t.success),
            ] {
                assert!(contrast(fg, surface) >= 4.5, "{:?}: {name} on {surface:?} is {:.2}:1", t.scheme, contrast(fg, surface));
            }
            for (name, fg) in [("control_border", t.control_border), ("accent", t.accent), ("spelling", t.spelling), ("grammar", t.grammar)] {
                assert!(contrast(fg, surface) >= 3.0, "{:?}: {name} on {surface:?} is {:.2}:1", t.scheme, contrast(fg, surface));
            }
        }
        // Formulas in the formatted view sit on a pressed surface.
        // The shade between brackets covers the line's band.
        let code = [t.surface, blend(t.surface, t.current_line), blend(t.surface, t.pressed), t.bracket_span];
        for surface in code {
            for (name, fg) in [
                ("command", t.syntax_command),
                ("comment", t.syntax_comment),
                ("group", t.syntax_group),
                ("math", t.syntax_math),
                ("environment", t.syntax_environment),
                ("special", t.syntax_special),
                ("text", t.text),
            ] {
                assert!(contrast(fg, surface) >= 4.5, "{:?}: {name} is {:.2}:1", t.scheme, contrast(fg, surface));
            }
        }
        assert!(contrast(t.on_accent, t.accent) >= 4.5, "{:?}: text on the accent", t.scheme);
        // The selection and the find bar's matches show over the shade, and the text on them.
        assert_eq!(t.bracket_span.a(), u8::MAX, "the shade lets the line's band through");
        for (name, over) in [("the selection", t.selection), ("a match", t.search_match)] {
            let bg = t.bracket_span.blend(over);
            assert!(contrast(t.text, bg) >= 4.5, "{:?}: text on {name} over the shade is {:.2}:1", t.scheme, contrast(t.text, bg));
        }
        assert!(contrast(t.text_muted, t.bracket_span) >= 3.0, "{:?}: the brackets' outline on the shade", t.scheme);
    }
}

/// A tone by its name, and how to take it from the tokens.
type Tone = (&'static str, fn(&Tokens) -> egui::Color32);

/// A state's badge (Settings › Accounts) is read on its tint, and the tint is seen in the dark
/// theme as well as in the light one (it was so faint there that only the words told it).
#[test]
fn badge_tints_keep_their_text_readable_and_show_in_both_themes() {
    let (dark, light) = (Tokens::dark(), Tokens::light());
    for t in [dark, light] {
        for (name, tone) in [("accent", t.accent), ("success", t.success), ("warning", t.warning), ("error", t.error), ("muted", t.text_muted)] {
            let tint = t.tint(tone);
            assert!(contrast(t.text, tint) >= 4.5, "{:?}: text on the {name} tint is {:.2}:1", t.scheme, contrast(t.text, tint));
        }
    }
    // How far the tint is from the surface, as a colour: a dark surface's tint must move as far
    // as a white one's to be seen as one (its luminance contrast is no measure of a tint's hue).
    let apart = |a: egui::Color32, b: egui::Color32| {
        let d = |x: u8, y: u8| (f32::from(x) - f32::from(y)).powi(2);
        (d(a.r(), b.r()) + d(a.g(), b.g()) + d(a.b(), b.b())).sqrt()
    };
    let tones: [Tone; 3] = [("accent", |t| t.accent), ("success", |t| t.success), ("warning", |t| t.warning)];
    for (name, tone) in tones {
        let seen = |t: &Tokens| apart(t.tint(tone(t)), t.surface);
        assert!(
            seen(&dark) >= seen(&light),
            "the {name} tint is fainter in the dark theme ({:.0}) than in the light ({:.0})",
            seen(&dark),
            seen(&light)
        );
    }
}

/// Accents a desktop may give that are hard to serve: too pale, too dark, too loud, or grey.
const HOSTILE: [(&str, u32); 8] = [
    ("pale yellow", 0xFFF3A0),
    ("near-white", 0xFAFAFA),
    ("near-black", 0x0A0A0C),
    ("pure red", 0xFF0000),
    ("pure green", 0x00FF00),
    ("saturated blue", 0x0000FF),
    ("mid grey", 0x808080),
    ("this desktop's purple", 0x9141AC),
];

fn hex(c: u32) -> egui::Color32 {
    egui::Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

/// Every rule an accent's tokens keep, said by the one that fails.
fn accent_rules(t: &Tokens, what: &str) {
    let accent = egui::Color32::from_rgb(t.accent.r(), t.accent.g(), t.accent.b());
    for surface in accent::text_surfaces(t) {
        assert!(contrast(accent, surface) >= 4.5, "{what} {:?}: the accent as text on {surface:?} is {:.2}:1", t.scheme, contrast(accent, surface));
        assert!(
            contrast(t.accent_muted, surface) >= 4.5,
            "{what} {:?}: accent_muted on {surface:?} is {:.2}:1",
            t.scheme,
            contrast(t.accent_muted, surface)
        );
    }
    for black in [0, 20, 40] {
        let button = accent::over(accent, egui::Color32::BLACK, black);
        assert!(
            contrast(t.on_accent, button) >= 4.5,
            "{what} {:?}: text on the accent button ({black} of black) is {:.2}:1",
            t.scheme,
            contrast(t.on_accent, button)
        );
    }
    for (name, bg) in [
        ("a selected row", accent::over(t.frame, accent, t.accent_soft.a())),
        ("selected text", accent::over(t.surface, accent, t.selection.a())),
        ("the accent's badge", t.tint(accent)),
    ] {
        assert!(contrast(t.text, bg) >= 4.5, "{what} {:?}: text on {name} is {:.2}:1", t.scheme, contrast(t.text, bg));
    }
    // The focus ring and an active field's outline, beside the controls' own outline.
    assert!(contrast(accent, t.surface) >= 3.0 && contrast(t.control_border, t.surface) >= 3.0, "{what} {:?}: the ring", t.scheme);
}

#[test]
fn texcraft_s_own_tokens_keep_the_accent_rules() {
    for t in [Tokens::dark(), Tokens::light()] {
        accent_rules(&t, "TeXCraft's");
    }
}

#[test]
fn hostile_desktop_accents_are_derived_and_keep_every_rule() {
    for (name, c) in HOSTILE {
        for own in [Tokens::dark(), Tokens::light()] {
            let t = accent::derive(&own, hex(c)).unwrap_or_else(|| panic!("{name} {:?}: no lightness serves it", own.scheme));
            accent_rules(&t, name);
        }
    }
}

#[test]
fn the_palette_keeps_every_rule_and_needs_little_change_in_the_light_theme() {
    for n in accent::PALETTE {
        for own in [Tokens::dark(), Tokens::light()] {
            let t = accent::derive(&own, n.base).unwrap_or_else(|| panic!("{} {:?}: no lightness serves it", n.key, own.scheme));
            accent_rules(&t, n.key);
        }
        // Chosen so that the light theme takes it as it is, or nearly.
        let light = accent::derive(&Tokens::light(), n.base).map(|t| t.accent);
        let moved = light.map_or(f64::INFINITY, |a| (accent::Lch::of(a).l - accent::Lch::of(n.base).l).abs());
        assert!(moved < 0.03, "{}: the light theme moved its lightness by {moved:.3}", n.key);
    }
}

#[test]
fn texcraft_s_blue_comes_out_of_the_derivation_as_it_went_in() {
    let near = |a: egui::Color32, b: egui::Color32| {
        [a.r().abs_diff(b.r()), a.g().abs_diff(b.g()), a.b().abs_diff(b.b()), a.a().abs_diff(b.a())].iter().all(|d| *d <= 1)
    };
    for own in [Tokens::dark(), Tokens::light()] {
        let t = accent::derive(&own, Tokens::light().accent).expect("TeXCraft's blue derives");
        for (name, a, b) in [
            ("accent", t.accent, own.accent),
            ("accent_muted", t.accent_muted, own.accent_muted),
            ("on_accent", t.on_accent, own.on_accent),
            ("accent_soft", t.accent_soft, own.accent_soft),
            ("selection", t.selection, own.selection),
        ] {
            assert!(near(a, b), "{:?}: {name} became {a:?}, from {b:?}", own.scheme);
        }
    }
}

/// Distinct choices stay distinct: two palette colours do not derive to the same accent.
#[test]
fn the_palette_s_colours_stay_apart_in_both_themes() {
    for own in [Tokens::dark(), Tokens::light()] {
        let accents: Vec<_> = accent::PALETTE.iter().filter_map(|n| accent::derive(&own, n.base)).map(|t| accent::Lch::of(t.accent)).collect();
        for (i, a) in accents.iter().enumerate() {
            for b in &accents[i + 1..] {
                let apart = (a.l - b.l).abs() + (a.c - b.c).abs() + (a.c.min(b.c) * ((a.h - b.h).to_radians() / 2.0).sin().abs() * 2.0);
                assert!(apart > 0.03, "{:?}: two palette colours derive to nearly one ({a:?}, {b:?})", own.scheme);
            }
        }
    }
}

#[test]
fn a_mark_on_a_pdf_page_keeps_its_outline_on_the_paper_in_both_themes() {
    // A comment's marker (#186) is drawn on the page: white, or the dimmed paper.
    for t in [Tokens::dark(), Tokens::light()] {
        for paper in [egui::Color32::WHITE, t.page_dim] {
            let outline = blend(paper, t.page_mark);
            assert!(contrast(outline, paper) >= 3.0, "{:?}: page_mark on {paper:?} is {:.2}:1", t.scheme, contrast(outline, paper));
        }
    }
}

/// The framework components (the Keyboard Shortcuts dialog) draw from craft-theme's tokens, made
/// from TeXCraft's own: resolved through craft-theme, in both modes and with every accent, each
/// colour they share is TeXCraft's, and none fails craft-theme's contrast rules.
#[test]
fn framework_components_resolve_to_texcraft_colours_with_every_accent() {
    use craft_theme::{Appearance, Contrast, Mode, Size, TextSize, resolve};
    use texcraft_ui_egui::framework_theme::theme_def;
    let rgba = |c: egui::Color32| craft_theme::Rgba([c.r(), c.g(), c.b(), 255]);
    let sources = std::iter::once(accent::TEXCRAFT).chain(accent::PALETTE.iter().map(|n| n.key));
    for source in sources {
        let (light, dark) = (accent::apply(Tokens::light(), source, None), accent::apply(Tokens::dark(), source, None));
        let def = theme_def(&light, &dark).unwrap_or_else(|| panic!("{source}: craft-theme refused the theme"));
        for (mode, t) in [(Mode::Light, &light), (Mode::Dark, &dark)] {
            let appearance =
                Appearance { mode, contrast: Contrast::Standard, size: Size::Comfortable, text_size: TextSize::Small, reduced_motion: false };
            let resolved = resolve(&def, appearance, None);
            let c = &resolved.tokens.color;
            for (name, theirs, ours) in [
                ("panel", c.surface.panel, t.frame),
                ("raised", c.surface.raised, t.raised),
                ("text", c.text.normal, t.text),
                ("muted text", c.text.muted, t.text_muted),
                ("accent fill", c.accent.fill, t.accent),
                ("text on the accent", c.text.on_accent_fill, t.on_accent),
                ("focus", c.line.focus, t.accent),
                ("selected row", c.state.selected, blend(t.frame, t.accent_soft)),
                ("divider", c.line.divider, t.separator),
                ("error", c.status.bad.text, t.error),
            ] {
                assert_eq!(theirs, rgba(ours), "{source}, {mode:?}: the framework's {name} is not TeXCraft's");
            }
            assert!(resolved.warnings.is_empty(), "{source}, {mode:?}: {:?}", resolved.warnings);
        }
    }
}
