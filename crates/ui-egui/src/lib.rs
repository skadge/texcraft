//! The TeXCraft interface in egui, shared by the desktop and the web app.
//!
//! The window is laid out as a rail of section buttons at the far left, a side panel (project
//! files and outline), the source editor and the PDF preview, with the build log taking the
//! preview's place when opened. Everything that changes the project goes through
//! [`Session::execute`]; the interface keeps only view state (layout, zoom, which panel is open).

#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

#[macro_use]
pub mod i18n;
pub mod accent;
pub mod syntax_colors;
pub mod syntax_schemes;
pub mod theme;

mod accounts;
mod ai;
mod ai_ask;
mod ai_chat;
mod ai_make;
mod app_icon;
mod autosave;
mod bib_tools;
mod bib_view;
mod collaborators;
mod combo;
pub mod commands;
mod conflicts;
pub mod control;
mod deck;
mod dialogs;
mod dispatch;
mod drop;
mod editor;
mod export_report;
mod fields;
mod figure_dialog;
mod figure_view;
mod find_bar;
pub mod fonts;
mod foreign_keys;
mod forge;
mod forge_pick;
mod forge_save;
mod forge_server;
mod formatted;
mod formatted_bar;
mod formatted_edit;
pub mod framework_theme;
mod gallery;
mod git_identity;
mod goto_file;
mod grammar;
pub mod icons;
mod insert_pick;
mod invitations;
mod join;
mod keep_packages;
mod keys;
mod live;
mod live_people;
pub use keys::CommandKeys;
mod breadcrumbs;
mod file_map;
mod missing_packages;
mod outside;
mod pdf_find;
mod pdf_search;
mod pdf_view;
pub mod prefs;
mod snippets;
mod source;
mod spell;
mod symbols;
mod table_pick;
mod toolbar;
mod toolbar_dialog;
pub use picks::{Pick, PickKind, PickRequest};
pub use presenter::Screen;
pub use start::{BrowserStorage, THUMBNAIL_WIDTH, Thumbnail};
mod history;
pub mod host;
mod ime;
mod import;
mod panes;
mod picks;
mod pictures;
mod preflight;
mod presenter;
mod preview;
mod programs;
mod project_settings;
mod rail;
mod resume;
mod review;
mod save_pdf;
mod search;
mod settings;
mod sheet;
mod shortcut_import;
mod shortcut_schemes;
mod shortcut_undo;
mod side;
mod slide_grid;
mod slide_tools;
mod slide_videos;
mod speaker_notes;
mod start;
mod status;
mod suggest;
mod sync;
mod system_menu;
mod tips;
mod title_bar;
mod top_bar;
mod touch;
pub mod ui_cmd;
mod updates;
mod where_step;
pub mod widgets;
mod window;
mod word_count;

use serde_json::{Value, json};
use texcraft_engine::Session;
use texcraft_engine::project::ProjectPath;

use theme::{Scheme, Tokens};

/// The app id every TeXCraft window carries (Wayland's app id, the desktop file's name).
pub const APP_ID: &str = "io.gitlab.severin_lemaignan.TeXCraft";

/// A region of the window, for F6 and Shift+F6.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Region {
    TopBar,
    Rail,
    Side,
    Editor,
    Review,
    Preview,
}

impl Region {
    fn name(self) -> &'static str {
        match self {
            Region::TopBar => tl!("Menu bar and project"),
            Region::Rail => tl!("Sections"),
            Region::Side => tl!("Project files and outline"),
            Region::Editor => tl!("Editor"),
            Region::Review => tl!("Comments"),
            Region::Preview => tl!("PDF and build log"),
        }
    }
}

/// What the side panel shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Files,
    Outline,
    /// The review's threads (where the margin goes when the editor pane is narrow).
    Review,
    /// Finding and replacing across the project's files.
    Search,
    /// The project's saved versions (its git history).
    History,
    /// The symbol palette (`edit.symbols`).
    Symbols,
    /// Questions to the connected model about the file or the project (`view.side.ask`).
    Ask,
    /// The live session: starting and joining, who is here, the chat (`view.side.live`).
    Live,
}

/// How the editor and the preview share the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    Split,
    EditorOnly,
    PreviewOnly,
}

/// Whether the shell can open the system's terminal (`view.open_terminal`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TerminalHost {
    /// It cannot: the browser.
    #[default]
    Unavailable,
    /// It runs in a sandbox that keeps it from starting other programs.
    Sandboxed,
    Available,
}

/// Which of the editor and the PDF a narrow window shows (`view.pane.source`, `view.pane.pdf`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pane {
    Source,
    Pdf,
}

/// The view state the interface keeps for itself.
pub(crate) struct View {
    pub side: Option<Side>,
    pub layout: Layout,
    pub logs: bool,
    pub dialog: Option<dialogs::Dialog>,
    /// Each region's first focusable control this frame, in the order F6 visits them.
    pub regions: Vec<(Region, egui::Id)>,
    /// Where each region is this frame, for F6 from a control inside one.
    pub region_areas: Vec<(Region, egui::Rect)>,
    /// A dialog was open at the end of the last frame.
    pub modal_was_open: bool,
    /// The control that had the keyboard before the open dialog opened; it gets it back.
    pub focus_before_modal: Option<egui::Id>,
    /// Frames since the open dialog opened, to give it the keyboard once it is drawn.
    pub modal_frames: u8,
    /// The control to give the keyboard back to, the frame after a dialog closed.
    pub focus_restore: Option<egui::Id>,
    /// Give the open dialog's first control the keyboard at the start of the next frame.
    pub focus_into_modal: bool,
    /// Where the keyboard goes back to when the control that had it is gone: the button of the
    /// menu whose entry opened the dialog.
    pub focus_fallback: Option<egui::Id>,
    /// The Settings dialog's open tab.
    pub settings_tab: usize,
    /// On a phone, Settings shows the section `settings_tab` (not the list of sections).
    pub settings_page: bool,
    /// Give the keyboard to the row of section `settings_tab` (back from its page).
    pub settings_focus: bool,
    /// What Settings' search looks for: empty, the sections; else the settings that match.
    pub settings_search: String,
    /// Give the keyboard to Settings' search field (Ctrl+F while Settings is open).
    pub settings_search_focus: bool,
    /// Which messages the build log lists.
    pub log_filter: preview::Filter,
    /// The Build Log's groups the user unfolded (true) or folded (false); the others are as
    /// [`preview::group_open_by_default`] says (#208).
    pub log_groups: std::collections::HashMap<texcraft_engine::message_groups::Category, bool>,
    /// The build log lists the messages of hidden kinds too, to show them again.
    pub log_hidden: bool,
    /// The raw log's search.
    pub log_search: preview::LogSearch,
    /// The file tree's folders opened (true) or folded (false) by the user; the others are as
    /// the side panel's default has them (folded in a long tree).
    pub folders: std::collections::HashMap<String, bool>,
    /// The files and folders the file tree's Copy took, for its Paste (#211): TeXCraft's own,
    /// not the system's clipboard.
    pub copied_files: Vec<String>,
    /// Entries folded in the outline, for the session: by document (its main file, or the file
    /// shown for one the document does not include), the entries' keys (`side::fold_key`).
    pub outline_folded: std::collections::HashMap<String, std::collections::HashSet<String>>,
    /// The caret's line and column (from 1) in the editor, for the status bar.
    pub cursor: Option<(u32, u32)>,
    /// The latest message for the status line, also announced to screen readers.
    pub status: Option<(String, bool)>,
    /// Seconds (egui time) of the last edit, for the automatic build.
    pub last_edit: Option<f64>,
    /// Move the editor's cursor to this line (from 1) of this file next frame.
    pub goto: Option<(ProjectPath, u32)>,
    /// The running build's progress and how long it has run, this frame.
    pub progress: Option<(texcraft_engine::Progress, f64)>,
    /// The running build's draft PDF, this frame.
    pub draft: Option<texcraft_engine::Draft>,
    /// The user said no when an automatic version asked for their email: not asked again while
    /// the window is open (#205).
    pub email_declined: bool,
    /// Settings › General's email as typed, until it is one git can carry.
    pub email_draft: Option<String>,
    /// Settings › Accounts' email for a forge's versions as typed, by host, until git can carry it.
    pub forge_email_drafts: std::collections::HashMap<String, String>,
    /// Settings › Building's address of another package server, while it is typed (the browser
    /// build); `None` when the field shows the setting.
    pub package_server_draft: Option<String>,
    /// The project's name being edited in the top bar.
    pub rename: Option<top_bar::Rename>,
    /// The menu bar, while the keyboard is in it (F10, or Alt alone).
    pub menu_nav: Option<top_bar::MenuNav>,
    /// The menu bar's buttons, last frame, in order.
    pub menu_ids: Vec<egui::Id>,
    /// Focus mode (`view.focus_mode`): the menu bar, the rail and the side panel are hidden, for
    /// this session only.
    pub focus_mode: bool,
    /// The PDF pane is in its own window (`view.pdf_window`, desktop only); the main window then
    /// shows the editor alone.
    pub pdf_window: bool,
    /// The control with the keyboard at the end of the last frame (Escape clears the focus before
    /// a frame sees it).
    pub focused_last: Option<egui::Id>,
    /// The window is narrower than the theme's `narrow_width` this frame (a phone): the side
    /// panel is a drawer and the editor and the PDF are tabs.
    pub narrow: bool,
    /// Whether the window was narrow last frame (`None` before the first).
    pub narrow_last: Option<bool>,
    /// The side panel shown before the window became narrow, shown again when it widens.
    pub side_wide: Option<Side>,
    /// The tab a narrow window shows.
    pub pane: Pane,
    /// The side panel as a drawer, while it is open in a narrow window.
    pub drawer: Option<side::Drawer>,
    /// The rail's button of the open section, this frame.
    pub rail_active: Option<egui::Id>,
}

/// The desktop's light or dark preference, asked with the frame's context.
pub type SystemTheme = Box<dyn Fn(&egui::Context) -> Option<egui::Theme>>;

/// GNOME's window-button layout (`org.gnome.desktop.wm.preferences` `button-layout`) as the
/// desktop reports it while the app runs, such as `appmenu:minimize,close`; `None` while it has
/// not answered.
pub type ButtonLayout = Box<dyn Fn() -> Option<String>>;

/// TeXCraft's theme and bar heights for the framework components, and the accent they were made
/// with.
struct FrameworkLook {
    accent: (String, Option<egui::Color32>),
    theme: Option<std::sync::Arc<craft_theme::ThemeDef>>,
    sizes: std::sync::Arc<craft_theme::AppSizes>,
}

pub struct App {
    session: Session,
    tokens: Tokens,
    view: View,
    editor: editor::Editor,
    review: review::ReviewView,
    search: search::Search,
    history: history::HistoryView,
    figure: figure_view::FigureView,
    pdf: pdf_view::PdfView,
    /// The theme and accent egui's own visuals were last given.
    applied: Option<(Scheme, egui::Color32)>,
    /// The desktop's accent colour, as the shell reads it (none in the browser, or where the
    /// desktop shares none).
    desktop_accent: Option<egui::Color32>,
    /// The desktop's light or dark preference, from the shell (craft-platform's appearance
    /// service, which follows the desktop's settings as they change); egui's own guess without it.
    system_theme: Option<SystemTheme>,
    /// craft-window's frame decision for the app's own bar, from the shell.
    frame_decision: Option<craft_window::policy::Decision>,
    /// Keeps the window buttons where the desktop puts them while the app runs (#198), for an
    /// integrated frame.
    layouts: Option<craft_window::policy::LayoutWatch>,
    /// GNOME's button layout, from the shell.
    button_layout: Option<ButtonLayout>,
    /// TeXCraft's look for the framework components, for the accent it was made with (the
    /// setting and the desktop's).
    framework: Option<FrameworkLook>,
    fonts_ready: bool,
    prefs: prefs::Prefs,
    keys: keys::Keys,
    /// The last import of shortcuts or choice of a scheme, until it is undone.
    shortcuts_changed: Option<shortcut_undo::Changed>,
    gallery: gallery::Gallery,
    /// Save Project Online, kept while the Add a Connection… it opened is in its place.
    save_online: Option<forge_save::Adding>,
    /// The start page is shown in place of the project.
    start: bool,
    thumbs: start::Thumbnails,
    /// The start page's search and list (issue #63).
    start_page: start::StartPage,
    /// The start page's tip of the day.
    tips: tips::TipState,
    /// Picks for the shell to show.
    picks: Vec<picks::PickRequest>,
    /// Whether the shell shows native pickers; without them paths are typed.
    native_pickers: bool,
    /// What the browser said of the room for its projects, once the shell asked (W13).
    browser_storage: Option<BrowserStorage>,
    /// Whether the shell can show a file in the system's file manager ([`App::take_reveals`]).
    file_manager: bool,
    /// Files for the shell to show in the file manager.
    reveals: Vec<std::path::PathBuf>,
    /// Whether the shell can open the system's terminal ([`App::take_terminals`]).
    terminal: TerminalHost,
    /// Folders for the shell to open a terminal in.
    terminals: Vec<std::path::PathBuf>,
    /// What to do once a Save As for unsaved changes has finished.
    after_save: Option<dialogs::Next>,
    /// The user chose to quit; the shell closes the window.
    quit: bool,
    /// The user chose Restart Now: the shell starts the new version as it exits.
    restart: bool,
    /// The user chose Reload for a new version of the page: the browser's shell reloads it.
    reload: bool,
    /// When the daily update check is due, and the What's New dialog's focus.
    updates: updates::UpdateView,
    /// Closing was confirmed: the next close request is let through.
    close_confirmed: bool,
    /// The context of the last frame, for commands run outside one.
    ctx: egui::Context,
    /// The preferences changed since the shell last took them.
    prefs_changed: bool,
    /// The snippets' revision last kept in the preferences and the keymap.
    snippets_kept: u64,
    /// A snippet with a clipboard mark waits for the clipboard's text: its id, and since when.
    snippet_paste: Option<(String, f64)>,
    /// The shell runs in a desktop window, whose frame the app can draw itself.
    desktop_window: bool,
    /// Whether the system's frame was last asked for (`ViewportCommand::Decorations`).
    decorations: Option<bool>,
    /// The screens, and a presentation's use of them (#170, #76).
    presenter: presenter::Presenter,
    notes: speaker_notes::SpeakerNotes,
    /// Files dropped in the browser, waiting for the shell to read them; and whether the files
    /// the shell reads next were dropped (one image then makes a figure in the formatted view).
    dropped: Vec<egui::DroppedFileHandle>,
    reading_drop: bool,
    /// Where the pointer was when files were last dropped on the window, when known: an image
    /// dropped on a slide becomes a figure in that slide.
    drop_at: Option<egui::Pos2>,
    /// The name given to an untitled project on the desktop, while the user chooses the folder
    /// to make its folder in.
    pending_name: Option<String>,
    /// The PDF to save once the build it waits for ends.
    pdf_to_save: Option<save_pdf::Waiting>,
    /// The files opened in this session, the latest first, for Go to File.
    recent_files: Vec<ProjectPath>,
    /// The files changed since the forge branch's base, as the top bar last counted them.
    forge_count: forge::Count,
    /// The forge branch checked for new commits.
    forge_check: forge::Check,
    /// Alt pressed alone, to reach the menu bar when it is released.
    alt: top_bar::AltTap,
    /// The system's menu bar (macOS), when the shell installed it; the in-window one is hidden then.
    system_menu: Option<craft_menu::NativeMenu>,
    /// The text field the Edit menu acts on, and what it is to do there.
    fields: fields::Fields,
    /// Settings › AI's form, and the AI settings last kept in the preferences.
    ai: ai::AiView,
    live: live::State,
    invitations: invitations::State,
    /// The symbol palette's search.
    symbols: symbols::Palette,
    /// The Tabular view of `.bib` files.
    bib: bib_view::State,
    /// Writing the project by itself, and versions made by themselves.
    autosave: autosave::Autosave,
    /// Looking at the project's folder for files changed outside TeXCraft.
    outside: outside::Outside,
    /// The conflict view (docs/design/conflicts.md).
    conflict_view: conflicts::ConflictView,
    /// The project's remote and the Sync under way.
    sync: sync::SyncView,
    collaborators: collaborators::View,
    pictures: pictures::Pictures,
    /// The system's documents folder, where Import a Project puts new folders until another is
    /// chosen (the shell says where it is).
    documents: Option<std::path::PathBuf>,
    /// A project's link the page was given while signing in to its forge: opened once signed in.
    waiting_link: Option<String>,
    /// Import a Project's Zip File: the folder to unzip the new project into (the desktop).
    zip_into: Option<std::path::PathBuf>,
    /// The git servers' credentials last put in the preferences, by revision.
    git_hosts_kept: u64,
    /// The import under way, or failed, shown as a card on the start page.
    importing: Option<import::Importing>,
    /// Settings › Accounts' Replace…: the server and the new token being typed.
    token_replace: Option<TokenReplace>,
    /// What the engine asked to ask about missing packages, until no other dialog is open.
    package_question: Option<texcraft_engine::missing::Lack>,
}

/// Settings › Accounts' Replace… of a token kept: for `host`, the new `token` typed.
pub(crate) struct TokenReplace {
    pub host: String,
    pub token: String,
    pub focus: bool,
}

impl App {
    pub fn new(session: Session) -> Self {
        Self::with_prefs(session, prefs::Prefs::default())
    }

    /// An interface over `session`, with the preferences the shell stored.
    pub fn with_prefs(mut session: Session, prefs: prefs::Prefs) -> Self {
        session.settings.auto_compile = prefs.auto_compile;
        session.settings.auto_compile_delay_ms = prefs.auto_compile_delay_ms.clamp(200, 10_000);
        session.settings.autosave = prefs.autosave;
        session.settings.build = prefs.build;
        session.set_author(prefs.identity.as_ref().map(prefs::Identity::author));
        session.settings.git_identity = prefs.git_identity.clone();
        session.restore_ai(prefs.ai.clone());
        session.restore_forge_servers(prefs.forge_servers.clone());
        session.restore_git_hosts(prefs.git_hosts.clone());
        session.restore_collaborators(prefs.collaborators.clone());
        session.restore_remember_in_browser(prefs.remember_in_browser);
        session.restore_default_connection(prefs.default_connection.clone());
        session.settings.spelling = prefs.spelling.clone();
        session.settings.grammar = prefs.grammar.clone();
        session.settings.hidden_messages = prefs.hidden_messages.clone();
        session.settings.updates = prefs.updates.clone();
        session.settings.package_server = prefs.package_server.clone();
        session.settings.missing_packages = prefs.missing_packages;
        session.restore_program_folders(prefs.program_folders.clone());
        // On the desktop the window asks the first time a package is missing (the browser's
        // engine has its own setting, Package server).
        session.set_asks_about_packages(cfg!(not(target_arch = "wasm32")));
        session.set_user_words(&prefs.words);
        session.set_snippets(prefs.snippets.clone().unwrap_or_else(texcraft_engine::snippets::starters));
        let (layout, side) = (prefs.layout(), prefs.side());
        let keys = keys::Keys::new(prefs.shortcuts.clone(), &prefs.shortcut_scheme, session.snippets());
        i18n::set_language(&prefs.language);
        session.set_interface_language(&i18n::spelling_fallback());
        let mut app = Self {
            session,
            tokens: Tokens::dark(),
            // A project is built once when it opens, through the automatic build's timer.
            view: View {
                side,
                layout,
                logs: false,
                dialog: None,
                cursor: None,
                log_filter: preview::Filter::All,
                log_groups: std::collections::HashMap::new(),
                log_hidden: false,
                log_search: preview::LogSearch::default(),
                settings_tab: 0,
                settings_page: false,
                settings_focus: false,
                settings_search: String::new(),
                settings_search_focus: false,
                regions: Vec::new(),
                region_areas: Vec::new(),
                modal_was_open: false,
                focus_before_modal: None,
                modal_frames: 0,
                focus_restore: None,
                focus_into_modal: false,
                focus_fallback: None,
                folders: std::collections::HashMap::new(),
                copied_files: Vec::new(),
                outline_folded: std::collections::HashMap::new(),
                status: None,
                last_edit: Some(0.0),
                goto: None,
                progress: None,
                draft: None,
                email_declined: false,
                email_draft: None,
                forge_email_drafts: std::collections::HashMap::new(),
                package_server_draft: None,
                rename: None,
                menu_nav: None,
                menu_ids: Vec::new(),
                focus_mode: false,
                pdf_window: false,
                focused_last: None,
                narrow: false,
                narrow_last: None,
                side_wide: None,
                pane: Pane::Source,
                drawer: None,
                rail_active: None,
            },
            editor: editor::Editor::default(),
            review: review::ReviewView::default(),
            search: search::Search::default(),
            history: history::HistoryView::default(),
            figure: figure_view::FigureView::default(),
            pdf: pdf_view::PdfView::default(),
            applied: None,
            desktop_accent: None,
            system_theme: None,
            frame_decision: None,
            layouts: None,
            button_layout: None,
            framework: None,
            fonts_ready: false,
            prefs,
            keys,
            gallery: gallery::Gallery::default(),
            save_online: None,
            start: false,
            thumbs: start::Thumbnails::default(),
            start_page: start::StartPage::default(),
            tips: tips::TipState::default(),
            picks: Vec::new(),
            after_save: None,
            quit: false,
            restart: false,
            reload: false,
            updates: updates::UpdateView::default(),
            close_confirmed: false,
            native_pickers: false,
            shortcuts_changed: None,
            browser_storage: None,
            file_manager: false,
            reveals: Vec::new(),
            terminal: TerminalHost::default(),
            terminals: Vec::new(),
            ctx: egui::Context::default(),
            prefs_changed: false,
            snippets_kept: 0,
            snippet_paste: None,
            desktop_window: false,
            decorations: None,
            presenter: presenter::Presenter::default(),
            notes: speaker_notes::SpeakerNotes::default(),
            dropped: Vec::new(),
            reading_drop: false,
            drop_at: None,
            pending_name: None,
            pdf_to_save: None,
            recent_files: Vec::new(),
            forge_count: forge::Count::default(),
            forge_check: forge::Check::default(),
            alt: top_bar::AltTap::default(),
            system_menu: None,
            fields: fields::Fields::default(),
            ai: ai::AiView::default(),
            live: live::State::default(),
            invitations: invitations::State::default(),
            symbols: symbols::Palette::default(),
            bib: bib_view::State::default(),
            autosave: autosave::Autosave::default(),
            outside: outside::Outside::default(),
            conflict_view: conflicts::ConflictView::default(),
            sync: sync::SyncView::default(),
            collaborators: collaborators::View::default(),
            pictures: pictures::Pictures::default(),
            documents: None,
            waiting_link: None,
            zip_into: None,
            git_hosts_kept: 0,
            importing: None,
            token_replace: None,
            package_question: None,
        };
        app.apply_pdf_layout();
        app.remember_project();
        app
    }

    /// The shell runs in a desktop window: unless the preferences ask for the system's title bar,
    /// the window has no system frame and the top bar holds its controls (`window.rs`).
    pub fn set_desktop_window(&mut self, on: bool) {
        self.desktop_window = on;
    }

    /// The desktop's accent colour, read by the shell at start and again when it changes; `None`
    /// where the desktop shares none. Settings › Appearance › Accent colour follows it while it
    /// is the desktop's.
    pub fn set_desktop_accent(&mut self, accent: Option<egui::Color32>) {
        if self.desktop_accent != accent {
            self.desktop_accent = accent;
            self.rebuild_tokens();
            self.ctx.request_repaint();
        }
    }

    /// Where the desktop's light or dark preference comes from, given by the shell: asked each
    /// frame, `None` while it does not know.
    pub fn set_system_theme(&mut self, theme: SystemTheme) {
        self.system_theme = Some(theme);
        self.ctx.request_repaint();
    }

    /// The desktop's light or dark preference: the shell's service, else egui's.
    fn system_theme(&self, ctx: &egui::Context) -> Option<egui::Theme> {
        self.system_theme.as_ref().and_then(|f| f(ctx)).or_else(|| ctx.system_theme())
    }

    /// The desktop's accent colour, as the shell last gave it.
    pub fn desktop_accent(&self) -> Option<egui::Color32> {
        self.desktop_accent
    }

    /// The tokens in use (the theme and the accent chosen).
    pub fn tokens(&self) -> &Tokens {
        &self.tokens
    }

    /// The PDF's page layout where it is now: in its own window, or beside the editor.
    pub(crate) fn pdf_layout(&self) -> prefs::PdfLayout {
        if self.view.pdf_window { self.prefs.pdf_window } else { self.prefs.pdf_pane }
    }

    /// Sets the PDF's page layout where it is now, kept with the preferences.
    pub(crate) fn set_pdf_layout(&mut self, layout: prefs::PdfLayout) {
        if self.pdf_layout() != layout {
            if self.view.pdf_window {
                self.prefs.pdf_window = layout;
            } else {
                self.prefs.pdf_pane = layout;
            }
            self.prefs_changed = true;
        }
        self.apply_pdf_layout();
    }

    /// Puts the PDF in its own window, or back in the main one, with that place's page layout.
    pub(crate) fn set_pdf_window(&mut self, on: bool) {
        self.view.pdf_window = on;
        self.apply_pdf_layout();
    }

    fn apply_pdf_layout(&mut self) {
        let layout = self.pdf_layout();
        self.pdf.set_thumbnails(layout.thumbnails);
        self.pdf.set_pages_layout(layout.pages);
        self.pdf.set_page_at_a_time(layout.page_at_a_time());
    }

    /// Who draws the title bar (craft-window's policy): the desktop's decision for the app's own
    /// bar, unless Settings › Use system title bar asks for the system's (an override in
    /// `TEXCRAFT_TITLEBAR` or `CRAFT_TITLEBAR` wins over both). In the browser, the system's.
    pub(crate) fn window_frame(&self) -> craft_window::policy::Frame {
        use craft_window::policy::Frame;
        if !self.desktop_window {
            return Frame::Native;
        }
        match &self.frame_decision {
            Some(d) if d.overridden.is_some() => d.frame.clone(),
            _ if self.prefs.system_title_bar => Frame::Native,
            Some(d) => d.frame.clone(),
            None => Frame::Integrated(craft_window::policy::Captions {
                family: craft_window::policy::CaptionFamily::Generic,
                layout: craft_window::Layout::default(),
            }),
        }
    }

    /// The decision for the app's own bar on this desktop, from the shell, which reads the desktop
    /// once at start ([`craft_window::policy::decide_for`] with the app's bar asked for).
    pub fn set_frame_decision(&mut self, decision: craft_window::policy::Decision) {
        self.layouts =
            matches!(decision.frame, craft_window::policy::Frame::Integrated(_)).then(|| craft_window::policy::LayoutWatch::new(&decision));
        self.frame_decision = Some(decision);
    }

    /// What the framework components look like and speak next frame: TeXCraft's theme in both
    /// modes with the accent chosen (made again when the accent changes), its bar heights, the
    /// interface language.
    fn framework_look(&mut self) -> host::Wanted {
        let accent = (self.prefs.accent.clone(), self.desktop_accent);
        if self.framework.as_ref().is_none_or(|f| f.accent != accent) {
            let light = accent::apply(Tokens::light(), &accent.0, accent.1);
            let dark = accent::apply(Tokens::dark(), &accent.0, accent.1);
            let theme = framework_theme::theme_def(&light, &dark);
            self.framework = Some(FrameworkLook { accent, theme, sizes: framework_theme::sizes(&light) });
        }
        let look = self.framework.as_ref();
        host::Wanted {
            dark: self.tokens.scheme == Scheme::Dark,
            theme: look.and_then(|f| f.theme.clone()),
            sizes: look.map(|f| std::sync::Arc::clone(&f.sizes)),
            host: Some(i18n::host()),
        }
    }

    /// Where GNOME's window-button layout comes from while the app runs, given by the shell
    /// (craft-platform's appearance watcher, through the settings portal: inside a Flatpak the
    /// layout read at start may not be the desktop's).
    pub fn set_button_layout(&mut self, layout: ButtonLayout) {
        self.button_layout = Some(layout);
        self.ctx.request_repaint();
    }

    /// Moves the window buttons when the desktop's layout changed: GNOME's as the shell reports
    /// it, other desktops' files read again when the window gains focus.
    fn follow_button_layout(&mut self, ctx: &egui::Context) {
        let Some(watch) = &mut self.layouts else { return };
        let gnome = self.button_layout.as_ref().and_then(|f| f());
        let mut changed = watch.set_gnome(gnome.as_deref());
        if ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::WindowFocused(true)))) {
            changed |= watch.on_focus();
        }
        if changed
            && let Some(craft_window::policy::Decision { frame: craft_window::policy::Frame::Integrated(captions), .. }) = &mut self.frame_decision
        {
            captions.layout = watch.layout().clone();
        }
    }

    /// Whether Settings › System title bar changes anything here: not where the desktop's frame
    /// is the only one (a tiling desktop) or the environment forces one.
    pub(crate) fn title_bar_choice(&self) -> bool {
        self.frame_decision.as_ref().is_none_or(|d| d.overridden.is_none() && !matches!(d.frame, craft_window::policy::Frame::Native))
    }

    /// Whether the app draws the window's frame: its buttons, moving and resizing.
    pub(crate) fn own_frame(&self) -> bool {
        matches!(self.window_frame(), craft_window::policy::Frame::Integrated(_))
    }

    /// Whether the app's bar is the window's title bar, with its own buttons or under macOS's
    /// traffic lights: its empty space moves the window.
    pub(crate) fn bar_is_title_bar(&self) -> bool {
        !matches!(self.window_frame(), craft_window::policy::Frame::Native)
    }

    /// The room macOS's traffic lights take at the start of the app's bar, when they sit over it.
    pub(crate) fn inset_leading(&self) -> f32 {
        match self.window_frame() {
            craft_window::policy::Frame::Inset(inset) => inset.leading,
            _ => 0.0,
        }
    }

    /// The preferences, when they changed since the last call; the shell stores them.
    pub fn take_changed_prefs(&mut self) -> Option<prefs::Prefs> {
        let mut current = self.prefs.clone();
        // A narrow window's drawer is not the side panel the wide window keeps.
        let side = if self.view.narrow { self.view.side_wide } else { self.view.side };
        current.set_view(self.view.layout, side);
        current.auto_compile = self.session.settings.auto_compile;
        current.autosave = self.session.settings.autosave;
        current.build = self.session.settings.build;
        current.spelling = self.session.settings.spelling.clone();
        current.grammar = self.session.settings.grammar.clone();
        current.hidden_messages = self.session.settings.hidden_messages.clone();
        current.updates = self.session.settings.updates.clone();
        current.package_server = self.session.settings.package_server.clone();
        current.missing_packages = self.session.settings.missing_packages;
        current.program_folders = self.session.program_folders().to_vec();
        current.git_identity = self.session.settings.git_identity.clone();
        current.words = self.session.user_words();
        if current != self.prefs {
            self.prefs = current;
            self.prefs_changed = true;
        }
        if std::mem::take(&mut self.prefs_changed) { Some(self.prefs.clone()) } else { None }
    }

    /// The project's name: its folder's, the forge project's for one opened from a forge in no
    /// folder, or "Untitled project".
    pub(crate) fn project_name(&self) -> String {
        if let Some(name) = self.session.dir().and_then(|d| d.file_name()) {
            return name.to_string_lossy().into_owned();
        }
        self.session.forge().map_or_else(|| tl!("Untitled project").to_owned(), |l| l.address.name().to_owned())
    }

    /// Gives the project the name `name` typed in the top bar. An untitled project is saved under
    /// it: in the browser at once, on the desktop in a new folder of that name, once the user has
    /// chosen where. A saved project is renamed: in the browser, its stored copy; on the desktop,
    /// its folder.
    pub(crate) fn rename_project(&mut self, name: &str) {
        let name = name.trim();
        if name.is_empty() || (self.session.dir().is_some() && name == self.project_name()) {
            return;
        }
        let Some(old) = self.session.dir().map(|d| d.display().to_string()) else {
            if self.session.library().is_some() {
                if self.run("project.save_as", json!({"path": name})).is_some() {
                    self.remember_project();
                    self.view.status = Some((tl!("The project is saved as {name}.").replace("{name}", name), false));
                }
            } else if let Err(e) = texcraft_engine::library::check_name(name) {
                self.view.status = Some((e, true));
            } else if self.native_pickers {
                self.pending_name = Some(name.to_owned());
                self.request_pick(picks::Pick::SaveProjectIn);
            } else {
                ui_cmd::ask_save_as(self, name.to_owned());
            }
            return;
        };
        let Some(result) = self.run("project.rename", json!({"name": name})) else { return };
        let new = result["path"].as_str().unwrap_or(name).to_owned();
        self.project_renamed(&old, &new);
        let said =
            if self.session.library().is_some() { tl!("The project is renamed {name}.") } else { tl!("The project's folder is renamed {name}.") };
        self.view.status = Some((said.replace("{name}", name), false));
    }

    /// The open project moved from `old` to `new`: its place among the recent projects and its
    /// thumbnail follow it.
    fn project_renamed(&mut self, old: &str, new: &str) {
        for path in &mut self.prefs.recent {
            if path == old {
                new.clone_into(path);
            }
        }
        if let Some(time) = self.prefs.recent_times.remove(old) {
            self.prefs.recent_times.insert(new.to_owned(), time);
        }
        if self.prefs.live_projects.remove(old) {
            self.prefs.live_projects.insert(new.to_owned());
        }
        self.prefs_changed = true;
        self.move_thumbnail(old, new);
        self.remember_project();
    }

    /// Does `next` now, the project's changes written and a version made first when the window
    /// saves it by itself; or first asks what to do with changes it could not write.
    pub(crate) fn guard(&mut self, next: dialogs::Next) {
        if autosave::before_leaving(self) {
            self.proceed(next);
        } else {
            self.view.dialog = Some(dialogs::Dialog::Unsaved(next));
        }
    }

    pub(crate) fn proceed(&mut self, next: dialogs::Next) {
        match next {
            dialogs::Next::Quit => {
                self.close_confirmed = true;
                self.quit = true;
            }
            dialogs::Next::Restart => {
                self.close_confirmed = true;
                self.quit = true;
                self.restart = true;
            }
            dialogs::Next::Reload | dialogs::Next::ReloadPage => self.reload = true,
            dialogs::Next::NewProject => {
                self.start = false;
                if self.run("project.new", json!({})).is_some() {
                    self.pdf = pdf_view::PdfView::default();
                }
            }
            dialogs::Next::OpenProject(folder) => self.open_project(&folder),
            dialogs::Next::PickProject => ui_cmd::pick_project(self),
            dialogs::Next::Import(source, address) => import::open_at(self, source, &address),
            dialogs::Next::ImportProject(params, name) => self.import_project(params, name),
        }
    }

    /// Saves, then does `next`. A project without a folder is saved through Save As first.
    pub(crate) fn save_then(&mut self, next: dialogs::Next) {
        if self.session.dir().is_some() {
            if self.run("project.save", json!({})).is_some() {
                self.proceed(next);
            }
        } else {
            self.after_save = Some(next);
            ui_cmd::run(self, "project.save_as");
        }
    }

    /// The window was asked to close. Returns whether the close must be cancelled (the user is
    /// asked about unsaved changes first).
    pub fn close_requested(&mut self) -> bool {
        if self.close_confirmed || autosave::before_leaving(self) {
            return false;
        }
        if !matches!(self.view.dialog, Some(dialogs::Dialog::Unsaved(_))) {
            self.view.dialog = Some(dialogs::Dialog::Unsaved(dialogs::Next::Quit));
        }
        true
    }

    /// Whether the user chose to quit since the last call; the shell then closes the window.
    pub fn take_quit(&mut self) -> bool {
        std::mem::take(&mut self.quit)
    }

    /// The program to start once the window has closed, when the user chose to restart into an
    /// update put in place (Restart Now): the shell starts it as it exits.
    pub fn restart_program(&self) -> Option<&std::path::Path> {
        if self.restart { self.session.updates().restart_program() } else { None }
    }

    /// Whether the user chose to reload the page to use a new version since the last call; the
    /// browser's shell then reloads it.
    pub fn take_reload(&mut self) -> bool {
        std::mem::take(&mut self.reload)
    }

    /// The system's documents folder, where Import a Project makes new folders until another is
    /// chosen (the desktop app gives it).
    pub fn set_documents_dir(&mut self, dir: Option<std::path::PathBuf>) {
        self.documents = dir;
    }

    /// Shows the start page (the desktop app does when it starts without a project).
    pub fn show_start_page(&mut self) {
        self.start = true;
    }

    /// The date the tip of the day is chosen by, in place of today's (tests).
    pub fn set_today(&mut self, date: chrono::NaiveDate) {
        self.tips.today = Some(date);
    }

    /// Opens what the command line or the desktop names: a project folder, or a file of one (its
    /// folder is opened and the file shown).
    /// A project's link given to the program (texcraft://join#…): the Live panel shows it,
    /// ready to open into a new folder.
    pub fn open_live_link(&mut self, link: &str) {
        self.live.link = link.to_owned();
        self.start = true;
        ui_cmd::run(self, "view.side.live");
    }

    pub fn open_path(&mut self, path: &str) {
        let p = std::path::Path::new(path);
        if p.is_file()
            && let (Some(dir), Some(name)) = (p.parent(), p.file_name().and_then(|n| n.to_str()))
        {
            let dir = if dir.as_os_str().is_empty() { std::path::Path::new(".") } else { dir };
            self.open_project(&dir.display().to_string());
            if self.session.dir().is_some() {
                self.run("file.open", json!({"path": name}));
            }
            return;
        }
        self.open_project(path);
    }

    /// Opens the project in `folder` and remembers it among the recent projects.
    pub fn open_project(&mut self, folder: &str) {
        if let Some(opened) = self.run("project.open", json!({"path": folder})) {
            self.start = false;
            self.remember_project();
            self.pdf = pdf_view::PdfView::default();
            self.view.last_edit = Some(0.0);
            if let Some(said) = not_loaded_words(&opened) {
                self.view.status = Some((said, false));
            }
        }
    }

    /// Whether the project at `path` is there to open: its folder, or its name in the browser's
    /// library.
    pub(crate) fn project_exists(&self, path: &str) -> bool {
        match self.session.library() {
            Some(library) => library.contains(path),
            None => std::path::Path::new(path).is_dir(),
        }
    }

    /// Whether the shell shows files in the system's file manager for [`App::take_reveals`]
    /// (the desktop app); without it the build log offers no Show in Folder.
    pub fn set_file_manager(&mut self, on: bool) {
        self.file_manager = on;
    }

    /// Files to show in the system's file manager, oldest first.
    pub fn take_reveals(&mut self) -> Vec<std::path::PathBuf> {
        std::mem::take(&mut self.reveals)
    }

    /// Whether the shell opens the system's terminal for [`App::take_terminals`] (the desktop app).
    pub fn set_terminal(&mut self, host: TerminalHost) {
        self.terminal = host;
    }

    /// Folders to open the system's terminal in, oldest first.
    pub fn take_terminals(&mut self) -> Vec<std::path::PathBuf> {
        std::mem::take(&mut self.terminals)
    }

    /// The files an export made in the browser, for the shell to hand to the browser as downloads.
    pub fn take_exported_files(&mut self) -> Vec<(String, Vec<u8>)> {
        self.session.take_exported_files()
    }

    /// The library's changes since the last call (the browser's projects), for the shell to
    /// store.
    pub fn take_library_changes(&mut self) -> Vec<texcraft_engine::library::Change> {
        self.session.take_library_changes()
    }

    /// The page is hidden, or (`gone`) reloaded or closed, for all one can know: what was typed is
    /// saved, and the others in a live session have it, and know this copy left (#258). The shell
    /// then stores what changed.
    pub fn put_aside(&mut self, gone: bool) {
        if autosave::applies(self) && self.session.is_dirty() {
            autosave::write(self);
        }
        if gone { self.session.live_going_away() } else { self.session.live_put_aside() }
    }

    /// The live projects' documents that changed, for a shell that keeps them (the browser).
    pub fn take_live_kept(&mut self) -> Vec<(String, Vec<u8>, Vec<u8>)> {
        self.session.take_live_kept()
    }

    /// Shows `message` on the status line, as an error or not: for the shell's own work, such
    /// as storing the projects.
    pub fn report(&mut self, message: String, error: bool) {
        self.view.status = Some((message, error));
    }

    /// The shell could not store `change` in the browser (IndexedDB refused it with `error`). The
    /// change's project, when it is the open one, has unsaved changes again (rule 15: no save is
    /// said to have worked when the write failed), and the status line says why and what to do.
    pub fn not_stored(&mut self, change: &texcraft_engine::library::Change, error: &str) {
        use texcraft_engine::library::{Change, out_of_room};
        self.session.not_stored(change);
        if self.session.is_dirty() {
            let at = (self.session.revision(), self.session.review_revision());
            self.autosave.not_kept(crate::i18n::msg(error), at);
        }
        let project = change.project();
        let said = if out_of_room(error) {
            tl!("There is no room left in this browser to keep {project}: its last changes are not saved. Download the project as a zip (File menu) to keep a copy, then delete projects you no longer need to make room.")
                .replace("{project}", project)
        } else {
            let what = match change {
                Change::Saved(..) | Change::Deleted(_) => tl!("{project} could not be kept in this browser: {error}"),
                Change::Versions { .. } => tl!("A version of {project} could not be kept in this browser: {error}"),
                Change::Thread { .. } => tl!("A comment of {project} could not be kept in this browser: {error}"),
                Change::Settings { .. } => tl!("The project settings of {project} could not be kept in this browser: {error}"),
            };
            let mut said = what.replace("{project}", project).replace("{error}", error);
            if !matches!(change, Change::Deleted(_)) {
                said.push(' ');
                said.push_str(tl!("Its changes are not saved."));
            }
            said
        };
        self.view.status = Some((said, true));
    }

    /// What the browser says of the room for its projects: shown on the start page.
    pub fn set_browser_storage(&mut self, storage: BrowserStorage) {
        self.browser_storage = Some(storage);
    }

    /// Puts the open project's folder first in the recent projects.
    pub(crate) fn remember_project(&mut self) {
        if let Some(dir) = self.session.dir() {
            let path = dir.display().to_string();
            self.remember_recent(path);
        }
    }

    /// Puts `path` first in the recent projects, opened now.
    pub(crate) fn remember_recent(&mut self, path: String) {
        self.prefs.recent.retain(|p| *p != path);
        self.prefs.recent.insert(0, path.clone());
        self.prefs.recent.truncate(prefs::RECENT_MAX);
        self.prefs.recent_times.insert(path, now_ms());
        let kept = &self.prefs.recent;
        self.prefs.recent_times.retain(|p, _| kept.contains(p));
        if self.session.library().is_none() {
            self.prefs.live_projects.retain(|p| kept.contains(p));
        }
        self.prefs_changed = true;
    }

    /// Takes `path` out of the recent projects.
    pub(crate) fn forget_recent(&mut self, path: &str) {
        self.prefs.recent.retain(|p| p != path);
        self.prefs.recent_times.remove(path);
        self.prefs.live_projects.remove(path);
        self.prefs_changed = true;
    }

    /// Applies a theme preference.
    pub(crate) fn set_theme(&mut self, ctx: &egui::Context, theme: prefs::ThemePref) {
        self.prefs.theme = theme;
        self.prefs_changed = true;
        self.tokens.scheme = self.wanted_scheme(ctx);
        self.rebuild_tokens();
    }

    /// The theme the window is drawn in: the preference's (the system's may be known only after the
    /// first frames, or change), but the presenter view is dark, for the slides to stand out.
    fn wanted_scheme(&self, ctx: &egui::Context) -> Scheme {
        match self.prefs.theme {
            _ if self.presenter.on_two_screens() => Scheme::Dark,
            prefs::ThemePref::System => Tokens::system_scheme(self.system_theme(ctx)),
            prefs::ThemePref::Light => Scheme::Light,
            prefs::ThemePref::Dark => Scheme::Dark,
        }
    }

    /// Changes the tokens, and egui's look with them, when another theme is wanted.
    fn follow_scheme(&mut self, ctx: &egui::Context) {
        let wanted = self.wanted_scheme(ctx);
        if wanted != self.tokens.scheme {
            self.tokens.scheme = wanted;
            self.rebuild_tokens();
        }
        if self.applied != Some((self.tokens.scheme, self.tokens.accent)) {
            self.tokens.apply(ctx);
            self.applied = Some((self.tokens.scheme, self.tokens.accent));
            ctx.request_repaint();
        }
    }

    /// Makes the tokens again for the theme in use, the accent chosen (`accent.rs`) and the syntax
    /// colours changed (`syntax_colors.rs`).
    pub(crate) fn rebuild_tokens(&mut self) {
        let own = Tokens::for_scheme(self.tokens.scheme);
        self.tokens = self.prefs.syntax_colors.apply(accent::apply(own, &self.prefs.accent, self.desktop_accent));
        self.apply_editor_font();
    }

    /// Chooses where the accent comes from: `desktop`, `texcraft` or a palette colour's name
    /// (`view.accent`).
    pub(crate) fn set_accent(&mut self, source: &str) -> Result<(), String> {
        if !accent::known(source) {
            let names: Vec<&str> = accent::PALETTE.iter().map(|n| n.key).collect();
            return Err(tl!("Give the accent as desktop, texcraft or one of these colours: {names}.").replace("{names}", &names.join(", ")));
        }
        if source == accent::DESKTOP && self.desktop_accent.is_none() {
            return Err(accent::unavailable().to_owned());
        }
        self.prefs.accent = source.to_owned();
        self.prefs_changed = true;
        self.rebuild_tokens();
        Ok(())
    }

    /// Records `id` as `region`'s first focusable control, once a frame. Only the main window's
    /// regions count: F6 does not cross into the PDF's own window.
    pub(crate) fn region(&mut self, region: Region, id: egui::Id) {
        if self.ctx.viewport_id() != egui::ViewportId::ROOT {
            return;
        }
        if !self.view.regions.iter().any(|(r, _)| *r == region) {
            self.view.regions.push((region, id));
        }
    }

    /// Records where `region` is this frame.
    pub(crate) fn region_area(&mut self, region: Region, rect: egui::Rect) {
        if self.ctx.viewport_id() == egui::ViewportId::ROOT {
            self.view.region_areas.push((region, rect));
        }
    }

    /// The region the control `id` is in: the smallest that holds it.
    fn region_of(&self, id: egui::Id) -> Option<Region> {
        let rect = self.ctx.read_response(id)?.rect;
        self.view
            .region_areas
            .iter()
            .filter(|(_, area)| area.contains(rect.center()))
            .min_by(|a, b| a.1.area().total_cmp(&b.1.area()))
            .map(|(r, _)| *r)
    }

    /// Moves the keyboard focus to the next region (or the previous one), and says which.
    pub(crate) fn cycle_region(&mut self, forward: bool) {
        let mut regions = self.view.regions.clone();
        let order = [Region::TopBar, Region::Rail, Region::Side, Region::Editor, Region::Review, Region::Preview];
        regions.sort_by_key(|(r, _)| order.iter().position(|o| o == r));
        if regions.is_empty() {
            return;
        }
        let focused = self.ctx.memory(|m| m.focused());
        let len = regions.len();
        let at = focused.and_then(|f| regions.iter().position(|(_, id)| *id == f));
        // A control inside a region, not its first: F6 goes on from that region, Shift+F6 back
        // to its start.
        let inside = focused.filter(|_| at.is_none()).and_then(|f| self.region_of(f)).and_then(|r| regions.iter().position(|(x, _)| *x == r));
        let next = match (at, inside, forward) {
            (Some(i), _, true) | (None, Some(i), true) => (i + 1) % len,
            (Some(i), _, false) => (i + len - 1) % len,
            (None, Some(i), false) => i,
            (None, None, true) => 0,
            (None, None, false) => len - 1,
        };
        if let Some((region, id)) = regions.get(next).copied() {
            self.ctx.memory_mut(|m| m.request_focus(id));
            self.view.status = Some((region.name().to_owned(), false));
        }
    }

    /// The text's size from the preferences: the source's, and the formatted view's in
    /// proportion to it.
    pub(crate) fn apply_editor_font(&mut self) {
        let size = self.prefs.editor_font_size.clamp(prefs::TEXT_SIZE_MIN, prefs::TEXT_SIZE_MAX);
        self.tokens.code_size = size;
        self.tokens.code_line_height = (size * 1.55).round();
        let scale = size / prefs::TEXT_SIZE_DEFAULT;
        let base = Tokens::dark();
        self.tokens.reading_size = base.reading_size * scale;
        self.tokens.heading_sizes = base.heading_sizes.map(|h| h * scale);
    }

    /// Makes the text `size` points (within the bounds), kept with the preferences: Ctrl with the
    /// mouse wheel over the text, and the text size commands (issue #33).
    pub(crate) fn set_text_size(&mut self, size: f32) {
        self.set_text_size_at(size, None);
    }

    /// [`Self::set_text_size`], the source's text at height `y` of the window staying there; else
    /// the caret's line, when it shows, or the first line.
    pub(crate) fn set_text_size_at(&mut self, size: f32, y: Option<f32>) {
        let size = size.clamp(prefs::TEXT_SIZE_MIN, prefs::TEXT_SIZE_MAX);
        if (size - self.prefs.editor_font_size).abs() > f32::EPSILON {
            self.prefs.editor_font_size = size;
            self.prefs_changed = true;
            let before = self.tokens.code_line_height;
            self.apply_editor_font();
            self.editor.source.hold_while_resized(y, self.tokens.code_line_height / before);
            self.ctx.request_repaint();
        }
    }

    /// How often, in seconds, the window looks at the project's folder for files changed outside
    /// TeXCraft: with the keyboard focus (or a build running), and without (tests look at every
    /// frame).
    pub fn set_outside_checks(&mut self, focused: f64, unfocused: f64) {
        self.outside.every = (focused, unfocused);
    }

    /// The chords that run a command (the user's shortcuts), so that the browser's own action for
    /// them (Ctrl+B: bookmarks) is withheld.
    pub fn command_keys(&self) -> CommandKeys {
        self.keys.command_keys()
    }

    pub fn session(&self) -> &Session {
        &self.session
    }

    /// The browser came back from signing in to GitLab, with the page's query (`code` and
    /// `state`, or `error`): it is finished in the background (`forge.sign_in_return`).
    pub fn forge_sign_in_returned(&mut self, params: Value) {
        forge::returned(self, params);
    }

    /// Another of the browser's tabs changed the sign-ins or tokens kept, or Remember sign-ins in
    /// this browser: they are read again (`accounts.reload`), so this tab shows the same.
    pub fn kept_sign_ins_changed(&mut self) {
        self.run("accounts.reload", json!({}));
        self.ctx.request_repaint();
    }

    /// A link's query (`gitlab=…&client_id=…`, the browser's address or the desktop's argument):
    /// when it proposes a server, a dialog asks before adding it. Whether it proposed one.
    pub fn forge_propose_server(&mut self, query: &str) -> bool {
        forge_server::propose(self, query)
    }

    /// Opens a project's link the page was given (`#repo=…&branch=…`, docs/collaboration.md
    /// §5.3); whether it is being opened (else Import a Project asks to sign in first).
    pub fn open_project_link(&mut self, link: &str) -> bool {
        if self.session.forge_signing_in().is_some() {
            self.waiting_link = Some(link.to_owned());
            return true;
        }
        live::open_given_link(self, link)
    }

    /// Runs an engine command and puts its error, if any, on the status line. A command that
    /// changed the sources (typing's `file.edit`, but also a slide added or moved, a figure or a
    /// table edited) is an edit: the automatic build counts its delay from it.
    pub(crate) fn run(&mut self, id: &str, params: Value) -> Option<Value> {
        let revision = self.session.revision();
        match self.session.execute(id, &params) {
            Ok(v) => {
                // A build already due right away (`Some(0.0)`) stays due.
                if self.session.revision() != revision && self.view.last_edit != Some(0.0) {
                    self.view.last_edit = Some(self.ctx.input(|i| i.time));
                }
                if id == "file.open"
                    && let Some(path) = params["path"].as_str().and_then(|p| ProjectPath::new(p).ok())
                {
                    goto_file::opened(&mut self.recent_files, path);
                }
                editor::say_tab_moved(self, id, &v);
                if matches!(id, "project.save" | "project.save_as") {
                    self.saved(&v);
                }
                Some(v)
            }
            Err(e) => {
                // A commit that needs the user's email asks for it, and runs again (#205).
                if !git_identity::ask(self, &e, Some((id, params)), false) {
                    self.view.status = Some((e, true));
                }
                None
            }
        }
    }

    /// After a save: says which removed files went to the trash, or could not leave the folder.
    pub(crate) fn saved(&mut self, result: &Value) {
        self.autosave.clear_failure();
        self.changed_now();
        if let Some(e) = result["history"]["error"].as_str() {
            // Saved, but its version needs the user's email: asked for, then made.
            git_identity::ask(self, e, Some(("history.version", json!({}))), false);
        }
        let names = |key: &str| -> Vec<String> {
            result["removed"][key].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect()).unwrap_or_default()
        };
        let trashed = names("trashed");
        if let Some(error) = result["removed"]["left"].get(0).and_then(|l| l["error"].as_str()) {
            self.view.status = Some((error.to_owned(), true));
        } else if !trashed.is_empty() {
            self.view.status = Some((tl!("Moved to the trash: {files}.").replace("{files}", &trashed.join(", ")), false));
        }
    }

    /// The open project folder was just saved: the start page's time for it says so. The
    /// preferences are written for it at most every few minutes, not at every save (the browser's
    /// library keeps its own time).
    fn changed_now(&mut self) {
        const WRITE_EVERY_MS: i64 = 10 * 60 * 1000;
        let Some(dir) = self.session.dir().filter(|_| self.session.library().is_none()) else { return };
        let path = dir.display().to_string();
        if !self.prefs.recent.contains(&path) {
            return;
        }
        let now = now_ms();
        if self.prefs.recent_times.insert(path, now).is_none_or(|last| now - last > WRITE_EVERY_MS) {
            self.prefs_changed = true;
        }
    }

    /// Draws one frame into the window's root `ui`. Called by the desktop and web shells from
    /// `eframe::App::ui`.
    pub fn frame(&mut self, ui: &mut egui::Ui) {
        // An Escape or a paste the craft-ui runtime took as the window's (nothing had the
        // keyboard) is TeXCraft's, as before it hosted the runtime.
        host::give_back_window_keys(ui.ctx(), self.keys.dialog.is_some() || dialogs::asks_in_framework(self, ui.ctx()));
        self.follow_button_layout(&ui.ctx().clone());
        self.draw(ui);
        // After the frame, so the system's menus show what it changed.
        self.sync_system_menu();
        let ctx = ui.ctx().clone();
        window::after_frame(self, &ctx);
        let wanted = self.framework_look();
        host::after_pass(&ctx, wanted);
    }

    fn draw(&mut self, ui: &mut egui::Ui) {
        let ctx = &ui.ctx().clone();
        self.ctx = ctx.clone();
        // The project's hidden kinds of build message, read again when another project opened.
        self.session.refresh_hidden();
        // The start page shown over a project offers the way back to it.
        self.start_page.over_project |= !self.start;
        // A dialog to give the keyboard to, or a menu opened from the keyboard last frame: Tab's
        // move, before anything is drawn, gives it to the dialog's first control, or from the
        // menu's button to its first entry, drawn right after it.
        let menu_entered = ctx.data_mut(|d| d.remove_temp::<bool>(egui::Id::unique(widgets::MENU_ENTER))).unwrap_or(false);
        if std::mem::take(&mut self.view.focus_into_modal) || menu_entered {
            ctx.memory_mut(|m| m.move_focus(egui::FocusDirection::Next));
        }
        if !self.fonts_ready {
            fonts::install(ctx);
            icons::install(ctx);
            self.fonts_ready = true;
        }
        if self.applied.is_none() {
            let theme = self.prefs.theme;
            self.set_theme(ctx, theme);
            self.prefs_changed = false;
        }
        self.follow_scheme(ctx);
        self.poll_gallery();
        match self.session.poll_export() {
            Some(Ok(done)) => ui_cmd::export_done(self, &done),
            Some(Err(e)) => self.view.status = Some((e, true)),
            None => {}
        }
        forge::poll(self, ctx);
        // Before autosave: a change outside is taken in before the session writes the files.
        outside::tick(self, ctx);
        autosave::tick(self, ctx);
        ai::poll(self, ctx);
        live::tick(self, ctx);
        updates::tick(self, ctx);
        if self.session.exporting() {
            // Look again until it ends.
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        let mut thumbnail = false;
        if let Some(outcome) = self.session.poll() {
            thumbnail = outcome.pdf.is_some();
            let job = outcome.job;
            // The build's result replaces any earlier message in the status bar.
            self.view.status = None;
            save_pdf::built(self, job);
        }
        if let Some(lack) = self.session.take_package_question() {
            self.package_question = Some(lack);
        }
        if self.view.dialog.is_none()
            && let Some(lack) = self.package_question.take()
        {
            missing_packages::ask(self, lack);
        }
        self.view.progress = self.session.progress();
        self.view.draft = self.session.draft_pdf().cloned();
        self.auto_compile(ctx);
        self.warm_up_when_idle(ctx);
        // While a shortcut is being chosen, the keys pressed are for the Keyboard Shortcuts
        // dialog only: none of them runs a command, Vim's or the window's (#160).
        let choosing = self.choosing_shortcuts();
        // Vim's own Ctrl keys go to the editor before the window's shortcuts see them.
        if !choosing {
            editor::claim_keys(self, ctx);
            conflicts::claim_keys(self, ctx);
            if self.alt.tapped(ctx) {
                ui_cmd::run(self, "view.menu_bar");
            }
        }
        self.system_menu_clicks(ctx);
        // Ctrl+F in Settings is its search, not the editor's.
        settings::claim_keys(self, ctx);
        for key in if choosing { Vec::new() } else { self.keys.dispatch(ctx) } {
            // A command with parameters (a snippet's shortcut) comes as `id {json}`.
            match craft_keymap::CommandRef::parse_key(&key) {
                Some(c) if !c.params.is_null() => ui_cmd::run_with(self, &c.id, &c.params),
                _ => ui_cmd::run(self, &key),
            }
        }
        snippets::take_paste(self, ctx);
        snippets::keep(self);
        fields::deliver(self, ctx);
        self.escape_focus_mode(ctx);
        start::escape(self, ctx);
        presenter::follow(self, ctx);
        self.follow_scheme(ctx);
        // Presentation mode: the PDF's page takes the whole window, or with a second screen that
        // one, and this window is the presenter's.
        if self.pdf.presenting().is_some() {
            if self.presenter.on_two_screens() {
                presenter::show(self, ui);
            } else {
                preview::present(self, ui);
            }
            dialogs::show(self, ctx);
            self.modal_focus(ctx);
            return;
        }
        if thumbnail {
            self.update_thumbnail();
        }
        let decorated = !self.own_frame();
        if self.desktop_window && self.decorations != Some(decorated) {
            self.decorations = Some(decorated);
            ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(decorated));
        }
        self.dropped_files(ctx);
        self.view.regions.clear();
        self.view.region_areas.clear();
        self.view.rail_active = None;
        self.narrow_check(ctx);
        // In focus mode the menu bar shows only while the keyboard is in it (F10, Alt).
        let focus_mode = self.view.focus_mode && !self.start;
        if !focus_mode || self.view.menu_nav.is_some() {
            top_bar::show(self, ui);
        }
        let status = status::reserve(self, ui);
        if self.start {
            start::show(self, ui);
            status::show(self, ui, status);
            gallery::show(self, ctx);
            dialogs::show(self, ctx);
            self.modal_focus(ctx);
            window::edges(self, ctx);
            fields::track(self, ctx);
            return;
        }
        if !focus_mode {
            rail::show(self, ui);
            if self.view.side.is_some() && !self.view.narrow {
                side::show(self, ui);
            }
        }
        self.panes(ui);
        status::show(self, ui, status);
        if self.view.narrow && !focus_mode {
            side::drawer(self, ctx);
        }
        // A narrow window shows one pane: a line to go to is shown in the source.
        if self.view.narrow && self.view.goto.is_some() {
            self.view.pane = Pane::Source;
        }
        if self.view.pdf_window {
            preview::window(self, ctx);
        }
        gallery::show(self, ctx);
        dialogs::show(self, ctx);
        self.modal_focus(ctx);
        inert_behind_modal(ctx, ui.unique_id());
        window::edges(self, ctx);
        if self.session.is_building() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        self.view.focused_last = ctx.memory(egui::Memory::focused);
        fields::track(self, ctx);
    }

    /// A dialog takes the keyboard once it is drawn, if it did not take it itself, and gives it
    /// back to the control that had it when it closes (standards/accessibility.md, rule 1).
    fn modal_focus(&mut self, ctx: &egui::Context) {
        let open = self.view.dialog.is_some() || self.gallery.open;
        match (self.view.modal_was_open, open) {
            (false, true) => {
                self.view.focus_fallback = ctx.data(|d| d.get_temp::<egui::Id>(egui::Id::unique(widgets::MENU_OWNER)));
                self.view.focus_before_modal = self.view.focused_last.or(self.view.focus_fallback);
                self.view.modal_frames = 0;
            }
            // The frame after: egui still keeps the keyboard in the dialog's layer this frame.
            (true, false) => {
                self.view.focus_restore = self.view.focus_before_modal.take();
                ctx.request_repaint();
            }
            (false, false) => {
                // A menu's entry that opened the dialog is gone: the menu's button, then.
                if let Some(id) = self.view.focus_restore.take() {
                    let id = if ctx.read_response(id).is_some() { Some(id) } else { self.view.focus_fallback.take() };
                    if let Some(id) = id {
                        ctx.memory_mut(|m| m.request_focus(id));
                    }
                }
            }
            _ => {}
        }
        self.view.modal_was_open = open;
        if !open || self.view.modal_frames > 2 {
            return;
        }
        self.view.modal_frames += 1;
        // The dialog has been drawn once: if nothing in it has the keyboard, its first control
        // takes it next frame (as Tab gives it to the first control of the top layer).
        let focused = ctx.memory(egui::Memory::focused);
        if self.view.modal_frames == 2 && (focused.is_none() || focused == self.view.focus_before_modal) {
            self.view.focus_into_modal = true;
        }
        ctx.request_repaint();
    }

    /// Focus mode: Escape leaves it when nothing had the keyboard (in the standard bindings, the
    /// first Escape leaves the editor, the second focus mode) and nothing else is open to close.
    /// Whether the Keyboard Shortcuts dialog is open: the keys pressed then are for it, and run no
    /// command (#160).
    pub(crate) fn choosing_shortcuts(&self) -> bool {
        matches!(self.view.dialog, Some(dialogs::Dialog::Shortcuts)) || self.keys.dialog.is_some()
    }

    fn escape_focus_mode(&mut self, ctx: &egui::Context) {
        if !self.view.focus_mode
            || self.start
            || self.view.dialog.is_some()
            || self.view.menu_nav.is_some()
            || self.view.focused_last.is_some()
            || self.pdf.presenting().is_some()
        {
            return;
        }
        if egui::Popup::is_any_open(ctx) {
            return;
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            ui_cmd::run(self, "view.focus_mode");
        }
    }

    /// Notes whether the window is narrow this frame. Becoming narrow hides the side panel (it
    /// opens as a drawer from the rail); widening again shows the one there was.
    fn narrow_check(&mut self, ctx: &egui::Context) {
        let narrow = ctx.content_rect().width() < self.tokens.narrow_width;
        if self.view.narrow_last != Some(narrow) {
            self.view.drawer = None;
            if narrow {
                self.view.side_wide = self.view.side.take();
            } else if self.view.side.is_none() {
                self.view.side = self.view.side_wide.take();
            }
            self.view.narrow_last = Some(narrow);
        }
        self.view.narrow = narrow;
    }

    fn panes(&mut self, ui: &mut egui::Ui) {
        let t = self.tokens;
        let frame = egui::Frame::new().fill(t.frame);
        if self.view.narrow && !self.view.pdf_window {
            panes::tabs(self, ui);
            match self.view.pane {
                Pane::Source => {
                    let editor = egui::CentralPanel::default().frame(egui::Frame::new()).show(ui, |ui| editor::show(self, ui));
                    self.region_area(Region::Editor, editor.response.rect);
                }
                Pane::Pdf => {
                    let preview = egui::CentralPanel::default().frame(frame).show(ui, |ui| preview::show(self, ui));
                    self.region_area(Region::Preview, preview.response.rect);
                }
            }
            return;
        }
        let layout = if self.view.pdf_window { Layout::EditorOnly } else { self.view.layout };
        match layout {
            // The editor's pane first, so the keyboard reaches it before the PDF's, as it reads.
            Layout::Split => {
                let width = ui.available_width();
                let editor = egui::Panel::left("editor-pane")
                    .resizable(true)
                    .default_size(width * 0.5)
                    .min_size(280.0)
                    .max_size((width - 280.0).max(280.0))
                    .frame(egui::Frame::new())
                    .show(ui, |ui| editor::show(self, ui));
                widgets::name_splitter(ui, "editor-pane", tl!("Resize the editor and the PDF"));
                self.region_area(Region::Editor, editor.response.rect);
                let preview = egui::CentralPanel::default().frame(frame).show(ui, |ui| preview::show(self, ui));
                self.region_area(Region::Preview, preview.response.rect);
            }
            Layout::EditorOnly => {
                let editor = egui::CentralPanel::default().frame(egui::Frame::new()).show(ui, |ui| editor::show(self, ui));
                self.region_area(Region::Editor, editor.response.rect);
            }
            Layout::PreviewOnly => {
                let preview = egui::CentralPanel::default().frame(frame).show(ui, |ui| preview::show(self, ui));
                self.region_area(Region::Preview, preview.response.rect);
            }
        }
    }

    /// The browser's warm-up, its second step once the editor is idle (no build, no edit for a
    /// while: [`texcraft_engine::warm_up::second_step_due`]); checked again each second until it
    /// ended, since an idle editor draws no frames.
    fn warm_up_when_idle(&mut self, ctx: &egui::Context) {
        #[cfg(target_arch = "wasm32")]
        {
            let now = ctx.input(|i| i.time);
            let edited = self.view.last_edit.map(|t| now - t);
            if self.session.warm_up_when_idle(edited) {
                ctx.request_repaint_after(std::time::Duration::from_secs(1));
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        let _ = ctx;
    }

    fn auto_compile(&mut self, ctx: &egui::Context) {
        let Some(edited) = self.view.last_edit else { return };
        if self.start {
            return;
        }
        if !self.session.settings.auto_compile || self.session.is_building() || !self.session.is_stale() {
            return;
        }
        let delay = self.session.settings.auto_compile_delay_ms as f64 / 1000.0;
        let now = ctx.input(|i| i.time);
        if now - edited >= delay {
            self.view.last_edit = None;
            self.run("build.compile", json!({}));
        } else {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(delay - (now - edited)));
        }
    }
}

/// While a modal dialog is open, what is behind it is hidden from screen readers as well: egui
/// keeps the pointer and the keyboard in the dialog's layer, but its accessibility tree still holds
/// every layer. The window's own `Ui` (`root`) and each layer under the dialog are hidden, with
/// what they hold; the dialog says it is modal. Menus and tooltips over it stay.
fn inert_behind_modal(ctx: &egui::Context, root: egui::Id) {
    let Some(modal) = ctx.memory(egui::Memory::top_modal_layer) else { return };
    // Closed this frame: nothing is behind it any more.
    if !ctx.has_accesskit_node(modal.id) {
        return;
    }
    let _ = ctx.accesskit_node_builder(modal.id, |node| node.set_modal());
    let behind: Vec<egui::Id> = ctx.memory(|m| m.layer_ids().filter(|l| !m.is_above_modal_layer(*l)).map(|l| l.id).collect());
    for id in std::iter::once(root).chain(behind) {
        if id != modal.id && ctx.has_accesskit_node(id) {
            let _ = ctx.accesskit_node_builder(id, |node| node.set_hidden());
        }
    }
}

/// What `project.open` left in the folder because it is too large to load, in words with each
/// file's size (issue #28); none when it loaded everything.
fn not_loaded_words(opened: &Value) -> Option<String> {
    let files: Vec<String> = opened["not_loaded"]
        .as_array()?
        .iter()
        .filter_map(|f| Some(format!("{} ({})", f["path"].as_str()?, i18n::file_size(f["bytes"].as_u64()?))))
        .collect();
    let limit = i18n::file_size(texcraft_engine::project::MAX_FILE_BYTES as u64);
    let template = match files.len() {
        0 => return None,
        1 => tl!("{files} was not loaded: a file larger than {limit} stays in the folder, unchanged, and is not part of the build."),
        _ => tl!("These files were not loaded: {files}. Files larger than {limit} stay in the folder, unchanged, and are not part of the build."),
    };
    Some(i18n::fill(template, &[("files", &files.join(", ")), ("limit", &limit)]))
}

/// Now, in milliseconds since 1970 (UTC).
pub(crate) fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}
