//! The user's preferences: appearance, building, layout and the recent projects. The interface
//! reads and changes them; the shell stores them (the desktop app in craft-settings' `config.toml`,
//! saved atomically) and hands them over at start.

use serde::{Deserialize, Serialize};

use crate::{Layout, Side};

/// Most recent projects remembered: the start page lists them all (issue #63).
pub const RECENT_MAX: usize = 200;

/// The recent projects the menus' Open Recent lists, the latest first.
pub const RECENT_MENU: usize = 12;

/// How the start page shows the projects (issue #63).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProjectsView {
    /// Cards while there are few projects, a list beyond, until the user chooses.
    #[default]
    Auto,
    Grid,
    List,
}

/// The order of the start page's projects.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProjectsSort {
    /// The last changed first.
    #[default]
    Recent,
    Name,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemePref {
    #[default]
    System,
    Light,
    Dark,
}

/// The source text's size by default, and its bounds, in points.
pub const TEXT_SIZE_DEFAULT: f32 = 13.5;
pub const TEXT_SIZE_MIN: f32 = 10.0;
pub const TEXT_SIZE_MAX: f32 = 72.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub theme: ThemePref,
    /// Where the accent colour comes from (Settings › Appearance › Accent colour): `desktop` (the
    /// desktop's, or TeXCraft's while it has none), `texcraft`, or a colour of the palette by its
    /// name (`teal`), so that the palette can be retuned (`accent::PALETTE`).
    pub accent: String,
    /// The source's syntax colours the user changed, in each theme (#222).
    pub syntax_colors: crate::syntax_colors::SyntaxColors,
    /// An interface language code, or `auto` for the system's.
    pub language: String,
    /// The source text's size, in points, from [`TEXT_SIZE_MIN`] to [`TEXT_SIZE_MAX`]; the
    /// formatted view's text follows it in proportion.
    pub editor_font_size: f32,
    pub auto_compile: bool,
    pub auto_compile_delay_ms: u64,
    /// The project's changes are written shortly after typing stops, and versions made by
    /// themselves (`project.autosave`).
    pub autosave: bool,
    /// `split`, `editor` or `preview`.
    pub layout: String,
    /// `files`, `outline`, `review` or empty for a hidden side panel.
    pub side: String,
    /// Project folders, most recent first.
    pub recent: Vec<String>,
    /// When each recent project was last opened or saved here, in milliseconds since 1970 (UTC),
    /// by folder: the start page's "changed" time and its order (issue #63).
    pub recent_times: std::collections::BTreeMap<String, i64>,
    /// The projects shared live, by folder (in the browser, by name), as seen when they were last
    /// open: the start page marks them (#257).
    pub live_projects: std::collections::BTreeSet<String>,
    /// The start page's projects as cards or as a list, and their order.
    pub projects_view: ProjectsView,
    pub projects_sort: ProjectsSort,
    /// The user's shortcut changes, as craft-keymap stores them.
    #[serde(with = "craft_keymap::keymap::overrides_list")]
    pub shortcuts: craft_keymap::Overrides,
    /// The shortcut scheme the changes are on top of, by its id; empty is TeXCraft's own.
    pub shortcut_scheme: String,
    /// The user's snippets (docs/design/snippets.md); none yet gives the starter snippets.
    pub snippets: Option<Vec<texcraft_engine::snippets::Snippet>>,
    /// The editor's key bindings are Vim's.
    pub vim: bool,
    /// The menus offer the advanced tools too ([`crate::ui_cmd::ADVANCED_COMMANDS`]); off at first,
    /// so the menus stay those of an editor for everyone. Hidden tools keep their shortcuts and
    /// stay in All Commands.
    pub advanced: bool,
    /// The editor toolbars' buttons the user chose (#128); a toolbar without a list shows its
    /// default.
    pub toolbar: Toolbars,
    /// The source shows the headings at the caret above the text (#142).
    pub breadcrumbs: bool,
    /// The source shows the file map at its right edge (#156).
    pub file_map: bool,
    /// One level of indentation in the source (#122): as the file indents, a tab, or spaces.
    pub indent: Indent,
    /// How many spaces one level is: with [`Indent::Spaces`], and with [`Indent::Detect`] for a
    /// file that does not indent yet.
    pub indent_width: usize,
    /// How long Edit › Reflow Paragraph and Vim's `gq` make lines, in characters (#123).
    pub reflow_width: usize,
    /// The source shows the formula at the caret typeset, above it (#143).
    pub formula_preview: bool,
    /// The formatted view shows the commands it does not know as the text of their arguments, not
    /// as their source (#117).
    pub hide_commands: bool,
    /// How wide the formatted view's text is (#188).
    pub text_width: TextWidth,
    /// A wide editor shows the open file's comments in a margin beside the text.
    pub review_margin: bool,
    /// The editor closes brackets and environments as they are typed.
    pub auto_close: bool,
    /// The desktop window has the system's title bar, not the window controls in the top bar.
    pub system_title_bar: bool,
    /// The engine, stopping at the first error, draft images.
    pub build: texcraft_engine::BuildOptions,
    /// Who the user's comments are from; made on the first comment.
    pub identity: Option<Identity>,
    /// The name and email versions carry (`git.set_identity`): the name, when empty, is the
    /// comments' one.
    pub git_identity: texcraft_engine::cmd::identity::GitIdentity,
    /// The AI connection (its token is in the keychain, never here), model and agreements.
    pub ai: texcraft_engine::ai::Saved,
    /// The GitLab and GitHub Enterprise servers added for signing in: address, service and
    /// application id (sign-ins are in the keychain, never here).
    pub forge_servers: Vec<texcraft_engine::forge::servers::Server>,
    /// Spell checking: on, the language, comments.
    pub spelling: texcraft_engine::SpellingOptions,
    /// Grammar checking: on, the rules and groups switched off.
    pub grammar: texcraft_engine::GrammarOptions,
    /// The user's words (Add to Dictionary), for every project.
    pub words: Vec<String>,
    /// The symbols inserted last, by command, the latest first.
    pub recent_symbols: Vec<String>,
    /// After a pause in typing, the model's next words are shown after the caret (AI3).
    pub ai_complete: bool,
    /// The instructions last given to Ask AI to Change This, the latest first.
    pub ai_instructions: Vec<String>,
    /// The start page shows a tip of the day.
    pub show_tips: bool,
    /// The start page asks GitHub for invitations to projects.
    pub check_invitations: bool,
    /// The PDF's pages are dimmed in the dark theme (Settings › Appearance).
    pub dim_pdf: bool,
    /// With two screens, a presentation's slides go to one and the presenter view to the other.
    pub presenter_view: bool,
    /// How large the speaker's notes are in the presenter view, 1 as they come.
    pub notes_scale: f32,
    /// The PDF's page layout beside the editor (in the main window), and in its own window: each
    /// kept apart, so the own window's thumbnails do not follow the PDF back (issue #59).
    pub pdf_pane: PdfLayout,
    pub pdf_window: PdfLayout,
    /// The kinds of build message hidden in every project (Hide Messages Like This).
    pub hidden_messages: Vec<String>,
    /// Where the browser build downloads missing TeX Live packages (Settings › Building).
    pub package_server: texcraft_engine::packages::PackageServer,
    /// What the desktop build does about missing TeX Live packages (Settings › Building).
    pub missing_packages: texcraft_engine::missing::MissingPackages,
    /// The folders of the projects whose documents may run programs, as the person allowed in the
    /// window (#195); kept here, never in a project.
    pub program_folders: Vec<texcraft_engine::programs::Allowed>,
    /// The folder Import a Project makes its clones and unzipped projects in, once one was
    /// chosen with Change… (the system's documents folder until then).
    pub clone_folder: Option<String>,
    /// The git servers whose credential is kept in the keychain (Remember on this computer), by
    /// host; the credentials themselves are in the keychain, never here.
    pub git_hosts: Vec<String>,
    /// The browser keeps sign-ins and tokens for every tab and later visits (its storage for the
    /// site), not only for the tab (Settings › Accounts › Remember sign-ins in this browser). On
    /// by default; the desktop keeps them in the keychain whatever this says.
    pub remember_in_browser: bool,
    /// The default connection (Settings › Accounts › Set as Default): a forge's address, such as
    /// `https://gitlab.com`. Import a Project and Save Project to… start from it.
    pub default_connection: Option<String>,
    /// The place New Project's "Where to Keep It" chose last: `local`, or a connection's address.
    pub new_project_place: Option<String>,
    /// The daily update check, and when it last answered.
    pub updates: texcraft_engine::update::Saved,
    /// The people invited to, or met in, live projects, the latest first: offered when inviting
    /// to another project (#109).
    pub collaborators: Vec<texcraft_engine::live::Collaborator>,
}

/// How the PDF's pages go: one under the other, in facing pairs as in a book, or as many across
/// as fit (issue #131).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Pages {
    /// One page across, at any zoom.
    #[default]
    Single,
    /// Facing pairs as in a printed book: the first page alone on the right, then even pages on
    /// the left and odd ones on the right, touching at the fold.
    Facing,
    /// Facing pairs from the first page: 1 and 2, 3 and 4, the even pages on the right.
    FacingEvenRight,
    /// As many pages across as fit, more as the zoom goes down; the fits make room for three.
    Overview,
}

impl Pages {
    pub const ALL: [Self; 4] = [Self::Single, Self::Facing, Self::FacingEvenRight, Self::Overview];

    /// Its name in the preferences, the automation interface and its command's id
    /// (`view.pages.<name>`).
    pub fn name(self) -> &'static str {
        match self {
            Self::Single => "single",
            Self::Facing => "facing",
            Self::FacingEvenRight => "facing_even_right",
            Self::Overview => "overview",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.name() == name)
    }

    /// Whether the pages go in facing pairs.
    pub fn facing(self) -> bool {
        matches!(self, Self::Facing | Self::FacingEvenRight)
    }
}

/// How wide the formatted view's text is (#188), in characters of its text, so it follows the
/// text's size; never wider than the pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TextWidth {
    /// A short line, as a printed page's.
    Narrow,
    /// A comfortable line that grows with the pane, up to a long one.
    #[default]
    Automatic,
    /// A long line.
    Wide,
    /// As wide as the pane.
    Full,
}

impl TextWidth {
    pub const ALL: [Self; 4] = [Self::Narrow, Self::Automatic, Self::Wide, Self::Full];

    /// Its name in the preferences, the automation interface and its command's id
    /// (`view.text_width.<name>`).
    pub fn name(self) -> &'static str {
        match self {
            Self::Narrow => "narrow",
            Self::Automatic => "automatic",
            Self::Wide => "wide",
            Self::Full => "full",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|w| w.name() == name)
    }
}

/// How the PDF's pages are laid out: the thumbnails beside them, and how the pages go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "SavedPdfLayout", into = "SavedPdfLayout")]
pub struct PdfLayout {
    pub thumbnails: bool,
    pub pages: Pages,
    /// The pages one after the other, scrolled through; off, one page (or one spread) at a time
    /// (#163). The overview is always continuous.
    pub continuous: bool,
}

impl Default for PdfLayout {
    fn default() -> Self {
        Self::PANE
    }
}

impl PdfLayout {
    /// Beside the editor, where room is short: one page across, no thumbnails.
    pub const PANE: Self = Self { thumbnails: false, pages: Pages::Single, continuous: true };
    /// In its own window: the thumbnails and the pages side by side (issue #57).
    pub const WINDOW: Self = Self { thumbnails: true, pages: Pages::Overview, continuous: true };

    /// Whether one page (or one spread) is shown at a time: not continuous, and not the overview.
    pub fn page_at_a_time(self) -> bool {
        !self.continuous && self.pages != Pages::Overview
    }
}

/// [`PdfLayout`] as saved. Before issue #131 the pages were `two_pages`, on or off: on is now
/// Page Overview. It is still written, for an older TeXCraft reading these preferences; with a
/// name this one does not know, it is what counts.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct SavedPdfLayout {
    thumbnails: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pages: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    two_pages: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    continuous: Option<bool>,
}

impl From<SavedPdfLayout> for PdfLayout {
    fn from(saved: SavedPdfLayout) -> Self {
        let pages = match (saved.pages.as_deref().and_then(Pages::from_name), saved.two_pages) {
            (Some(pages), _) => pages,
            (None, Some(true)) => Pages::Overview,
            (None, _) => Pages::Single,
        };
        Self { thumbnails: saved.thumbnails, pages, continuous: saved.continuous.unwrap_or(true) }
    }
}

impl From<PdfLayout> for SavedPdfLayout {
    fn from(layout: PdfLayout) -> Self {
        Self {
            thumbnails: layout.thumbnails,
            pages: Some(layout.pages.name().to_owned()),
            two_pages: Some(layout.pages != Pages::Single),
            continuous: Some(layout.continuous),
        }
    }
}

/// The name and key a person's comments carry (docs/collaboration-roadmap.md, R1). No accounts:
/// the key pair is made on first use. The secret key is kept here, in the preferences file, until
/// the system's key store is used (docs/review-format.md).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Identity {
    pub name: String,
    /// The ed25519 public key, in hex.
    pub key: String,
    /// The ed25519 secret key, in hex.
    pub secret: String,
}

impl Identity {
    /// A new identity named `name`, with a new key pair.
    pub fn new(name: &str) -> Result<Self, String> {
        let (key, secret) = texcraft_engine::new_key_pair()?;
        Ok(Self { name: name.trim().to_owned(), key, secret })
    }

    pub fn author(&self) -> texcraft_engine::review::Author {
        texcraft_engine::review::Author::new(self.name.clone(), self.key.clone())
    }
}

/// The name the system knows the user by, to start the identity's name from.
pub fn system_user_name() -> String {
    ["USER", "USERNAME", "LOGNAME"].iter().find_map(|v| std::env::var(v).ok().filter(|n| !n.trim().is_empty())).unwrap_or_default()
}

/// Sets the one name this person's comments and live sessions carry (#108): the identity renamed,
/// or made, key and all, when there is none yet; the session's author follows.
pub(crate) fn set_name(app: &mut crate::App, name: &str) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(crate::tl!("Give a name.").to_owned());
    }
    let identity = match app.prefs.identity.clone() {
        Some(identity) if identity.name == name => return Ok(()),
        Some(identity) => Identity { name: name.to_owned(), ..identity },
        None => Identity::new(name)?,
    };
    app.session.set_author(Some(identity.author()));
    app.prefs.identity = Some(identity);
    app.prefs_changed = true;
    Ok(())
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            theme: ThemePref::System,
            accent: crate::accent::DESKTOP.to_owned(),
            syntax_colors: Default::default(),
            language: "auto".to_owned(),
            editor_font_size: TEXT_SIZE_DEFAULT,
            auto_compile: true,
            auto_compile_delay_ms: 800,
            autosave: true,
            layout: "split".to_owned(),
            side: "files".to_owned(),
            recent: Vec::new(),
            recent_times: std::collections::BTreeMap::new(),
            live_projects: std::collections::BTreeSet::new(),
            projects_view: ProjectsView::Auto,
            projects_sort: ProjectsSort::Recent,
            shortcuts: craft_keymap::Overrides::default(),
            shortcut_scheme: String::new(),
            snippets: None,
            vim: false,
            advanced: false,
            toolbar: Toolbars::default(),
            breadcrumbs: true,
            file_map: true,
            indent: Indent::Detect,
            indent_width: 4,
            reflow_width: 65,
            formula_preview: true,
            hide_commands: false,
            text_width: TextWidth::Automatic,
            review_margin: true,
            auto_close: true,
            system_title_bar: false,
            build: texcraft_engine::BuildOptions::default(),
            identity: None,
            git_identity: Default::default(),
            ai: texcraft_engine::ai::Saved::default(),
            forge_servers: Vec::new(),
            spelling: texcraft_engine::SpellingOptions::default(),
            grammar: texcraft_engine::GrammarOptions::default(),
            hidden_messages: Vec::new(),
            package_server: Default::default(),
            missing_packages: Default::default(),
            program_folders: Vec::new(),
            words: Vec::new(),
            recent_symbols: Vec::new(),
            ai_complete: false,
            ai_instructions: Vec::new(),
            show_tips: true,
            check_invitations: true,
            dim_pdf: false,
            presenter_view: true,
            notes_scale: 1.0,
            pdf_pane: PdfLayout::PANE,
            pdf_window: PdfLayout::WINDOW,
            clone_folder: None,
            git_hosts: Vec::new(),
            remember_in_browser: true,
            default_connection: None,
            new_project_place: None,
            updates: texcraft_engine::update::Saved::default(),
            collaborators: Vec::new(),
        }
    }
}

impl Prefs {
    pub(crate) fn layout(&self) -> Layout {
        match self.layout.as_str() {
            "editor" => Layout::EditorOnly,
            "preview" => Layout::PreviewOnly,
            _ => Layout::Split,
        }
    }

    pub(crate) fn side(&self) -> Option<Side> {
        match self.side.as_str() {
            "outline" => Some(Side::Outline),
            "review" => Some(Side::Review),
            "search" => Some(Side::Search),
            "history" => Some(Side::History),
            "symbols" => Some(Side::Symbols),
            "ask" => Some(Side::Ask),
            "live" => Some(Side::Live),
            "" => None,
            _ => Some(Side::Files),
        }
    }

    pub(crate) fn set_view(&mut self, layout: Layout, side: Option<Side>) {
        self.layout = match layout {
            Layout::Split => "split",
            Layout::EditorOnly => "editor",
            Layout::PreviewOnly => "preview",
        }
        .to_owned();
        self.side = match side {
            Some(Side::Files) => "files",
            Some(Side::Outline) => "outline",
            Some(Side::Review) => "review",
            Some(Side::Search) => "search",
            Some(Side::History) => "history",
            Some(Side::Symbols) => "symbols",
            Some(Side::Ask) => "ask",
            Some(Side::Live) => "live",
            None => "",
        }
        .to_owned();
    }
}

/// The buttons of the editor's toolbars, by command id or toolbar item (`separator`,
/// `toolbar.formula`), in order (#128): the source's and the formatted view's. `None`: the
/// toolbar's default ([`crate::toolbar::defaults`]).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Toolbars {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub formatted: Option<Vec<String>>,
}

impl Toolbars {
    pub(crate) fn get(&self, bar: crate::toolbar::Bar) -> Option<&Vec<String>> {
        match bar {
            crate::toolbar::Bar::Source => self.source.as_ref(),
            crate::toolbar::Bar::Formatted => self.formatted.as_ref(),
        }
    }

    pub(crate) fn set(&mut self, bar: crate::toolbar::Bar, items: Option<Vec<String>>) {
        match bar {
            crate::toolbar::Bar::Source => self.source = items,
            crate::toolbar::Bar::Formatted => self.formatted = items,
        }
    }
}

/// What one level of indentation is in the source (#122).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Indent {
    /// As the file already indents; [`Prefs::indent_width`] spaces when it does not.
    #[default]
    Detect,
    Tab,
    /// [`Prefs::indent_width`] spaces.
    Spaces,
}

/// The fewest and the most spaces one level can be.
pub const INDENT_WIDTHS: std::ops::RangeInclusive<usize> = texcraft_engine::project_settings::INDENT_WIDTHS;

/// The narrowest and widest a reflowed line can be set to.
pub const REFLOW_MIN: usize = *texcraft_engine::project_settings::REFLOW_WIDTHS.start();
pub const REFLOW_MAX: usize = *texcraft_engine::project_settings::REFLOW_WIDTHS.end();
