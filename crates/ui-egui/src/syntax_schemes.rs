//! The colour schemes of the source (Settings › Appearance › Syntax colours, #222): sets of syntax
//! colours to start from, for the light theme and the dark one. They are TeXCraft's own: hues
//! chosen for each scheme, their lightness worked out (in OKLCH) so that each reads at 4.5:1 or
//! more on the editor's background and on the shade between matching brackets, 7:1 in High
//! Contrast. In Colour-Blind Friendly the commands, environments, formulas and comments stay
//! apart in simulations of the three kinds of colour blindness.

/// A scheme beside the theme's own colours.
pub struct SyntaxScheme {
    /// Its name in the preferences and in `view.syntax_scheme`.
    pub id: &'static str,
    pub name: &'static str,
    /// `0xRRGGBB` for the kinds of text, in the order of [`crate::syntax_colors::COLORS`].
    pub light: [u32; 6],
    pub dark: [u32; 6],
}

/// The theme's own colours, as a scheme.
pub const OWN: &str = "texcraft";

/// The schemes, in the order Settings shows them after TeXCraft's own.
pub const SCHEMES: [SyntaxScheme; 8] = [
    SyntaxScheme {
        id: "warm",
        name: tn!("Warm"),
        light: [0x9F3A21, 0x8D3665, 0x5F6718, 0x7A4408, 0x805F00, 0x766758],
        dark: [0xFF987E, 0xFA98C7, 0xC9D487, 0xF8B985, 0xF9D280, 0xAC9D8C],
    },
    SyntaxScheme {
        id: "forest",
        name: tn!("Forest"),
        light: [0x1D6835, 0x874901, 0x056678, 0x4D5A19, 0x805F00, 0x5B6E67],
        dark: [0x85CF95, 0xFAB57B, 0x74D9F1, 0xC8DA96, 0xFCD176, 0x90A39C],
    },
    SyntaxScheme {
        id: "berry",
        name: tn!("Berry"),
        light: [0x693DA4, 0xAA2960, 0x03648C, 0x364890, 0x9B4630, 0x6C6777],
        dark: [0xBF9BFE, 0xFF87AF, 0x7ED0FF, 0xA3BAFF, 0xFEBBA9, 0xA29CAD],
    },
    SyntaxScheme {
        id: "classic",
        name: tn!("Classic"),
        light: [0x0C4CC6, 0xAD272B, 0x037434, 0x782EB4, 0x8A5B00, 0x696969],
        dark: [0x7CAAFE, 0xFE827B, 0x64D883, 0xC793FF, 0xFDBA54, 0x9D9D9D],
    },
    SyntaxScheme {
        id: "soft",
        name: tn!("Soft"),
        light: [0x3F658B, 0x87563F, 0x3F6E56, 0x705982, 0x736338, 0x656C74],
        dark: [0x91BAE4, 0xE2A990, 0x92C4A8, 0xC6ACDA, 0xCCBA8C, 0x969EA6],
    },
    SyntaxScheme {
        id: "high-contrast",
        name: tn!("High Contrast"),
        light: [0x0039A9, 0x970007, 0x015524, 0x6E019E, 0x5E4500, 0x505050],
        dark: [0xA0C2FF, 0xFFACA0, 0x73EF93, 0xDCAFFE, 0xFFD783, 0xC0C0C0],
    },
    SyntaxScheme {
        id: "colour-blind-friendly",
        name: tn!("Colour-Blind Friendly"),
        light: [0x00459A, 0xA74D02, 0x017393, 0x383E49, 0x6A5302, 0x6B6B6B],
        dark: [0x62A1FE, 0xFE9A5E, 0x71D8FE, 0xDAE2EF, 0xF4C947, 0x9D9D9D],
    },
    SyntaxScheme {
        id: "one-accent",
        name: tn!("One Accent"),
        light: [0x1D5098, 0x2F61AB, 0x3E4550, 0x59606B, 0x59606B, 0x686B71],
        dark: [0xABCDFE, 0x82B5FF, 0xE4EDFA, 0xB1B9C6, 0xB1B9C6, 0x9A9EA4],
    },
];
