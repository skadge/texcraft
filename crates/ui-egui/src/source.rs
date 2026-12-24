//! TeXCraft's source editor widget (docs/ROADMAP.md): a [`Buffer`] laid out one
//! galley per line, with the gutter, the caret line's band, selection, search matches and the
//! caret painted around it.
//!
//! - **Input** comes in the order the platform sent it through the input method's [`Composer`]:
//!   typed and committed text, keys, line breaks, clipboard events and the IME's corrections. The
//!   marked text of a composition is painted at the caret.
//! - **Key bindings** are the standard ones, or Vim's ([`Vim`]) when the setting is on. In Vim
//!   mode, Vim's Ctrl keys are taken from the input before the window's shortcuts see them
//!   ([`SourceEditor::claim_keys`]); the others (Ctrl+S) still run the window's commands.
//! - **Folding:** environments, sections and the preamble fold ([`texcraft_latex::fold`]) from
//!   their gutter marker, the Fold commands or Vim's `z` keys. A folded region keeps its first line,
//!   with a "…" chip, and its other lines take no room; folds follow edits through buffer marks,
//!   and open when the caret lands inside or the region's structure breaks.
//! - **Several carets** (outside Vim mode): Alt+click adds or removes a caret, Cmd+D selects the
//!   word at the caret and then each next occurrence of it. Typing, Backspace, Delete, Enter, Tab
//!   and the arrows, Home and End act at every caret, an edit at all of them undone as one; Escape
//!   returns to one caret. Other commands act on the primary caret.
//! - **Accessibility:** the editor is an editable multi-line text node with its value, caret and
//!   selection, one text run per line. Escape leaves the editor in the standard bindings, and F6
//!   moves between regions in both, so the keyboard is never trapped.
//!
//! - **Highlighting:** LaTeX by [`texcraft_latex::lex`]; a `.bib` file's entries by
//!   [`texcraft_latex::lex_bib`], with the LaTeX of its values coloured too ([`Syntax`]).
//!
//! The widget knows nothing of projects or sessions: the editor pane hands it a document and reads
//! back whether the text changed and what Vim asked the window to do.

use std::sync::Arc;

use crate::ime::{Composer, Edit};
use egui::text::{CCursor, LayoutJob, TextFormat};
use egui::{Align2, Galley, Pos2, Rect, Sense, Vec2, pos2, vec2};
use texcraft_buffer::{Bias, Buffer, Change, EditKind, MarkId, Range, Selection, Transaction};
use texcraft_engine::Severity;
use texcraft_latex::fold::{FoldKind, FoldRegion};
use texcraft_vim::{Ctx, Effect, Fold, Key, Mode, Vim};

use crate::icons;
use crate::theme::Tokens;

/// The theme's text colour, the source font and the syntax colours.
type ThemeKey = (egui::Color32, egui::FontId, [egui::Color32; crate::syntax_colors::COLORS.len()]);

/// One file's text, where its caret is, and what of it is folded.
#[derive(Debug, Clone, Default)]
pub(crate) struct Doc {
    pub buffer: Buffer,
    pub selection: Selection,
    /// The folded regions: a mark at the start of each one's first line, which follows edits, and
    /// what the region is. A fold whose region is no longer there (its structure broke) unfolds.
    folds: Vec<(MarkId, FoldKind)>,
    /// How its text is coloured.
    pub syntax: Syntax,
    /// Where its view was when another file was shown: a mark at the start of the line then
    /// first in view, which follows edits, and how far below that line's top the view began.
    view: Option<(MarkId, f32)>,
}

impl Doc {
    pub fn new(text: &str) -> Self {
        Self { buffer: Buffer::new(text), selection: Selection::point(0), folds: Vec::new(), syntax: Syntax::default(), view: None }
    }
}

/// The language a document's text is coloured as.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Syntax {
    #[default]
    Latex,
    /// A `.bib` file (#100).
    Bib,
}

/// Whether a fold of `kind` still stands for `region`: the same environment, or a heading of the
/// same level (its title may change), or the preamble.
fn same_kind(fold: &FoldKind, region: &FoldKind) -> bool {
    match (fold, region) {
        (FoldKind::Section { level: a, .. }, FoldKind::Section { level: b, .. }) => a == b,
        _ => fold == region,
    }
}

/// What a region is, for its fold marker's name and the announcements.
fn describe(kind: &FoldKind) -> String {
    match kind {
        FoldKind::Section { title, .. } => tl!("section {title}").replace("{title}", title),
        FoldKind::Environment(name) => tl!("environment {name}").replace("{name}", name),
        FoldKind::Preamble => tl!("the preamble").to_owned(),
    }
}

/// Diagnostics by line (from 0): the most severe one's severity and message.
pub(crate) type Markers = std::collections::HashMap<u32, (Severity, String)>;

#[derive(Default)]
struct Layout {
    version: u64,
    width: f32,
    /// What the jobs were made with, so a change of the theme, the size or a colour rebuilds them.
    theme: ThemeKey,
    /// One per line, rebuilt when the text changes.
    jobs: Vec<LayoutJob>,
    /// Laid out every frame: egui keeps the galleys of unchanged jobs, and they follow its font
    /// atlas, which a kept galley would not.
    galleys: Vec<Arc<Galley>>,
    /// Each line's top, from the text's top; one more entry for the end.
    tops: Vec<f32>,
}

/// Where a frame paints: the editor's rectangle, the text's top left, the gutter's width, the
/// lines shown, and whether the editor has the keyboard.
struct Area {
    rect: Rect,
    origin: Pos2,
    gutter: f32,
    lines: (usize, usize),
    focused: bool,
    bracket: Option<AtCaret>,
}

/// The bracket the caret is next to, and its match when it has one.
#[derive(Clone, Copy, PartialEq, Eq)]
struct AtCaret {
    at: usize,
    mate: Option<usize>,
}

/// What a frame of the editor did.
#[derive(Default)]
pub(crate) struct Output {
    /// The text changed.
    pub changed: bool,
    /// The caret's line and column, from 0.
    pub caret: (usize, usize),
    /// What Vim asked the window to do.
    pub effects: Vec<Effect>,
    /// Ask the language server for completions at this line and column (characters, from 0).
    pub complete_at: Option<(usize, usize)>,
    /// Go to the definition of what is at this line and column (Ctrl+click, F12).
    pub definition_at: Option<(usize, usize)>,
    /// Ask what the thing the pointer rests on is (its line and column).
    pub hover_at: Option<(usize, usize)>,
    /// Ask the language server for the fixes of the problems on this line (from 0).
    pub fixes_for: Option<usize>,
    /// Apply this fix.
    pub apply_fix: Option<texcraft_engine::Fix>,
    /// Run this command of a spelling or grammar popup (Add to Dictionary, Ignore, Turn Off This
    /// Rule) on its problem.
    pub popup_action: Option<(&'static str, Problem)>,
    /// Explain the build's message on this line (from 0) with AI.
    pub explain: Option<usize>,
    /// Cancel the AI request in flight.
    pub cancel_ai: bool,
    /// The next words shown after the caret were taken with Tab (true) or dismissed with Escape.
    pub ghost: Option<bool>,
    /// What was being dragged was let go over the text, at this position.
    pub dropped_at: Option<usize>,
    /// Something to tell the user (and announce): a fold or an unfold.
    pub announce: Option<String>,
    /// The text's response, for its context menu.
    pub response: Option<egui::Response>,
}

/// A problem in the text: a build's message or the language server's hint, on chars `start..end`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Problem {
    pub start: usize,
    pub end: usize,
    pub line: usize,
    pub severity: Severity,
    pub message: String,
    pub help: Vec<String>,
    /// The build's own fixes of it (a hint's come from the language server when asked).
    pub fixes: Vec<texcraft_engine::Fix>,
    /// A build's message (AI can explain it), not the language server's hint.
    pub build: bool,
    /// A misspelled word: its fixes are the dictionary's spellings.
    pub spelling: bool,
    /// A grammar problem: its fixes are its replacements.
    pub grammar: Option<GrammarMark>,
}

/// What a grammar problem is, for Ignore and Turn Off This Rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GrammarMark {
    /// As `grammar.ignore` takes it.
    pub id: String,
    /// Harper's rule; `None` for one the model found.
    pub rule: Option<String>,
}

/// How a problem is underlined: the shape tells kinds apart as well as the colour.
#[derive(Clone, Copy)]
enum Line {
    Wavy,
    Dotted,
    Double,
}

/// One problem a popup shows: its message, help and fixes.
pub(crate) struct PopupItem {
    pub problem: Problem,
    /// The fixes, once the editor pane asked the language server (with Fix All last).
    pub fixes: Option<Vec<texcraft_engine::Fix>>,
    /// For a build message, when a model is connected: its explanation, if asked for, and whether
    /// a request is in flight. The editor pane sets it every frame, on the first build message.
    pub ai: Option<(Option<texcraft_engine::ai::Explanation>, Option<String>)>,
}

impl PopupItem {
    fn new(problem: Problem) -> Self {
        let fixes = (!problem.fixes.is_empty()).then(|| problem.fixes.clone());
        Self { problem, fixes, ai: None }
    }
}

/// The popup of problems: one under the pointer, a misspelled word's, or every problem of a line
/// (from its gutter marker or Quick Fix), most severe first.
pub(crate) struct ProblemPopup {
    pub items: Vec<PopupItem>,
    /// Where it opens, on screen.
    at: Pos2,
    /// Opened from the keyboard or the gutter (Quick Fix, a marker): it stays until Escape, a fix
    /// or a click elsewhere, and Up/Down choose among all its fixes.
    pinned: bool,
    selected: usize,
    /// Drawn once already: a click in the frame it opened (on the marker, a menu) is not one
    /// elsewhere.
    shown: bool,
}

impl ProblemPopup {
    fn new(items: Vec<PopupItem>, at: Pos2, pinned: bool) -> Self {
        Self { items, at, pinned, selected: 0, shown: false }
    }

    /// Its first problem: the only one of a popup the pointer opened.
    pub fn problem(&self) -> Option<&Problem> {
        self.items.first().map(|i| &i.problem)
    }

    /// A misspelled word's or a grammar problem's popup, drawn small.
    fn compact(&self) -> bool {
        matches!(self.items.as_slice(), [only] if only.problem.spelling || only.problem.grammar.is_some())
    }

    /// The fixes it lists, in order, for Up/Down and Enter.
    fn shown_fixes(&self) -> Vec<texcraft_engine::Fix> {
        self.items.iter().flat_map(shown_fixes).collect()
    }

    /// The commands it offers after its fixes: a lone spelling or grammar problem's.
    fn actions(&self) -> Vec<(&'static str, &'static str)> {
        match self.items.as_slice() {
            [only] => popup_actions(&only.problem),
            _ => Vec::new(),
        }
    }
}

/// Replacements a spelling or grammar popup offers, at most.
pub(crate) const POPUP_FIXES: usize = 5;

/// The fixes a popup lists for a problem: a spelling or grammar problem's first [`POPUP_FIXES`],
/// the others' all.
fn shown_fixes(item: &PopupItem) -> Vec<texcraft_engine::Fix> {
    let fixes = item.fixes.clone().unwrap_or_default();
    if item.problem.spelling || item.problem.grammar.is_some() { fixes.into_iter().take(POPUP_FIXES).collect() } else { fixes }
}

/// The commands a spelling or grammar popup offers after its replacements, with their labels.
fn popup_actions(problem: &Problem) -> Vec<(&'static str, &'static str)> {
    if problem.spelling {
        return vec![("edit.spelling.add", tl!("Add to Dictionary")), ("edit.spelling.ignore", tl!("Ignore"))];
    }
    match &problem.grammar {
        Some(mark) => {
            let mut v = vec![("edit.grammar.ignore", tl!("Ignore"))];
            if mark.rule.is_some() {
                v.push(("edit.grammar.rule_off", tl!("Turn Off This Rule")));
            }
            v
        }
        None => Vec::new(),
    }
}

/// How a passage of the review is drawn. Struck and underlined text tell a suggestion apart
/// without its colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Mark {
    /// A commented passage: tinted.
    #[default]
    Comment,
    /// Text a suggestion deletes or replaces: struck through.
    Deleted,
    /// Text a suggestion puts in, shown though not in the file: underlined.
    Inserted,
}

/// A passage of the review: tinted under the text in its author's colour, more strongly when its
/// thread is selected, and marked in the gutter; a suggestion's text is also struck through or
/// underlined ([`Mark`]).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Passage {
    pub start: usize,
    pub end: usize,
    pub color: egui::Color32,
    pub selected: bool,
    pub mark: Mark,
}

/// Completions offered at the caret.
/// A snippet's fields being filled in: each field's places, as marks that follow the typing, the
/// field the caret is in, and where the caret goes after the last.
struct Fields {
    groups: Vec<Vec<(MarkId, MarkId)>>,
    current: usize,
    end: MarkId,
}

/// What a screen reader hears when the caret goes to a field.
fn field_said(n: usize, total: usize) -> String {
    tf!("Field {n} of {total}: Tab for the next", n = n, total = total)
}

pub(crate) struct CompletionList {
    pub items: Vec<texcraft_engine::Completion>,
    pub selected: usize,
}

/// How long a line gone to stays highlighted, in seconds.
const FLASH_SECONDS: f64 = 1.5;

/// How long the caret rests next to a bracket without a match before that is said, in seconds: not
/// at each one it passes.
const UNMATCHED_SECONDS: f64 = 0.8;

/// How long the window may take to answer Edit › Paste with the clipboard's text, in seconds.
const PASTE_SECONDS: f64 = 2.0;

/// Rows of the completion list shown at once.
const COMPLETION_ROWS: usize = 8;

/// Room between the gutter and the text, and above the first line.
const TEXT_MARGIN: Vec2 = vec2(4.0, 8.0);

/// What [`SourceEditor::comment_lines`] does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum LineComment {
    Out,
    In,
    Toggle,
}

/// The editor's state across frames (one per editor pane).
pub(crate) struct SourceEditor {
    pub doc: Doc,
    pub vim: Option<Vim>,
    /// Typing an opening bracket adds its closing one, and `\begin{…}` its `\end{…}`.
    pub auto_close: bool,
    /// The text may be read, not edited (watching a live project): assistive technology is
    /// told so, and what is typed is taken back.
    pub read_only: bool,
    composer: Composer,
    layout: Layout,
    /// Reads a `.bib` file's text again only where it changed.
    bib: texcraft_latex::BibLexer,
    /// Where a mouse drag started.
    drag: Option<usize>,
    /// The last click's time and position, and how many clicks it made (word, line).
    clicks: (f64, usize, u8),
    /// The horizontal position kept by Up and Down.
    want_x: Option<f32>,
    /// Bring the caret into view next frame.
    pub reveal: bool,
    /// The width Vim's `gq` and `gw` reflow lines to (#123), as Settings › Editor sets it.
    pub reflow_width: usize,
    /// A scroll asked for by Vim, applied next frame.
    scroll: Option<texcraft_vim::Scroll>,
    /// Keys taken from the input for Vim before the window's shortcuts ran.
    claimed: Vec<egui::Event>,
    /// The first line shown and how many fit.
    view: (usize, usize),
    /// How far down the text is scrolled, as last drawn.
    offset: f32,
    /// The text to keep at the top of the view next frame, after edits made elsewhere
    /// ([`SourceEditor::keep_view`]): a mark at the start of the line that was first, and how far
    /// below that line's top the view began.
    anchor: Option<(MarkId, f32)>,
    /// The find bar's matches (chars, in order) and its current one, painted in the text.
    pub matches: Vec<(usize, usize)>,
    pub current_match: Option<(usize, usize)>,
    /// The problems in the text, underlined by severity.
    pub problems: Vec<Problem>,
    pub popup: Option<ProblemPopup>,
    /// Where the popup was last drawn, so the pointer can move into it.
    popup_rect: Option<Rect>,
    apply_fix: Option<texcraft_engine::Fix>,
    popup_action: Option<(&'static str, Problem)>,
    /// What the popup's AI part asked for: explain (the message's line) or cancel.
    ai_act: Option<Option<usize>>,
    /// A line just gone to (from the PDF, the log, the outline) and when, flashed for a moment.
    flash: Option<(usize, f64)>,
    /// The completion list, while it is open.
    pub completion: Option<CompletionList>,
    /// Ask for completions at the end of this frame.
    wants_completion: bool,
    /// A snippet's fields being filled in.
    fields: Option<Fields>,
    /// A snippet chosen in the completion list, by its id: the window inserts it.
    pub wants_snippet: Option<String>,
    /// The caret's rectangle on screen, for the completion list.
    caret_screen: Option<Rect>,
    /// Where the pointer rests and since when; then what the language server said about it.
    resting: Option<(usize, f64)>,
    pub hover: Option<(usize, String)>,
    /// Go to the definition at this position at the end of the frame.
    wants_definition: Option<usize>,
    /// The commented passages, in order.
    pub passages: Vec<Passage>,
    /// Where the others in a live session are in this file: their carets and selections.
    pub peers: Vec<crate::live::Mark>,
    /// Where the text was drawn last: its top left, and the part of the editor shown, on screen.
    shown: Option<(Pos2, Rect)>,
    /// Something the editor takes is being dragged: show where it would go, and say where it was
    /// let go ([`Output::dropped_at`]).
    pub accept_drop: bool,
    /// When the window was asked for the clipboard's text (Edit › Paste): the paste that comes
    /// back inserts it, even in Vim's Normal mode, where Ctrl+V's paste is Vim's own key.
    paste_asked: Option<f64>,
    /// The text's foldable regions and the text version they are of.
    regions: (Option<u64>, Vec<FoldRegion>),
    /// The text's brackets and the text version they are of, read when the caret is next to one.
    brackets: (Option<u64>, Vec<texcraft_latex::brackets::Bracket>),
    /// The bracket without a match the caret is next to, and since when; no time when an edit left
    /// it so, which is not said: typing goes through it all the time.
    unmatched: Option<(usize, Option<f64>)>,
    /// The text's version in the last frame, to tell the caret's moves from edits.
    seen_version: u64,
    /// The folded regions this frame, as lines (first, last), by their first line, with each
    /// one's mark.
    folded: Vec<(usize, usize, MarkId)>,
    /// Per line: hidden in a fold.
    hidden: Vec<bool>,
    /// A fold or unfold to announce, for [`Output::announce`].
    announce: Option<String>,
    /// The next words a model suggests (AI3), drawn in grey after the caret at this position:
    /// Tab takes them, Escape dismisses them. The editor pane sets them every frame.
    pub ghost: Option<(usize, String)>,
    /// The selection last put in the primary selection (X11, Wayland), so it goes once it settles.
    primary_sent: Option<(usize, usize)>,
    /// Draw the file map at the right edge, named for this file (Settings › Editor › Show the file
    /// map; #156). It hides when the pane is too narrow for it ([`crate::file_map::fits`]).
    pub file_map: Option<String>,
    map: MapState,
}

/// What the file map's blocks were made from: the text's version, the layout's width (its bits)
/// and theme, and the folds.
type MapKey = (u64, u32, ThemeKey, Vec<(usize, usize)>);

/// The file map's state across frames.
#[derive(Default)]
struct MapState {
    key: Option<MapKey>,
    /// Its blocks, in the text's points, in order down the text.
    runs: Vec<crate::file_map::Run<egui::Color32>>,
    /// The band is being dragged, held this far below its top, and how far the strip was
    /// scrolled when the drag began (the pointer moves the band over that drawing).
    grab: Option<(f32, f32)>,
    /// How far the strip's own drawing is scrolled ([`crate::file_map::Geometry::follow`]).
    scrolled: f32,
    /// The editor's scroll offset the map asked for, applied next frame.
    pending: Option<f32>,
    /// The editor's content and view heights, as last drawn.
    frame: Option<(f32, f32)>,
}

impl Default for SourceEditor {
    fn default() -> Self {
        Self {
            doc: Doc::default(),
            vim: None,
            composer: Composer::new(),
            layout: Layout::default(),
            bib: texcraft_latex::BibLexer::default(),
            drag: None,
            clicks: (0.0, 0, 0),
            want_x: None,
            reveal: false,
            reflow_width: 65,
            scroll: None,
            claimed: Vec::new(),
            view: (0, 40),
            offset: 0.0,
            anchor: None,
            matches: Vec::new(),
            current_match: None,
            problems: Vec::new(),
            popup: None,
            popup_rect: None,
            apply_fix: None,
            popup_action: None,
            ai_act: None,
            flash: None,
            completion: None,
            wants_completion: false,
            fields: None,
            wants_snippet: None,
            caret_screen: None,
            resting: None,
            hover: None,
            wants_definition: None,
            auto_close: true,
            read_only: false,
            passages: Vec::new(),
            peers: Vec::new(),
            shown: None,
            accept_drop: false,
            paste_asked: None,
            regions: (None, Vec::new()),
            brackets: (None, Vec::new()),
            unmatched: None,
            seen_version: 0,
            folded: Vec::new(),
            hidden: Vec::new(),
            announce: None,
            ghost: None,
            primary_sent: None,
            file_map: None,
            map: MapState::default(),
        }
    }
}

/// Vim's Ctrl keys, by mode (the command line apart, `line`): taken before the window's
/// shortcuts. Ctrl+W is Vim's everywhere: it deletes a word in Insert mode and on the command
/// line, and starts a window command in Normal and Visual mode, never the window's Close.
fn vim_claims(mode: Mode, line: bool, key: egui::Key) -> bool {
    use egui::Key as K;
    match mode {
        Mode::Insert | Mode::Replace if !line => matches!(key, K::W | K::U | K::O | K::R | K::H | K::OpenBracket),
        // Normal mode's keys, which the command line drops, and its own Ctrl+W, Ctrl+U, Ctrl+H.
        _ => matches!(
            key,
            K::W | K::R | K::D | K::U | K::F | K::B | K::O | K::I | K::V | K::A | K::X | K::E | K::Y | K::N | K::P | K::H | K::J | K::OpenBracket
        ),
    }
}

/// An egui key as Vim's, when Vim has a use for it.
fn vim_key(key: egui::Key, modifiers: egui::Modifiers) -> Option<Key> {
    use egui::Key as K;
    match (key, modifiers.command || modifiers.ctrl, modifiers.shift) {
        (K::ArrowLeft, true, _) => return Some(Key::CtrlLeft),
        (K::ArrowRight, true, _) => return Some(Key::CtrlRight),
        (K::ArrowLeft, false, true) => return Some(Key::ShiftLeft),
        (K::ArrowRight, false, true) => return Some(Key::ShiftRight),
        // The window's Undo and Redo, which Vim has no other use for: one change in every mode.
        (K::Z, true, false) => return Some(Key::Undo),
        (K::Z, true, true) => return Some(Key::Redo),
        _ => {}
    }
    if modifiers.command || modifiers.ctrl {
        let name = key.name();
        let c = match key {
            K::OpenBracket => '[',
            _ if name.len() == 1 => name.chars().next()?.to_ascii_lowercase(),
            _ => return None,
        };
        return Some(Key::Ctrl(c));
    }
    Some(match key {
        K::Escape => Key::Esc,
        K::Enter => Key::Enter,
        K::Backspace => Key::Backspace,
        K::Delete => Key::Delete,
        K::Tab => Key::Tab,
        K::ArrowLeft => Key::Left,
        K::ArrowRight => Key::Right,
        K::ArrowUp => Key::Up,
        K::ArrowDown => Key::Down,
        K::Home => Key::Home,
        K::End => Key::End,
        K::PageUp => Key::PageUp,
        K::PageDown => Key::PageDown,
        // Printable keys arrive as text.
        _ => return None,
    })
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

impl SourceEditor {
    /// Before the window's shortcuts run: in Vim mode, takes Vim's own Ctrl keys from the input
    /// when the editor has the keyboard.
    pub fn claim_keys(&mut self, ctx: &egui::Context, id: egui::Id) {
        let Some(vim) = &self.vim else { return };
        if !ctx.memory(|m| m.has_focus(id)) {
            return;
        }
        let (mode, line) = (vim.mode(), vim.command_line().is_some());
        let mut claimed = Vec::new();
        ctx.input_mut(|i| {
            i.events.retain(|e| match e {
                egui::Event::Key { key, pressed: true, modifiers, .. }
                    if modifiers.command && !modifiers.shift && !modifiers.alt && vim_claims(mode, line, *key) =>
                {
                    claimed.push(e.clone());
                    false
                }
                _ => true,
            });
        });
        self.claimed.extend(claimed);
    }

    /// A new document: Vim's marks and commands in progress belong to the old one.
    /// Runs `change`, which edits the text from elsewhere (an agent, a change made outside
    /// TeXCraft), and keeps the view on the same text: the line that was first in view is first
    /// again next frame, however many lines the edit added or removed above it.
    pub fn keep_view(&mut self, change: impl FnOnce(&mut Doc)) {
        let b = &self.doc.buffer;
        let first = self.view.0.min(b.len_lines().saturating_sub(1));
        let top = self.layout.tops.get(first).copied().unwrap_or(0.0) + TEXT_MARGIN.y;
        let into = self.offset - top;
        let (version, start) = (b.version(), b.line_to_char(first));
        // Text inserted right at the line's start goes above the view: the mark stays after it.
        let mark = self.doc.buffer.add_mark(start, Bias::Right);
        change(&mut self.doc);
        if let Some((old, _)) = self.anchor.take() {
            self.doc.buffer.remove_mark(old);
        }
        if self.doc.buffer.version() == version || self.layout.tops.is_empty() {
            self.doc.buffer.remove_mark(mark);
        } else {
            self.anchor = Some((mark, into));
        }
    }

    /// The line the reader is on, as last drawn: the caret's when it is in view, else the first
    /// shown. `None` before the editor was first drawn.
    pub fn reading_line(&self) -> Option<usize> {
        if self.layout.tops.is_empty() {
            return None;
        }
        let (first, count) = self.view;
        let caret = self.doc.buffer.char_to_line(self.caret().min(self.doc.buffer.len_chars()));
        Some(if (first..first + count).contains(&caret) { caret } else { first })
    }

    /// Next frame, shows the line holding char `at` `below` points under the view's top (where
    /// another view showed it), the caret staying where it is.
    pub fn show_line_at(&mut self, at: usize, below: f32) {
        if let Some((old, _)) = self.anchor.take() {
            self.doc.buffer.remove_mark(old);
        }
        let at = self.doc.buffer.line_to_char(self.doc.buffer.char_to_line(at.min(self.doc.buffer.len_chars())));
        let mark = self.doc.buffer.add_mark(at, Bias::Right);
        self.anchor = Some((mark, -below.max(0.0)));
        self.reveal = false;
    }

    /// The text's lines are about to be `ratio` times as tall: next frame, what is at height `y`
    /// of the window (else the caret's line, when it shows, or the first line) is still there.
    pub fn hold_while_resized(&mut self, y: Option<f32>, ratio: f32) {
        let Some((origin, clip)) = self.shown.filter(|_| !self.layout.tops.is_empty()) else { return };
        // Two changes before the text is drawn: the first one's line is held.
        if self.anchor.is_some() {
            return;
        }
        let b = &self.doc.buffer;
        let line = match y.filter(|y| clip.y_range().contains(*y)) {
            Some(y) => self.line_at_y(y - origin.y),
            None => self.reading_line().unwrap_or(0),
        }
        .min(b.len_lines().saturating_sub(1));
        let top = origin.y + self.layout.tops.get(line).copied().unwrap_or(0.0);
        // How far into the line the held height is: as far, in proportion, once it is resized.
        let y = y.filter(|y| clip.y_range().contains(*y)).unwrap_or(top);
        let into = (y - top) * ratio - (y - clip.top());
        let start = b.line_to_char(line);
        let mark = self.doc.buffer.add_mark(start, Bias::Right);
        self.anchor = Some((mark, into));
    }

    /// Takes the shown document away, to put it aside while another is shown ([`Self::set_doc`]).
    /// Vim's insert in progress ends in it first: it is one undo step there.
    /// Its caret and selection stay in it, and where its view was, to come back to.
    pub fn take_doc(&mut self) -> Doc {
        self.leave_vim();
        let view = match self.anchor.take() {
            // A view to restore not drawn yet: still the one to restore.
            Some(anchor) => Some(anchor),
            None if !self.layout.tops.is_empty() => {
                let b = &self.doc.buffer;
                let first = self.view.0.min(b.len_lines().saturating_sub(1));
                let top = self.layout.tops.get(first).copied().unwrap_or(0.0) + TEXT_MARGIN.y;
                let start = b.line_to_char(first);
                Some((self.doc.buffer.add_mark(start, Bias::Right), self.offset - top))
            }
            None => None,
        };
        let mut doc = std::mem::take(&mut self.doc);
        if let Some((old, _)) = std::mem::replace(&mut doc.view, view) {
            doc.buffer.remove_mark(old);
        }
        doc
    }

    /// Shows `doc`: where its view was when it was put away ([`Self::take_doc`]), its caret and
    /// selection as they were; a document not shown before, from its caret.
    pub fn set_doc(&mut self, mut doc: Doc) {
        self.anchor = doc.view.take();
        self.doc = doc;
        self.layout = Layout::default();
        self.regions = (None, Vec::new());
        self.brackets = (None, Vec::new());
        self.unmatched = None;
        self.resolve_folds();
        self.drag = None;
        self.want_x = None;
        if let Some(vim) = &mut self.vim {
            vim.switch_buffer();
        }
        // Vim's caret is the document's.
        self.vim_sync();
        self.reveal = self.anchor.is_none();
    }

    pub fn set_vim(&mut self, on: bool) {
        match (on, self.vim.is_some()) {
            (true, false) => {
                // Vim mode has one caret.
                let r = self.doc.selection.primary();
                self.doc.selection = Selection::single(r.anchor, r.head);
                self.vim = Some(Vim::new());
            }
            (false, true) => {
                self.leave_vim();
                self.vim = None;
            }
            _ => {}
        }
    }

    /// Ends Vim's insert or command line in progress on the shown text, before it is put away or
    /// Vim mode is turned off ([`Vim::leave`]).
    fn leave_vim(&mut self) {
        let Some(vim) = &mut self.vim else { return };
        let (top, rows) = self.view;
        let mut vctx = Ctx {
            buffer: &mut self.doc.buffer,
            selection: &mut self.doc.selection,
            now: 0.0,
            view_top: top,
            view_rows: rows,
            clipboard: None,
            indent: "  ",
            reflow: None,
        };
        vim.leave(&mut vctx);
    }

    pub fn caret(&self) -> usize {
        match &self.vim {
            Some(v) => v.cursor(),
            None => self.doc.selection.primary().head,
        }
    }

    /// Highlights line `line` (from 0) for a moment, to show where a jump landed.
    pub fn flash_line(&mut self, line: usize, now: f64) {
        self.flash = Some((line, now));
    }

    /// Selects `start..end` and brings it into view.
    pub fn select(&mut self, start: usize, end: usize) {
        let len = self.doc.buffer.len_chars();
        self.doc.selection = Selection::single(start.min(len), end.min(len));
        self.doc.buffer.seal();
        self.reveal = true;
        self.vim_sync();
    }

    /// The selected text, if any.
    pub fn selected(&self) -> Option<String> {
        let r = self.doc.selection.primary();
        (!r.is_empty()).then(|| self.doc.buffer.slice(r.start(), r.end()))
    }

    /// The lines shown, first to last (from 0, end excluded), as last drawn.
    pub fn visible_lines(&self) -> std::ops::Range<usize> {
        self.view.0..self.view.0 + self.view.1 + 1
    }

    /// The misspelled word at the caret, if it is on one.
    pub fn misspelling_at_caret(&self) -> Option<&Problem> {
        let caret = self.caret();
        self.problems.iter().find(|p| p.spelling && p.start <= caret && caret <= p.end)
    }

    /// The grammar problem at the caret, if it is on one.
    pub fn grammar_at_caret(&self) -> Option<&Problem> {
        let caret = self.caret();
        self.problems.iter().find(|p| p.grammar.is_some() && p.start <= caret && caret <= p.end)
    }

    /// Whether typing inserts text: always, or in Vim's Insert mode.
    pub fn inserting(&self) -> bool {
        self.vim.as_ref().is_none_or(|v| v.mode().is_inserting())
    }

    /// Whether the one caret is at the end of its line's text (only spaces after it).
    pub fn at_line_end(&self) -> bool {
        let b = &self.doc.buffer;
        let caret = self.caret();
        !self.multi() && b.slice(caret, b.line_end(b.char_to_line(caret))).trim().is_empty()
    }

    /// Whether the caret is on a problem's text (Quick Fix opens its popup).
    pub fn on_problem(&self) -> bool {
        let caret = self.caret();
        self.problems.iter().any(|p| p.start <= caret && caret <= p.end)
    }

    /// A command outside Vim acted on the selection: Vim leaves Visual mode, as after an operator.
    pub fn end_visual(&mut self) {
        let Some(vim) = &mut self.vim else { return };
        let (top, rows) = self.view;
        let mut vctx = Ctx {
            buffer: &mut self.doc.buffer,
            selection: &mut self.doc.selection,
            now: 0.0,
            view_top: top,
            view_rows: rows,
            clipboard: None,
            indent: "  ",
            reflow: None,
        };
        vim.end_visual(&mut vctx);
    }

    /// Puts the selection on the clipboard (Edit › Copy), and removes it from the text when
    /// `cut`; false when nothing is selected. In Vim mode it acts on Visual mode's selection and
    /// leaves Visual mode.
    pub fn copy(&mut self, ctx: &egui::Context, cut: bool) -> bool {
        let Some(text) = self.selected() else { return false };
        ctx.copy_text(text);
        if cut {
            self.replace_selection("", EditKind::Other);
            self.doc.buffer.seal();
            self.vim_sync();
        } else {
            self.end_visual();
        }
        true
    }

    /// The window was asked for the clipboard's text at `now`: the paste it sends next goes into
    /// the text at the selection ([`Edit::Paste`]).
    pub fn ask_paste(&mut self, now: f64) {
        self.paste_asked = Some(now);
    }

    // ----- Folding -----

    /// The text's foldable regions, made again when the text changed.
    pub fn regions(&mut self) -> &[FoldRegion] {
        let version = self.doc.buffer.version();
        if self.regions.0 != Some(version) {
            self.regions = (Some(version), texcraft_latex::fold::regions(&self.doc.buffer.text()));
        }
        &self.regions.1
    }

    /// Finds each fold's region again after edits; a fold whose region is gone unfolds. Then marks
    /// the lines the folds hide.
    fn resolve_folds(&mut self) {
        self.regions();
        let (regions, buffer) = (&self.regions.1, &mut self.doc.buffer);
        let mut folded = Vec::new();
        let mut gone = Vec::new();
        self.doc.folds.retain(|(mark, kind)| {
            let line = buffer.mark(*mark).map(|p| buffer.char_to_line(p));
            let region = line.and_then(|l| regions.iter().find(|r| r.start == l && same_kind(kind, &r.kind)));
            match region {
                Some(r) if !folded.iter().any(|(s, _, _)| *s == r.start) => {
                    folded.push((r.start, r.end, *mark));
                    true
                }
                _ => {
                    gone.push(*mark);
                    false
                }
            }
        });
        for mark in gone {
            buffer.remove_mark(mark);
        }
        folded.sort_unstable_by_key(|(s, _, _)| *s);
        let mut hidden = vec![false; buffer.len_lines()];
        for (s, e, _) in &folded {
            for h in hidden.iter_mut().take(e + 1).skip(s + 1) {
                *h = true;
            }
        }
        self.folded = folded;
        self.hidden = hidden;
    }

    fn is_hidden(&self, line: usize) -> bool {
        self.hidden.get(line).copied().unwrap_or(false)
    }

    /// The outermost fold that hides `line`.
    fn fold_hiding(&self, line: usize) -> Option<(usize, usize, MarkId)> {
        self.folded.iter().find(|(s, e, _)| *s < line && line <= *e).copied()
    }

    /// Whether the region that starts on `line` is folded.
    pub fn is_folded(&self, line: usize) -> bool {
        self.folded.iter().any(|(s, _, _)| *s == line)
    }

    fn unfold_mark(&mut self, mark: MarkId) {
        self.doc.folds.retain(|(m, _)| *m != mark);
        self.doc.buffer.remove_mark(mark);
    }

    /// Unfolds what hides the caret: a jump, a search or a motion landed inside a fold.
    fn reveal_caret(&mut self) {
        let line = self.doc.buffer.char_to_line(self.caret());
        if !self.is_hidden(line) {
            return;
        }
        while let Some((_, _, mark)) = self.fold_hiding(line) {
            self.unfold_mark(mark);
            self.resolve_folds();
        }
        self.reveal = true;
    }

    /// After folding: a caret inside a fold goes to its first line.
    fn caret_out_of_folds(&mut self) {
        let b = &self.doc.buffer;
        let caret = self.caret();
        let line = b.char_to_line(caret);
        let Some((start, _, _)) = self.fold_hiding(line) else { return };
        let col = caret - b.line_to_char(line);
        let to = b.line_to_char(start) + col.min(b.line(start).chars().count());
        self.doc.selection = Selection::point(to);
        self.doc.buffer.seal();
        self.vim_sync();
        self.reveal = true;
    }

    /// Folds the region that starts on `line`.
    fn fold_line(&mut self, line: usize) -> Option<String> {
        if self.is_folded(line) {
            return None;
        }
        let region = self.regions().iter().find(|r| r.start == line)?.clone();
        let at = self.doc.buffer.line_to_char(line);
        let mark = self.doc.buffer.add_mark(at, Bias::Right);
        self.doc.folds.push((mark, region.kind.clone()));
        self.resolve_folds();
        self.caret_out_of_folds();
        Some(fold_message(true, &region))
    }

    /// Unfolds the region that starts on `line`.
    fn unfold_line(&mut self, line: usize) -> Option<String> {
        let (s, e, mark) = self.folded.iter().find(|(s, _, _)| *s == line).copied()?;
        let region = self.regions().iter().find(|r| r.start == s && r.end == e).cloned();
        self.unfold_mark(mark);
        self.resolve_folds();
        Some(region.map_or_else(|| tl!("Unfolded").to_owned(), |r| fold_message(false, &r)))
    }

    /// Folds or unfolds the region that starts on `line` (its gutter marker, its "…" chip).
    pub fn toggle_fold(&mut self, line: usize) -> Option<String> {
        if self.is_folded(line) { self.unfold_line(line) } else { self.fold_line(line) }
    }

    /// Fold, Unfold, Fold All and Unfold All (and Vim's `zc`, `zo`, `za`, `zM`, `zR`): what to
    /// announce, or why nothing changed.
    pub fn fold(&mut self, action: Fold) -> String {
        self.resolve_folds();
        let line = self.doc.buffer.char_to_line(self.caret());
        // The innermost region around the caret that is not folded yet.
        let innermost_open = |me: &mut Self| {
            let folded: Vec<usize> = me.folded.iter().map(|(s, _, _)| *s).collect();
            me.regions().iter().filter(|r| r.start <= line && line <= r.end && !folded.contains(&r.start)).max_by_key(|r| r.start).map(|r| r.start)
        };
        let said = match action {
            Fold::Close => innermost_open(self).and_then(|l| self.fold_line(l)),
            Fold::Open => self.unfold_line(line),
            Fold::Toggle if self.is_folded(line) => self.unfold_line(line),
            Fold::Toggle => innermost_open(self).and_then(|l| self.fold_line(l)),
            Fold::CloseAll => {
                let starts: Vec<usize> = self.regions().iter().map(|r| r.start).collect();
                let mut n = 0;
                for start in starts {
                    if !self.is_folded(start) {
                        let at = self.doc.buffer.line_to_char(start);
                        let kind = self.regions.1.iter().find(|r| r.start == start).map(|r| r.kind.clone());
                        if let Some(kind) = kind {
                            let mark = self.doc.buffer.add_mark(at, Bias::Right);
                            self.doc.folds.push((mark, kind));
                            n += 1;
                        }
                    }
                }
                self.resolve_folds();
                self.caret_out_of_folds();
                (n > 0).then(|| crate::i18n::trn(n, "Folded {n} region", "Folded {n} regions"))
            }
            Fold::OpenAll => {
                let n = self.doc.folds.len();
                for (mark, _) in std::mem::take(&mut self.doc.folds) {
                    self.doc.buffer.remove_mark(mark);
                }
                self.resolve_folds();
                (n > 0).then(|| crate::i18n::trn(n, "Unfolded {n} region", "Unfolded {n} regions"))
            }
        };
        said.unwrap_or_else(|| match action {
            Fold::Close | Fold::Toggle => tl!("There is nothing to fold at the caret.").to_owned(),
            Fold::Open => tl!("There is no fold at the caret.").to_owned(),
            Fold::CloseAll => tl!("There is nothing to fold in this file.").to_owned(),
            Fold::OpenAll => tl!("Nothing in this file is folded.").to_owned(),
        })
    }

    fn lay_out(&mut self, ui: &egui::Ui, t: &Tokens, width: f32) {
        let version = self.doc.buffer.version();
        let theme = (t.text, t.code_font(), crate::syntax_colors::in_use(t));
        let l = &self.layout;
        if l.version != version || (l.width - width).abs() >= 0.5 || l.theme != theme || l.jobs.is_empty() {
            let text = self.doc.buffer.text();
            let tokens = match self.doc.syntax {
                Syntax::Latex => texcraft_latex::lex(&text),
                Syntax::Bib => self.bib.lex(&text),
            };
            self.layout.jobs = Self::jobs(&text, &tokens, t, width);
            self.layout.version = version;
            self.layout.width = width;
            self.layout.theme = theme;
        }
        let mut galleys = Vec::with_capacity(self.layout.jobs.len());
        let mut tops = Vec::with_capacity(self.layout.jobs.len() + 1);
        let mut y = 0.0;
        ui.fonts_mut(|f| {
            for (line, job) in self.layout.jobs.iter().enumerate() {
                let galley = f.layout_job(job.clone());
                tops.push(y);
                // A line hidden in a fold takes no room.
                if !self.hidden.get(line).copied().unwrap_or(false) {
                    y += galley.size().y.max(t.code_line_height);
                }
                galleys.push(galley);
            }
        });
        tops.push(y);
        self.layout.galleys = galleys;
        self.layout.tops = tops;
    }

    /// One layout job per line of `text`, coloured by its highlighting `tokens`.
    fn jobs(text: &str, tokens: &[texcraft_latex::Token], t: &Tokens, width: f32) -> Vec<LayoutJob> {
        let font = t.code_font();
        let format = |kind| TextFormat { font_id: font.clone(), color: t.syntax(kind), line_height: Some(t.code_line_height), ..Default::default() };
        let mut jobs = vec![LayoutJob::default()];
        for token in tokens {
            let Some(run) = text.get(token.range.clone()) else { continue };
            for (i, piece) in run.split('\n').enumerate() {
                if i > 0 {
                    jobs.push(LayoutJob::default());
                }
                if !piece.is_empty()
                    && let Some(job) = jobs.last_mut()
                {
                    job.append(piece, 0.0, format(token.kind));
                }
            }
        }
        let plain = TextFormat { font_id: font.clone(), color: t.text, line_height: Some(t.code_line_height), ..Default::default() };
        for job in &mut jobs {
            if job.sections.is_empty() {
                job.append("", 0.0, plain.clone());
            }
            job.wrap.max_width = width;
        }
        jobs
    }

    fn line_at_y(&self, y: f32) -> usize {
        let tops = &self.layout.tops;
        // A hidden line has no height: the last line starting above `y` is a shown one, except
        // past the end of a fold that ends the text, where its first line is.
        let line = tops.partition_point(|top| *top <= y).saturating_sub(1).min(self.layout.galleys.len().saturating_sub(1));
        self.fold_hiding(line).map_or(line, |(start, _, _)| start)
    }

    /// The position under `p` (relative to the text's top left).
    fn pos_at(&self, p: Vec2) -> usize {
        let line = self.line_at_y(p.y);
        let Some(galley) = self.layout.galleys.get(line) else { return 0 };
        let top = self.layout.tops.get(line).copied().unwrap_or(0.0);
        let col: usize = galley.cursor_from_pos(vec2(p.x, p.y - top)).index.into();
        self.doc.buffer.line_to_char(line) + col.min(self.doc.buffer.line(line).chars().count())
    }

    /// Whether `p` (relative to the text's top left) is on the text of its line, not in the
    /// space after it.
    fn over_text(&self, p: Vec2) -> bool {
        let line = self.line_at_y(p.y);
        let Some(galley) = self.layout.galleys.get(line) else { return false };
        let top = self.layout.tops.get(line).copied().unwrap_or(0.0);
        let local = pos2(p.x, p.y - top);
        galley.rows.iter().any(|r| r.size.x > 0.0 && r.rect().expand2(vec2(1.0, 0.0)).contains(local))
    }

    /// The caret's rectangle at `pos` (relative to the text's top left).
    fn rect_at(&self, pos: usize) -> Rect {
        let b = &self.doc.buffer;
        let line = b.char_to_line(pos);
        let col = pos - b.line_to_char(line);
        let top = self.layout.tops.get(line).copied().unwrap_or(0.0);
        match self.layout.galleys.get(line) {
            Some(g) => g.pos_from_cursor(CCursor::new(col)).translate(vec2(0.0, top)),
            None => Rect::from_min_size(pos2(0.0, top), vec2(0.0, 16.0)),
        }
    }

    /// The on-screen rectangle of the caret at `pos`, as drawn this frame (after [`Self::show`]).
    pub fn screen_rect(&self, pos: usize) -> Option<Rect> {
        let (origin, _) = self.shown?;
        Some(self.rect_at(pos).translate(origin.to_vec2()))
    }

    /// The part of the editor shown, on screen, and where its text starts (after [`Self::show`]).
    pub fn shown(&self) -> Option<(Pos2, Rect)> {
        self.shown
    }

    /// Shows the editor; `id` is its focus and accessibility id.
    pub fn show(&mut self, ui: &mut egui::Ui, t: &Tokens, id: egui::Id, markers: &Markers, name: &str, indent: &str) -> Output {
        let mut out = Output::default();
        let ctx = ui.ctx().clone();
        let focused = ctx.memory(|m| m.has_focus(id));
        let vim_mode = self.vim.as_ref().map(Vim::mode);
        // The window's document canvas for the craft-ui runtime, with Vim's Ctrl chords claimed.
        let keys = match &self.vim {
            None => crate::host::EditorKeys::Standard,
            Some(vim) if matches!(vim.mode(), Mode::Insert | Mode::Replace) && vim.command_line().is_none() => crate::host::EditorKeys::VimInsert,
            Some(_) => crate::host::EditorKeys::VimNormal,
        };
        crate::host::declare_editor(&ctx, id, keys);
        ctx.memory_mut(|m| {
            m.set_focus_lock_filter(
                id,
                egui::EventFilter {
                    tab: true,
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    // Escape returns several carets to one before it leaves the editor; while an
                    // input method composes, it only cancels the composition.
                    escape: vim_mode.is_some()
                        || self.completion.is_some()
                        || self.multi()
                        || self.ghost.is_some()
                        || self.fields.is_some()
                        || self.composer.is_composing(),
                },
            );
        });
        let version = self.doc.buffer.version();
        // Input first, so this frame shows its result.
        let edits = self.composer.update(&ctx, focused);
        let claimed = std::mem::take(&mut self.claimed);
        if focused {
            let now = ctx.input(|i| i.time);
            for event in claimed {
                if let egui::Event::Key { key, modifiers, .. } = event {
                    self.key(key, modifiers, now, indent, &ctx, &mut out);
                }
            }
            for edit in edits {
                self.apply(edit, now, indent, &ctx, &mut out);
            }
        } else if self.vim.as_ref().is_none_or(|v| v.mode().is_inserting()) {
            // The keyboard went elsewhere while composing: the composer keeps the marked text as
            // typed (its only edits now), and it goes in at the caret, as in most editors. In
            // Vim's Normal mode marked text is not yet keys, and runs nothing.
            let now = ctx.input(|i| i.time);
            for edit in edits {
                self.apply(edit, now, indent, &ctx, &mut out);
            }
        }
        self.middle_click_paste(&ctx, id);
        self.follow_fields();
        out.changed = self.doc.buffer.version() != version;
        // Folds follow the edits; a jump or a motion into one unfolds it.
        self.resolve_folds();
        self.reveal_caret();

        let lines = self.doc.buffer.len_lines();
        let digits = lines.to_string().len().max(2) as f32;
        let char_w = ui.fonts_mut(|f| f.glyph_width(&t.code_font(), '0'));
        // The numbers, then the fold markers.
        let gutter = digits * char_w + 13.0 * t.unit;
        let margin = TEXT_MARGIN;
        // The file map takes the right edge when the text beside it keeps room enough.
        let whole = ui.available_rect_before_wrap();
        let map_width = t.file_map_width;
        let map = self.file_map.is_some() && crate::file_map::fits(whole.width() - gutter - margin.x - 24.0, map_width);
        let text_rect = if map { whole.with_max_x(whole.right() - map_width) } else { whole };
        let mut scroll = egui::ScrollArea::vertical().id_salt(id.with("scroll")).auto_shrink([false, false]);
        if let Some((mark, into)) = self.anchor.take() {
            // The text as it is now, laid out at last frame's width, gives where that line went.
            let at = self.doc.buffer.mark(mark);
            self.doc.buffer.remove_mark(mark);
            if let Some(at) = at {
                // Not drawn yet at any width (shown formatted until now): the width it will have.
                let width = if self.layout.width > 0.0 { self.layout.width } else { (text_rect.width() - gutter - margin.x - 24.0).max(40.0) };
                self.lay_out(ui, t, width);
                let line = self.doc.buffer.char_to_line(at);
                let top = self.layout.tops.get(line).copied().unwrap_or(0.0) + margin.y;
                scroll = scroll.vertical_scroll_offset((top + into).max(0.0));
            }
        }
        if let Some(request) = self.scroll.take() {
            let caret_top = self.rect_at(self.caret()).top();
            let (view_h, offset) = ui.ctx().data(|d| d.get_temp::<(f32, f32)>(id.with("view"))).unwrap_or((400.0, 0.0));
            let target = match request {
                texcraft_vim::Scroll::Center => caret_top - view_h / 2.0,
                texcraft_vim::Scroll::Top => caret_top,
                texcraft_vim::Scroll::Bottom => caret_top - view_h + t.code_line_height * 2.0,
                texcraft_vim::Scroll::Lines(n) => offset + n as f32 * t.code_line_height,
            };
            scroll = scroll.vertical_scroll_offset(target.max(0.0));
        }
        if let Some(offset) = self.map.pending.take() {
            scroll = scroll.vertical_scroll_offset(offset);
        }
        // The text's context menu is open (or opens this frame): no problem popup covers it.
        let mut menu_open = false;
        // The text in its own part of the pane, the same with the file map or without, so its
        // scrolling is kept when the map shows or hides.
        ui.scope_builder(egui::UiBuilder::new().id_salt("text").max_rect(text_rect), |ui| {
            scroll.show_viewport(ui, |ui, viewport| {
                // The visible width, less the gutter, the margins and the scroll bar.
                let width = (viewport.width() - gutter - margin.x - 24.0).max(40.0);
                self.lay_out(ui, t, width);
                let height = self.layout.tops.last().copied().unwrap_or(0.0) + margin.y + 40.0;
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height.max(viewport.height())), Sense::hover());
                ui.ctx().data_mut(|d| d.insert_temp(id.with("view"), (viewport.height(), viewport.min.y)));
                self.offset = viewport.min.y;
                self.map.frame = Some((rect.height(), viewport.height()));
                let origin = rect.min + vec2(gutter + margin.x, margin.y);
                let response = ui.interact(rect, id, Sense::click_and_drag());
                // A finger's drag scrolls; its tap or long press takes the keyboard.
                let finger = crate::touch::scroll(ui, &response);
                if response.clicked() || (!finger && (response.drag_started() || response.secondary_clicked())) {
                    response.request_focus();
                }
                self.mouse(&response, origin, &ctx, finger);
                menu_open = response.secondary_clicked() || egui::Popup::is_id_open(&ctx, egui::Popup::default_response_id(&response));
                let first = self.line_at_y(viewport.min.y - margin.y);
                let last = self.line_at_y(viewport.max.y - margin.y);
                self.view = (first, last.saturating_sub(first).max(1));
                let bracket = if focused { self.bracket_at_caret() } else { None };
                let area = Area { rect, origin, gutter, lines: (first, last), focused, bracket };
                self.shown = Some((origin, ui.clip_rect()));
                self.paint(ui, t, &area, markers);
                self.say_unmatched(ui, t, id, &area);
                self.problem_markers(ui, t, &area, id, markers);
                self.fold_controls(ui, t, &area, id);
                if self.accept_drop
                    && response.contains_pointer()
                    && let Some(p) = ctx.pointer_interact_pos()
                {
                    let at = self.pos_at(p - origin);
                    let line = self.rect_at(at).translate(origin.to_vec2());
                    ui.painter().rect_filled(Rect::from_min_size(line.min, vec2(2.0, line.height())), 0.0, t.accent);
                    if ctx.input(|i| i.pointer.any_released()) {
                        out.dropped_at = Some(at);
                    }
                }
                let caret = self.rect_at(self.caret()).translate(origin.to_vec2());
                if std::mem::take(&mut self.reveal) {
                    ui.scroll_to_rect(caret.expand2(vec2(0.0, t.code_line_height)), None);
                }
                if focused {
                    self.composer.set_caret(&ctx, caret);
                }
                self.caret_screen = (focused && ui.clip_rect().intersects(caret)).then_some(caret);
                self.accessibility(ui, &response, id, name, origin);
                out.response = Some(response);
            })
        });
        if map {
            let rect = whole.with_min_x(text_rect.right());
            ui.advance_cursor_after_rect(rect);
            self.file_map(ui, t, id, rect, markers, focused);
        } else {
            self.map.grab = None;
        }
        if self.caret_screen.is_none() {
            self.completion = None;
        }
        if focused {
            self.offer_primary(&ctx);
        }
        self.paint_completion(&ctx, t, id);
        if menu_open && self.popup.as_ref().is_some_and(|p| !p.pinned) {
            self.popup = None;
        }
        self.paint_popup(&ctx, t, id);
        if let Some((_, text)) = self.hover.as_ref().filter(|(_, text)| !text.is_empty() && self.popup.is_none() && !menu_open)
            && let Some(p) = ctx.pointer_hover_pos()
        {
            let text = text.replace('`', "");
            egui::Area::new(id.with("hover")).order(egui::Order::Tooltip).fixed_pos(p + vec2(12.0, 18.0)).interactable(false).show(&ctx, |ui| {
                egui::Frame::popup(ui.style()).fill(t.raised).stroke(t.hairline()).show(ui, |ui| {
                    ui.set_max_width(420.0);
                    ui.label(egui::RichText::new(text).font(t.small()).color(t.text));
                });
            });
        }
        let caret = self.caret();
        let b = &self.doc.buffer;
        let line = b.char_to_line(caret);
        out.caret = (line, caret - b.line_to_char(line));
        if std::mem::take(&mut self.wants_completion) {
            out.complete_at = Some(out.caret);
        }
        let line_col = |b: &Buffer, p: usize| {
            let l = b.char_to_line(p);
            (l, p - b.line_to_char(l))
        };
        if let Some(p) = self.wants_definition.take() {
            out.definition_at = Some(line_col(&self.doc.buffer, p));
        }
        let now = ctx.input(|i| i.time);
        // Resting on a problem's text opens its popup.
        if let Some((p, since)) = self.resting
            && now - since >= 0.4
            && self.completion.is_none()
            && !menu_open
            && self.popup.as_ref().is_none_or(|pp| !(pp.pinned || pp.problem().is_some_and(|pr| pr.start <= p && p <= pr.end)))
            && let Some(problem) = self.problems.iter().find(|pr| pr.start <= p && p <= pr.end).cloned()
            && let Some(pointer) = ctx.pointer_hover_pos()
        {
            self.popup = Some(ProblemPopup::new(vec![PopupItem::new(problem)], pointer + vec2(0.0, 14.0), false));
        }
        if let Some(item) = self.popup.as_ref().and_then(|p| p.items.iter().find(|i| i.fixes.is_none())) {
            out.fixes_for = Some(item.problem.line);
        }
        out.apply_fix = self.apply_fix.take();
        out.popup_action = self.popup_action.take();
        match self.ai_act.take() {
            Some(Some(line)) => out.explain = Some(line),
            Some(None) => out.cancel_ai = true,
            None => {}
        }
        out.announce = self.announce.take();
        if let Some((p, since)) = self.resting
            && now - since >= 0.6
            && self.hover.is_none()
            && self.completion.is_none()
            && self.popup.is_none()
            && !menu_open
        {
            out.hover_at = Some(line_col(&self.doc.buffer, p));
            // Asked once per resting place: an empty answer is kept.
            self.hover = Some((p, String::new()));
        }
        out
    }

    // ----- Input -----

    /// A middle click on the text pastes the primary selection there (X11, Wayland: the window
    /// sends it with the click's place). Before this frame's text is drawn, so the place is read
    /// on last frame's, which the pointer saw; a click on a window over the text is not ours.
    fn middle_click_paste(&mut self, ctx: &egui::Context, id: egui::Id) {
        let Some((origin, clip)) = self.shown else { return };
        let Some(response) = ctx.read_response(id) else { return };
        let pasted = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::MiddleClickPaste { pos, text } => Some((*pos, text.clone())),
                _ => None,
            })
        });
        let Some((p, text)) = pasted else { return };
        if text.is_empty() || !response.rect.contains(p) || !clip.contains(p) || ctx.layer_id_at(p) != Some(response.layer_id) {
            return;
        }
        let at = self.pos_at(p - origin);
        // Its own undo step, as a paste is.
        self.doc.buffer.seal();
        self.replace_range(at, at, &text, EditKind::Other);
        self.doc.buffer.seal();
        self.completion = None;
        self.vim_sync();
        ctx.memory_mut(|m| m.request_focus(id));
    }

    /// Once the selection settles (no button held), its text becomes the primary selection, to
    /// paste with a middle click here or in another program (X11, Wayland; elsewhere the window
    /// ignores it).
    fn offer_primary(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.pointer.any_down()) {
            return;
        }
        let r = self.doc.selection.primary();
        let selected = (!r.is_empty()).then(|| (r.start(), r.end()));
        if selected == self.primary_sent {
            return;
        }
        self.primary_sent = selected;
        if let Some((start, end)) = selected {
            ctx.send_cmd(egui::OutputCommand::TextSelectionSettled(self.doc.buffer.slice(start, end)));
        }
    }

    fn apply(&mut self, edit: Edit, now: f64, indent: &str, ctx: &egui::Context, out: &mut Output) {
        match edit {
            Edit::Preedit { .. } => {}
            Edit::Insert(text) => {
                let inserting = self.vim.as_ref().is_none_or(|v| v.mode().is_inserting());
                if self.vim.is_some() {
                    for c in text.chars() {
                        self.vim_key(Key::Char(c), now, indent, ctx, out);
                    }
                } else if self.auto_close && text.chars().count() == 1 && !self.multi() {
                    let c = text.chars().next().unwrap_or(' ');
                    self.type_char(c, now, indent);
                } else {
                    self.replace_selection(&text, EditKind::Typing { at: now });
                }
                // A command, a reference, a citation, an environment being typed: ask what fits.
                let trigger = text.chars().last().is_some_and(|c| c.is_alphanumeric() || matches!(c, '\\' | '{' | ',' | ':' | '-' | '_'));
                if inserting && !self.multi() && (trigger || self.completion.is_some()) {
                    self.wants_completion = true;
                } else {
                    self.completion = None;
                }
            }
            Edit::LineBreak { modifiers } => self.key(egui::Key::Enter, modifiers, now, indent, ctx, out),
            Edit::Key { key, modifiers, .. } => self.key(key, modifiers, now, indent, ctx, out),
            // The paste asked for by Edit › Paste: in Vim mode it replaces Visual mode's selection
            // or goes in before the caret, as `"+P` would.
            Edit::Paste(text) if self.paste_asked.take().is_some_and(|at| now - at < PASTE_SECONDS) && self.vim.is_some() => {
                self.replace_selection(&text, EditKind::Other);
                self.doc.buffer.seal();
                self.vim_sync();
            }
            Edit::Paste(text) => match &self.vim {
                Some(v) if v.mode().is_inserting() => {
                    for c in text.chars() {
                        self.vim_key(Key::Char(c), now, indent, ctx, out);
                    }
                }
                Some(_) => self.vim_key(Key::Ctrl('v'), now, indent, ctx, out),
                None => self.replace_selection(&text, EditKind::Other),
            },
            Edit::Copy | Edit::Cut => {
                if self.vim.is_some() {
                    let key = if edit == Edit::Copy { 'c' } else { 'x' };
                    self.vim_key(Key::Ctrl(key), now, indent, ctx, out);
                    return;
                }
                let ranges = self.doc.selection.ranges();
                if ranges.iter().all(Range::is_empty) {
                    return;
                }
                // With several selections, their texts one per line.
                let texts: Vec<String> = ranges.iter().filter(|r| !r.is_empty()).map(|r| self.doc.buffer.slice(r.start(), r.end())).collect();
                ctx.copy_text(texts.join("\n"));
                if edit == Edit::Cut {
                    self.replace_selection("", EditKind::Other);
                }
            }
            Edit::DeleteSurrounding { before_chars, after_chars } => {
                let caret = self.caret();
                let len = self.doc.buffer.len_chars();
                self.replace_range(caret.saturating_sub(before_chars), (caret + after_chars).min(len), "", EditKind::Other);
            }
            Edit::DeleteSurroundingBytes { before_bytes, after_bytes } => {
                let caret = self.caret();
                let b = &self.doc.buffer;
                let line = b.char_to_line(caret);
                let (before, after) = (b.slice(b.line_to_char(line), caret), b.slice(caret, b.line_end(line)));
                let (bc, ac) = crate::ime::surrounding_chars(&before, &after, before_bytes, after_bytes);
                self.replace_range(caret - bc, caret + ac, "", EditKind::Other);
            }
        }
    }

    fn key(&mut self, key: egui::Key, modifiers: egui::Modifiers, now: f64, indent: &str, ctx: &egui::Context, out: &mut Output) {
        if self.completion_key(key, modifiers) || self.popup_key(key) || self.field_key(key, modifiers) {
            return;
        }
        let inserting = self.vim.as_ref().is_none_or(|v| v.mode().is_inserting());
        // The next words shown after the caret: Tab takes them, Escape dismisses them (in Vim,
        // Escape also leaves Insert mode).
        if let Some((at, text)) = self.ghost.take() {
            if key == egui::Key::Tab && modifiers.is_none() && inserting && at == self.caret() {
                self.replace_selection(&text, EditKind::Other);
                self.doc.buffer.seal();
                self.vim_sync();
                out.ghost = Some(true);
                return;
            }
            if key == egui::Key::Escape {
                out.ghost = Some(false);
                if self.vim.is_none() {
                    return;
                }
            }
        }
        if key == egui::Key::F12 {
            self.wants_definition = Some(self.caret());
            return;
        }
        if key == egui::Key::Space && modifiers.command && inserting {
            self.wants_completion = true;
            return;
        }
        if key == egui::Key::Backspace && self.completion.is_some() {
            self.wants_completion = true;
        } else {
            self.completion = None;
        }
        if self.vim.is_some() {
            if let Some(k) = vim_key(key, modifiers) {
                self.vim_key(k, now, indent, ctx, out);
            }
            return;
        }
        self.standard_key(key, modifiers, now, indent, ctx);
    }

    fn vim_key(&mut self, key: Key, now: f64, indent: &str, ctx: &egui::Context, out: &mut Output) {
        let Some(vim) = &mut self.vim else { return };
        let (rows, top) = (self.view.1, self.view.0);
        let from = self.doc.buffer.char_to_line(vim.cursor());
        let width = self.reflow_width;
        let reflow = move |text: &str, first: usize, last: usize| texcraft_latex::reflow::reflow(text, first, last, width);
        let mut vctx = Ctx {
            buffer: &mut self.doc.buffer,
            selection: &mut self.doc.selection,
            now,
            view_top: top,
            view_rows: rows,
            clipboard: None,
            indent,
            reflow: Some(&reflow),
        };
        // On the command line, Up and Down go through its history rather than the lines.
        let on_line = vim.command_line().is_some();
        let result = vim.key(key, &mut vctx);
        // `j` and `k` step over a fold, as Vim's do, rather than open it.
        if matches!(key, Key::Char('j' | 'k') | Key::Down | Key::Up) && vim.mode() == Mode::Normal && !on_line {
            self.step_over_fold(from);
        }
        for effect in result.effects {
            match effect {
                Effect::Copy(text) => ctx.copy_text(text),
                Effect::Scroll(s) => self.scroll = Some(s),
                Effect::Fold(f) => {
                    let said = self.fold(f);
                    self.announce = Some(said);
                }
                other => out.effects.push(other),
            }
        }
        self.reveal = true;
    }

    // ----- Snippets -----

    /// Puts `body` (a snippet's, docs/design/snippets.md) in place of the selection, the selection
    /// in its selection mark, then selects its first field, or puts the caret at its caret mark.
    /// One undoable edit. The number of fields to fill in.
    pub fn insert_snippet(&mut self, body: &str, clipboard: &str) -> usize {
        self.end_fields();
        self.completion = None;
        let r = self.doc.selection.primary();
        let (a, b) = (r.start(), r.end());
        let buffer = &self.doc.buffer;
        let selected = buffer.slice(a, b);
        let line_start = buffer.line_to_char(buffer.char_to_line(a));
        let indent: String = buffer.slice(line_start, a).chars().take_while(|c| matches!(c, ' ' | '\t')).collect();
        let x = texcraft_engine::snippets::expand(body, &selected, clipboard, &indent);
        let first = x.fields.first().and_then(|(_, places)| places.first()).map(|p| (a + p.start, a + p.end));
        let (anchor, head) = first.unwrap_or((a + x.caret, a + x.caret));
        let before = self.doc.selection.clone();
        let after = Selection::single(anchor, head);
        if self.doc.buffer.edit(Transaction::replace(a, b, &x.text), &before, &after, EditKind::Other).is_err() {
            return 0;
        }
        self.doc.buffer.seal();
        self.doc.selection = after;
        self.want_x = None;
        self.reveal = true;
        if !x.fields.is_empty() {
            let buffer = &mut self.doc.buffer;
            let groups = x
                .fields
                .iter()
                .map(|(_, places)| {
                    places.iter().map(|p| (buffer.add_mark(a + p.start, Bias::Left), buffer.add_mark(a + p.end, Bias::Right))).collect()
                })
                .collect();
            let end = buffer.add_mark(a + x.caret, Bias::Right);
            self.fields = Some(Fields { groups, current: 0, end });
            self.announce = Some(field_said(1, x.fields.len()));
        }
        self.vim_insert();
        x.fields.len()
    }

    /// The places of the snippet's fields, the current field's first: for drawing them.
    fn field_places(&self) -> Vec<(bool, usize, usize)> {
        let Some(f) = &self.fields else { return Vec::new() };
        let b = &self.doc.buffer;
        f.groups.iter().enumerate().flat_map(|(i, g)| g.iter().filter_map(move |(s, e)| Some((i == f.current, b.mark(*s)?, b.mark(*e)?)))).collect()
    }

    /// Tab and Shift+Tab step through the fields; Escape ends them (and, in Vim, leaves Insert
    /// mode too). True when the key was the fields'.
    fn field_key(&mut self, key: egui::Key, m: egui::Modifiers) -> bool {
        let Some(f) = &self.fields else { return false };
        if m.command || m.alt {
            return false;
        }
        match key {
            egui::Key::Tab if m.shift => {
                if let Some(i) = f.current.checked_sub(1) {
                    self.go_to_field(i);
                }
                true
            }
            egui::Key::Tab => {
                self.go_to_field(f.current + 1);
                true
            }
            egui::Key::Escape => {
                self.end_fields();
                self.vim.is_none()
            }
            _ => false,
        }
    }

    /// Selects field `i`'s first place; past the last field, the caret goes to the snippet's caret
    /// mark and the fields end.
    fn go_to_field(&mut self, i: usize) {
        let Some(f) = &mut self.fields else { return };
        let total = f.groups.len();
        let place = f.groups.get(i).and_then(|g| g.first()).copied();
        let b = &self.doc.buffer;
        match place.and_then(|(s, e)| Some((b.mark(s)?, b.mark(e)?))) {
            Some((s, e)) => {
                f.current = i;
                // Vim types at the caret: it goes after the field's text.
                let anchor = if self.vim.is_some() { e } else { s };
                self.doc.selection = Selection::single(anchor, e);
                self.announce = Some(field_said(i + 1, total));
            }
            None => {
                let end = b.mark(f.end).unwrap_or_else(|| self.caret());
                self.doc.selection = Selection::single(end, end);
                self.end_fields();
                self.announce = Some(tl!("Snippet filled in").to_owned());
            }
        }
        self.doc.buffer.seal();
        self.vim_sync();
        self.want_x = None;
        self.reveal = true;
    }

    /// The fields end: the caret went elsewhere, Escape, or past the last.
    pub fn end_fields(&mut self) {
        let Some(f) = self.fields.take() else { return };
        for (s, e) in f.groups.into_iter().flatten() {
            self.doc.buffer.remove_mark(s);
            self.doc.buffer.remove_mark(e);
        }
        self.doc.buffer.remove_mark(f.end);
    }

    /// After the frame's input: the places of the current field take the text typed in the one the
    /// caret is in, as part of the same undo step; the fields end when the caret leaves them.
    fn follow_fields(&mut self) {
        let Some(f) = &self.fields else { return };
        let b = &self.doc.buffer;
        let places: Vec<(usize, usize)> =
            f.groups.get(f.current).into_iter().flatten().filter_map(|(s, e)| Some((b.mark(*s)?, b.mark(*e)?))).collect();
        let r = self.doc.selection.primary();
        let Some(&(s0, e0)) = places.iter().find(|(s, e)| *s <= r.start() && r.end() <= *e) else {
            self.end_fields();
            return;
        };
        let text = b.slice(s0, e0);
        let changes: Vec<Change> = places
            .iter()
            .filter(|(s, e)| (*s, *e) != (s0, e0) && b.slice(*s, *e) != text)
            .map(|(s, e)| Change { start: *s, end: *e, text: text.clone() })
            .collect();
        if changes.is_empty() {
            return;
        }
        let Ok(tx) = Transaction::new(changes) else { return };
        let before = self.doc.selection.clone();
        let after = before.map(&tx);
        self.doc.buffer.join_next(true);
        if self.doc.buffer.edit(tx, &before, &after, EditKind::Other).is_ok() {
            self.doc.selection = after;
        }
        self.doc.buffer.join_next(false);
    }

    /// In Vim's Normal mode, a snippet just inserted goes on in Insert mode, as after `c`, with
    /// the caret after its first field's text.
    fn vim_insert(&mut self) {
        let Some(vim) = &mut self.vim else { return };
        if vim.mode().is_inserting() {
            return;
        }
        let head = self.doc.selection.primary().end();
        self.doc.selection = Selection::single(head, head);
        let (top, rows) = self.view;
        let mut vctx = Ctx {
            buffer: &mut self.doc.buffer,
            selection: &mut self.doc.selection,
            now: 0.0,
            view_top: top,
            view_rows: rows,
            clipboard: None,
            indent: "  ",
            reflow: None,
        };
        vim.sync(&mut vctx);
        let _ = vim.key(Key::Char('i'), &mut vctx);
    }

    // ----- Several carets -----

    /// More than one caret or selection.
    fn multi(&self) -> bool {
        self.doc.selection.ranges().len() > 1
    }

    fn announce_carets(&mut self) {
        let n = self.doc.selection.ranges().len();
        self.announce = Some(if n > 1 { crate::i18n::trn(n, "{n} caret", "{n} carets") } else { tl!("One caret").to_owned() });
    }

    /// One edit at every caret or selection, undone as one: `f` gives what each range's change
    /// replaces and with what (none: that range changes nothing). Each range becomes a caret after
    /// its change.
    fn edit_each(&mut self, kind: EditKind, f: impl Fn(&Buffer, Range) -> Option<(usize, usize, String)>) {
        let before = self.doc.selection.clone();
        let b = &self.doc.buffer;
        let mut changes: Vec<Change> =
            before.ranges().iter().filter_map(|r| f(b, *r)).map(|(start, end, text)| Change { start, end, text }).collect();
        changes.sort_by_key(|c| (c.start, c.end));
        // Two carets whose changes overlap (Backspace at both ends of a character) make one.
        let mut merged: Vec<Change> = Vec::with_capacity(changes.len());
        for c in changes {
            match merged.last_mut() {
                Some(last) if c.start < last.end => last.end = last.end.max(c.end),
                _ => merged.push(c),
            }
        }
        let Ok(tx) = Transaction::new(merged) else { return };
        let ranges = before.ranges().iter().map(|r| Range::point(tx.map(r.end(), Bias::Right))).collect();
        let after = Selection::with_primary(ranges, before.primary_index()).merged();
        if self.doc.buffer.edit(tx, &before, &after, kind).is_ok() {
            self.doc.selection = after;
        }
        self.want_x = None;
        self.reveal = true;
    }

    /// Moves every range with `f`.
    fn move_each(&mut self, f: impl Fn(&mut Self, Range) -> Range) {
        let before = self.doc.selection.clone();
        let ranges = before.ranges().iter().map(|r| f(self, *r)).collect();
        self.doc.selection = Selection::with_primary(ranges, before.primary_index()).merged();
        self.doc.buffer.seal();
        self.reveal = true;
    }

    /// The keys that act on every caret; false for the others, which act on the primary one.
    fn multi_key(&mut self, key: egui::Key, m: egui::Modifiers, now: f64, indent: &str) -> bool {
        use egui::Key as K;
        let word = m.command || m.alt;
        let to = |r: Range, pos: usize| if m.shift { Range::new(r.anchor, pos) } else { Range::point(pos) };
        match key {
            K::Escape => {
                let r = self.doc.selection.primary();
                self.doc.selection = Selection::single(r.anchor, r.head);
                self.announce_carets();
            }
            K::ArrowLeft | K::ArrowRight => {
                let left = key == K::ArrowLeft;
                self.move_each(|me, r| {
                    if !r.is_empty() && !m.shift {
                        return Range::point(if left { r.start() } else { r.end() });
                    }
                    let pos = match (left, word) {
                        (true, true) => me.word_left(r.head),
                        (false, true) => me.word_right(r.head),
                        (true, false) => r.head.saturating_sub(1),
                        (false, false) => (r.head + 1).min(me.doc.buffer.len_chars()),
                    };
                    to(r, pos)
                });
            }
            K::ArrowUp | K::ArrowDown => {
                let rows = if key == K::ArrowUp { -1.0 } else { 1.0 };
                self.move_each(|me, r| {
                    me.want_x = None;
                    let pos = me.row_step(r.head, rows);
                    to(r, pos)
                });
                self.want_x = None;
            }
            K::Home | K::End => {
                self.move_each(|me, r| {
                    let b = &me.doc.buffer;
                    let line = b.char_to_line(r.head);
                    let pos = if key == K::End {
                        b.line_end(line)
                    } else {
                        let start = b.line_to_char(line);
                        let first = start + b.line(line).chars().take_while(|c| *c == ' ' || *c == '\t').count();
                        if r.head == first { start } else { first }
                    };
                    to(r, pos)
                });
            }
            K::Backspace | K::Delete => {
                let back = key == K::Backspace;
                let len = self.doc.buffer.len_chars();
                let (left, right): (Vec<usize>, Vec<usize>) = if word {
                    self.doc.selection.ranges().iter().map(|r| (self.word_left(r.head), self.word_right(r.head))).unzip()
                } else {
                    self.doc.selection.ranges().iter().map(|r| (r.head.saturating_sub(1), (r.head + 1).min(len))).unzip()
                };
                let ranges = self.doc.selection.ranges().to_vec();
                self.edit_each(EditKind::Deleting { at: now }, |_, r| {
                    let i = ranges.iter().position(|x| *x == r)?;
                    match (r.is_empty(), back) {
                        (false, _) => Some((r.start(), r.end(), String::new())),
                        (true, true) => Some((left[i], r.head, String::new())).filter(|(s, e, _)| s < e),
                        (true, false) => Some((r.head, right[i], String::new())).filter(|(s, e, _)| s < e),
                    }
                });
            }
            K::Enter => self.edit_each(EditKind::Typing { at: now }, |b, r| {
                let line = b.char_to_line(r.start());
                let lead: String = b.line(line).chars().take(r.start() - b.line_to_char(line)).take_while(|c| *c == ' ' || *c == '\t').collect();
                Some((r.start(), r.end(), format!("\n{lead}")))
            }),
            K::Tab if !m.shift => {
                let indent = indent.to_owned();
                self.edit_each(EditKind::Typing { at: now }, |_, r| Some((r.start(), r.end(), indent.clone())));
            }
            _ => return false,
        }
        true
    }

    /// Cmd+D: selects the word at the caret, or adds the next occurrence of the selected text as
    /// one more selection (after the last, from the start again at the end).
    fn add_next_occurrence(&mut self) {
        let sel = self.doc.selection.clone();
        let p = sel.primary();
        let b = &self.doc.buffer;
        if p.is_empty() {
            let (mut s, mut e) = (p.head, p.head);
            while s > 0 && b.char_at(s - 1).is_some_and(is_word) {
                s -= 1;
            }
            while b.char_at(e).is_some_and(is_word) {
                e += 1;
            }
            if s < e {
                let mut ranges = sel.ranges().to_vec();
                if let Some(r) = ranges.get_mut(sel.primary_index()) {
                    *r = Range::new(s, e);
                }
                self.doc.selection = Selection::with_primary(ranges, sel.primary_index()).merged();
                self.doc.buffer.seal();
            }
            return;
        }
        let needle = b.slice(p.start(), p.end());
        let text = b.text();
        let from = b.char_to_byte(sel.ranges().iter().map(Range::end).max().unwrap_or(p.end()));
        let taken = |s: usize, e: usize| sel.ranges().iter().any(|r| s < r.end() && r.start() < e);
        let after = text.get(from..).unwrap_or("").match_indices(needle.as_str()).map(|(i, _)| from + i);
        let before = text.match_indices(needle.as_str()).map(|(i, _)| i).take_while(|i| *i < from);
        let n = needle.chars().count();
        let found = after.chain(before).map(|i| b.byte_to_char(i)).find(|s| !taken(*s, s + n));
        match found {
            Some(s) => {
                let mut ranges = sel.ranges().to_vec();
                ranges.push(Range::new(s, s + n));
                self.doc.selection = Selection::many(ranges).merged();
                self.doc.buffer.seal();
                self.reveal = true;
                self.announce_carets();
            }
            None => self.announce = Some(tl!("There is no other occurrence.").to_owned()),
        }
    }

    /// After a line motion from line `from` that landed inside a fold: the caret goes on to the
    /// line after the fold going down, or to its first line going up.
    fn step_over_fold(&mut self, from: usize) {
        if self.regions.0 != Some(self.doc.buffer.version()) {
            return;
        }
        let b = &self.doc.buffer;
        let caret = self.caret();
        let line = b.char_to_line(caret);
        let Some((start, end, _)) = self.fold_hiding(line) else { return };
        let target = if line > from && end + 1 < b.len_lines() { end + 1 } else { start };
        let col = caret - b.line_to_char(line);
        let to = b.line_to_char(target) + col.min(b.line(target).chars().count().saturating_sub(1));
        self.doc.selection = Selection::point(to);
        self.vim_sync();
    }

    fn replace_range(&mut self, start: usize, end: usize, text: &str, kind: EditKind) {
        let before = self.doc.selection.clone();
        let after = Selection::point(start + text.chars().count());
        if self.doc.buffer.edit(Transaction::replace(start, end, text), &before, &after, kind).is_ok() {
            self.doc.selection = after;
        }
        self.want_x = None;
        self.reveal = true;
    }

    fn replace_selection(&mut self, text: &str, kind: EditKind) {
        if self.multi() {
            let text = text.to_owned();
            self.edit_each(kind, |_, r| Some((r.start(), r.end(), text.clone())));
            return;
        }
        let r = self.doc.selection.primary();
        // Typing over a selection is its own undo step.
        if !r.is_empty() {
            self.doc.buffer.seal();
        }
        self.replace_range(r.start(), r.end(), text, if r.is_empty() { kind } else { EditKind::Other });
    }

    fn move_to(&mut self, pos: usize, extend: bool) {
        let anchor = if extend { self.doc.selection.primary().anchor } else { pos };
        self.doc.selection = Selection::single(anchor, pos.min(self.doc.buffer.len_chars()));
        self.doc.buffer.seal();
        self.reveal = true;
    }

    fn word_left(&self, pos: usize) -> usize {
        let b = &self.doc.buffer;
        let mut p = pos;
        while p > 0 && b.char_at(p - 1).is_some_and(|c| c.is_whitespace()) {
            p -= 1;
        }
        let word = b.char_at(p.saturating_sub(1)).is_some_and(is_word);
        while p > 0 && b.char_at(p - 1).is_some_and(|c| !c.is_whitespace() && is_word(c) == word) {
            p -= 1;
        }
        p
    }

    fn word_right(&self, pos: usize) -> usize {
        let b = &self.doc.buffer;
        let len = b.len_chars();
        let mut p = pos;
        let word = b.char_at(p).is_some_and(is_word);
        while p < len && b.char_at(p).is_some_and(|c| !c.is_whitespace() && is_word(c) == word) {
            p += 1;
        }
        while p < len && b.char_at(p).is_some_and(|c| c.is_whitespace() && c != '\n') {
            p += 1;
        }
        if p == pos && p < len {
            p += 1;
        }
        p
    }

    /// The position one visual row above or below `pos`, keeping `want_x`.
    fn row_step(&mut self, pos: usize, rows: f32) -> usize {
        let caret = self.rect_at(pos);
        let x = *self.want_x.get_or_insert(caret.left());
        let y = caret.center().y + rows * caret.height().max(1.0);
        let total = self.layout.tops.last().copied().unwrap_or(0.0);
        if y < 0.0 {
            return 0;
        }
        if y > total {
            return self.doc.buffer.len_chars();
        }
        self.pos_at(vec2(x, y))
    }

    fn standard_key(&mut self, key: egui::Key, m: egui::Modifiers, now: f64, indent: &str, ctx: &egui::Context) {
        use egui::Key as K;
        if key == K::D && m.command {
            self.add_next_occurrence();
            return;
        }
        if self.multi() && self.multi_key(key, m, now, indent) {
            return;
        }
        let b = &self.doc.buffer;
        let r = self.doc.selection.primary();
        let pos = r.head;
        let line = b.char_to_line(pos);
        let word = m.command || m.alt;
        let keep_x = matches!(key, K::ArrowUp | K::ArrowDown | K::PageUp | K::PageDown);
        match key {
            K::ArrowLeft | K::ArrowRight => {
                let left = key == K::ArrowLeft;
                let to = if !r.is_empty() && !m.shift {
                    if left { r.start() } else { r.end() }
                } else if word {
                    if left { self.word_left(pos) } else { self.word_right(pos) }
                } else if left {
                    pos.saturating_sub(1)
                } else {
                    (pos + 1).min(b.len_chars())
                };
                // Over a fold rather than into it.
                let to = match self.fold_hiding(b.char_to_line(to)) {
                    Some((start, _, _)) if left => b.line_end(start),
                    Some((_, end, _)) if end + 1 < b.len_lines() => b.line_to_char(end + 1),
                    Some((start, _, _)) => b.line_end(start),
                    None => to,
                };
                self.move_to(to, m.shift);
            }
            K::ArrowUp | K::ArrowDown => {
                let to = self.row_step(pos, if key == K::ArrowUp { -1.0 } else { 1.0 });
                self.move_to(to, m.shift);
            }
            K::PageUp | K::PageDown => {
                let rows = self.view.1.max(2) as f32 - 1.0;
                let to = self.row_step(pos, if key == K::PageUp { -rows } else { rows });
                self.move_to(to, m.shift);
            }
            K::Home => {
                let to = if m.command {
                    0
                } else {
                    // The first non-blank, then the line's start.
                    let start = b.line_to_char(line);
                    let first = start + b.line(line).chars().take_while(|c| *c == ' ' || *c == '\t').count();
                    if pos == first { start } else { first }
                };
                self.move_to(to, m.shift);
            }
            K::End => {
                let to = if m.command { b.len_chars() } else { b.line_end(line) };
                self.move_to(to, m.shift);
            }
            K::Backspace | K::Delete => {
                if !r.is_empty() {
                    self.replace_selection("", EditKind::Other);
                } else if key == K::Backspace && pos > 0 && !word && self.auto_close && self.in_empty_pair(pos) {
                    // Inside a pair the editor added: both go.
                    self.replace_range(pos - 1, pos + 1, "", EditKind::Deleting { at: now });
                } else if key == K::Backspace && pos > 0 {
                    let from = if word { self.word_left(pos) } else { pos - 1 };
                    self.replace_range(from, pos, "", EditKind::Deleting { at: now });
                } else if key == K::Delete && pos < b.len_chars() {
                    let to = if word { self.word_right(pos) } else { pos + 1 };
                    self.replace_range(pos, to, "", EditKind::Deleting { at: now });
                }
            }
            K::Enter => {
                let lead: String = b.line(line).chars().take(pos - b.line_to_char(line)).take_while(|c| *c == ' ' || *c == '\t').collect();
                self.replace_selection(&format!("\n{lead}"), EditKind::Typing { at: now });
            }
            K::Tab => {
                let (first, last) = (b.char_to_line(r.start()), b.char_to_line(r.end().saturating_sub(1).max(r.start())));
                if m.shift || first != last {
                    self.shift_lines(first, last, !m.shift, indent);
                } else {
                    self.replace_selection(indent, EditKind::Typing { at: now });
                }
            }
            K::A if m.command => {
                self.doc.selection = Selection::single(0, b.len_chars());
            }
            K::Z if m.command && !m.shift => self.undo(false),
            K::Z if m.command && m.shift => self.undo(true),
            K::Y if m.command => self.undo(true),
            _ => {}
        }
        if !keep_x {
            self.want_x = None;
        }
        let _ = ctx;
    }

    fn in_empty_pair(&self, pos: usize) -> bool {
        let b = &self.doc.buffer;
        let (Some(before), Some(after)) = (b.char_at(pos - 1), b.char_at(pos)) else { return false };
        closing(before) == Some(after) && !(pos >= 2 && b.char_at(pos - 2) == Some('\\'))
    }

    /// Types `c` with brackets closed: an opening bracket adds its closing one (or wraps the
    /// selection), a closing bracket steps over the same one after the caret, and finishing
    /// `\begin{name}` adds `\end{name}`.
    fn type_char(&mut self, c: char, now: f64, indent: &str) {
        let r = self.doc.selection.primary();
        let b = &self.doc.buffer;
        let pos = r.head;
        let escaped = pos > 0 && b.char_at(pos - 1) == Some('\\');
        if let Some(close) = closing(c).filter(|_| !escaped) {
            if !r.is_empty() {
                let inner = b.slice(r.start(), r.end());
                let (start, n) = (r.start(), inner.chars().count());
                self.replace_range(start, r.end(), &format!("{c}{inner}{close}"), EditKind::Other);
                self.doc.selection = Selection::single(start + 1, start + 1 + n);
                return;
            }
            let next = b.char_at(pos);
            if next.is_none_or(|n| n.is_whitespace() || matches!(n, ')' | ']' | '}' | ',' | '.')) {
                self.replace_range(pos, pos, &format!("{c}{close}"), EditKind::Typing { at: now });
                self.doc.selection = Selection::point(pos + 1);
                return;
            }
        }
        if matches!(c, ')' | ']' | '}') && r.is_empty() && b.char_at(pos) == Some(c) {
            self.doc.selection = Selection::point(pos + 1);
        } else {
            self.replace_selection(&c.to_string(), EditKind::Typing { at: now });
        }
        if c == '}' {
            self.close_environment(indent);
        }
    }

    /// After `\begin{name}` was typed at the caret: adds `\end{name}` on a line of its own, with
    /// an indented line between for the caret, unless the environment is closed further on.
    fn close_environment(&mut self, indent: &str) {
        let b = &self.doc.buffer;
        let pos = self.doc.selection.primary().head;
        let line = b.char_to_line(pos);
        let before = b.slice(b.line_to_char(line), pos);
        let Some(at) = before.rfind("\\begin{") else { return };
        let Some(name) = before[at + 7..].strip_suffix('}') else { return };
        if name.is_empty() || name.contains(['{', '}', '\\']) {
            return;
        }
        // Text right after the caret (an argument, a comment) is left alone.
        if b.slice(pos, b.line_end(line)).trim().is_empty() {
            let rest = b.slice(pos, b.len_chars());
            let (begins, ends) = (rest.matches(&format!("\\begin{{{name}}}")).count(), rest.matches(&format!("\\end{{{name}}}")).count());
            if ends > begins {
                return;
            }
            let lead: String = before.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
            let inner = format!("\n{lead}{indent}");
            let text = format!("{inner}\n{lead}\\end{{{name}}}");
            let caret = pos + inner.chars().count();
            self.replace_range(pos, pos, &text, EditKind::Other);
            self.doc.selection = Selection::point(caret);
        }
    }

    /// The bracket at the caret (or, but on Vim's block caret, just before it) that has a match or
    /// lacks one. The text's brackets are read once per version of it, and only when the caret is
    /// next to one.
    fn bracket_at_caret(&mut self) -> Option<AtCaret> {
        let caret = self.caret();
        let before = caret.checked_sub(1).filter(|_| self.inserting());
        let b = &self.doc.buffer;
        let is_bracket = |p: &usize| b.char_at(*p).is_some_and(|c| closing(c).is_some() || opening(c).is_some());
        let near = [Some(caret), before].map(|p| p.filter(is_bracket));
        if near == [None, None] {
            return None;
        }
        let version = b.version();
        if self.brackets.0 != Some(version) {
            self.brackets = (Some(version), texcraft_latex::brackets::brackets(&b.text(), self.doc.syntax == Syntax::Latex));
        }
        let all = &self.brackets.1;
        near.into_iter().flatten().find_map(|at| {
            let i = all.binary_search_by_key(&b.char_to_byte(at), |x| x.at).ok()?;
            Some(AtCaret { at, mate: all.get(i)?.mate.map(|m| b.byte_to_char(m)) })
        })
    }

    fn undo(&mut self, redo: bool) {
        let sel = if redo { self.doc.buffer.redo() } else { self.doc.buffer.undo() };
        if let Some(sel) = sel {
            self.doc.selection = sel.clamp(self.doc.buffer.len_chars());
            self.reveal = true;
        }
    }

    /// Reflows the selected lines, or the caret's paragraph (its lines between blank lines), to
    /// [`Self::reflow_width`] (Edit › Reflow Paragraph, #123); the caret goes to the end of the
    /// lines reflowed. False when that changes nothing.
    pub fn reflow(&mut self) -> bool {
        let b = &self.doc.buffer;
        let r = self.doc.selection.primary();
        let blank = |l: usize| b.line(l).trim().is_empty();
        let (mut first, mut last) = (b.char_to_line(r.start()), b.char_to_line(r.end().saturating_sub(1).max(r.start())));
        if r.is_empty() {
            if blank(first) {
                return false;
            }
            while first > 0 && !blank(first - 1) {
                first -= 1;
            }
            while last + 1 < b.len_lines() && !blank(last + 1) {
                last += 1;
            }
        }
        let Some(new) = texcraft_latex::reflow::reflow(&b.text(), first, last, self.reflow_width) else { return false };
        let (start, end) = (b.line_to_char(first), b.line_end(last));
        self.replace_range(start, end, &new, EditKind::Other);
        let caret = start + new.chars().count();
        self.doc.selection = Selection::single(caret, caret);
        self.doc.buffer.seal();
        self.vim_sync();
        self.reveal = true;
        true
    }

    /// Indents (`right`) or unindents the lines of the selection, or the caret's line, by one
    /// level `indent` (Edit › Indent Lines and Unindent Lines, #122): as Tab and Shift+Tab do.
    pub fn shift_selected_lines(&mut self, right: bool, indent: &str) {
        let b = &self.doc.buffer;
        let r = self.doc.selection.primary();
        let (first, last) = (b.char_to_line(r.start()), b.char_to_line(r.end().saturating_sub(1).max(r.start())));
        self.shift_lines(first, last, right, indent);
        self.doc.buffer.seal();
        self.vim_sync();
        self.reveal = true;
    }

    fn shift_lines(&mut self, first: usize, last: usize, right: bool, indent: &str) {
        let b = &self.doc.buffer;
        // Unindenting takes a level's spaces, or a tab; with tabs for levels, up to a tab's width
        // of spaces from a line indented with them.
        let width = if indent == "\t" { 4 } else { indent.chars().count().max(1) };
        let mut changes = Vec::new();
        for l in first..=last {
            let start = b.line_to_char(l);
            let text = b.line(l);
            if right {
                if !text.is_empty() {
                    changes.push(texcraft_buffer::Change { start, end: start, text: indent.to_owned() });
                }
            } else {
                let n = text.chars().take(width).take_while(|c| *c == ' ').count().max(usize::from(text.starts_with('\t')));
                if n > 0 {
                    changes.push(texcraft_buffer::Change { start, end: start + n, text: String::new() });
                }
            }
        }
        let Ok(tx) = Transaction::new(changes) else { return };
        let before = self.doc.selection.clone();
        let after = before.map(&tx);
        if self.doc.buffer.edit(tx, &before, &after, EditKind::Other).is_ok() {
            // Keep whole lines selected.
            let b = &self.doc.buffer;
            self.doc.selection =
                if first == last && before.primary().is_empty() { after } else { Selection::single(b.line_to_char(first), b.line_end(last)) };
        }
    }

    /// Deletes the lines of the selection, or the caret's line, with their line breaks; the caret
    /// goes to the start of the line that comes up in their place.
    pub fn delete_lines(&mut self) {
        let b = &self.doc.buffer;
        let r = self.doc.selection.primary();
        let first = b.char_to_line(r.start());
        let mut last = b.char_to_line(r.end());
        // A selection that ends at a line's start does not take that line.
        if last > first && b.line_to_char(last) == r.end() {
            last -= 1;
        }
        let (start, end) = if last + 1 < b.len_lines() {
            (b.line_to_char(first), b.line_to_char(last + 1))
        } else if first > 0 {
            // The last line: the line break before it goes with it.
            (b.line_end(first - 1), b.len_chars())
        } else {
            (0, b.len_chars())
        };
        if start == end {
            return;
        }
        let Ok(tx) = Transaction::new(vec![texcraft_buffer::Change { start, end, text: String::new() }]) else { return };
        let before = self.doc.selection.clone();
        let caret = if first > 0 && last + 1 >= b.len_lines() { b.line_to_char(first - 1) } else { start };
        let after = Selection::point(caret);
        if self.doc.buffer.edit(tx, &before, &after, EditKind::Other).is_ok() {
            self.doc.selection = after;
            self.reveal = true;
        }
    }

    /// Comments the lines of the selection out with `%`, or back in (#87): each line not blank,
    /// at its indentation. [`LineComment::Toggle`] comments them in when all are comments, else
    /// out. What it did, for the status line; `None` when it changed nothing.
    pub fn comment_lines(&mut self, how: LineComment) -> Option<String> {
        let b = &self.doc.buffer;
        let r = self.doc.selection.primary();
        let (first, last) = (b.char_to_line(r.start()), b.char_to_line(r.end().saturating_sub(1).max(r.start())));
        let lines: Vec<(usize, String)> = (first..=last).map(|l| (l, b.line(l))).filter(|(_, t)| !t.trim().is_empty()).collect();
        let commented = |t: &str| t.trim_start().starts_with('%');
        let out = match how {
            LineComment::Out => true,
            LineComment::In => false,
            LineComment::Toggle => !lines.iter().all(|(_, t)| commented(t)),
        };
        let mut changes = Vec::new();
        for (l, text) in &lines {
            let lead = text.chars().take_while(|c| *c == ' ' || *c == '\t').count();
            let at = b.line_to_char(*l) + lead;
            if out {
                changes.push(texcraft_buffer::Change { start: at, end: at, text: "% ".to_owned() });
            } else if commented(text) {
                let n = if text.chars().nth(lead + 1) == Some(' ') { 2 } else { 1 };
                changes.push(texcraft_buffer::Change { start: at, end: at + n, text: String::new() });
            }
        }
        let count = changes.len();
        if count == 0 {
            return None;
        }
        let tx = Transaction::new(changes).ok()?;
        let before = self.doc.selection.clone();
        let after = before.map(&tx);
        self.doc.buffer.edit(tx, &before, &after, EditKind::Other).ok()?;
        self.doc.selection = after;
        let said = match (out, count) {
            (true, 1) => tl!("Line commented out."),
            (true, _) => tl!("{n} lines commented out."),
            (false, 1) => tl!("Line uncommented."),
            (false, _) => tl!("{n} lines uncommented."),
        };
        Some(said.replace("{n}", &count.to_string()))
    }

    /// Keys for the completion list while it is open; true when the list used the key.
    fn completion_key(&mut self, key: egui::Key, m: egui::Modifiers) -> bool {
        use egui::Key as K;
        let Some(list) = &mut self.completion else { return false };
        if m.command || m.alt {
            return false;
        }
        let n = list.items.len().max(1);
        match key {
            K::ArrowDown => list.selected = (list.selected + 1) % n,
            K::ArrowUp => list.selected = (list.selected + n - 1) % n,
            K::PageDown => list.selected = (list.selected + COMPLETION_ROWS).min(n - 1),
            K::PageUp => list.selected = list.selected.saturating_sub(COMPLETION_ROWS),
            K::Enter | K::Tab => self.accept_completion(),
            K::Escape => self.completion = None,
            _ => return false,
        }
        true
    }

    /// Puts the chosen completion in place of what it completes.
    fn accept_completion(&mut self) {
        let Some(list) = self.completion.take() else { return };
        let Some(item) = list.items.get(list.selected) else { return };
        let caret = self.caret();
        let b = &self.doc.buffer;
        let start = b.line_to_char(b.char_to_line(caret)) + item.from;
        if start > caret {
            return;
        }
        let text = item.text.clone();
        let snippet = item.snippet.clone();
        if let Some(id) = snippet {
            // The abbreviation goes; the window inserts the snippet in its place.
            self.replace_range(start, caret, "", EditKind::Other);
            self.wants_snippet = Some(id);
            return;
        }
        self.replace_range(start, caret, &text, EditKind::Other);
        self.vim_sync();
    }

    /// The editor pane's answer to `Output::complete_at`.
    pub fn offer(&mut self, items: Vec<texcraft_engine::Completion>) {
        let keep = self.completion.as_ref().and_then(|l| l.items.get(l.selected)).map(|i| i.label.clone());
        self.completion = if items.is_empty() {
            None
        } else {
            let selected = keep.and_then(|k| items.iter().position(|i| i.label == k)).unwrap_or(0);
            Some(CompletionList { items, selected })
        };
    }

    /// The completion list under the caret, when it is open.
    fn paint_completion(&mut self, ctx: &egui::Context, t: &Tokens, id: egui::Id) {
        let (Some(list), Some(caret)) = (&self.completion, self.caret_screen) else { return };
        let selected = list.selected;
        let first = selected.saturating_sub(COMPLETION_ROWS - 1);
        let mut chosen = None;
        egui::Area::new(id.with("completion")).order(egui::Order::Foreground).fixed_pos(caret.left_bottom() + vec2(-4.0, 2.0)).show(ctx, |ui| {
            egui::Frame::popup(ui.style()).fill(t.raised).stroke(t.hairline()).inner_margin(egui::Margin::same(4)).show(ui, |ui| {
                ui.set_width(380.0);
                ui.spacing_mut().item_spacing.y = 0.0;
                for (i, item) in list.items.iter().enumerate().skip(first).take(COMPLETION_ROWS) {
                    let (rect, r) = ui.allocate_exact_size(vec2(380.0, t.code_line_height + 4.0), Sense::click());
                    crate::widgets::item_info(&r, egui::Role::ListBoxOption, true, i == selected, &item.label);
                    if i == selected {
                        ui.painter().rect_filled(rect, t.corner(), t.accent_soft);
                    } else if r.hovered() {
                        ui.painter().rect_filled(rect, t.corner(), t.hover);
                    }
                    // One line each: the label, then the detail in what is left, cut with "…".
                    let one_line = |text: &str, font: egui::FontId, color: egui::Color32, width: f32| {
                        let mut job = LayoutJob::simple_singleline(text.to_owned(), font, color);
                        job.wrap =
                            egui::text::TextWrapping {
                                max_width: width.max(0.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…')
                            };
                        ui.fonts_mut(|f| f.layout_job(job))
                    };
                    let inner = rect.shrink2(vec2(8.0, 0.0));
                    let label = one_line(&item.label, t.code_font(), t.text, inner.width() * 0.6);
                    let gap = 12.0;
                    let detail = one_line(&item.detail, t.small(), t.text_muted, inner.width() - label.size().x - gap);
                    let painter = ui.painter_at(rect);
                    painter.galley(egui::pos2(inner.left(), rect.center().y - label.size().y / 2.0), label, t.text);
                    painter.galley(egui::pos2(inner.right() - detail.size().x, rect.center().y - detail.size().y / 2.0), detail, t.text_muted);
                    let r = if item.detail.is_empty() { r } else { r.on_hover_text(&item.detail) };
                    if r.clicked() {
                        chosen = Some(i);
                    }
                }
                if list.items.len() > COMPLETION_ROWS {
                    ui.label(
                        egui::RichText::new(crate::i18n::trn(list.items.len(), "{n} completion", "{n} completions"))
                            .font(t.small())
                            .color(t.text_muted),
                    );
                }
                // The highlighted entry, announced as it changes.
                if let Some(item) = list.items.get(selected) {
                    let text = format!("{} {}", item.label, item.detail);
                    let (rect, _) = ui.allocate_exact_size(vec2(0.0, 0.0), Sense::hover());
                    let r = ui.interact(rect, id.with("completion-live"), Sense::hover());
                    crate::status::announce(ui, &r, text.trim());
                }
            });
        });
        if let Some(i) = chosen {
            if let Some(list) = &mut self.completion {
                list.selected = i;
            }
            self.accept_completion();
            ctx.memory_mut(|m| m.request_focus(id));
        }
    }

    /// Opens the popup of every problem on the caret's line, most severe first (Quick Fix,
    /// Cmd+.); with the caret on a misspelled word or a grammar problem, or a line with only
    /// those, that one's small popup. False when there is none.
    pub fn quick_fix(&mut self) -> bool {
        let caret = self.caret();
        let line = self.doc.buffer.char_to_line(caret);
        let at = self.caret_screen.map_or(Pos2::ZERO, |c| c.left_bottom() + vec2(0.0, 4.0));
        let words = |p: &&Problem| p.spelling || p.grammar.is_some();
        let on_word = self.problems.iter().filter(words).find(|p| p.start <= caret && caret <= p.end);
        let items: Vec<PopupItem> = match on_word {
            Some(word) => vec![PopupItem::new(word.clone())],
            None => self.line_items(line, None),
        };
        let items = if items.is_empty() {
            self.problems.iter().filter(words).find(|p| p.line == line).cloned().map(PopupItem::new).into_iter().collect()
        } else {
            items
        };
        if items.is_empty() {
            return false;
        }
        self.popup = Some(ProblemPopup::new(items, at, true));
        true
    }

    /// A line's build messages and hints (not its misspellings or grammar), most severe first;
    /// with its gutter `marker`'s message too when no problem in the text says it (TeX noticed
    /// there a problem that starts elsewhere).
    fn line_items(&self, line: usize, marker: Option<&(Severity, String)>) -> Vec<PopupItem> {
        let mut items: Vec<PopupItem> =
            self.problems.iter().filter(|p| p.line == line && !p.spelling && p.grammar.is_none()).cloned().map(PopupItem::new).collect();
        if let Some((severity, message)) = marker.filter(|(_, m)| !items.iter().any(|i| &i.problem.message == m)) {
            let start = self.doc.buffer.line_to_char(line);
            let problem = Problem {
                start,
                end: start,
                line,
                severity: *severity,
                message: message.clone(),
                help: Vec::new(),
                fixes: Vec::new(),
                build: false,
                spelling: false,
                grammar: None,
            };
            // Nothing to fix on this line.
            items.push(PopupItem { problem, fixes: Some(Vec::new()), ai: None });
        }
        items.sort_by(|a, b| b.problem.severity.cmp(&a.problem.severity).then(a.problem.start.cmp(&b.problem.start)));
        items
    }

    /// Keys for a popup opened from the keyboard; true when it used the key.
    fn popup_key(&mut self, key: egui::Key) -> bool {
        use egui::Key as K;
        let Some(popup) = self.popup.as_mut().filter(|p| p.pinned) else { return false };
        let fixes = popup.shown_fixes();
        let actions = popup.actions();
        let n = fixes.len() + actions.len();
        match key {
            K::ArrowDown if n > 0 => popup.selected = (popup.selected + 1) % n,
            K::ArrowUp if n > 0 => popup.selected = (popup.selected + n - 1) % n,
            K::Enter | K::Tab if n > 0 => {
                match fixes.get(popup.selected) {
                    Some(fix) => self.apply_fix = Some(fix.clone()),
                    None => {
                        let action = actions.get(popup.selected - fixes.len()).map(|(id, _)| *id);
                        self.popup_action = action.zip(popup.problem().cloned());
                    }
                }
                self.popup = None;
            }
            K::Escape => self.popup = None,
            _ => {
                self.popup = None;
                return false;
            }
        }
        true
    }

    /// The problem popup: each problem's message, its help, and a button per fix.
    fn paint_popup(&mut self, ctx: &egui::Context, t: &Tokens, id: egui::Id) {
        let Some(popup) = &mut self.popup else {
            self.popup_rect = None;
            return;
        };
        let fresh = !std::mem::replace(&mut popup.shown, true);
        // A popup the pointer opened closes when the pointer leaves both the text and the popup.
        if !popup.pinned
            && let Some(p) = ctx.pointer_hover_pos()
        {
            let in_popup = self.popup_rect.is_some_and(|r| r.expand(8.0).contains(p));
            let on_text = self.resting.zip(popup.problem()).is_some_and(|((at, _), pr)| pr.start <= at && at <= pr.end);
            if !in_popup && !on_text {
                self.popup = None;
                self.popup_rect = None;
                return;
            }
        }
        // One the keyboard or a gutter marker opened closes at a click elsewhere.
        let elsewhere =
            ctx.input(|i| i.pointer.any_click() && i.pointer.interact_pos().is_some_and(|p| self.popup_rect.is_none_or(|r| !r.contains(p))));
        if popup.pinned && !fresh && elsewhere {
            self.popup = None;
            self.popup_rect = None;
            return;
        }
        if popup.compact() {
            return self.paint_compact_popup(ctx, t, id);
        }
        let Some(popup) = &self.popup else { return };
        let mut chosen = None;
        let mut close = false;
        let mut ai_act = None;
        let area = egui::Area::new(id.with("problem")).order(egui::Order::Foreground).fixed_pos(popup.at).show(ctx, |ui| {
            egui::Frame::popup(ui.style()).fill(t.raised).stroke(t.hairline()).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
                ui.set_max_width(440.0);
                // The fixes of all the problems are counted together, for Up/Down.
                let mut index = 0;
                for (n, item) in popup.items.iter().enumerate() {
                    if n > 0 {
                        ui.add_space(t.unit);
                        ui.separator();
                        ui.add_space(t.unit);
                    }
                    let problem = &item.problem;
                    let (icon, color) = match problem.severity {
                        Severity::Error => ("circle-exclamation-point", t.error),
                        Severity::Warning => ("triangle-exclamation-point", t.warning),
                        _ => ("info", t.note),
                    };
                    ui.horizontal(|ui| {
                        crate::icons::decorative(ui, icon, 16.0, color);
                        let label = ui.add(egui::Label::new(egui::RichText::new(&problem.message).font(t.strong()).color(t.text)).wrap());
                        crate::status::announce(ui, &label, &problem.message);
                    });
                    for help in &problem.help {
                        ui.label(egui::RichText::new(help).font(t.small()).color(t.text_muted));
                    }
                    match &item.fixes {
                        Some(fixes) if !fixes.is_empty() => {
                            ui.add_space(t.unit * 2.0);
                            for fix in fixes {
                                let all = fix.everywhere > 0;
                                let text = if all {
                                    crate::i18n::trn(
                                        fix.everywhere,
                                        "Apply this fix everywhere in this file ({n} place)",
                                        "Apply this fix everywhere in this file ({n} places)",
                                    )
                                } else {
                                    fix.title.clone()
                                };
                                let selected = popup.pinned && index == popup.selected;
                                index += 1;
                                let button =
                                    egui::Button::image_and_text(crate::icons::image(if all { "list" } else { "pencil" }, 14.0, t.text_muted), text)
                                        .fill(if selected { t.accent_soft } else { t.surface })
                                        .stroke(if selected { egui::Stroke::new(1.0, t.accent) } else { t.hairline() });
                                if ui.add(button).clicked() {
                                    chosen = Some(fix.clone());
                                }
                            }
                        }
                        Some(_) => {}
                        None => {
                            ui.label(egui::RichText::new(tl!("Looking for fixes…")).font(t.small()).color(t.text_muted));
                        }
                    }
                    if let Some((explanation, blocked)) = &item.ai {
                        ui.add_space(t.unit);
                        match crate::ai::explanation(ui, t, explanation.as_ref(), blocked.as_deref()) {
                            crate::ai::Act::Explain => ai_act = Some(Some(problem.line)),
                            crate::ai::Act::Cancel => ai_act = Some(None),
                            crate::ai::Act::None => {}
                        }
                    }
                }
                if popup.pinned {
                    ui.add_space(t.unit);
                    let hint = tl!("Up and Down choose a fix, Enter applies it, Escape closes.");
                    ui.label(egui::RichText::new(hint).font(t.small()).color(t.text_muted));
                    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        close = true;
                    }
                }
            });
        });
        self.popup_rect = Some(area.response.rect);
        if ai_act.is_some() {
            self.ai_act = ai_act;
        }
        if let Some(fix) = chosen {
            self.apply_fix = Some(fix);
            self.popup = None;
            ctx.memory_mut(|m| m.request_focus(id));
        } else if close {
            self.popup = None;
        }
    }

    /// A misspelled word's or a grammar problem's popup, small so it stays out of the way: the
    /// grammar problem's message in a line of small text (a misspelling needs none: the
    /// underline says it), up to [`POPUP_FIXES`] replacements, then Add to Dictionary and Ignore
    /// (Ignore and Turn Off This Rule). The message is announced all the same.
    fn paint_compact_popup(&mut self, ctx: &egui::Context, t: &Tokens, id: egui::Id) {
        let Some(popup) = &self.popup else { return };
        let Some(problem) = popup.problem() else { return };
        let fixes = popup.shown_fixes();
        let actions = popup.actions();
        let mut chosen = None;
        let mut action = None;
        let mut close = false;
        let row = |ui: &mut egui::Ui, text: &str, selected: bool| {
            let button = egui::Button::selectable(selected, egui::RichText::new(text).color(t.text)).min_size(vec2(ui.available_width(), 24.0));
            ui.add(button)
        };
        let area = egui::Area::new(id.with("problem")).order(egui::Order::Foreground).fixed_pos(popup.at).show(ctx, |ui| {
            egui::Frame::popup(ui.style()).fill(t.raised).stroke(t.hairline()).inner_margin(egui::Margin::same(4)).show(ui, |ui| {
                ui.set_min_width(140.0);
                ui.set_max_width(280.0);
                ui.spacing_mut().item_spacing.y = 0.0;
                // Said, not shown, for a misspelling; shown small for grammar, whose rule needs it.
                let (spot, _) = ui.allocate_exact_size(vec2(0.0, 0.0), Sense::hover());
                let said = ui.interact(spot, id.with("problem-said"), Sense::hover());
                crate::status::announce(ui, &said, &problem.message);
                if problem.grammar.is_some() {
                    let message = egui::RichText::new(&problem.message).font(t.small()).color(t.text_muted);
                    egui::Frame::new().inner_margin(egui::Margin::symmetric(6, 4)).show(ui, |ui| ui.add(egui::Label::new(message).wrap()));
                }
                match popup.items.first().and_then(|i| i.fixes.as_ref()) {
                    None => {
                        ui.label(egui::RichText::new(tl!("Looking for fixes…")).font(t.small()).color(t.text_muted));
                    }
                    Some(_) if fixes.is_empty() && problem.spelling => {
                        egui::Frame::new()
                            .inner_margin(egui::Margin::symmetric(6, 4))
                            .show(ui, |ui| ui.label(egui::RichText::new(tl!("No spellings to offer")).font(t.small()).color(t.text_muted)));
                    }
                    Some(_) => {}
                }
                for (i, fix) in fixes.iter().enumerate() {
                    let text = match fix.edits.first().map(|e| e.text.as_str()) {
                        Some(word) if !word.is_empty() => word,
                        _ => fix.title.as_str(),
                    };
                    if row(ui, text, popup.pinned && i == popup.selected).clicked() {
                        chosen = Some(fix.clone());
                    }
                }
                if !fixes.is_empty() {
                    ui.add_space(t.unit);
                    ui.separator();
                    ui.add_space(t.unit);
                }
                for (i, (command, label)) in actions.iter().enumerate() {
                    if row(ui, label, popup.pinned && fixes.len() + i == popup.selected).clicked() {
                        action = Some(*command);
                    }
                }
                if popup.pinned && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    close = true;
                }
            });
        });
        self.popup_rect = Some(area.response.rect);
        if let Some(fix) = chosen {
            self.apply_fix = Some(fix);
            self.popup = None;
            ctx.memory_mut(|m| m.request_focus(id));
        } else if let Some(command) = action {
            self.popup_action = self.popup.take().and_then(|p| p.items.into_iter().next()).map(|i| (command, i.problem));
            ctx.memory_mut(|m| m.request_focus(id));
        } else if close {
            self.popup = None;
        }
    }

    /// Makes a fix's edits on the buffer, as one undoable edit.
    pub fn apply_fix(&mut self, fix: &texcraft_engine::Fix) {
        let b = &self.doc.buffer;
        let at = |line: usize, col: usize| {
            let line = line.min(b.len_lines().saturating_sub(1));
            (b.line_to_char(line) + col).min(b.line_end(line))
        };
        let changes = fix
            .edits
            .iter()
            .map(|e| texcraft_buffer::Change { start: at(e.line, e.column), end: at(e.end_line, e.end_column), text: e.text.clone() })
            .collect();
        let Ok(tx) = Transaction::new(changes) else { return };
        let before = self.doc.selection.clone();
        let after = before.map(&tx);
        if self.doc.buffer.edit(tx, &before, &after, EditKind::Other).is_ok() {
            self.doc.buffer.seal();
            self.doc.selection = after;
            self.vim_sync();
        }
    }

    /// Notes where the pointer rests on the text, for the language server's description.
    fn rest(&mut self, response: &egui::Response, origin: Pos2, ctx: &egui::Context) {
        let Some(p) = response.hover_pos().filter(|_| !response.dragged()) else {
            self.resting = None;
            self.hover = None;
            return;
        };
        // Past a line's end, or in the space of an empty line, the pointer rests on no text: the
        // nearest character there is not what it points at (issue #191).
        if !self.over_text(p - origin) {
            self.resting = None;
            self.hover = None;
            return;
        }
        let pos = self.pos_at(p - origin);
        let now = ctx.input(|i| i.time);
        match self.resting {
            Some((at, _)) if at == pos => {}
            _ => {
                self.resting = Some((pos, now));
                if self.hover.as_ref().is_some_and(|(at, _)| *at != pos) {
                    self.hover = None;
                }
                ctx.request_repaint_after(std::time::Duration::from_millis(400));
            }
        }
    }

    /// Vim takes a selection the mouse made at once, so its caret shows where the click was.
    fn vim_sync(&mut self) {
        let Some(vim) = &mut self.vim else { return };
        let (top, rows) = self.view;
        let mut vctx = Ctx {
            buffer: &mut self.doc.buffer,
            selection: &mut self.doc.selection,
            now: 0.0,
            view_top: top,
            view_rows: rows,
            clipboard: None,
            indent: "  ",
            reflow: None,
        };
        vim.sync(&mut vctx);
    }

    fn mouse(&mut self, response: &egui::Response, origin: Pos2, ctx: &egui::Context, finger: bool) {
        // Ctrl+click (Cmd+click) goes to the definition of what is clicked.
        if response.clicked()
            && ctx.input(|i| i.modifiers.command)
            && let Some(p) = response.interact_pointer_pos()
        {
            self.wants_definition = Some(self.pos_at(p - origin));
            return;
        }
        // Alt+click adds a caret, or takes one away (outside Vim mode).
        if self.vim.is_none()
            && response.clicked()
            && ctx.input(|i| i.modifiers.alt)
            && let Some(p) = response.interact_pointer_pos()
        {
            let pos = self.pos_at(p - origin);
            let mut ranges = self.doc.selection.ranges().to_vec();
            match ranges.iter().position(|r| r.is_empty() && r.head == pos) {
                Some(i) if ranges.len() > 1 => {
                    ranges.remove(i);
                }
                Some(_) => {}
                None => ranges.push(Range::point(pos)),
            }
            self.doc.selection = Selection::many(ranges).merged();
            self.doc.buffer.seal();
            self.completion = None;
            self.announce_carets();
            return;
        }
        self.rest(response, origin, ctx);
        let before = self.doc.selection.clone();
        // A right-click outside the selection places the caret there, for the context menu.
        if response.secondary_clicked()
            && let Some(p) = response.interact_pointer_pos()
        {
            let pos = self.pos_at(p - origin);
            let r = self.doc.selection.primary();
            if r.is_empty() || pos < r.start() || pos > r.end() {
                self.doc.selection = Selection::point(pos);
                self.doc.buffer.seal();
            }
        }
        if finger {
            // A tap places the caret; the drag scrolled.
            if response.clicked()
                && let Some(p) = response.interact_pointer_pos()
            {
                self.doc.selection = Selection::point(self.pos_at(p - origin));
                self.doc.buffer.seal();
                self.want_x = None;
            }
        } else if response.long_touched() || crate::touch::selecting(ctx) {
            self.touch_select(response, origin, ctx);
        } else {
            self.mouse_select(response, origin, ctx);
        }
        if self.doc.selection != before {
            self.completion = None;
            self.vim_sync();
        }
    }

    /// A finger's long press selects the word there; moving the finger, still down, extends the
    /// selection from it.
    fn touch_select(&mut self, response: &egui::Response, origin: Pos2, ctx: &egui::Context) {
        let Some(p) = ctx.input(|i| i.pointer.latest_pos()) else { return };
        let pos = self.pos_at(p - origin);
        if response.long_touched() {
            let (start, end) = self.word_at(pos);
            self.doc.selection = Selection::single(start, end);
            self.doc.buffer.seal();
            self.drag = Some(start);
            self.want_x = None;
        } else if let Some(anchor) = self.drag {
            self.doc.selection = Selection::single(anchor, pos);
        }
    }

    /// The word around `pos`: its start and end.
    fn word_at(&self, pos: usize) -> (usize, usize) {
        let b = &self.doc.buffer;
        let mut s = pos;
        while s > 0 && b.char_at(s - 1).is_some_and(is_word) {
            s -= 1;
        }
        let mut e = pos;
        while b.char_at(e).is_some_and(is_word) {
            e += 1;
        }
        (s, e)
    }

    fn mouse_select(&mut self, response: &egui::Response, origin: Pos2, ctx: &egui::Context) {
        let Some(p) = response.interact_pointer_pos() else {
            self.drag = None;
            return;
        };
        let shift = ctx.input(|i| i.modifiers.shift);
        let started = response.drag_started_by(egui::PointerButton::Primary);
        // The anchor is where the button went down, not where egui noticed the drag past its
        // threshold: pressing inside a character starts the selection on it.
        let pos = if started {
            ctx.input(|i| i.pointer.press_origin()).map_or_else(|| self.pos_at(p - origin), |press| self.pos_at(press - origin))
        } else {
            self.pos_at(p - origin)
        };
        if started || response.clicked() {
            let now = ctx.input(|i| i.time);
            let (last_time, last_pos, count) = self.clicks;
            let count = if now - last_time < 0.4 && last_pos == pos { count % 3 + 1 } else { 1 };
            self.clicks = (now, pos, count);
            let b = &self.doc.buffer;
            let (start, end) = match count {
                2 => self.word_at(pos),
                3 => {
                    let line = b.char_to_line(pos);
                    (b.line_to_char(line), (b.line_end(line) + 1).min(b.len_chars()))
                }
                _ => (pos, pos),
            };
            if shift && count == 1 {
                self.move_to(pos, true);
            } else {
                self.doc.selection = Selection::single(start, end);
                self.doc.buffer.seal();
            }
            self.drag = Some(self.doc.selection.primary().anchor);
            self.want_x = None;
        } else if response.dragged_by(egui::PointerButton::Primary)
            && let Some(anchor) = self.drag
        {
            self.doc.selection = Selection::single(anchor, pos);
        }
    }

    // ----- Painting -----

    fn paint(&self, ui: &egui::Ui, t: &Tokens, area: &Area, markers: &Markers) {
        let Area { rect, origin, gutter, lines: (first, last), focused, bracket } = *area;
        let painter = ui.painter();
        let b = &self.doc.buffer;
        let caret = self.caret();
        let caret_line = b.char_to_line(caret);
        let font = egui::FontId::new(t.code_size - 1.5, egui::FontFamily::Monospace);
        let number_right = rect.left() + gutter - 7.0 * t.unit;
        let sel = self.doc.selection.primary();
        let highlight = self.vim.as_ref().and_then(Vim::highlighted);
        for line in first..=last.min(self.layout.galleys.len().saturating_sub(1)) {
            if self.is_hidden(line) {
                continue;
            }
            let (Some(galley), Some(top)) = (self.layout.galleys.get(line), self.layout.tops.get(line)) else { continue };
            let bottom = self.layout.tops.get(line + 1).copied().unwrap_or(*top);
            let y0 = origin.y + top;
            let band = Rect::from_min_max(pos2(rect.left(), y0), pos2(rect.right(), origin.y + bottom));
            if matches!(markers.get(&(line as u32)), Some((Severity::Error, _))) {
                painter.rect_filled(band, 0.0, t.error_line);
            } else if focused && line == caret_line && sel.is_empty() && !self.multi() {
                painter.rect_filled(band, 0.0, t.current_line);
            }
            let line_start = b.line_to_char(line);
            let line_len = galley.rows.iter().map(|r| r.char_count_excluding_newline().0).sum::<usize>();
            // A line just gone to, fading.
            if let Some((flashed, since)) = self.flash
                && flashed == line
            {
                let now = ui.input(|i| i.time);
                let left = FLASH_SECONDS - (now - since);
                // With reduced motion it stays whole, then goes at once.
                let reduced = ui.ctx().global_style().animation_time <= 0.0;
                let fade = if reduced { 1.0 } else { (left / FLASH_SECONDS) as f32 };
                if left > 0.0 {
                    painter.rect_filled(band, 0.0, t.search_match.gamma_multiply(fade.clamp(0.0, 1.0)));
                    if reduced {
                        ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(left));
                    } else {
                        ui.ctx().request_repaint();
                    }
                }
            }
            // Between the bracket at the caret and its match, both included.
            if let Some(AtCaret { at, mate: Some(mate) }) = bracket {
                let (a, z) = (at.min(mate), at.max(mate) + 1);
                if a <= line_start + line_len && z > line_start {
                    let span = (a.saturating_sub(line_start), (z - line_start).min(line_len));
                    paint_span(painter, galley, origin + vec2(0.0, *top), span, t.bracket_span, z > line_start + line_len);
                }
            }
            // Commented passages, under everything else; a removed one is a thin mark where it was.
            let line_end = line_start + line_len;
            for p in self.passages.iter().filter(|p| p.end >= line_start && p.start <= line_end && (p.end > line_start || p.start == p.end)) {
                let (s, e) = (p.start.saturating_sub(line_start).min(line_len), (p.end.saturating_sub(line_start)).min(line_len));
                paint_passage(painter, galley, origin + vec2(0.0, *top), p, (s, e), p.end > line_end);
                let bar =
                    Rect::from_min_max(pos2(rect.left() + gutter - 1.5 * t.unit, y0), pos2(rect.left() + gutter - 0.75 * t.unit, origin.y + bottom));
                painter.rect_filled(bar, 1.0, if p.selected { p.color } else { p.color.gamma_multiply(0.7) });
            }
            self.paint_fields(painter, t, galley, origin + vec2(0.0, *top), (line_start, line_len));
            // The find bar's matches.
            let from = self.matches.partition_point(|(_, e)| *e <= line_start);
            for (ms, me) in self.matches[from..].iter().take_while(|(s, _)| *s <= line_end) {
                let s = ms.saturating_sub(line_start).min(line_len);
                let e = me.saturating_sub(line_start).min(line_len);
                let color = if self.current_match == Some((*ms, *me)) { t.selection } else { t.search_match };
                paint_span(painter, galley, origin + vec2(0.0, *top), (s, e.max(s)), color, *me > line_end);
            }
            // Vim's search matches.
            if let Some(re) = highlight.filter(|_| self.matches.is_empty()) {
                let text = b.line(line);
                for m in re.find_iter(&text) {
                    let (s, e) = (text[..m.start()].chars().count(), text[..m.end()].chars().count());
                    paint_span(painter, galley, origin + vec2(0.0, *top), (s, e.max(s + 1).min(line_len.max(s + 1))), t.search_match, false);
                }
            }
            // The others' selections in a live session, in their colours, under this copy's own.
            for m in self.peers.iter().filter(|m| m.anchor != m.head) {
                let (ms, me) = (m.anchor.min(m.head), m.anchor.max(m.head));
                if ms <= line_start + line_len && me > line_start {
                    let s = ms.saturating_sub(line_start);
                    let e = (me - line_start).min(line_len);
                    paint_span(painter, galley, origin + vec2(0.0, *top), (s, e), m.color.gamma_multiply(0.28), me > line_start + line_len);
                }
            }
            // The selection, or the selections.
            for r in self.doc.selection.ranges().iter().filter(|r| !r.is_empty() && r.start() <= line_start + line_len && r.end() > line_start) {
                let s = r.start().saturating_sub(line_start);
                let e = (r.end() - line_start).min(line_len);
                let through_break = r.end() > line_start + line_len;
                paint_span(painter, galley, origin + vec2(0.0, *top), (s, e), t.selection, through_break);
            }
            painter.galley(origin + vec2(0.0, *top), galley.clone(), t.text);
            self.paint_problems(painter, t, galley, origin + vec2(0.0, *top), (line_start, line_len));
            // The gutter.
            let first_row = galley.rows.first().map_or(t.code_line_height, |r| r.max_y());
            let mid = y0 + first_row / 2.0;
            let color = if line == caret_line { t.text } else { t.text_muted };
            painter.text(pos2(number_right, mid), Align2::RIGHT_CENTER, (line + 1).to_string(), font.clone(), color);
        }
        self.paint_bracket_marks(ui, t, area);
        // Without the keyboard, Vim's caret stays visible as an outline.
        if !focused && self.vim.as_ref().is_some_and(|v| !v.mode().is_inserting()) {
            let c = self.rect_at(caret).translate(origin.to_vec2());
            let w = ui.fonts_mut(|f| f.glyph_width(&t.code_font(), b.char_at(caret).filter(|c| *c != '\n').unwrap_or(' ')));
            painter.rect_stroke(
                Rect::from_min_size(c.min, vec2(w.max(4.0), c.height())),
                1.0,
                egui::Stroke::new(1.0, t.text_muted),
                egui::StrokeKind::Inside,
            );
        }
        self.paint_peers(ui, t, origin);
        // The caret, and the marked text of a composition.
        if focused {
            let c = self.rect_at(caret).translate(origin.to_vec2());
            let mode = self.vim.as_ref().map(Vim::mode);
            match mode {
                Some(m) if !m.is_inserting() => {
                    // A solid block, its character drawn over it in reverse.
                    let under = b.char_at(caret).filter(|c| *c != '\n');
                    let w = ui.fonts_mut(|f| f.glyph_width(&t.code_font(), under.unwrap_or(' ')));
                    let block = Rect::from_min_size(c.min, vec2(w.max(4.0), c.height()));
                    let _ = painter.rect_filled(block, 1.0, t.caret_block);
                    if let Some(ch) = under {
                        painter.text(pos2(block.left(), block.center().y), Align2::LEFT_CENTER, ch.to_string(), t.code_font(), t.caret_text);
                    }
                }
                Some(Mode::Replace) => {
                    let _ = painter.rect_filled(Rect::from_min_max(pos2(c.left(), c.bottom() - 2.0), pos2(c.left() + 8.0, c.bottom())), 0.0, t.text);
                }
                _ => {
                    let _ = painter.rect_filled(Rect::from_min_size(c.min, vec2(2.0, c.height())), 0.0, t.text);
                }
            }
            // The other carets.
            let ranges = self.doc.selection.ranges();
            if ranges.len() > 1 {
                for r in ranges.iter().filter(|r| r.head != caret && !self.is_hidden(b.char_to_line(r.head))) {
                    let c = self.rect_at(r.head).translate(origin.to_vec2());
                    let _ = painter.rect_filled(Rect::from_min_size(c.min, vec2(2.0, c.height())), 0.0, t.text);
                }
            }
            self.paint_ghost(ui, t, c, caret);
            if let Some(pre) = self.composer.preedit() {
                let g = ui.fonts_mut(|f| f.layout_no_wrap(pre.text.to_owned(), t.code_font(), t.text));
                let r = Rect::from_min_size(c.min, g.size());
                painter.rect_filled(r, 0.0, t.surface);
                painter.galley(c.min, g, t.text);
                painter.hline(r.x_range(), r.bottom(), egui::Stroke::new(1.0, t.text));
            }
        }
    }

    /// The others' carets in a live session: a bar in their colour, with their name on a flag above
    /// it while they are active.
    fn paint_peers(&self, ui: &egui::Ui, t: &Tokens, origin: Pos2) {
        let painter = ui.painter();
        let len = self.doc.buffer.len_chars();
        for m in &self.peers {
            let head = m.head.min(len);
            if self.is_hidden(self.doc.buffer.char_to_line(head)) {
                continue;
            }
            let c = self.rect_at(head).translate(origin.to_vec2());
            painter.rect_filled(Rect::from_min_size(c.min, vec2(2.0, c.height())), 0.0, m.color);
            if m.flag <= 0.0 {
                continue;
            }
            let font = t.small();
            let g = ui.fonts_mut(|f| f.layout_no_wrap(m.name.clone(), font, egui::Color32::WHITE));
            let pad = vec2(4.0, 1.0);
            let size = g.size() + 2.0 * pad;
            // Above the line, or below it on the first line shown.
            let top = if c.top() - size.y >= origin.y { c.top() - size.y } else { c.bottom() };
            let flag = Rect::from_min_size(pos2(c.left(), top), size);
            painter.rect_filled(flag, 2.0, m.color.gamma_multiply(m.flag));
            painter.galley(flag.min + pad, g, egui::Color32::WHITE.gamma_multiply(m.flag));
        }
    }

    /// The box of the character at `pos` (relative to the text's top left).
    fn bracket_rect(&self, ui: &egui::Ui, t: &Tokens, pos: usize) -> Rect {
        let r = self.rect_at(pos);
        let w = ui.fonts_mut(|f| f.glyph_width(&t.code_font(), self.doc.buffer.char_at(pos).unwrap_or(' ')));
        Rect::from_min_size(r.min, vec2(w, r.height()))
    }

    /// Outlines the bracket at the caret and its match; one without a match has a dashed box.
    fn paint_bracket_marks(&self, ui: &egui::Ui, t: &Tokens, area: &Area) {
        let Some(AtCaret { at, mate }) = area.bracket else { return };
        for p in [Some(at), mate].into_iter().flatten().filter(|p| !self.is_hidden(self.doc.buffer.char_to_line(*p))) {
            let r = self.bracket_rect(ui, t, p).translate(area.origin.to_vec2());
            if mate.is_some() {
                ui.painter().rect_stroke(r, 1.0, egui::Stroke::new(1.0, t.text_muted), egui::StrokeKind::Inside);
            } else {
                let corners = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
                ui.painter().extend(egui::Shape::dashed_line(&corners, egui::Stroke::new(1.5, t.warning), 3.0, 2.0));
            }
        }
    }

    /// Tells screen readers of a bracket without a match, once, when the caret has moved next to it
    /// and rests there: a live region at the bracket, which goes when the caret does.
    fn say_unmatched(&mut self, ui: &egui::Ui, t: &Tokens, id: egui::Id, area: &Area) {
        let version = self.doc.buffer.version();
        let edited = std::mem::replace(&mut self.seen_version, version) != version;
        let Some(AtCaret { at, mate: None }) = area.bracket else {
            self.unmatched = None;
            return;
        };
        let now = ui.input(|i| i.time);
        if edited {
            self.unmatched = Some((at, None));
        } else if self.unmatched.is_none_or(|(p, _)| p != at) {
            self.unmatched = Some((at, Some(now)));
        }
        let Some((_, Some(since))) = self.unmatched else { return };
        let left = UNMATCHED_SECONDS - (now - since);
        if left > 0.0 {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(left));
            return;
        }
        // In words: many readers skip a bracket's character.
        let said = match self.doc.buffer.char_at(at) {
            Some('{') => tl!("This brace is not closed"),
            Some('(') => tl!("This parenthesis is not closed"),
            Some('[') => tl!("This square bracket is not closed"),
            Some('}') => tl!("This closing brace has no opening one"),
            Some(')') => tl!("This closing parenthesis has no opening one"),
            _ => tl!("This closing square bracket has no opening one"),
        };
        let r = self.bracket_rect(ui, t, at).translate(area.origin.to_vec2());
        let response = ui.interact(r, id.with("unmatched"), Sense::hover());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, said));
        crate::status::announce(ui, &response, said);
    }

    /// The problems of one line, underlined: hints with dots, warnings, errors and misspelled words
    /// with waves, grammar problems with a double line.
    fn paint_problems(&self, painter: &egui::Painter, t: &Tokens, galley: &Galley, at: Pos2, (line_start, line_len): (usize, usize)) {
        for p in self.problems.iter().filter(|p| p.end > line_start && p.start <= line_start + line_len) {
            let (s, e) = (p.start.saturating_sub(line_start).min(line_len), (p.end - line_start).min(line_len));
            let span = (s, e.max(s + 1).min(line_len.max(s + 1)));
            match p.severity {
                _ if p.spelling => underline(painter, galley, at, span, t.spelling, Line::Wavy),
                _ if p.grammar.is_some() => underline(painter, galley, at, span, t.grammar, Line::Double),
                Severity::Error => underline(painter, galley, at, span, t.error, Line::Wavy),
                Severity::Warning => underline(painter, galley, at, span, t.warning, Line::Wavy),
                _ => underline(painter, galley, at, span, t.note, Line::Dotted),
            }
        }
    }

    /// The next words a model suggests, in grey after the caret (`c`, on screen, at `caret`).
    fn paint_ghost(&self, ui: &egui::Ui, t: &Tokens, c: Rect, caret: usize) {
        let Some((at, text)) = &self.ghost else { return };
        if *at != caret || self.composer.preedit().is_some() {
            return;
        }
        let g = ui.fonts_mut(|f| f.layout_no_wrap(text.clone(), t.code_font(), t.text_muted));
        ui.painter().galley(c.min + vec2(2.0, 0.0), g, t.text_muted);
    }

    /// The problem markers in the gutter, a line's most severe problem's icon. Each is a button:
    /// a click opens the popup of every problem on its line, as Quick Fix does, or closes it.
    fn problem_markers(&mut self, ui: &egui::Ui, t: &Tokens, area: &Area, id: egui::Id, markers: &Markers) {
        let Area { rect, origin, lines: (first, last), .. } = *area;
        let mut clicked = None;
        for line in first..=last.min(self.layout.galleys.len().saturating_sub(1)) {
            let Some(marker @ (severity, message)) = markers.get(&(line as u32)) else { continue };
            if self.is_hidden(line) {
                continue;
            }
            let (Some(galley), Some(top)) = (self.layout.galleys.get(line), self.layout.tops.get(line)) else { continue };
            let first_row = galley.rows.first().map_or(t.code_line_height, |r| r.max_y());
            let mid = origin.y + top + first_row / 2.0;
            let (icon, color, kind) = match severity {
                Severity::Error => ("circle-exclamation-point", t.error, tl!("Error: {what}")),
                Severity::Warning => ("triangle-exclamation-point", t.warning, tl!("Warning: {what}")),
                Severity::Note => ("info", t.note, tl!("Note: {what}")),
                Severity::Hint => ("info", t.note, tl!("Hint: {what}")),
            };
            let r = Rect::from_center_size(pos2(rect.left() + 2.5 * t.unit, mid), vec2(14.0, 14.0));
            let count = self.line_items(line, Some(marker)).len();
            let many = crate::i18n::fill(
                &crate::i18n::trn(count, "{n} problem on line {line}", "{n} problems on line {line}"),
                &[("line", &(line + 1).to_string())],
            );
            let name = crate::i18n::fill(kind, &[("what", if count > 1 { &many } else { message })]);
            let response = ui.interact(r, id.with(("marker", line)), Sense::click());
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
            let open = self.popup.as_ref().is_some_and(|p| p.pinned && p.problem().is_some_and(|pr| pr.line == line));
            ui.ctx().accesskit_node_builder(response.id, |node| node.set_expanded(open));
            if response.hovered() || response.has_focus() || open {
                ui.painter().rect_filled(r.expand(2.0), t.corner(), t.hover);
            }
            if response.has_focus() {
                ui.painter().rect_stroke(r.expand(2.0), t.corner(), egui::Stroke::new(1.5, t.accent), egui::StrokeKind::Inside);
            }
            icons::paint(ui, r, icon, 13.0, color);
            let hover = if count > 1 { format!("{message}\n{many}") } else { message.clone() };
            if response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(hover).clicked() {
                clicked = Some((line, marker.clone(), open, r));
            }
        }
        let Some((line, marker, open, r)) = clicked else { return };
        self.popup = None;
        if !open {
            let items = self.line_items(line, Some(&marker));
            self.popup = Some(ProblemPopup::new(items, r.right_bottom() + vec2(4.0, 2.0), true));
            // Up/Down and Enter choose a fix, as after Quick Fix.
            ui.ctx().memory_mut(|m| m.request_focus(id));
        }
    }

    /// The fold markers in the gutter, on the shown lines that start a region, and the "…" chip
    /// after a folded region's first line. Both are buttons: a click folds or unfolds.
    fn fold_controls(&mut self, ui: &egui::Ui, t: &Tokens, area: &Area, id: egui::Id) {
        let Area { rect, origin, gutter, lines: (first, last), focused, .. } = *area;
        let caret_line = self.doc.buffer.char_to_line(self.caret());
        let in_gutter = ui.ctx().pointer_hover_pos().is_some_and(|p| p.x < rect.left() + gutter && rect.contains(p));
        let regions: Vec<FoldRegion> = self.regions().iter().filter(|r| r.start >= first && r.start <= last).cloned().collect();
        let mut toggled = None;
        for region in regions {
            let line = region.start;
            if self.is_hidden(line) {
                continue;
            }
            let (Some(galley), Some(top)) = (self.layout.galleys.get(line), self.layout.tops.get(line)) else { continue };
            let folded = self.is_folded(line);
            let first_row = galley.rows.first().map_or(t.code_line_height, |r| r.max_y());
            let mid = origin.y + top + first_row / 2.0;
            let marker = Rect::from_center_size(pos2(rect.left() + gutter - 4.5 * t.unit, mid), vec2(3.5 * t.unit, first_row.max(3.5 * t.unit)));
            let what = describe(&region.kind);
            let (from, to) = ((region.start + 1).to_string(), (region.end + 1).to_string());
            let name = if folded { tl!("Unfold lines {from}–{to}, {what}") } else { tl!("Fold lines {from}–{to}, {what}") }
                .replace("{from}", &from)
                .replace("{to}", &to)
                .replace("{what}", &what);
            let r = ui.interact(marker, id.with(("fold", line)), Sense::click());
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
            ui.ctx().accesskit_node_builder(r.id, |node| node.set_expanded(!folded));
            let shown = folded || in_gutter || r.hovered() || r.has_focus() || (focused && line == caret_line);
            if shown {
                if r.hovered() || r.has_focus() {
                    ui.painter().rect_filled(marker, t.corner(), t.hover);
                }
                let color = if folded || r.hovered() { t.text } else { t.text_muted };
                icons::paint(ui, marker, if folded { "chevron-right" } else { "chevron-down" }, 3.0 * t.unit, color);
            }
            if r.has_focus() {
                ui.painter().rect_stroke(marker, t.corner(), egui::Stroke::new(1.5, t.accent), egui::StrokeKind::Inside);
            }
            let r = r.on_hover_text(&name);
            if r.clicked() {
                toggled = Some(line);
            }
            // The chip that stands for the hidden lines.
            if folded && let Some(row) = galley.rows.last() {
                let label = ui.fonts_mut(|f| f.layout_no_wrap("…".to_owned(), t.code_font(), t.text_muted));
                let at = origin + vec2(row.rect().right() + 2.0 * t.unit, top + row.min_y());
                let chip = Rect::from_min_size(at, vec2(label.size().x + 3.0 * t.unit, row.height())).shrink2(vec2(0.0, 1.0));
                let c = ui.interact(chip, id.with(("fold-chip", line)), Sense::click());
                let unfold = tl!("Unfold lines {from}–{to}, {what}").replace("{from}", &from).replace("{to}", &to).replace("{what}", &what);
                c.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &unfold));
                let fill = if c.hovered() || c.has_focus() { t.hover } else { t.raised };
                ui.painter().rect(chip, t.corner(), fill, t.hairline(), egui::StrokeKind::Inside);
                if c.has_focus() {
                    ui.painter().rect_stroke(chip, t.corner(), egui::Stroke::new(1.5, t.accent), egui::StrokeKind::Inside);
                }
                ui.painter().galley(chip.center() - label.size() / 2.0, label, t.text_muted);
                if c.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(&unfold).clicked() {
                    toggled = Some(line);
                }
            }
        }
        if let Some(line) = toggled {
            self.announce = self.toggle_fold(line);
            ui.ctx().memory_mut(|m| m.request_focus(id));
        }
    }

    // ----- File map -----

    /// The file map in `rect` (#156): the file drawn small, the band of the part in view, and the
    /// marks of problems, matches, the caret and comments. A click centres the line clicked and
    /// flashes it; dragging the band, or the wheel over the map, scrolls. The caret and the
    /// keyboard stay where they are: the map takes no focus (a pointer's shortcut; the keyboard has
    /// Go to Line, the outline and the find bar).
    /// A line's place on the file map drawn in `rect`, its top and bottom: the first line of the
    /// fold hiding it, if any.
    fn map_place(&self, g: &crate::file_map::Geometry, rect: Rect, line: usize) -> (f32, f32) {
        let line = self.fold_hiding(line).map_or(line, |(start, _, _)| start);
        let line_top = self.layout.tops.get(line).copied().unwrap_or(0.0);
        let line_bottom = self.layout.tops.get(line + 1).copied().unwrap_or(line_top);
        let y = rect.top() + g.strip_y(line_top + TEXT_MARGIN.y);
        (y, (y + (line_bottom - line_top) * g.scale).max(y + 2.0))
    }

    fn file_map(&mut self, ui: &mut egui::Ui, t: &Tokens, id: egui::Id, rect: Rect, markers: &Markers, focused: bool) {
        use crate::file_map::Geometry;
        let Some((content, view)) = self.map.frame else { return };
        let scale = t.file_map_row / t.code_line_height;
        let mut g = Geometry { content, view, offset: self.offset, strip: rect.height(), scale, scrolled: self.map.scrolled };
        g.scrolled = g.follow();
        self.map.scrolled = g.scrolled;
        let margin = TEXT_MARGIN.y;
        let response = ui.interact(rect, id.with("file map"), Sense::CLICK | Sense::DRAG);
        let ctx = ui.ctx().clone();
        let (top, bottom) = g.band();
        // egui gives up the text's focus on a press elsewhere: the map's press keeps it there.
        if focused && (response.is_pointer_button_down_on() || response.clicked() || response.drag_stopped()) {
            ctx.memory_mut(|m| m.request_focus(id));
        }
        if let Some(p) = response.interact_pointer_pos() {
            let y = p.y - rect.top();
            if response.drag_started() {
                // Held where it was taken, or by its middle when the press was outside it.
                let grab = if (top..=bottom).contains(&y) { y - top } else { (bottom - top) / 2.0 };
                self.map.grab = Some((grab, g.scrolled));
            }
            if response.dragged()
                && let Some((grab, scrolled)) = self.map.grab
            {
                self.map.pending = Some(Geometry { scrolled, ..g }.offset_for_band_top(y - grab));
                ctx.request_repaint();
            }
            if response.clicked() {
                let line = self.line_at_y(g.content_y(y) - margin);
                let line_top = self.layout.tops.get(line).copied().unwrap_or(0.0);
                let line_bottom = self.layout.tops.get(line + 1).copied().unwrap_or(line_top);
                self.map.pending = Some(g.centre_on(margin + (line_top + line_bottom) / 2.0));
                self.flash = Some((line, ctx.input(|i| i.time)));
                ctx.request_repaint();
            }
        }
        if !response.dragged() {
            self.map.grab = None;
        }
        if response.hovered() {
            let wheel = ui.input(|i| i.smooth_scroll_delta.y);
            if wheel != 0.0 {
                self.map.pending = Some((self.offset - wheel).clamp(0.0, (content - view).max(0.0)));
                ctx.request_repaint();
            }
        }

        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, t.surface);
        // The marks' column at the right edge: comments, then matches, then problems.
        let lane = 0.75 * t.unit;
        let marks_left = rect.right() - 4.0 * lane;
        let text_left = rect.left() + t.unit;
        self.map_runs(t);
        let (from, to) = (g.content_y(0.0) - margin, g.content_y(rect.height()) - margin);
        let mut mesh = egui::Mesh::default();
        // Rows on whole pixels of the screen, a pixel apart: a row straddling two pixels as the
        // strip scrolls by fractions would blur the drawing into grey.
        let ppp = ctx.pixels_per_point();
        let snap = |y: f32| (y * ppp).round() / ppp;
        for r in crate::file_map::runs_between(&self.map.runs, from, to) {
            let x0 = text_left + r.x0 * scale;
            if x0 >= marks_left - lane {
                continue;
            }
            let x1 = (text_left + r.x1 * scale).min(marks_left - lane);
            let y0 = snap(rect.top() + g.strip_y(r.y + margin));
            let h = ((r.height * scale * ppp).round() - 1.0).max(1.0) / ppp;
            mesh.add_colored_rect(Rect::from_min_max(pos2(x0, y0), pos2(x1, y0 + h)), r.color.gamma_multiply(0.7));
        }
        painter.add(egui::Shape::mesh(mesh));
        painter.vline(rect.left(), rect.y_range(), t.hairline());
        // The selection (#158), over the lines it takes, in the text's selection colour.
        for r in self.doc.selection.ranges().iter().filter(|r| r.start() != r.end()) {
            let b = &self.doc.buffer;
            let line = |at: usize| b.char_to_line(at.min(b.len_chars()));
            let (y0, y1) = (self.map_place(&g, rect, line(r.start())).0, self.map_place(&g, rect, line(r.end())).1);
            if y1 >= rect.top() && y0 <= rect.bottom() {
                painter.rect_filled(Rect::from_min_max(pos2(text_left, y0), pos2(marks_left - lane, y1)), 0.0, t.selection);
            }
        }

        // The band of the part in view.
        let band = Rect::from_min_max(pos2(rect.left() + 1.0, rect.top() + top), pos2(rect.right(), rect.top() + bottom.max(top + 2.0)));
        let fill = if self.map.grab.is_some() { t.pressed } else { t.hover };
        painter.rect_filled(band, 0.0, fill);
        painter.rect_stroke(band, 0.0, egui::Stroke::new(1.0, t.control_border), egui::StrokeKind::Inside);

        let b = &self.doc.buffer;
        let place = |line: usize| self.map_place(&g, rect, line);
        let seen = |y: f32| rect.y_range().contains(y);
        // The caret's line: a rule across the text.
        let (caret_y, _) = place(b.char_to_line(self.caret().min(b.len_chars())));
        if seen(caret_y) {
            painter.hline(text_left..=marks_left - lane, caret_y, egui::Stroke::new(1.0, t.text));
        }
        // Comments, in their author's colour, over their lines.
        for p in &self.passages {
            let (y0, _) = place(b.char_to_line(p.start.min(b.len_chars())));
            let (_, y1) = place(b.char_to_line(p.end.min(b.len_chars())));
            if y1 >= rect.top() && y0 <= rect.bottom() {
                painter.rect_filled(Rect::from_min_max(pos2(marks_left, y0), pos2(marks_left + lane, y1)), 0.0, p.color);
            }
        }
        // The find bar's matches; the current one longer, in the accent.
        let mut last = f32::NEG_INFINITY;
        for m in &self.matches {
            let (y, _) = place(b.char_to_line(m.0.min(b.len_chars())));
            if seen(y) && y - last >= 1.0 {
                painter.rect_filled(Rect::from_min_size(pos2(marks_left + lane, y), vec2(lane, 2.0)), 0.0, t.text_muted);
                last = y;
            }
        }
        if let Some(m) = self.current_match {
            let (y, _) = place(b.char_to_line(m.0.min(b.len_chars())));
            if seen(y) {
                painter.rect_filled(Rect::from_min_size(pos2(marks_left, y - 0.5), vec2(2.0 * lane, 3.0)), 0.0, t.accent);
            }
        }
        // Problems, each severity its own shape: a bar for an error, a triangle for a warning, a
        // dot for a note; the most severe drawn last, on top.
        let mut problems: Vec<(usize, Severity)> = markers.iter().map(|(line, (s, _))| (*line as usize, *s)).collect();
        problems.sort_by_key(|(line, s)| (*s, *line));
        let x = marks_left + 2.0 * lane;
        let w = rect.right() - x;
        for (line, severity) in problems {
            let (y, _) = place(line);
            if !seen(y) {
                continue;
            }
            let mid = y + 1.0;
            match severity {
                Severity::Error => {
                    painter.rect_filled(Rect::from_min_max(pos2(x, mid - 2.0), pos2(x + w, mid + 2.0)), 0.0, t.error);
                }
                Severity::Warning => {
                    let points = vec![pos2(x, mid), pos2(x + w, mid - w / 2.0), pos2(x + w, mid + w / 2.0)];
                    painter.add(egui::Shape::convex_polygon(points, t.warning, egui::Stroke::NONE));
                }
                Severity::Note | Severity::Hint => {
                    painter.circle_filled(pos2(x + w / 2.0, mid), w / 4.0, t.note);
                }
            }
        }

        // One node for assistive technology: what it is, and which lines the band covers.
        let lines = b.len_lines();
        let (first, count) = self.view;
        let shown_to = (first + count).min(lines.saturating_sub(1));
        let name = tf!("File map of {file}", file = self.file_map.as_deref().unwrap_or_default());
        let value = tf!("Lines {first} to {last} of {count} shown", first = first + 1, last = shown_to + 1, count = lines);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ScrollBar, true, &name));
        ctx.accesskit_node_builder(response.id, |node| {
            node.set_orientation(egui::accesskit::Orientation::Vertical);
            node.set_value(value);
        });
    }

    /// Makes the file map's blocks again when the text, its layout, the theme or the folds
    /// changed.
    fn map_runs(&mut self, t: &Tokens) {
        let folds: Vec<(usize, usize)> = self.folded.iter().map(|(a, b, _)| (*a, *b)).collect();
        let key = (self.layout.version, self.layout.width.to_bits(), self.layout.theme.clone(), folds);
        if self.map.key.as_ref() == Some(&key) {
            return;
        }
        let mut runs = Vec::new();
        for (line, (galley, job)) in self.layout.galleys.iter().zip(&self.layout.jobs).enumerate() {
            if self.is_hidden(line) {
                continue;
            }
            let top = self.layout.tops.get(line).copied().unwrap_or(0.0);
            // Each character's colour, from its section of the line's job.
            let colors: Vec<egui::Color32> = job
                .sections
                .iter()
                .flat_map(|s| job.text.get(s.byte_range.start.0..s.byte_range.end.0).unwrap_or_default().chars().map(|_| s.format.color))
                .collect();
            let mut k = 0;
            for row in &galley.rows {
                let mut glyphs = Vec::with_capacity(row.row.glyphs.len());
                for glyph in &row.row.glyphs {
                    glyphs.push((row.pos.x + glyph.pos.x, glyph.advance_width, glyph.chr.is_whitespace(), colors.get(k).copied().unwrap_or(t.text)));
                    k += 1;
                }
                crate::file_map::add_runs(&mut runs, top + row.pos.y, row.row.size.y.max(1.0), glyphs);
            }
        }
        self.map.runs = runs;
        self.map.key = Some(key);
    }

    // ----- Accessibility -----

    fn accessibility(&self, ui: &mut egui::Ui, response: &egui::Response, id: egui::Id, name: &str, origin: Pos2) {
        let enabled = ui.ctx().accesskit_node_builder(id, |_| ()).is_some();
        if !enabled {
            return;
        }
        let b = &self.doc.buffer;
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::MultilineTextInput, true, name));
        let run = |line: usize| id.with(("line", line));
        let position = |pos: usize| {
            let line = b.char_to_line(pos);
            egui::accesskit::TextPosition { node: run(line).accesskit_id(), character_index: pos - b.line_to_char(line) }
        };
        let sel = self.doc.selection.primary();
        let mode = self.vim.as_ref().map(Vim::mode);
        ui.ctx().accesskit_node_builder(id, |node| {
            node.set_role(egui::accesskit::Role::MultilineTextInput);
            node.set_label(name);
            if self.read_only {
                node.set_read_only();
            }
            node.set_value(b.text());
            let (anchor, focus) = match mode {
                Some(m) if !m.is_inserting() && !m.is_visual() => (self.caret(), self.caret()),
                _ => (sel.anchor, sel.head),
            };
            node.set_text_selection(egui::accesskit::TextSelection { anchor: position(anchor), focus: position(focus) });
        });
        let child = ui.new_child(egui::UiBuilder::new().accessibility_parent(id));
        for line in 0..b.len_lines() {
            let mut value = b.line(line);
            if line + 1 < b.len_lines() {
                value.push('\n');
            }
            let top = self.layout.tops.get(line).copied().unwrap_or(0.0);
            let bottom = self.layout.tops.get(line + 1).copied().unwrap_or(top);
            let width = self.layout.galleys.get(line).map_or(0.0, |g| g.size().x);
            // A widget of a child of the editor's node, so the run is the editor's child.
            let line_rect = Rect::from_min_max(pos2(origin.x, origin.y + top), pos2(origin.x + width.max(1.0), origin.y + bottom.max(top + 1.0)));
            let _ = child.interact(line_rect, run(line), Sense::hover());
            child.ctx().accesskit_node_builder(run(line), |node| {
                node.set_role(egui::accesskit::Role::TextRun);
                node.set_bounds(egui::accesskit::Rect {
                    x0: origin.x.into(),
                    y0: (origin.y + top).into(),
                    x1: (origin.x + width).into(),
                    y1: (origin.y + bottom).into(),
                });
                let lengths: Vec<u8> = value.chars().map(|c| c.len_utf8() as u8).collect();
                node.set_value(value);
                node.set_character_lengths(lengths);
            });
        }
    }
}

/// Paints chars `s..e` of one line's galley (`through_break`: and its line break).
impl SourceEditor {
    /// A snippet's fields on one line (`line_start`, `line_len`, in characters): the current
    /// field's places stronger; an empty place is a thin bar.
    fn paint_fields(&self, painter: &egui::Painter, t: &Tokens, galley: &Galley, at: Pos2, (line_start, line_len): (usize, usize)) {
        let line_end = line_start + line_len;
        for (current, fs, fe) in self.field_places().into_iter().filter(|(_, fs, fe)| *fe >= line_start && *fs <= line_end) {
            let (a, z) = (fs.saturating_sub(line_start).min(line_len), fe.saturating_sub(line_start).min(line_len));
            let color = if current { t.search_match } else { t.search_match.gamma_multiply(0.5) };
            if a < z {
                paint_span(painter, galley, at, (a, z), color, false);
                continue;
            }
            let mut rows = galley.rows.iter().scan(0, |n, r| {
                let start = *n;
                *n += r.char_count_excluding_newline().0;
                Some((start, r))
            });
            if let Some((start, row)) = rows.find(|(start, r)| a <= start + r.char_count_excluding_newline().0) {
                let x = row.pos.x + row.x_offset(egui::text::CharIndex(a - start));
                let bar = Rect::from_min_max(pos2(x - 1.0, row.min_y()), pos2(x + 1.0, row.max_y())).translate(at.to_vec2());
                painter.rect_filled(bar, 0.0, if current { t.accent } else { t.text_muted });
            }
        }
    }
}

fn paint_span(painter: &egui::Painter, galley: &Galley, at: Pos2, (s, e): (usize, usize), color: egui::Color32, through_break: bool) {
    let len = galley.rows.iter().map(|r| r.char_count_excluding_newline().0).sum::<usize>();
    let mut row_start = 0;
    for row in &galley.rows {
        let n = row.char_count_excluding_newline().0;
        let (a, z) = (s.max(row_start), e.min(row_start + n));
        let last_row = row_start + n >= len;
        if a < z || (through_break && last_row && e >= row_start + n) {
            let x0 = row.pos.x + row.x_offset(egui::text::CharIndex(a - row_start));
            let mut x1 = row.pos.x + row.x_offset(egui::text::CharIndex(z.max(a) - row_start));
            if through_break && last_row {
                x1 += 6.0;
            }
            let r = Rect::from_min_max(pos2(x0, row.min_y()), pos2(x1, row.max_y())).translate(at.to_vec2());
            painter.rect_filled(r, 0.0, color);
        }
        row_start += n;
    }
}

/// The closing bracket of an opening one.
fn closing(c: char) -> Option<char> {
    match c {
        '(' => Some(')'),
        '[' => Some(']'),
        '{' => Some('}'),
        _ => None,
    }
}

/// The opening bracket of a closing one.
fn opening(c: char) -> Option<char> {
    match c {
        ')' => Some('('),
        ']' => Some('['),
        '}' => Some('{'),
        _ => None,
    }
}

/// Passage `p` on chars `s..e` of one line's galley (`through_break`: and its line break).
fn paint_passage(painter: &egui::Painter, galley: &Galley, at: Pos2, p: &Passage, (s, e): (usize, usize), through_break: bool) {
    if p.start == p.end {
        let c = galley.pos_from_cursor(CCursor::new(s)).translate(at.to_vec2());
        painter.rect_filled(Rect::from_min_size(c.min - vec2(1.0, 0.0), vec2(2.0, c.height())), 1.0, p.color);
        return;
    }
    let strength = match (p.mark, p.selected) {
        (Mark::Comment, false) => 0.2,
        (_, true) => 0.42,
        (_, false) => 0.14,
    };
    paint_span(painter, galley, at, (s, e), p.color.gamma_multiply(strength), through_break);
    match p.mark {
        Mark::Comment if p.selected => underline(painter, galley, at, (s, e), p.color, Line::Dotted),
        Mark::Comment => {}
        Mark::Deleted => rule(painter, galley, at, (s, e), p.color, 0.5),
        Mark::Inserted => rule(painter, galley, at, (s, e), p.color, 1.0),
    }
}

/// A solid line across chars `s..e` of one line's galley, at `height` of each row from its top
/// (0.5 strikes the text through, 1.0 underlines it).
fn rule(painter: &egui::Painter, galley: &Galley, at: Pos2, (s, e): (usize, usize), color: egui::Color32, height: f32) {
    let mut row_start = 0;
    for row in &galley.rows {
        let n = row.char_count_excluding_newline().0;
        let (a, z) = (s.max(row_start), e.min(row_start + n));
        if a < z {
            let x0 = at.x + row.pos.x + row.x_offset(egui::text::CharIndex(a - row_start));
            let x1 = at.x + row.pos.x + row.x_offset(egui::text::CharIndex(z - row_start));
            let y = at.y + row.min_y() + (row.max_y() - row.min_y()) * height - if height >= 1.0 { 1.5 } else { 0.0 };
            painter.line_segment([pos2(x0, y), pos2(x1, y)], egui::Stroke::new(1.5, color));
        }
        row_start += n;
    }
}

/// A dotted (or, `wavy`, a wavy) line under chars `s..e` of one line's galley.
fn underline(painter: &egui::Painter, galley: &Galley, at: Pos2, (s, e): (usize, usize), color: egui::Color32, line: Line) {
    let mut row_start = 0;
    for row in &galley.rows {
        let n = row.char_count_excluding_newline().0;
        let (a, z) = (s.max(row_start), e.min(row_start + n));
        if a < z {
            let x0 = at.x + row.pos.x + row.x_offset(egui::text::CharIndex(a - row_start));
            let x1 = at.x + row.pos.x + row.x_offset(egui::text::CharIndex(z - row_start));
            let y = at.y + row.max_y() - 1.5;
            if let Line::Double = line {
                for dy in [-1.5, 0.5] {
                    painter.hline(x0..=x1, y + dy, egui::Stroke::new(1.0, color));
                }
            } else if let Line::Wavy = line {
                let mut points = Vec::new();
                let mut x = x0;
                let mut up = true;
                while x <= x1 {
                    points.push(pos2(x, if up { y - 1.2 } else { y + 1.2 }));
                    x += 2.5;
                    up = !up;
                }
                painter.add(egui::Shape::line(points, egui::Stroke::new(1.0, color)));
            } else {
                let mut x = x0;
                while x < x1 {
                    painter.circle_filled(pos2(x + 1.0, y), 1.0, color);
                    x += 3.5;
                }
            }
        }
        row_start += n;
    }
}

/// "Folded lines 12–40, section Introduction", or Unfolded.
fn fold_message(folded: bool, r: &FoldRegion) -> String {
    let text = if folded { tl!("Folded lines {from}–{to}, {what}") } else { tl!("Unfolded lines {from}–{to}, {what}") };
    text.replace("{from}", &(r.start + 1).to_string()).replace("{to}", &(r.end + 1).to_string()).replace("{what}", &describe(&r.kind))
}
