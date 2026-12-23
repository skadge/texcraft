//! The source's syntax colours (Settings › Appearance › Syntax colours, #222): each kind of text
//! in the source can have a colour of the user's, in the light theme and in the dark one, over
//! those of the colour scheme (`syntax_schemes`). What was chosen is kept in the preferences as `#rrggbb`, by theme and kind; a
//! value that cannot be read counts as none. [`COLORS`] is the one list of what can be changed.

use std::collections::BTreeMap;

use egui::Color32;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::control::hex;
use crate::syntax_schemes::{OWN, SCHEMES, SyntaxScheme};
use crate::theme::{Scheme, Tokens, contrast};
use crate::{App, settings, widgets};

/// A colour that can be changed: a token, with its name and how well it reads.
pub struct SyntaxColor {
    /// Its name in the preferences and in `view.syntax_color`.
    pub key: &'static str,
    label: &'static str,
    help: &'static str,
    get: fn(&Tokens) -> Color32,
    set: fn(&mut Tokens, Color32),
    /// The contrast to keep at [`CONTRAST_MIN`]: of text in this colour on the editor's background
    /// ([`on_editor`]), or, for a background, of the text drawn over it.
    contrast: fn(&Tokens) -> f32,
}

/// Every colour that can be changed, in the order Settings shows them.
pub const COLORS: [SyntaxColor; 7] = [
    SyntaxColor {
        key: "command",
        label: tn!("Commands"),
        help: tn!("Syntax colour of command names, such as \\section."),
        get: |t| t.syntax_command,
        set: |t, c| t.syntax_command = c,
        contrast: |t| on_editor(t, t.syntax_command),
    },
    SyntaxColor {
        key: "environment",
        label: tn!("Environments"),
        help: tn!("Syntax colour of the names in \\begin{…} and \\end{…}."),
        get: |t| t.syntax_environment,
        set: |t, c| t.syntax_environment = c,
        contrast: |t| on_editor(t, t.syntax_environment),
    },
    SyntaxColor {
        key: "math",
        label: tn!("Math"),
        help: tn!("Syntax colour of formulas and what opens and closes them."),
        get: |t| t.syntax_math,
        set: |t, c| t.syntax_math = c,
        contrast: |t| on_editor(t, t.syntax_math),
    },
    SyntaxColor {
        key: "group",
        label: tn!("Brackets"),
        help: tn!("Syntax colour of braces and square brackets."),
        get: |t| t.syntax_group,
        set: |t, c| t.syntax_group = c,
        contrast: |t| on_editor(t, t.syntax_group),
    },
    SyntaxColor {
        key: "special",
        label: tn!("Special characters"),
        help: tn!("Syntax colour of & ~ ^ _ and #."),
        get: |t| t.syntax_special,
        set: |t, c| t.syntax_special = c,
        contrast: |t| on_editor(t, t.syntax_special),
    },
    SyntaxColor {
        key: "comment",
        label: tn!("Comments"),
        help: tn!("Syntax colour of comments, from % to the end of the line."),
        get: |t| t.syntax_comment,
        set: |t, c| t.syntax_comment = c,
        contrast: |t| on_editor(t, t.syntax_comment),
    },
    SyntaxColor {
        key: "bracket_span",
        label: tn!("Between matching brackets"),
        help: tn!("Syntax colour behind the text between the bracket at the caret and its match."),
        get: |t| t.bracket_span,
        set: |t, c| t.bracket_span = c,
        contrast: over_brackets,
    },
];

/// Text's contrast (standards/accessibility.md); a colour under it is flagged, not refused.
pub const CONTRAST_MIN: f32 = 4.5;

/// The contrast of text in `color` on the editor's background.
fn on_editor(t: &Tokens, color: Color32) -> f32 {
    contrast(color, t.surface)
}

/// The least contrast on the shade between matching brackets of the text it can be behind.
fn over_brackets(t: &Tokens) -> f32 {
    let text = [t.text, t.syntax_command, t.syntax_environment, t.syntax_math, t.syntax_group, t.syntax_special, t.syntax_comment];
    text.into_iter().map(|color| contrast(color, t.bracket_span)).fold(f32::INFINITY, f32::min)
}

/// The colours of `t` that can be changed: what is laid out in them is made again when one does.
pub(crate) fn in_use(t: &Tokens) -> [Color32; COLORS.len()] {
    COLORS.each_ref().map(|c| (c.get)(t))
}

/// Colours chosen, by [`SyntaxColor::key`].
type Chosen = BTreeMap<String, String>;

/// The colours chosen over a scheme's, by theme.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
struct Changes {
    light: Chosen,
    dark: Chosen,
}

impl Changes {
    fn read(saved: &Value) -> Self {
        let read = |scheme| {
            let colors = saved.get(scheme_key(scheme)).and_then(Value::as_object);
            colors.into_iter().flatten().filter_map(|(key, color)| Some((key.clone(), color.as_str()?.to_owned()))).collect()
        };
        Self { light: read(Scheme::Light), dark: read(Scheme::Dark) }
    }
}

/// The colour scheme (`syntax_schemes`) and the colours chosen over it. Text that is no colour is
/// kept but not used; anything else that cannot be read is dropped, and never costs the other
/// preferences.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(from = "Value")]
pub struct SyntaxColors {
    /// [`SyntaxScheme::id`]; the theme's own colours when no scheme has it.
    scheme: String,
    #[serde(flatten)]
    now: Changes,
    /// What was chosen over the schemes not in use, for when they are again.
    aside: BTreeMap<String, Changes>,
}

impl From<Value> for SyntaxColors {
    fn from(saved: Value) -> Self {
        let aside = saved.get("aside").and_then(Value::as_object);
        Self {
            scheme: saved.get("scheme").and_then(Value::as_str).unwrap_or_default().to_owned(),
            now: Changes::read(&saved),
            aside: aside.into_iter().flatten().map(|(id, changes)| (id.clone(), Changes::read(changes))).collect(),
        }
    }
}

impl SyntaxColors {
    fn of(&self, scheme: Scheme) -> &Chosen {
        match scheme {
            Scheme::Light => &self.now.light,
            Scheme::Dark => &self.now.dark,
        }
    }

    fn of_mut(&mut self, scheme: Scheme) -> &mut Chosen {
        match scheme {
            Scheme::Light => &mut self.now.light,
            Scheme::Dark => &mut self.now.dark,
        }
    }

    /// The scheme in use beside the theme's own.
    fn scheme(&self) -> Option<&'static SyntaxScheme> {
        SCHEMES.iter().find(|s| s.id == self.scheme)
    }

    fn scheme_id(&self) -> &'static str {
        self.scheme().map_or(OWN, |s| s.id)
    }

    /// Uses the scheme `id`, with the colours chosen over it before.
    fn use_scheme(&mut self, id: &'static str) {
        let was = self.scheme_id();
        if was != id {
            let changes = std::mem::replace(&mut self.now, self.aside.remove(id).unwrap_or_default());
            if changes != Changes::default() {
                self.aside.insert(was.to_owned(), changes);
            }
            id.clone_into(&mut self.scheme);
        }
    }

    /// `tokens` with the scheme's colours for their theme.
    fn plain(&self, mut tokens: Tokens) -> Tokens {
        if let Some(scheme) = self.scheme() {
            let colors = match tokens.scheme {
                Scheme::Light => scheme.light,
                Scheme::Dark => scheme.dark,
            };
            for (c, color) in COLORS.iter().zip(colors) {
                let [_, r, g, b] = color.to_be_bytes();
                (c.set)(&mut tokens, Color32::from_rgb(r, g, b));
            }
        }
        tokens
    }

    /// `tokens` with the scheme's colours for their theme and those chosen over them.
    pub fn apply(&self, tokens: Tokens) -> Tokens {
        let mut tokens = self.plain(tokens);
        let chosen = self.of(tokens.scheme);
        for c in &COLORS {
            if let Some(color) = chosen.get(c.key).and_then(|text| parse(text)) {
                (c.set)(&mut tokens, color);
            }
        }
        tokens
    }

    /// Keeps `color` for `c` in the theme `scheme`: nothing when it is the colour scheme's own.
    fn choose(&mut self, scheme: Scheme, c: &SyntaxColor, color: Color32) {
        if color == (c.get)(&self.plain(Tokens::for_scheme(scheme))) {
            self.of_mut(scheme).remove(c.key);
        } else {
            self.of_mut(scheme).insert(c.key.to_owned(), hex(color));
        }
    }
}

fn scheme_key(scheme: Scheme) -> &'static str {
    match scheme {
        Scheme::Light => "light",
        Scheme::Dark => "dark",
    }
}

/// The opaque colour `#rrggbb` or `#rgb`.
fn parse(text: &str) -> Option<Color32> {
    let digits = text.strip_prefix('#')?;
    let plain = matches!(digits.len(), 3 | 6) && digits.bytes().all(|b| b.is_ascii_hexdigit());
    if plain { Color32::from_hex(text).ok() } else { None }
}

/// The colour `params` name by its `kind`, if they do.
fn kind_of(params: &Value) -> Result<Option<&'static SyntaxColor>, String> {
    let Some(kind) = params.get("kind") else { return Ok(None) };
    let known = kind.as_str().and_then(|key| COLORS.iter().find(|c| c.key == key));
    known.map(Some).ok_or_else(|| tf!("Give the kind as one of these: {kinds}.", kinds = COLORS.each_ref().map(|c| c.key).join(", ")))
}

/// The `theme` of `params`, if they have one.
fn theme_of(params: &Value) -> Result<Option<Scheme>, String> {
    let Some(theme) = params.get("theme") else { return Ok(None) };
    let known = [Scheme::Light, Scheme::Dark].into_iter().find(|s| theme.as_str() == Some(scheme_key(*s)));
    known.map(Some).ok_or_else(|| tl!("Give the theme as light or dark.").to_owned())
}

fn changed(app: &mut App) {
    app.prefs_changed = true;
    app.rebuild_tokens();
}

fn try_set(app: &mut App, params: &Value) -> Result<(), String> {
    let kind = kind_of(params)?.ok_or_else(|| tl!("Give the kind of text to colour.").to_owned())?;
    let scheme = theme_of(params)?.unwrap_or(app.tokens.scheme);
    let color = params.get("color").and_then(Value::as_str).and_then(parse);
    let color = color.ok_or_else(|| tl!("Give the colour as #rrggbb.").to_owned())?;
    app.prefs.syntax_colors.choose(scheme, kind, color);
    changed(app);
    Ok(())
}

/// `view.syntax_color {kind, color, theme?}`: a kind's colour in a theme, the one in use without
/// one; with no parameters, Settings › Appearance, where they are chosen.
pub(crate) fn set(app: &mut App, params: &Value) {
    if params.as_object().is_none_or(serde_json::Map::is_empty) {
        settings::open(app, &json!({"tab": "appearance"}));
    } else if let Err(e) = try_set(app, params) {
        app.view.status = Some((e, true));
    }
}

/// `view.syntax_color.reset {kind?, theme?}`: the colour scheme's own colour again, for every kind
/// without one, in both themes without one.
pub(crate) fn reset(app: &mut App, params: &Value) {
    let (kind, theme) = match (kind_of(params), theme_of(params)) {
        (Ok(kind), Ok(theme)) => (kind, theme),
        (Err(e), _) | (_, Err(e)) => {
            app.view.status = Some((e, true));
            return;
        }
    };
    for scheme in [Scheme::Light, Scheme::Dark] {
        if theme.is_none_or(|t| t == scheme) {
            let chosen = app.prefs.syntax_colors.of_mut(scheme);
            match kind {
                Some(c) => drop(chosen.remove(c.key)),
                None => chosen.clear(),
            }
        }
    }
    changed(app);
}

/// `view.syntax_scheme {scheme}`: the colours to start from, in both themes. What was chosen over
/// the scheme left is kept for when it is used again. With no parameters, Settings › Appearance.
pub(crate) fn set_scheme(app: &mut App, params: &Value) {
    if params.as_object().is_none_or(serde_json::Map::is_empty) {
        settings::open(app, &json!({"tab": "appearance"}));
        return;
    }
    let ids = || std::iter::once(OWN).chain(SCHEMES.iter().map(|s| s.id));
    match ids().find(|id| params.get("scheme").and_then(Value::as_str) == Some(id)) {
        Some(id) => {
            app.prefs.syntax_colors.use_scheme(id);
            changed(app);
        }
        None => {
            let schemes = ids().collect::<Vec<_>>().join(", ");
            app.view.status = Some((tf!("Give the scheme as one of these: {schemes}.", schemes = schemes), true));
        }
    }
}

/// The scheme and the colours of both themes for `ui.inspect`: each with its contrast, and whether it was changed.
pub(crate) fn inspect(app: &App) -> Value {
    let of = |scheme| {
        let own = app.prefs.syntax_colors.plain(Tokens::for_scheme(scheme));
        let t = app.prefs.syntax_colors.apply(own);
        let colors = COLORS.iter().map(|c| {
            let color = (c.get)(&t);
            let ratio = (c.contrast)(&t);
            let entry = json!({"color": hex(color), "contrast": ratio, "low_contrast": ratio < CONTRAST_MIN, "changed": color != (c.get)(&own)});
            (c.key.to_owned(), entry)
        });
        Value::Object(colors.collect())
    };
    json!({"scheme": app.prefs.syntax_colors.scheme_id(), "light": of(Scheme::Light), "dark": of(Scheme::Dark)})
}

/// The part of [`SAMPLE`] shown as between matching brackets.
const SAMPLE_SPAN: &str = "{i\\pi}";

/// A bit of LaTeX with every kind in it.
const SAMPLE: &str = "\\begin{center} % a comment\n  Euler~: $e^{i\\pi} + 1 = 0$\n\\end{center}";

/// The theme whose colours Settings shows: the one in use, until the other is chosen, and again
/// once the theme in use changes.
fn shown_scheme(ui: &egui::Ui, in_use: Scheme) -> Scheme {
    let chosen: Option<(Scheme, Scheme)> = ui.data(|d| d.get_temp(shown_key()));
    chosen.filter(|(_, then)| *then == in_use).map_or(in_use, |(scheme, _)| scheme)
}

fn shown_key() -> egui::Id {
    egui::Id::unique("texcraft-settings-syntax-theme")
}

/// The section's settings: the theme, a row for each colour, what they give, and Reset All.
pub(crate) fn section(app: &mut App, ui: &mut egui::Ui, t: &Tokens, searching: bool) {
    let mut scheme = shown_scheme(ui, t.scheme);
    let help = tl!("The colours to start from, in both themes. A colour changed below stays with the scheme it was changed in.");
    settings::setting(ui, t, tl!("Syntax colour scheme"), help, |ui| {
        let mut choices = vec![(OWN, "TeXCraft".to_owned())];
        choices.extend(SCHEMES.iter().map(|s| (s.id, crate::i18n::t(s.name).to_owned())));
        let now = app.prefs.syntax_colors.scheme_id();
        let (response, chosen) =
            widgets::select(ui, "settings-syntax-scheme", tl!("Syntax colour scheme"), t.settings_field_width, &now, None, &choices);
        if let Some(id) = chosen {
            crate::ui_cmd::run_with(app, "view.syntax_scheme", &json!({"scheme": id}));
        }
        Some(response)
    });
    let help = tl!("The light and the dark theme each have their own colours for the source.");
    settings::setting(ui, t, tl!("Syntax colours of"), help, |ui| {
        let schemes = [Scheme::Light, Scheme::Dark];
        let selected = schemes.iter().position(|s| *s == scheme).unwrap_or(0);
        let options = [(tl!("Light theme"), None), (tl!("Dark theme"), None)];
        if let Some(chosen) = widgets::segmented(ui, t, "settings-syntax-theme", &options, selected).and_then(|i| schemes.get(i)) {
            scheme = *chosen;
            ui.data_mut(|d| d.insert_temp(shown_key(), (scheme, t.scheme)));
        }
        None
    });
    let theirs = app.prefs.syntax_colors.apply(Tokens::for_scheme(scheme));
    for c in &COLORS {
        row(app, ui, t, &theirs, c);
    }
    if !searching {
        sample(ui, &theirs);
    }
    let help = match scheme {
        Scheme::Light => tl!("Every syntax colour of the light theme as the colour scheme has it."),
        Scheme::Dark => tl!("Every syntax colour of the dark theme as the colour scheme has it."),
    };
    let any = !app.prefs.syntax_colors.of(scheme).is_empty();
    settings::setting_below(ui, t, tl!("Reset syntax colours"), help, |ui| {
        if ui.add_enabled(any, egui::Button::new(tl!("Reset All"))).clicked() {
            crate::ui_cmd::run_with(app, "view.syntax_color.reset", &json!({"theme": scheme_key(scheme)}));
        }
    });
}

/// A colour's row: a well that opens a picker, its digits, Reset, and a warning in words while it
/// is hard to read. `theirs` are the tokens of the theme shown, with the colours chosen.
fn row(app: &mut App, ui: &mut egui::Ui, t: &Tokens, theirs: &Tokens, c: &SyntaxColor) {
    let name = crate::i18n::t(c.label);
    let scheme = theirs.scheme;
    let of = match scheme {
        Scheme::Light => tl!("In the light theme."),
        Scheme::Dark => tl!("In the dark theme."),
    };
    let help = format!("{} {of}", crate::i18n::t(c.help));
    settings::setting_below(ui, t, name, &help, |ui| {
        let now = (c.get)(theirs);
        let mut picked = now;
        let well = egui::color_picker::color_edit_button_srgba(ui, &mut picked, egui::color_picker::Alpha::Opaque);
        let well = well.accessible_name(name);
        // An outline, so that a colour near the surface's still shows as a control.
        ui.painter().rect_stroke(well.rect, t.corner(), egui::Stroke::new(1.0, t.control_border), egui::StrokeKind::Inside);
        widgets::focus_ring(ui, t, &well, well.rect, t.corner());
        let mut new = (well.changed() && picked != now).then_some(picked);
        if let Some(typed) = digits(ui, t, c.key, &tf!("{name}: colour in hexadecimal", name = name), now) {
            new = Some(typed);
        }
        let kept = app.prefs.syntax_colors.of(scheme).contains_key(c.key);
        let reset = ui.add_enabled(kept, egui::Button::new(tl!("Reset"))).accessible_name(tf!("Reset: {name}", name = name));
        if reset.clicked() {
            crate::ui_cmd::run_with(app, "view.syntax_color.reset", &json!({"kind": c.key, "theme": scheme_key(scheme)}));
        } else if let Some(color) = new.filter(|color| *color != now) {
            crate::ui_cmd::run_with(app, "view.syntax_color", &json!({"kind": c.key, "theme": scheme_key(scheme), "color": hex(color)}));
        }
        let ratio = (c.contrast)(theirs);
        if ratio < CONTRAST_MIN {
            ui.end_row();
            // Rounded down, so that a colour just short of the minimum does not read as having it.
            let shown = crate::i18n::number(f64::from((ratio * 10.0).floor() / 10.0), 1);
            let least = crate::i18n::number(f64::from(CONTRAST_MIN), 1);
            // Named, as a screen reader says it by itself when it appears.
            let said = tf!("{name}: hard to read. The contrast is {ratio}:1, under {least}:1.", name = name, ratio = shown, least = least);
            let label = ui.add(egui::Label::new(egui::RichText::new(&said).color(t.warning)).wrap());
            crate::status::announce(ui, &label, &said);
        }
    });
}

/// A field over a colour's digits, `#rrggbb`: the colour typed in this pass. Six digits are used as
/// they are typed, three (`#rgb`) on leaving the field, and what is no colour is then dropped.
fn digits(ui: &mut egui::Ui, t: &Tokens, key: &str, name: &str, color: Color32) -> Option<Color32> {
    let id = egui::Id::unique(("settings-syntax-digits", key));
    let draft = id.with("draft");
    let mut text = ui.data(|d| d.get_temp::<String>(draft)).unwrap_or_else(|| hex(color));
    let field = egui::TextEdit::singleline(&mut text).id(id).font(egui::TextStyle::Monospace).desired_width(t.settings_field_width / 2.5);
    let r = ui.add(field).accessible_name(name);
    let typed = text.trim().trim_start_matches('#');
    let new = parse(&format!("#{typed}")).filter(|_| (r.changed() && typed.len() == 6) || r.lost_focus());
    if r.has_focus() {
        ui.data_mut(|d| d.insert_temp(draft, text));
    } else {
        ui.data_mut(|d| d.remove::<String>(draft));
    }
    new
}

/// [`SAMPLE`] as the source shows it in the theme of `theirs`.
fn sample(ui: &mut egui::Ui, theirs: &Tokens) {
    let mut job = egui::text::LayoutJob::default();
    let span = SAMPLE.find(SAMPLE_SPAN).map_or(0..0, |at| at..at + SAMPLE_SPAN.len());
    for token in texcraft_latex::lex(SAMPLE) {
        let piece = SAMPLE.get(token.range.clone()).unwrap_or_default();
        let mut format = egui::TextFormat::simple(theirs.code_font(), theirs.syntax(token.kind));
        if span.contains(&token.range.start) {
            format.background = theirs.bracket_span;
        }
        job.append(piece, 0.0, format);
    }
    settings::note(ui, theirs, |ui| {
        let margin = egui::Margin::same((theirs.unit * 2.5) as i8);
        let frame = egui::Frame::new().fill(theirs.surface).stroke(theirs.hairline()).corner_radius(theirs.corner()).inner_margin(margin);
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(job);
        });
    });
}
