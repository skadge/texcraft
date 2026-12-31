//! Commands that change only the view (layout, panels, theme), and the menu entries that run
//! engine commands needing input first. Menus are built from [`MENUS`] and the engine registry,
//! so every entry has a command id the control channel can run too (docs/ROADMAP.md).

use serde_json::json;

use crate::dialogs::{Dialog, Next, Prompt};
use crate::picks::Pick;
use crate::prefs::ThemePref;
use crate::theme::Scheme;
use crate::{App, Layout, Side};

pub struct UiCommand {
    pub id: &'static str,
    pub label: &'static str,
    /// Where the command belongs, as the Keyboard Shortcuts list groups it; where the menus put
    /// it is [`MENU_BAR`]'s.
    pub menu: &'static str,
    pub shortcut: Option<&'static str>,
}

const fn ui(id: &'static str, label: &'static str, menu: &'static str, shortcut: Option<&'static str>) -> UiCommand {
    UiCommand { id, label, menu, shortcut }
}

/// Shortcuts that come first on Windows and Linux, where they are the usual ones, before the
/// command's own (which stays a second shortcut there, and the only one on a Mac, where ⌘H hides
/// the app) (#89).
pub const FIRST_OFF_MAC: &[(&str, &str)] = &[("edit.replace", "Ctrl+H")];

/// Second shortcuts, after the command's own: the keys of Overleaf's editor where ours differ, so
/// that hands used to them find their commands (docs/ui-parity.md), and keys a command had before. `true`: on Windows and Linux
/// only, where the key is the usual one.
pub const ALSO: &[(&str, &str, bool)] = &[
    ("edit.redo", "Ctrl+Y", true),
    ("edit.goto_line", "Cmd+Shift+L", false),
    ("edit.suggest_mode", "Cmd+Shift+A", false),
    ("edit.comment", "Cmd+Shift+C", false),
    ("view.side.review", "Cmd+J", false),
    // Focus Mode's key before it took Overleaf's.
    ("view.focus_mode", "Cmd+Shift+Enter", false),
];

/// View commands.
pub const UI_COMMANDS: &[UiCommand] = &[
    ui("edit.undo", "Undo", "Edit", Some("Cmd+Z")),
    ui("edit.redo", "Redo", "Edit", Some("Cmd+Shift+Z")),
    // The clipboard chords run in the text itself; these are their menu entries.
    ui("edit.cut", "Cut", "Edit", Some("Cmd+X")),
    ui("edit.copy", "Copy", "Edit", Some("Cmd+C")),
    ui("edit.paste", "Paste", "Edit", Some("Cmd+V")),
    ui("edit.select_all", "Select All", "Edit", Some("Cmd+A")),
    ui("edit.find", "Find", "Edit", Some("Cmd+F")),
    ui("edit.replace", "Replace", "Edit", Some("Cmd+Alt+F")),
    ui("edit.goto_line", "Go to Line…", "Edit", Some("Cmd+Alt+G")),
    ui("view.go_to_file", "Go to File…", "Edit", Some("Cmd+P")),
    ui("view.find_in_project", "Find in Project", "Edit", Some("Cmd+Shift+F")),
    // The side panel's Search with its Replace row shown (#88).
    ui("view.replace_in_project", "Replace in Project", "Edit", Some("Cmd+Shift+H")),
    // The caret's line, or `{"path": "chapters/one.tex", "line": 3}`: that place, its file not opened.
    ui("view.show_in_pdf", "Show in PDF", "Edit", Some("Cmd+Alt+J")),
    // From the formatted view: the source, with the caret and selection where they were.
    ui("view.show_in_source", "Show in Source", "Edit", None),
    // A line of a version's changes in History, shown in the editor (#200); `{"line"}`, and
    // `{"commit", "path"}` for another comparison than the one open (`history::show_line`).
    ui("history.show_line", "Show Changed Line in Editor", "Edit", None),
    ui("edit.quick_fix", "Quick Fix", "Edit", Some("Cmd+.")),
    ui("edit.spelling.next", "Next Spelling or Grammar Problem", "Edit", Some("F7")),
    // Sends the selection, or the paragraph at the caret, to the connected model; the problems it
    // finds are underlined as grammar problems.
    ui("edit.ai_grammar", "Check Grammar with AI", "Edit", None),
    ui("edit.fold", "Fold", "Edit", Some("Cmd+Shift+[")),
    ui("edit.unfold", "Unfold", "Edit", Some("Cmd+Shift+]")),
    ui("edit.fold_all", "Fold All", "Edit", Some("Cmd+Alt+Shift+[")),
    ui("edit.unfold_all", "Unfold All", "Edit", Some("Cmd+Alt+Shift+]")),
    // `%` before the selected lines, and taken away (#87). Cmd+D adds the next occurrence.
    ui("edit.comment_lines", "Comment Out Lines", "Edit", None),
    ui("edit.uncomment_lines", "Uncomment Lines", "Edit", None),
    ui("edit.toggle_line_comment", "Toggle Line Comment", "Edit", Some("Cmd+/")),
    ui("edit.delete_line", "Delete Line", "Edit", Some("Cmd+Shift+K")),
    // One level of indentation, as Tab and Shift+Tab on selected lines (#122), an advanced tool.
    ui("edit.indent_lines", "Indent Lines", "Edit", None),
    ui("edit.unindent_lines", "Unindent Lines", "Edit", None),
    // Lines joined and broken again at Settings › Editor › Reflow width (#123), an advanced tool.
    ui("edit.reflow", "Reflow Paragraph", "Edit", Some("Alt+Q")),
    // Change Case (#124), an advanced tool: the selection's letters, its markup unchanged.
    ui("edit.case.upper", "UPPERCASE", "Edit", Some("Cmd+U")),
    ui("edit.case.lower", "lowercase", "Edit", Some("Cmd+Shift+U")),
    ui("edit.case.title", "Capitalize Each Word", "Edit", None),
    ui("edit.case.sentence", "Sentence case", "Edit", None),
    ui("edit.comment", "Comment", "Insert", Some("Cmd+Alt+M")),
    ui("edit.next_comment", "Next Comment", "Edit", Some("F8")),
    ui("edit.previous_comment", "Previous Comment", "Edit", Some("Shift+F8")),
    // A comment on the PDF (issue #186), written in the Review panel: `{page, x, y, width?,
    // height?}` (page from 1, PDF points from its top left) gives the place; without them, the
    // text selected on the current page, or its middle. Comment (Cmd+Alt+M) does it too while a
    // page has the keyboard, and the page's menu has Add Comment Here.
    ui("view.comment_on_pdf", "Comment on the PDF", "Edit", None),
    // The PDF's find bar (#231), which Find opens too while the PDF has the keyboard; `{pattern,
    // regex?, case?, word?}` says what to find. `pdf.find` lists the matches, without the window.
    ui("view.find_in_pdf", "Find in the PDF", "Edit", None),
    ui("view.find_in_pdf.next", "Next Match in the PDF", "Edit", None),
    ui("view.find_in_pdf.previous", "Previous Match in the PDF", "Edit", None),
    ui("edit.suggest_mode", "Suggest Changes", "Edit", Some("Cmd+Shift+E")),
    ui("edit.accept_all", "Accept All Suggestions", "Edit", None),
    // Sends the section at the caret to the connected model; its remarks arrive as comments.
    ui("edit.ai_review", "Review This Section with AI", "Edit", None),
    ui("edit.reject_all", "Reject All Suggestions", "Edit", None),
    // Files in conflict (docs/design/conflicts.md): the conflict view and its moves; choosing in
    // a passage is `conflict.resolve`.
    ui("conflict.open", "Choose Passage by Passage", "Edit", None),
    ui("conflict.next", "Next Conflict", "Edit", Some("F9")),
    ui("conflict.previous", "Previous Conflict", "Edit", Some("Shift+F9")),
    ui("conflict.keep_all_mine", "Keep All Mine", "Edit", Some("Cmd+Alt+Shift+M")),
    ui("conflict.take_all_theirs", "Take All Theirs", "Edit", Some("Cmd+Alt+Shift+T")),
    ui("conflict.close", "Back to the Text", "Edit", None),
    ui("app.settings", "Settings…", "Edit", Some("Cmd+,")),
    // The one name comments and live sessions carry (#108): `{"name": "Ada"}` sets it; without
    // one, Settings › General, where it is typed. `ui.inspect` says it (`name`).
    ui("app.name", "Your Name…", "Edit", None),
    // The open project's own settings, kept with this copy in .retex/texcraft-project.toml (#206).
    ui("view.project_settings", "Project Settings…", "File", None),
    // Asks whether the project's documents may run programs (#195); only its answer allows it.
    ui("view.allow_programs", "Allow Programs…", "File", None),
    // Settings › Accounts' Add a Connection… (`{"kind": "gitlab"}` at that card's page).
    ui("app.add_connection", "Add a Connection…", "Edit", None),
    // Every command in a searchable list (`commands.rs`): what the menus leave out is there.
    ui("view.commands", "All Commands…", "Edit", Some("Cmd+Shift+P")),
    // `{"how": "shorter"}`, or `{"how": "translate", "language": "French"}`: the Edit menu's and
    // the text's context menu's Rewrite with AI submenu, whose entries carry these parameters.
    ui("edit.rewrite", "Rewrite with AI", "Rewrite with AI", None),
    // Opens a field for how to change the selection, in the user's words ("flesh out these
    // bullet points"); the change arrives as a suggestion, as a rewrite does.
    ui("edit.instruct", "Ask AI to Change This…", "Rewrite with AI", None),
    // The AI Chat panel with the selection attached, the keyboard in its message: the text's
    // context menu's entry on a selection.
    ui("edit.ai_edit", "Edit with AI…", "Edit", None),
    // Insert holds what the editor's toolbar does, for the keyboard and when the toolbar is narrow.
    // The paragraph styles: body text, and Heading 1 to 3 as the document's sectioning levels
    // (`\chapter`, `\section`, `\subsection` in a class with chapters).
    ui("edit.body", "Body Text", "Format", Some("Cmd+Alt+0")),
    ui("edit.heading_1", "Heading 1", "Format", Some("Cmd+Alt+1")),
    ui("edit.heading_2", "Heading 2", "Format", Some("Cmd+Alt+2")),
    ui("edit.heading_3", "Heading 3", "Format", Some("Cmd+Alt+3")),
    ui("edit.part", "Part", "Format", None),
    ui("edit.chapter", "Chapter", "Format", None),
    ui("edit.section", "Section", "Format", None),
    ui("edit.subsection", "Subsection", "Format", None),
    ui("edit.subsubsection", "Subsubsection", "Format", None),
    ui("edit.paragraph", "Paragraph Heading", "Format", None),
    ui("edit.subparagraph", "Subparagraph Heading", "Format", None),
    ui("edit.bold", "Bold", "Format", Some("Cmd+B")),
    ui("edit.italic", "Italic", "Format", Some("Cmd+I")),
    ui("edit.code", "Code", "Format", Some("Cmd+Alt+C")),
    ui("edit.small_caps", "Small Caps", "Format", None),
    ui("edit.slanted", "Slanted", "Format", None),
    ui("edit.superscript", "Superscript", "Format", None),
    ui("edit.subscript", "Subscript", "Format", None),
    ui("edit.figure", "Figure", "Insert", None),
    // Insert › Environments (#127), advanced tools: the selection wrapped in an environment, or an
    // empty one inserted.
    ui("edit.env.flushleft", "Left", "Insert", None),
    ui("edit.env.flushright", "Right", "Insert", None),
    ui("edit.env.center", "Centered", "Insert", None),
    ui("edit.env.quote", "Short Quotation", "Insert", None),
    ui("edit.env.quotation", "Long Quotation", "Insert", None),
    ui("edit.env.figure", "Figure Environment", "Insert", None),
    ui("edit.env.table", "Table Environment", "Insert", None),
    ui("edit.env.description", "Description List", "Format", None),
    ui("edit.env.verse", "Verse", "Insert", None),
    ui("edit.env.tabular", "Tabular", "Insert", None),
    ui("edit.env.verbatim", "Verbatim", "Insert", None),
    // The figure holding the caret, in the formatted view, over the block before it or under the
    // block after it (#149); its card's frame is dragged for the same.
    ui("edit.move_figure_up", "Move Figure Up", "Insert", None),
    ui("edit.move_figure_down", "Move Figure Down", "Insert", None),
    ui("edit.table", "Table", "Insert", None),
    ui("edit.math_inline", "Inline Formula", "Insert", Some("Cmd+Alt+E")),
    ui("edit.math_display", "Displayed Formula", "Insert", None),
    ui("edit.equation", "Numbered Equation", "Insert", None),
    ui("edit.symbols", "Symbols…", "Insert", None),
    // The user's snippets (docs/design/snippets.md); each one is `snippet.insert` with its id.
    ui("snippet.new_from_selection", "New Snippet from Selection…", "Insert", None),
    ui("snippet.manage", "Manage Snippets…", "Insert", None),
    // A presentation's slides (beamer frames), in either view: after the slide at the caret, or
    // the slide itself moved over the block before or after it (a slide, a section's heading).
    ui("edit.new_slide", "New Slide", "Insert", None),
    ui("edit.move_slide_up", "Move Slide Up", "Insert", Some("Alt+Up")),
    ui("edit.move_slide_down", "Move Slide Down", "Insert", Some("Alt+Down")),
    // Left out of the presentation (`\begin{frame}<0>`) or put back; `{hidden}` sets it, without
    // it the slide's state is toggled.
    ui("edit.hide_slide", "Hide Slide", "Insert", None),
    // A presentation's slides as a grid of small frames, to reorder them; `{on}` sets it.
    ui("view.slide_overview", "Slide Overview", "View", Some("Cmd+Alt+O")),
    // In the formatted view these ask for what they insert (a picker of the project's labels and
    // bibliography entries, a field); `{key}`, `{url, text?}`, `{text}` give it.
    ui("edit.ref", "Cross-Reference", "Insert", Some("Cmd+Alt+R")),
    ui("edit.cite", "Citation", "Insert", Some("Cmd+Alt+B")),
    ui("edit.link", "Link", "Insert", Some("Cmd+K")),
    ui("edit.footnote", "Footnote", "Insert", Some("Cmd+Alt+N")),
    ui("edit.itemize", "Bulleted List", "Format", Some("Cmd+Alt+8")),
    ui("edit.enumerate", "Numbered List", "Format", Some("Cmd+Alt+7")),
    ui("edit.indent", "Indent Item", "Format", Some("Cmd+]")),
    ui("edit.outdent", "Outdent Item", "Format", Some("Cmd+[")),
    // The connected model writes LaTeX (a table, an equation, a TikZ diagram, a figure) or a
    // BibTeX entry; it goes in as a suggested change.
    ui("edit.ai_make", "Make with AI…", "Insert", None),
    ui("edit.ai_reference", "Add a Reference with AI…", "Insert", None),
    // Not in the menu bar: each has its button in the window (the layout switch, the rail, the
    // PDF pane's toolbar, the app mark), and its shortcut and command for the keyboard and agents.
    ui("view.layout.split", "Editor and PDF", "View", None),
    ui("view.layout.editor", "Editor Only", "View", None),
    ui("view.layout.preview", "PDF Only", "View", None),
    // A narrow window's tabs (a phone); in a wide one, the layout shows that pane too.
    ui("view.pane.source", "Show the Source", "View", None),
    ui("view.pane.pdf", "Show the PDF", "View", None),
    ui("view.side.files", "Project Files", "View", None),
    ui("view.side.outline", "Outline", "View", None),
    ui("view.side.review", "Review", "View", None),
    ui("view.side.search", "Search", "View", None),
    ui("view.side.history", "History", "View", None),
    ui("view.side.ask", "AI Chat", "View", None),
    ui("view.side.live", "Live Session", "View", None),
    ui("project.share", "Share the Project…", "File", None),
    ui("view.side.hide", "Hide Side Panel", "View", None),
    // The outline's sections, folded to their first level or unfolded, in the outline shown;
    // the folds are kept per document for the session.
    // Every folder of the file tree folded, or open (#81).
    ui("files.collapse_all", "Collapse All Folders", "View", None),
    ui("files.expand_all", "Expand All Folders", "View", None),
    // The matches of every file found by Search, folded or shown (#226).
    ui("search.collapse_all", "Collapse All Results", "View", None),
    ui("search.expand_all", "Expand All Results", "View", None),
    ui("outline.collapse_all", "Collapse All", "View", None),
    ui("outline.expand_all", "Expand All", "View", None),
    ui("view.comments", "Show or Hide the Comments Beside the Text", "View", None),
    ui("view.review_list", "Comments in All Files", "View", None),
    ui("view.breadcrumbs", "Show Breadcrumbs", "View", None),
    ui("view.file_map", "Show File Map", "View", None),
    ui("view.formula_preview", "Show Formula Preview", "View", None),
    ui("view.hide_commands", "Hide Commands", "View", None),
    // How wide the formatted view's text is (#188): a short line, one that grows with the pane
    // (the default), a long one, or the pane's width. Settings › Editor has the same choice.
    ui("view.text_width.narrow", "Narrow Text", "View", None),
    ui("view.text_width.automatic", "Automatic Text Width", "View", None),
    ui("view.text_width.wide", "Wide Text", "View", None),
    ui("view.text_width.full", "Text as Wide as the Pane", "View", None),
    ui("view.logs", "Build Log", "View", None),
    // The editor toolbar's buttons (#128), an advanced tool: Customize Toolbar… opens their
    // dialog; `view.toolbar.set {view: "source" | "formatted", items: [id, …]}` sets one toolbar's
    // buttons in order (a command's id, `separator`, or a menu: `toolbar.heading`,
    // `toolbar.paragraph_style`, `toolbar.formula`, `toolbar.references`), and reset puts back
    // the default, of `{view}` or both.
    ui("view.toolbar.customize", "Customize Toolbar…", "View", None),
    ui("view.toolbar.set", "Set the Toolbar's Buttons", "View", None),
    ui("view.toolbar.reset", "Reset the Toolbar", "View", None),
    // The build log's output files: `{"output": "pdf"}` (`build.outputs` lists them). Desktop only,
    // once the file is saved: the build keeps its files in memory.
    ui("view.show_output", "Show Build Output in Folder", "View", None),
    // The system's own terminal, a window for the person (#234): in the project's folder, or
    // `{"path": "chapters"}` in that folder of it, or a file's. It takes no command to run there.
    ui("view.open_terminal", "Open Terminal in Project Folder", "File", None),
    // Every check of the last print or accessible build (`pdf.checks`), by category; Run Checks
    // builds that PDF again.
    ui("view.checks", "Pre-flight Checks…", "File", None),
    // The document's words, headings, floats and formulas, and the selection's (`project.word_count`).
    ui("view.word_count", "Word Count…", "File", None),
    // Desktop only; closing the window, or choosing a layout, puts the PDF back.
    ui("view.pdf_window", "PDF in Its Own Window", "View", None),
    // The text's size, in the source and the formatted view (Ctrl with the mouse wheel over the
    // text does it too); kept with the preferences. Ctrl+0, Ctrl+= and Ctrl+- zoom the PDF.
    ui("view.text_larger", "Larger Text", "View", None),
    ui("view.text_smaller", "Smaller Text", "View", None),
    ui("view.text_default", "Default Text Size", "View", None),
    ui("view.zoom_in", "Zoom In", "View", Some("Cmd+=")),
    ui("view.zoom_out", "Zoom Out", "View", Some("Cmd+-")),
    ui("view.fit_width", "Fit Width", "View", None),
    ui("view.fit_page", "Fit Page", "View", None),
    ui("view.actual_size", "Actual Size", "View", Some("Cmd+0")),
    // How the PDF's pages go (issue #131): one across at any zoom; facing pairs as in a printed
    // book, the first page alone on the right; facing pairs from page 1, the even pages on the
    // right; or as many across as fit, the fits making room for three. And the pages' miniatures
    // beside them, which switch on and off, or `{"on": true}` sets them. Each is kept apart for
    // the PDF beside the editor and in its own window (which starts with the miniatures and the
    // overview). The PDF pane's Page Layout menu has them.
    ui("view.pages.single", "Single Page", "View", None),
    ui("view.pages.facing", "Facing Pages", "View", None),
    ui("view.pages.facing_even_right", "Facing Pages, Even on the Right", "View", None),
    ui("view.pages.overview", "Page Overview", "View", None),
    ui("view.thumbnails", "Page Thumbnails", "View", None),
    ui("view.continuous", "Continuous Pages", "View", None),
    // `{"percent": 200}`: the zoom menu's fixed zooms, and any other from 25 to 10000 %.
    ui("view.zoom", "Zoom To", "View", None),
    ui("view.present", "Present the PDF", "View", Some("F5")),
    ui("view.present_start", "Present from the Start", "View", Some("Shift+F5")),
    // In presentation mode the arrows, Space, Page Up and Page Down, and Escape run these.
    ui("view.present.next", "Next Page", "View", None),
    ui("view.present.previous", "Previous Page", "View", None),
    ui("view.present.end", "Leave Presentation", "View", None),
    // With two screens, the slides on one and the presenter view on the other (issue #76):
    // switched, or set by `{"on": true}`. While presenting: the time paused or resumed (`{"on":
    // true}` pauses), or counted from now; the two screens exchanged, or the slides on the screen
    // `{"slides": 2}` (`ui.inspect` lists them, in `presentation`).
    ui("view.presenter_view", "Presenter View", "View", None),
    ui("view.present.pause_timer", "Pause or Resume the Presentation Timer", "View", None),
    ui("view.present.reset_timer", "Reset the Presentation Timer", "View", None),
    ui("view.present.swap_screens", "Swap the Slides' and the Presenter's Screens", "View", None),
    // The videos of the slide presented (issue #246; `ui.inspect` lists them, in `presentation`):
    // `{"video": 2}` is the second, without it all of them are meant. Played or paused (`{"on": true}`
    // plays); moved to `{"seconds": 12.5}`, or `{"by": -5}` from where it is; the sound of all of
    // them off or on (`{"on": true}` is off).
    ui("view.present.video_play", "Play or Pause the Slide's Video", "View", None),
    ui("view.present.video_seek", "Go to a Time in the Slide's Video", "View", None),
    ui("view.present.video_mute", "Mute or Unmute the Slides' Videos", "View", None),
    // Every slide in the presenter view, to go to one: switched, or set by `{"on": true}`. Without it,
    // to the slide `{"slide": 7}`, or the page `{"page": 19}` of the presentation.
    ui("view.present.overview", "Overview of the Slides", "View", None),
    ui("view.present.go_to", "Go to a Slide", "View", None),
    // The laser pointer in the place of the mouse on the slide: switched, or set by `{"on": true}`;
    // `{"x": 0.5, "y": 0.2}` puts it there, from 0 to 1 across and down the slide.
    ui("view.present.pointer", "Laser Pointer", "View", None),
    // The marker: switched or set likewise, with `{"color": "red" | "blue" | "green" | "yellow",
    // "width": "thin" | "thick"}`. A line on the slide, `{"points": [[0.1, 0.2], [0.4, 0.2]]}` in the
    // pointer's measures and with a colour and width of its own; the slide's last line taken back,
    // or those just cleared; all of them cleared.
    ui("view.present.marker", "Drawing Marker", "View", None),
    ui("view.present.draw", "Draw on the Slide", "View", None),
    ui("view.present.undo_drawing", "Undo the Last Drawing on the Slide", "View", None),
    ui("view.present.clear_drawing", "Clear the Drawings on the Slide", "View", None),
    // The speaker's notes in the presenter view: their size, kept for the next talks, and scrolled
    // by `{"by": 3}` lines, up when negative.
    ui("view.present.notes_larger", "Larger Notes", "View", None),
    ui("view.present.notes_smaller", "Smaller Notes", "View", None),
    ui("view.present.notes_scroll", "Scroll the Notes", "View", None),
    // Alt pressed and released alone does it too (not on a Mac, whose menus are the system's).
    ui("view.menu_bar", "Go to the Menu Bar", "View", Some("F10")),
    ui("view.next_region", "Next Region", "View", Some("F6")),
    ui("view.previous_region", "Previous Region", "View", Some("Shift+F6")),
    // Hides the menu bar, the rail and the side panel; Escape, when no field has the keyboard,
    // leaves it too.
    ui("view.focus_mode", "Focus Mode", "View", Some("Cmd+Shift+M")),
    ui("view.theme", "Switch Light and Dark", "View", None),
    // Settings › Appearance's Dim the PDF in the dark theme; `{"on": false}` sets it.
    ui("view.dim_pdf", "Dim the PDF in the Dark Theme", "View", None),
    // Settings › Appearance's Accent colour: `{"source": "desktop" | "texcraft" | "teal"}` (a
    // colour of `accent::PALETTE` by its name); without one it opens that section.
    ui("view.accent", "Accent Colour", "View", None),
    // Settings › Appearance's Syntax colours (#222): `{"kind": "command", "color": "#2050c0",
    // "theme": "light" | "dark"}` (a key of `syntax_colors::COLORS`; the theme in use without
    // `theme`); without any it opens that page. Reset puts back the theme's own colour, of `{kind}`
    // or all, in `{theme}` or both. The scheme they start from: `{"scheme": "warm"}` (an id of
    // `syntax_schemes::SCHEMES`, or `texcraft`).
    ui("view.syntax_scheme", "Syntax Colour Scheme", "View", None),
    ui("view.syntax_color", "Syntax Colours", "View", None),
    ui("view.syntax_color.reset", "Reset Syntax Colours", "View", None),
    ui("app.start", "Start Page", "View", None),
    // From the start page to the project it was opened over; Escape does it there too.
    ui("start.back", "Back to the Project", "View", None),
    // The start page's projects (issue #63): `{"view": "grid" | "list" | "auto"}` (switched without
    // it), `{"by": "recent" | "name"}` (switched without it), and `{"text": …}` to search (without
    // it, the search field takes the keyboard). Each shows the start page.
    ui("start.view", "Show Projects as Cards or a List", "View", None),
    ui("start.sort", "Sort Projects by Recent Change or Name", "View", None),
    ui("start.search", "Search Projects", "View", None),
    // Import a Project (docs/design/import-dialog.md): GitLab, GitHub, Overleaf, a GitLab server,
    // a git address, a folder or a zip file. `{"source": "overleaf", "address": …}` opens it at a
    // source (`import.sources` lists them).
    ui("project.import_dialog", "Import a Project…", "File", Some("Cmd+Shift+O")),
    // The text's context menu on a misspelled word; `{"text": …}` chooses the spelling, `{"to":
    // "project"}` adds to the project's words.
    ui("edit.spelling.replace", "Change Spelling", "Spelling", None),
    ui("edit.spelling.add", "Add to Dictionary", "Spelling", None),
    ui("edit.spelling.ignore", "Ignore Word", "Spelling", None),
    // The text's context menu on a grammar problem; `{"text": …}` chooses the replacement.
    ui("edit.grammar.replace", "Take the Grammar Replacement", "Grammar", None),
    ui("edit.grammar.ignore", "Ignore Grammar Problem", "Grammar", None),
    ui("edit.grammar.rule_off", "Turn Off This Rule", "Grammar", None),
    // The palette's symbols: `{"command": "\\alpha"}`.
    ui("edit.insert_symbol", "Insert Symbol", "Symbols", None),
    // The user guide online; `{"page": "ai.html"}` opens one of its pages (docs/guide/).
    ui("help.guide", "User Guide", "Help", Some("F1")),
    ui("help.shortcuts", "Keyboard Shortcuts", "Help", None),
    // The shortcuts set in another editor, from its file (`shortcut_import`): `{"path": …}` or
    // `{"text": …}`, and `{"mode": "preview"}` to change nothing (docs/control-protocol.md).
    ui("shortcuts.import", "Import Shortcuts…", "Help", None),
    // The shortcuts the commands start from (`shortcut_schemes`): `{"scheme": "vscode"}`, and
    // `{"mode": "list"}` for those there are (docs/control-protocol.md).
    ui("shortcuts.scheme", "Shortcut Scheme…", "Help", None),
    ui("shortcuts.undo", "Undo Shortcut Change", "Help", None),
    ui("help.manual", "retex User Manual", "Help", None),
    // A short paper of TeXCraft's to explore (`templates/builtin/example`), made a project as a
    // template is: in a folder the user picks, or in the browser under a name.
    ui("help.example", "Open the Example Project…", "Help", None),
    // Shows the one-line hint above the editor that points at the formatted view, or dismisses it.
    ui("help.first_steps", "First Steps", "Help", None),
    // Opens What's New and checks at once (the daily check runs by itself when Settings allow).
    ui("help.check_updates", "Check for Updates…", "Help", None),
    ui("help.desktop_app", "Get the Desktop App", "Help", None),
    // A new issue on GitLab, with this copy's version and system filled in (and nothing else).
    ui("help.report_problem", "Report a Problem…", "Help", None),
    // Once an update is in place (the AppImage): quit, unsaved changes asked about first, and
    // start the new version; in the browser, reload the page.
    ui("app.restart_to_update", "Restart to Update", "Help", None),
    ui("help.about", "About TeXCraft", "Help", None),
];

/// TeXCraft's user guide, published with the browser version (docs/guide/). The packages do not
/// carry a copy yet, so the desktop opens it online too.
pub const USER_GUIDE: &str = "https://texcraft.online/guide/";

/// The address of the guide's `page` (`ai.html`, `forges.html#servers`): the guide's start when
/// `page` is not the name of one of its pages, so a parameter cannot open another site.
pub fn guide_page(page: &str) -> String {
    let plain = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    let (file, anchor) = page.split_once('#').map_or((page, None), |(f, a)| (f, Some(a)));
    let ok = file.strip_suffix(".html").is_some_and(plain) && anchor.is_none_or(plain);
    if ok { format!("{USER_GUIDE}{page}") } else { USER_GUIDE.to_owned() }
}

/// A new issue on TeXCraft's issue tracker, on GitHub (#202), its description holding this copy's
/// version and system: what a report needs first, and nothing about the user. A beta's says it is
/// one.
pub fn problem_report() -> String {
    new_issue("", "What I did:\n\nWhat happened:\n\nWhat I expected:\n")
}

/// As [`problem_report`], for what one thinks of live collaboration.
pub fn live_feedback() -> String {
    new_issue("Live collaboration: ", "My feedback:\n")
}

fn new_issue(about: &str, questions: &str) -> String {
    let system = if cfg!(target_arch = "wasm32") { "the browser" } else { std::env::consts::OS };
    let version = env!("CARGO_PKG_VERSION");
    let description = format!("TeXCraft {version}, {system}.\n\n{questions}");
    let title = if texcraft_engine::update::beta_build() { format!("[{version}] {about}") } else { about.to_owned() };
    let encode = |s: &str| {
        s.bytes().fold(String::new(), |mut out, b| {
            if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
                out.push(char::from(b));
            } else {
                out.push_str(&format!("%{b:02X}"));
            }
            out
        })
    };
    format!("https://github.com/{}/issues/new?title={}&body={}", texcraft_engine::update::GITHUB_REPO, encode(&title), encode(&description))
}

/// retex's user manual: the engine's options, its packages and fonts, and its messages.
pub const RETEX_MANUAL: &str = "https://severin-lemaignan.gitlab.io/retex/retex-manual.pdf";

/// The menus of the menu bar, in order. Compiling and its options are on the Compile button. The
/// view's switches have their buttons, and the View menu gathers them too, as Overleaf's does (#144).
pub const MENUS: &[&str] = &[tn!("File"), tn!("Edit"), tn!("Insert"), tn!("Format"), tn!("View"), tn!("Help")];

/// An entry of a menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entry {
    /// A command, by id: an engine command or a view command.
    Command(&'static str),
    /// A line between groups.
    Separator,
    /// A submenu: its title (English, the translation key) and its entries.
    Submenu(&'static str, &'static [Entry]),
    /// Open Recent: the recent projects.
    Recent,
    /// Export to…: the formats of the PDF pane's Export menu.
    Export,
    /// Rewrite with AI: the ways of rewriting the selection, when a model is connected.
    Rewrite,
    /// My Snippets: the user's snippets in their menu, then New Snippet from Selection… and,
    /// always last, Manage Snippets….
    Snippets,
}

use Entry::{Command as C, Export, Recent, Rewrite, Separator as S, Snippets, Submenu as Sub};

/// The menus' entries, the one definition the in-window menus and the system's menu bar (macOS)
/// are built from. They keep what is used often; the rest is a level down, and every command,
/// these and the others, is in All Commands (`view.commands`). An entry that cannot apply here
/// (the forge's for a project on none, AI's without a model) is left out ([`in_menus`]).
pub const MENU_BAR: &[(&str, &[Entry])] = &[
    (
        tn!("File"),
        &[
            C("project.new"),
            C("project.from_template"),
            C("project.open"),
            Recent,
            C("project.import_dialog"),
            S,
            C("project.save"),
            C("project.save_as"),
            C("project.download_zip"),
            C("build.save_pdf"),
            Export,
            C("view.checks"),
            C("view.word_count"),
            C("view.project_settings"),
            C("build.keep_packages"),
            C("view.open_terminal"),
            S,
            Sub(tn!("Add to Project"), &[C("file.new"), C("file.new_folder"), S, C("file.import"), C("file.unzip")]),
            S,
            C("project.sync"),
            C("forge.commit"),
            C("forge.pull"),
            Sub(tn!("Save Project Online"), &[C("forge.save_to_gitlab"), C("forge.save_to_github"), C("forge.save_to_gitea")]),
            C("git.add_remote"),
            S,
            C("project.share"),
            Sub(tn!("Live Session"), &[C("session.start"), C("session.join"), C("session.leave"), C("view.side.live")]),
        ],
    ),
    (
        tn!("Edit"),
        &[
            C("edit.undo"),
            C("edit.redo"),
            S,
            C("edit.cut"),
            C("edit.copy"),
            C("edit.paste"),
            C("edit.select_all"),
            S,
            C("edit.find"),
            C("edit.replace"),
            C("view.find_in_pdf"),
            C("view.find_in_project"),
            C("view.replace_in_project"),
            Sub(tn!("Go To"), &[C("view.go_to_file"), C("edit.goto_line"), C("view.show_in_pdf"), C("view.show_in_source")]),
            S,
            Sub(tn!("Spelling and Grammar"), &[C("edit.spelling.next"), C("edit.quick_fix"), C("edit.ai_grammar")]),
            Sub(
                tn!("Review"),
                &[
                    C("edit.next_comment"),
                    C("edit.previous_comment"),
                    C("view.comment_on_pdf"),
                    S,
                    C("edit.suggest_mode"),
                    C("edit.accept_all"),
                    C("edit.reject_all"),
                    S,
                    C("edit.ai_review"),
                ],
            ),
            Sub(
                tn!("Conflicts"),
                &[C("conflict.open"), C("conflict.next"), C("conflict.previous"), S, C("conflict.keep_all_mine"), C("conflict.take_all_theirs")],
            ),
            Sub(tn!("Folding"), &[C("edit.fold"), C("edit.unfold"), S, C("edit.fold_all"), C("edit.unfold_all")]),
            Sub(tn!("Line Comments"), &[C("edit.comment_lines"), C("edit.uncomment_lines"), C("edit.toggle_line_comment")]),
            C("edit.indent_lines"),
            C("edit.unindent_lines"),
            C("edit.reflow"),
            Sub(tn!("Change Case"), &[C("edit.case.upper"), C("edit.case.lower"), C("edit.case.title"), C("edit.case.sentence")]),
            Rewrite,
            C("edit.ai_edit"),
            S,
            C("view.commands"),
            C("app.settings"),
        ],
    ),
    (
        tn!("Insert"),
        &[
            C("edit.figure"),
            C("edit.table"),
            Sub(tn!("Formula"), &[C("edit.math_inline"), C("edit.math_display"), C("edit.equation")]),
            Sub(
                tn!("Environments"),
                &[
                    Sub(tn!("Alignment"), &[C("edit.env.flushleft"), C("edit.env.flushright"), C("edit.env.center")]),
                    Sub(tn!("Quotation"), &[C("edit.env.quote"), C("edit.env.quotation")]),
                    Sub(tn!("Floats"), &[C("edit.env.figure"), C("edit.env.table")]),
                    C("edit.env.verse"),
                    C("edit.env.tabular"),
                    C("edit.env.verbatim"),
                ],
            ),
            C("edit.symbols"),
            Snippets,
            Sub(
                tn!("Slides"),
                &[C("edit.new_slide"), C("edit.move_slide_up"), C("edit.move_slide_down"), S, C("edit.hide_slide"), S, C("view.slide_overview")],
            ),
            S,
            C("edit.ref"),
            C("edit.cite"),
            C("edit.link"),
            C("edit.footnote"),
            // A review comment on the selection, in Insert as in Overleaf (#140).
            C("edit.comment"),
            S,
            C("edit.ai_make"),
            C("edit.ai_reference"),
        ],
    ),
    // Formatting, as in Overleaf and word processors (#139): Insert keeps what adds new content.
    (
        tn!("Format"),
        &[
            C("edit.bold"),
            C("edit.italic"),
            C("edit.code"),
            C("edit.small_caps"),
            C("edit.slanted"),
            C("edit.superscript"),
            C("edit.subscript"),
            S,
            C("edit.itemize"),
            C("edit.enumerate"),
            // With the advanced tools on, beside the other lists (#127).
            C("edit.env.description"),
            C("edit.indent"),
            C("edit.outdent"),
            S,
            Sub(
                tn!("Paragraph Style"),
                &[
                    C("edit.body"),
                    C("edit.heading_1"),
                    C("edit.heading_2"),
                    C("edit.heading_3"),
                    S,
                    C("edit.part"),
                    C("edit.chapter"),
                    C("edit.section"),
                    C("edit.subsection"),
                    C("edit.subsubsection"),
                    C("edit.paragraph"),
                    C("edit.subparagraph"),
                ],
            ),
        ],
    ),
    // The view's switches and panels in one place, as in Overleaf (#144); checked where on.
    (
        tn!("View"),
        &[
            C("view.layout.split"),
            C("view.layout.editor"),
            C("view.layout.preview"),
            C("view.pdf_window"),
            C("view.focus_mode"),
            S,
            Sub(
                tn!("Side Panel"),
                &[
                    C("view.side.files"),
                    C("view.side.outline"),
                    C("view.side.review"),
                    C("view.side.search"),
                    C("view.side.history"),
                    C("view.side.ask"),
                    S,
                    C("view.side.hide"),
                ],
            ),
            C("view.comments"),
            C("view.review_list"),
            C("view.breadcrumbs"),
            C("view.file_map"),
            C("view.formula_preview"),
            C("view.hide_commands"),
            Sub(
                tn!("Text Width"),
                &[C("view.text_width.narrow"), C("view.text_width.automatic"), C("view.text_width.wide"), C("view.text_width.full")],
            ),
            C("view.logs"),
            C("view.toolbar.customize"),
            S,
            C("view.text_larger"),
            C("view.text_smaller"),
            C("view.text_default"),
            S,
            C("view.present"),
            C("view.present_start"),
            C("view.presenter_view"),
            Sub(
                tn!("Page Layout"),
                &[
                    C("view.pages.single"),
                    C("view.pages.facing"),
                    C("view.pages.facing_even_right"),
                    C("view.pages.overview"),
                    S,
                    C("view.thumbnails"),
                    C("view.continuous"),
                ],
            ),
            Sub(tn!("PDF Zoom"), &[C("view.zoom_in"), C("view.zoom_out"), S, C("view.fit_width"), C("view.fit_page"), C("view.actual_size")]),
            S,
            C("view.theme"),
        ],
    ),
    (
        tn!("Help"),
        &[
            C("help.guide"),
            C("help.shortcuts"),
            C("help.manual"),
            S,
            C("help.example"),
            C("help.first_steps"),
            S,
            C("help.check_updates"),
            C("help.desktop_app"),
            C("help.report_problem"),
            C("help.about"),
        ],
    ),
];

/// The entries of the menu titled `title` (English).
pub fn menu(title: &str) -> &'static [Entry] {
    MENU_BAR.iter().find(|(t, _)| *t == title).map_or(&[], |(_, entries)| entries)
}

/// Every command id in `entries` and their submenus, in order.
pub fn commands_in(entries: &[Entry]) -> Vec<&'static str> {
    let mut out = Vec::new();
    for e in entries {
        match e {
            Entry::Command(id) => out.push(*id),
            Entry::Submenu(_, inner) => out.extend(commands_in(inner)),
            _ => {}
        }
    }
    out
}

/// A command's menu entry as it shows now: its label, and whether it can run (or why not).
pub(crate) fn menu_entry(app: &App, id: &'static str) -> (&'static str, Result<(), String>) {
    if let Some(spec) = texcraft_engine::cmd::find(id) {
        return (label(app, id, spec.label), command_enabled(app, id));
    }
    let english = UI_COMMANDS.iter().find(|c| c.id == id).map_or(id, |c| c.label);
    (crate::i18n::tid(id, english), enabled(app, id))
}

/// The menus to show here, by title: on the start page, those with an entry that applies there
/// (#268).
pub(crate) fn menus_shown(app: &App) -> Vec<&'static str> {
    MENUS.iter().copied().filter(|m| menu(m).iter().any(|e| shown(app, e))).collect()
}

/// Whether the menus show `entry` here (a line between groups is up to what is around it).
pub(crate) fn shown(app: &App, entry: &Entry) -> bool {
    match entry {
        Entry::Command(id) => in_menus(app, id),
        Entry::Submenu(_, inner) => inner.iter().any(|e| shown(app, e)),
        Entry::Recent => true,
        Entry::Snippets | Entry::Export => !app.start,
        Entry::Rewrite => !app.start && crate::ai::offered(app),
        Entry::Separator => false,
    }
}

/// Whether command `id` has something to act on on the start page, where no project shows:
/// opening one, the app's settings and theme, and help. The Mac's menu bar keeps the Edit
/// commands that act on the page's text fields, as Mac apps' do.
fn on_start_page(app: &App, id: &str) -> bool {
    match id {
        "project.new" | "project.from_template" | "project.open" | "project.import_dialog" => true,
        "view.commands" | "app.settings" | "view.theme" => true,
        "edit.undo" | "edit.redo" | "edit.cut" | "edit.copy" | "edit.paste" | "edit.select_all" => app.has_system_menu(),
        id => id.starts_with("help."),
    }
}

/// Whether Undo (`redo`: Redo) has something to take back (make again) in the file shown: its
/// text, or the choices made in its conflict view (#121).
fn undo_enabled(app: &App, redo: bool) -> Result<(), String> {
    let nothing = || Err(if redo { tl!("There is nothing to redo.") } else { tl!("There is nothing to undo.") }.to_owned());
    let Some(path) = app.session.current() else { return nothing() };
    if crate::conflicts::shows(app, path) {
        let can = app.session.conflict(path).is_some_and(|c| if redo { c.can_redo() } else { c.can_undo() });
        return if can { Ok(()) } else { nothing() };
    }
    if !matches!(app.session.project().get(path), Some(texcraft_engine::project::Contents::Text(_))) {
        return nothing();
    }
    let buffer = &app.editor.source.doc.buffer;
    if if redo { buffer.can_redo() } else { buffer.can_undo() } { Ok(()) } else { nothing() }
}

/// Whether menu entry `id` is a switch, and on (a check before it), or `None` for an action.
pub(crate) fn checked(app: &App, id: &str) -> Option<bool> {
    let on = match id {
        "view.layout.split" => app.view.layout == Layout::Split && !app.view.pdf_window,
        "view.layout.editor" => app.view.layout == Layout::EditorOnly && !app.view.pdf_window,
        "view.layout.preview" => app.view.layout == Layout::PreviewOnly && !app.view.pdf_window,
        "view.pdf_window" => app.view.pdf_window,
        "view.presenter_view" => app.prefs.presenter_view && enabled(app, id).is_ok(),
        "view.focus_mode" => app.view.focus_mode,
        "view.breadcrumbs" => app.prefs.breadcrumbs,
        "view.file_map" => app.prefs.file_map,
        "view.formula_preview" => app.prefs.formula_preview,
        "view.hide_commands" => app.prefs.hide_commands,
        id if id.starts_with("view.text_width.") => {
            id.strip_prefix("view.text_width.").and_then(crate::prefs::TextWidth::from_name) == Some(app.prefs.text_width)
        }
        id if id.starts_with("view.pages.") => {
            id.strip_prefix("view.pages.").and_then(crate::prefs::Pages::from_name) == Some(app.pdf_layout().pages)
        }
        "view.thumbnails" => app.pdf_layout().thumbnails,
        "view.continuous" => app.pdf_layout().continuous,
        "view.side.files" => app.view.side == Some(Side::Files),
        "view.side.outline" => app.view.side == Some(Side::Outline),
        "view.side.review" => crate::review::on_view(app),
        "view.side.search" => app.view.side == Some(Side::Search),
        "view.side.history" => app.view.side == Some(Side::History),
        "view.side.ask" => app.view.side == Some(Side::Ask),
        "edit.suggest_mode" => app.editor.suggest,
        _ => return None,
    };
    Some(on)
}

/// Whether view command `id` can run now, or why not (its menu entry is disabled with the reason).
pub(crate) fn enabled(app: &App, id: &str) -> Result<(), String> {
    if id.starts_with("conflict.") {
        return crate::conflicts::enabled(app, id);
    }
    match id {
        "edit.undo" | "edit.redo" => undo_enabled(app, id == "edit.redo"),
        "edit.cut" | "edit.copy" if app.editor.source.selected().is_none() => Err(tl!("Select some text first.").to_owned()),
        "edit.new_slide" | "edit.move_slide_up" | "edit.move_slide_down" | "edit.hide_slide" => crate::formatted::slide_enabled(app, id),
        "view.slide_overview" => crate::formatted::overview_enabled(app),
        "start.back" => crate::start::can_go_back(app),
        "edit.move_figure_up" | "edit.move_figure_down" => crate::formatted::figure_move_enabled(app, id),
        "edit.rewrite" => crate::ai::can_rewrite(app, crate::ai::Kind::Rewrite),
        "edit.instruct" => crate::ai::can_rewrite(app, crate::ai::Kind::Instruct),
        "edit.ai_edit" => crate::ai::can_rewrite(app, crate::ai::Kind::Chat),
        "edit.ai_make" => crate::ai_make::can_make(app, crate::ai::Kind::Make),
        "edit.ai_reference" => crate::ai_make::can_make(app, crate::ai::Kind::Reference),
        "edit.ai_review" => crate::ai_ask::can_review(app),
        "edit.ai_grammar" => crate::grammar::can_check_with_ai(app),
        "edit.comment" | "edit.suggest_mode" | "edit.accept_all" | "edit.reject_all" if app.session.live_watching() => {
            Err(tl!("You may read this live project's review but not add to it: ask its owner for write access on its forge.").to_owned())
        }
        "project.share" if app.session.project().is_empty() => Err(tl!("Open a project to share first.").to_owned()),
        "edit.accept_all" | "edit.reject_all" if crate::review::open_suggestions_in_current(app) == 0 => {
            Err(tl!("There are no open suggestions in this file.").to_owned())
        }
        "view.comment_on_pdf" if !app.pdf.has_pdf() => Err(tl!("There is no PDF to comment on yet: compile the project first.").to_owned()),
        "view.find_in_pdf" | "view.find_in_pdf.next" | "view.find_in_pdf.previous" => crate::pdf_find::enabled(app, id),
        "view.continuous" if app.pdf_layout().pages == crate::prefs::Pages::Overview => {
            Err(tl!("The page overview always shows the pages one after the other.").to_owned())
        }
        "view.present.notes_larger" | "view.present.notes_smaller" | "view.present.notes_scroll" => crate::speaker_notes::enabled(app),
        "view.presenter_view"
        | "view.present.pause_timer"
        | "view.present.reset_timer"
        | "view.present.swap_screens"
        | "view.present.overview"
        | "view.present.go_to" => crate::presenter::enabled(app, id),
        "view.present.video_play" | "view.present.video_seek" | "view.present.video_mute" => crate::slide_videos::enabled(app),
        "view.pdf_window" if cfg!(target_arch = "wasm32") => {
            Err(tl!("In the browser the PDF stays in the page: a web page cannot open a second window of the app.").to_owned())
        }
        "view.pdf_window" if app.view.narrow && !app.view.pdf_window => {
            Err(tl!("On a screen this narrow the PDF is a tab beside the source: a window of its own would not help.").to_owned())
        }
        "view.show_in_source" if !crate::formatted::shown(app) => {
            Err(tl!("The source is shown already: this goes from the formatted view to it.").to_owned())
        }
        "view.show_output" if !app.file_manager || app.session.library().is_some() => {
            Err(tl!("This window cannot open the system's file manager.").to_owned())
        }
        "view.open_terminal" => terminal_enabled(app),
        "shortcuts.undo" => crate::shortcut_undo::enabled(app),
        "view.menu_bar" if app.has_system_menu() => {
            Err(tl!("The menus are in the menu bar at the top of the screen; Ctrl+F2 reaches it from the keyboard.").to_owned())
        }
        "view.allow_programs" => crate::programs::enabled(app),
        "snippet.new_from_selection" => crate::snippets::from_selection_enabled(app),
        "view.word_count" if app.session.project().main().is_none() => Err(tl!("The project has no main document to count.").to_owned()),
        // The browser gives a page the clipboard's text only with the paste keys.
        "edit.paste" if cfg!(target_arch = "wasm32") => {
            Err(tl!("In the browser, paste with Ctrl+V (Cmd+V on a Mac): a menu cannot read the clipboard there.").to_owned())
        }
        _ => Ok(()),
    }
}

/// Runs `id`: a view command, an engine command that first asks for input, or a plain engine
/// command.
pub fn run(app: &mut App, id: &str) {
    run_with(app, id, &json!({}));
}

/// The view commands that are AI's: shown, in menus, All Commands and Keyboard Shortcuts, only
/// while AI is offered ([`crate::ai::offered`]); the user can turn them all off (issue #43).
pub const AI_COMMANDS: &[&str] =
    &["edit.ai_grammar", "edit.ai_review", "edit.rewrite", "edit.instruct", "edit.ai_edit", "edit.ai_make", "edit.ai_reference", "view.side.ask"];

/// The advanced tools: in the menus only with Settings › Editor › Show advanced tools, so the menus
/// stay approachable. A shortcut, All Commands and the automation interface reach them always.
pub const ADVANCED_COMMANDS: &[&str] = &[
    "view.continuous",
    "edit.case.title",
    "edit.case.sentence",
    "edit.part",
    "edit.small_caps",
    "edit.slanted",
    "edit.superscript",
    "edit.subscript",
    "edit.indent_lines",
    "edit.unindent_lines",
    "edit.reflow",
    "edit.env.flushleft",
    "edit.env.flushright",
    "edit.env.center",
    "edit.env.quote",
    "edit.env.quotation",
    "edit.env.figure",
    "edit.env.table",
    "edit.env.description",
    "edit.env.verse",
    "edit.env.tabular",
    "edit.env.verbatim",
    "view.toolbar.customize",
    "view.toolbar.reset",
];

/// Whether `id` is an advanced tool ([`ADVANCED_COMMANDS`]).
pub fn is_advanced(id: &str) -> bool {
    ADVANCED_COMMANDS.contains(&id)
}

/// Whether `id` is one of AI's commands (a view command of [`AI_COMMANDS`], or the engine's `ai.*`).
pub fn is_ai(id: &str) -> bool {
    AI_COMMANDS.contains(&id) || id.starts_with("ai.")
}

/// Runs AI's view command `id` ([`AI_COMMANDS`]). A shortcut or the automation interface reaches
/// them even while their entries are hidden: then they say why nothing happens.
fn run_ai(app: &mut App, id: &str, params: &serde_json::Value) {
    if !crate::ai::offered(app) {
        app.view.status = Some((crate::ai::not_offered(app), true));
        return;
    }
    match id {
        "edit.rewrite" => crate::ai::rewrite(app, params),
        "edit.instruct" => crate::ai::open_instruct(app),
        "edit.ai_edit" => crate::ai_chat::edit_with_ai(app),
        "edit.ai_make" => crate::ai_make::open_make(app),
        "edit.ai_reference" => crate::ai_make::open_reference(app),
        "edit.ai_review" => crate::ai_ask::review(app),
        "edit.ai_grammar" => crate::grammar::check_with_ai(app),
        "view.side.ask" => app.view.side = Some(Side::Ask),
        _ => log::warn!("unknown AI command {id}"),
    }
}

/// `view.pages.*`: how the pages go; `view.thumbnails` and `view.continuous`: switched, or set by
/// `{"on": bool}`. For where the PDF is (its own window, or beside the editor).
fn page_layout(app: &mut App, id: &str, params: &serde_json::Value) {
    let mut layout = app.pdf_layout();
    if let Some(pages) = id.strip_prefix("view.pages.").and_then(crate::prefs::Pages::from_name) {
        layout.pages = pages;
    } else if id == "view.continuous" {
        layout.continuous = params.get("on").and_then(serde_json::Value::as_bool).unwrap_or(!layout.continuous);
    } else {
        layout.thumbnails = params.get("on").and_then(serde_json::Value::as_bool).unwrap_or(!layout.thumbnails);
    }
    app.set_pdf_layout(layout);
}

/// `view.text_width.<name>`: how wide the formatted view's text is (#188).
fn text_width(app: &mut App, id: &str) {
    if let Some(width) = id.strip_prefix("view.text_width.").and_then(crate::prefs::TextWidth::from_name) {
        app.prefs.text_width = width;
        app.prefs_changed = true;
    }
}

/// `view.accent`: the accent's `source`, or without one Settings › Appearance, where it is chosen.
/// The line (from 1) of the caret when the formatted view shows the file.
fn formatted_caret_line(app: &App) -> Option<u32> {
    let doc = &app.editor.source.doc;
    let head = doc.selection.primary().head.min(doc.buffer.len_chars());
    crate::formatted::shown(app).then(|| doc.buffer.char_to_line(head) as u32 + 1)
}

fn accent(app: &mut App, params: &serde_json::Value) {
    match params.get("source").and_then(serde_json::Value::as_str) {
        Some(source) => {
            if let Err(e) = app.set_accent(source) {
                app.view.status = Some((e, true));
            }
        }
        None => crate::settings::open(app, &json!({"tab": "appearance"})),
    }
}

/// Runs `id` with `params`, for the view commands that take some (`view.zoom`); the others
/// ignore them.
pub fn run_with(app: &mut App, id: &str, params: &serde_json::Value) {
    // The start page's, and on it Find, which searches the projects.
    if crate::start::takes(app, id) {
        crate::start::command(app, id, params);
    } else if id == "edit.comment" && app.pdf.has_keyboard() {
        // Comment, while a page of the PDF has the keyboard: on the PDF.
        comment_on_pdf(app, &json!({}));
    } else if id == "edit.find" && crate::pdf_find::has_keyboard(app) {
        // Find, while the PDF or its find bar has the keyboard: in the PDF.
        crate::pdf_find::command(app, "view.find_in_pdf", &json!({}));
    } else {
        run_view(app, id, params);
    }
}

/// `view.comment_on_pdf`: a comment on the place `params` give, or on the text selected on the
/// current page, or on its middle.
fn comment_on_pdf(app: &mut App, params: &serde_json::Value) {
    if let Err(reason) = enabled(app, "view.comment_on_pdf") {
        app.view.status = Some((reason, true));
        return;
    }
    let number = |name: &str| params.get(name).and_then(serde_json::Value::as_f64).map(|v| v as f32);
    let page = params.get("page").and_then(serde_json::Value::as_u64).and_then(|p| u32::try_from(p).ok());
    let place = match (page, number("x"), number("y")) {
        (Some(page), Some(x), Some(y)) if page >= 1 && page as usize <= app.pdf.page_count() => {
            texcraft_engine::PageRect { page: page - 1, x, y, width: number("width").unwrap_or(0.0), height: number("height").unwrap_or(0.0) }
        }
        (None, None, None) => match app.pdf.comment_place() {
            Some(place) => place,
            None => return,
        },
        _ => {
            let said = tl!("Give the place as a page of the PDF (from 1) and a point of it, x and y in PDF points from its top left corner.");
            app.view.status = Some((said.to_owned(), true));
            return;
        }
    };
    crate::review::start_on_pdf(app, place);
}

/// Presentation mode from the slide in view, or from the first (`view.present_start`). While
/// presenting, F5 again (a presenter's remote sends it) changes nothing: the talk and its time go
/// on.
fn present(app: &mut App, id: &str) {
    crate::preview::sync(app);
    if id == "view.present" && app.pdf.presenting().is_some() {
        return;
    }
    app.presenter.start();
    if id == "view.present_start" {
        app.pdf.present_from(0);
    } else {
        app.pdf.present();
    }
    if app.pdf.presenting().is_none() {
        app.view.status = Some((tl!("There is no PDF to present yet: compile the project first.").to_owned(), true));
    }
}

/// `view.show_in_pdf`: the place `{path, line}` names, its file not opened, or the caret's. The
/// formatted view shares the source's caret: its line is the place to show.
fn show_in_pdf(app: &mut App, params: &serde_json::Value) {
    if let Some(line) = params.get("line") {
        let line = line.as_u64().and_then(|l| u32::try_from(l).ok()).filter(|l| *l > 0);
        let path = match params["path"].as_str() {
            Some(path) => texcraft_engine::project::ProjectPath::new(path).ok(),
            None => app.session.current().cloned(),
        };
        match (path, line) {
            (Some(path), Some(line)) => crate::preview::show_in_pdf(app, &path, line),
            _ => app.view.status = Some((tl!("Show in PDF needs a file of the project and a line from 1.").to_owned(), true)),
        }
        return;
    }
    match (app.session.current().cloned(), app.view.cursor.map(|(line, _)| line).or_else(|| formatted_caret_line(app))) {
        (Some(path), Some(line)) => crate::preview::show_in_pdf(app, &path, line),
        _ => app.view.status = Some((tl!("Open a source file to show its place in the PDF.").to_owned(), false)),
    }
}

/// `view.zoom {percent}`: the zoom menu's fixed zooms, and any other in its range.
fn zoom(app: &mut App, params: &serde_json::Value) {
    use crate::pdf_view::{Fit, MAX_ZOOM, MIN_ZOOM};
    match params.get("percent").and_then(serde_json::Value::as_f64) {
        Some(p) if (MIN_ZOOM * 100.0..=MAX_ZOOM * 100.0).contains(&(p as f32)) => app.pdf.set_fit(Fit::Zoom(p as f32 / 100.0)),
        _ => {
            let why = tl!("Give the zoom as a percentage from {least} to {most}.");
            let why = why.replace("{least}", &(MIN_ZOOM * 100.0).to_string()).replace("{most}", &(MAX_ZOOM * 100.0).to_string());
            app.view.status = Some((why, true));
        }
    }
}

/// The window's layout, and the pane shown in a narrow one.
fn layout(app: &mut App, id: &str) {
    match id {
        "view.pane.source" => {
            app.view.pane = crate::Pane::Source;
            if !app.view.narrow && app.view.layout == Layout::PreviewOnly {
                app.view.layout = Layout::Split;
            }
        }
        "view.pane.pdf" => {
            app.view.pane = crate::Pane::Pdf;
            if !app.view.narrow && app.view.layout == Layout::EditorOnly && !app.view.pdf_window {
                app.view.layout = Layout::Split;
            }
        }
        _ => {
            app.view.layout = match id {
                "view.layout.split" => Layout::Split,
                "view.layout.editor" => Layout::EditorOnly,
                _ => Layout::PreviewOnly,
            };
            // A layout is the main window's: the PDF comes back into it.
            app.set_pdf_window(false);
        }
    }
}

fn run_view(app: &mut App, id: &str, params: &serde_json::Value) {
    match id {
        "view.zoom" => zoom(app, params),
        "view.layout.split" | "view.layout.editor" | "view.layout.preview" | "view.pane.source" | "view.pane.pdf" => layout(app, id),
        "view.pdf_window" => match enabled(app, id) {
            Err(reason) => app.view.status = Some((reason, true)),
            Ok(()) => {
                app.set_pdf_window(!app.view.pdf_window);
                let said = if app.view.pdf_window {
                    tl!("The PDF is in its own window; close it to put the PDF back.")
                } else {
                    tl!("The PDF is back in the main window.")
                };
                app.view.status = Some((said.to_owned(), false));
            }
        },
        "view.find_in_pdf" | "view.find_in_pdf.next" | "view.find_in_pdf.previous" => crate::pdf_find::command(app, id, params),
        "view.side.files" => app.view.side = Some(Side::Files),
        "view.side.outline" => app.view.side = Some(Side::Outline),
        "view.side.review" => crate::review::toggle(app),
        "view.review_list" => crate::review::list_all(app),
        "view.side.live" => app.view.side = Some(Side::Live),
        "project.share" => crate::live::share_project(app),
        // From a menu, the panel's forms; with parameters (automation), at once.
        "session.start" | "session.join" if params.as_object().is_none_or(serde_json::Map::is_empty) => crate::live::open(app),
        "view.side.search" => app.view.side = Some(Side::Search),
        "view.side.history" => app.view.side = Some(Side::History),
        "view.find_in_project" => crate::search::open(app),
        "view.replace_in_project" => {
            crate::search::open(app);
            app.search.replace = true;
        }
        "view.side.hide" => app.view.side = None,
        "files.collapse_all" => crate::side::fold_folders(app, false),
        "files.expand_all" => crate::side::fold_folders(app, true),
        "search.collapse_all" => app.search.fold_all(true),
        "search.expand_all" => app.search.fold_all(false),
        "outline.collapse_all" => crate::side::fold_all(app, true),
        "outline.expand_all" => crate::side::fold_all(app, false),
        "view.comments" => crate::review::toggle_margin(app),
        "view.formula_preview" => {
            app.prefs.formula_preview = !app.prefs.formula_preview;
            app.prefs_changed = true;
        }
        "view.breadcrumbs" => {
            app.prefs.breadcrumbs = !app.prefs.breadcrumbs;
            app.prefs_changed = true;
        }
        "view.file_map" => {
            app.prefs.file_map = !app.prefs.file_map;
            app.prefs_changed = true;
        }
        "view.hide_commands" => {
            app.prefs.hide_commands = !app.prefs.hide_commands;
            app.prefs_changed = true;
        }
        "view.text_width.narrow" | "view.text_width.automatic" | "view.text_width.wide" | "view.text_width.full" => text_width(app, id),
        "view.logs" => app.view.logs = !app.view.logs,
        "view.toolbar.customize" => crate::toolbar_dialog::open(app, params),
        "view.toolbar.set" => crate::toolbar::set(app, params),
        "view.toolbar.reset" => crate::toolbar::reset(app, params),
        "view.checks" => crate::preflight::open(app),
        "view.word_count" => crate::word_count::open(app),
        "shortcuts.import" | "shortcuts.scheme" | "shortcuts.undo" => crate::shortcut_undo::run(app, id, params),
        "view.show_output" => show_output(app, params),
        "view.open_terminal" => open_terminal(app, params),
        "build.save_output" => save_output(app, params),
        "project.download_zip" => download_zip(app, params),
        "view.theme" => {
            let next = if app.tokens.scheme == Scheme::Dark { ThemePref::Light } else { ThemePref::Dark };
            let ctx = app.ctx.clone();
            app.set_theme(&ctx, next);
        }
        "view.dim_pdf" => {
            app.prefs.dim_pdf = params.get("on").and_then(serde_json::Value::as_bool).unwrap_or(!app.prefs.dim_pdf);
            app.prefs_changed = true;
        }
        "view.accent" => accent(app, params),
        "view.syntax_scheme" => crate::syntax_colors::set_scheme(app, params),
        "view.syntax_color" => crate::syntax_colors::set(app, params),
        "view.syntax_color.reset" => crate::syntax_colors::reset(app, params),
        "project.clear_recent" => {
            app.prefs.recent.clear();
            app.prefs.recent_times.clear();
            app.prefs_changed = true;
        }
        "view.show_in_pdf" => show_in_pdf(app, params),
        "view.show_in_source" => match enabled(app, id) {
            Err(reason) => app.view.status = Some((reason, false)),
            Ok(()) => crate::formatted::show_in_source(app),
        },
        "view.text_larger" => app.set_text_size(app.prefs.editor_font_size + 1.0),
        "view.text_smaller" => app.set_text_size(app.prefs.editor_font_size - 1.0),
        "view.text_default" => app.set_text_size(crate::prefs::TEXT_SIZE_DEFAULT),
        "view.zoom_in" => app.pdf.zoom_by(1.25),
        "view.zoom_out" => app.pdf.zoom_by(0.8),
        "view.present" | "view.present_start" => present(app, id),
        "view.present.next" => app.pdf.present_step(1),
        "view.present.previous" => app.pdf.present_step(-1),
        "view.present.end" => app.pdf.present_end(),
        "view.presenter_view"
        | "view.present.pause_timer"
        | "view.present.reset_timer"
        | "view.present.swap_screens"
        | "view.present.overview"
        | "view.present.go_to"
        | "view.present.pointer"
        | "view.present.marker"
        | "view.present.draw"
        | "view.present.undo_drawing"
        | "view.present.clear_drawing" => {
            crate::presenter::command(app, id, params);
        }
        "view.present.video_play" | "view.present.video_seek" | "view.present.video_mute" => crate::slide_videos::command(app, id, params),
        "view.present.notes_larger" | "view.present.notes_smaller" | "view.present.notes_scroll" => {
            crate::speaker_notes::command(app, id, params);
        }
        "view.fit_width" => app.pdf.set_fit(crate::pdf_view::Fit::Width),
        "view.fit_page" => app.pdf.set_fit(crate::pdf_view::Fit::Page),
        "view.actual_size" => app.pdf.set_fit(crate::pdf_view::Fit::Zoom(1.0)),
        "view.thumbnails"
        | "view.continuous"
        | "view.pages.single"
        | "view.pages.facing"
        | "view.pages.facing_even_right"
        | "view.pages.overview" => page_layout(app, id, params),
        "edit.spelling.replace" | "edit.spelling.add" | "edit.spelling.ignore" | "edit.spelling.next" => crate::spell::run(app, id, params),
        "edit.grammar.replace" | "edit.grammar.ignore" | "edit.grammar.rule_off" => crate::grammar::run(app, id, params),
        "edit.symbols" => crate::symbols::toggle(app),
        "edit.new_slide" | "edit.move_slide_up" | "edit.move_slide_down" | "edit.hide_slide" => crate::formatted::slide_command(app, id, params),
        "view.slide_overview" => crate::formatted::overview_command(app, params),
        "edit.move_figure_up" | "edit.move_figure_down" => crate::formatted::figure_move_command(app, id),
        "edit.insert_symbol" => crate::symbols::run(app, params),
        id if id.starts_with("snippet.") => crate::snippets::run(app, id, params),
        id if id.starts_with("conflict.") && crate::conflicts::run(app, id) => {}
        id if id.starts_with("window.") => {
            if !crate::window::run(app, id) {
                log::warn!("unknown window command {id}");
            }
        }
        // AI_COMMANDS.
        "edit.ai_grammar" | "edit.ai_review" | "edit.rewrite" | "edit.instruct" | "edit.ai_edit" | "edit.ai_make" | "edit.ai_reference"
        | "view.side.ask" => {
            run_ai(app, id, params);
        }
        "view.comment_on_pdf" => comment_on_pdf(app, params),
        id if id.starts_with("edit.") => {
            if !crate::editor::edit_with(app, id, params) {
                app.view.status = Some((tl!("Open a text file to edit it.").to_owned(), true));
            }
        }
        "file.close" => {
            if let Some(path) = app.session.current().cloned() {
                app.run("file.close", json!({"path": path.as_str()}));
            }
        }
        "view.go_to_file" => crate::goto_file::open(app),
        "help.guide" => {
            let page = params.get("page").and_then(serde_json::Value::as_str).unwrap_or_default();
            app.ctx.open_url(egui::OpenUrl::new_tab(guide_page(page)));
            app.view.status = Some((tl!("Opening the user guide in your browser.").to_owned(), false));
        }
        "help.shortcuts" => app.view.dialog = Some(Dialog::Shortcuts),
        "view.commands" => crate::commands::open(app),
        "help.manual" => {
            app.ctx.open_url(egui::OpenUrl::new_tab(RETEX_MANUAL));
            app.view.status = Some((tl!("Opening the retex user manual (PDF) in your browser.").to_owned(), false));
        }
        "help.about" => app.view.dialog = Some(Dialog::About),
        "help.check_updates" => crate::updates::check_now(app),
        "help.desktop_app" => desktop_app(app),
        "help.report_problem" => {
            app.ctx.open_url(egui::OpenUrl::new_tab(problem_report()));
            app.view.status = Some((tl!("Opening a new issue on GitLab in your browser.").to_owned(), false));
        }
        "app.restart_to_update" => crate::updates::restart(app),
        "app.settings" => crate::settings::open(app, params),
        "app.name" => match params.get("name").and_then(serde_json::Value::as_str) {
            Some(name) => {
                if let Err(e) = crate::prefs::set_name(app, name) {
                    app.view.status = Some((e, true));
                }
            }
            None => crate::settings::open(app, &json!({"tab": "general"})),
        },
        "view.project_settings" => crate::project_settings::open(app),
        "view.allow_programs" => crate::programs::ask(app),
        "help.example" => app.open_example(),
        "help.first_steps" => app.ctx.open_url(egui::OpenUrl::new_tab(guide_page("getting-started.html"))),
        "app.start" => app.start = true,
        "view.menu_bar" => crate::top_bar::toggle_menu_bar(app),
        "view.focus_mode" => {
            app.view.focus_mode = !app.view.focus_mode;
            let said = if app.view.focus_mode {
                tl!("Focus mode: only the text and its PDF. Escape, when no field has the keyboard, leaves it.")
            } else {
                tl!("Focus mode is off.")
            };
            app.view.status = Some((said.to_owned(), false));
        }
        "view.next_region" => app.cycle_region(true),
        "view.previous_region" => app.cycle_region(false),
        // With a path (the system menu's Open Recent), that project; without, a folder to choose.
        "project.open" => match params.get("path").and_then(serde_json::Value::as_str) {
            Some(path) => app.guard(Next::OpenProject(path.to_owned())),
            None => app.guard(Next::PickProject),
        },
        // Importing replaces the project: unsaved changes are asked about first. `forge.open`
        // opens Import a Project at the GitLab or GitHub card (`{url, service}` fill it in).
        "project.import_dialog" => crate::import::run(app, params),
        "app.add_connection" => crate::accounts::run(app, params),
        "forge.open" => crate::import::run_forge_open(app, params),
        // A live project's changes are saved for everyone together, by Sync.
        "forge.commit" | "forge.pull" if app.session.live_shared() => crate::sync::start(app, json!({})),
        "forge.commit" => crate::forge::ask_commit(app),
        "forge.pull" => crate::forge::pull(app),
        "forge.save_to_github" => crate::forge_save::ask(app, texcraft_engine::forge::Service::GitHub),
        "forge.save_to_gitlab" => crate::forge_save::ask(app, texcraft_engine::forge::Service::GitLab),
        "forge.save_to_gitea" => crate::forge_save::ask(app, texcraft_engine::forge::Service::Gitea),
        "project.sync" => crate::sync::start(app, json!({})),
        // Link to a Repository (docs/design/add-remote.md): Import's dialog for a repository that
        // exists; `{source, url}` open it at a card. Unlink… asks first.
        "git.add_remote" => crate::import::link::run(app, params),
        "git.remove_remote" => crate::import::link::ask_unlink(app, params),
        "project.autosave" => {
            let on = !app.session.settings.autosave;
            app.run("project.autosave", json!({"on": on}));
        }
        "git.push" => crate::history::push(app),
        "git.pull" => crate::history::pull(app),
        "project.new" => app.guard(Next::NewProject),
        "project.from_template" => app.open_gallery(),
        "project.save_as" if app.session.library().is_some() => {
            ask(app, tl!("Save Project As"), tl!("A name for the project, kept in this browser"), tl!("Save"), "project.save_as")
        }
        "project.save_as" if app.native_pickers => app.request_pick(Pick::SaveProjectAs),
        // In the browser the PDF is downloaded, as the build log's output files are.
        "build.save_pdf" if app.session.library().is_some() => crate::save_pdf::save(app, None),
        "build.save_pdf" if app.native_pickers => app.request_pick(Pick::SavePdf),
        "file.import" if app.native_pickers => app.request_pick(Pick::AddFiles),
        "file.unzip" if app.native_pickers => app.request_pick(Pick::ImportZip),
        "file.unzip" => {
            let prompt = Prompt {
                title: tl!("Import a Zip File"),
                label: tl!("The zip file on disk to unzip into the project"),
                value: String::new(),
                action: tl!("Unzip"),
                command: "file.unzip",
                params: Box::new(|v| json!({"source": v})),
                focus: true,
            };
            app.view.dialog = Some(Dialog::Prompt(prompt));
        }
        // Without native pickers (the web app, for now) the path is typed.
        "file.import" => {
            let prompt = Prompt {
                title: tl!("Add a File"),
                label: tl!("The file on disk to copy into the project"),
                value: String::new(),
                action: tl!("Add"),
                command: "file.import",
                params: Box::new(|v| json!({"source": v})),
                focus: true,
            };
            app.view.dialog = Some(Dialog::Prompt(prompt));
        }
        "project.save_as" => ask(app, tl!("Save Project As"), tl!("The folder to write the project's files to"), tl!("Save"), "project.save_as"),
        "build.save_pdf" => ask(app, tl!("Save PDF As"), tl!("The file to write the PDF to"), tl!("Save"), "build.save_pdf"),
        "project.save" if app.session.dir().is_none() => run(app, "project.save_as"),
        // The system's Export to… menu: which format; where, it asks.
        "build.export" if params["path"].is_null() => ask_export(app, params),
        "file.new" => ask(app, tl!("New File"), tl!("Its path in the project, such as chapters/intro.tex"), tl!("Create"), "file.new"),
        "file.new_folder" => ask(app, tl!("New Folder"), tl!("Its path in the project, such as chapters/figures"), tl!("Create"), "file.new_folder"),
        // Compiling from the button, its shortcut, a menu or All Commands shows the PDF again
        // when the build log was shown in its place (#209). The automatic build leaves the log
        // where it is: it runs while the log is read.
        "build.compile" => {
            app.view.logs = false;
            app.run(id, json!({}));
        }
        crate::keep_packages::COMMAND => crate::keep_packages::start(app),
        "history.show_line" => crate::history::show_line(app, params),
        "build.auto" => {
            let on = !app.session.settings.auto_compile;
            app.run("build.auto", json!({"on": on}));
        }
        _ => {
            app.run(id, json!({}));
        }
    }
}

/// Why engine command `id` cannot run now, if it cannot, as the window offers it: the PDF can be
/// saved before the first build, which saving it runs.
pub(crate) fn command_enabled(app: &App, id: &str) -> Result<(), String> {
    if id == "build.save_pdf" {
        return crate::save_pdf::enabled(app);
    }
    if matches!(id, "file.move_tab_left" | "file.move_tab_right")
        && let Some(at) = app.session.current().and_then(|c| app.session.open_files().iter().position(|o| o == c))
    {
        return crate::editor::can_move_tab(id, at, app.session.open_files().len());
    }
    texcraft_engine::cmd::find(id).map_or_else(|| enabled(app, id), |c| (c.enabled)(&app.session))
}

/// The label of command `id` where the window words it differently from the registry: what Save
/// and Save PDF do in the browser, and the forge's name on its commands.
pub(crate) fn label(app: &App, id: &'static str, english: &'static str) -> &'static str {
    let browser = app.session.library().is_some();
    match id {
        "build.save_pdf" if browser => tl!("Download PDF"),
        "project.save" if browser => tl!("Keep in This Browser"),
        "edit.hide_slide" if crate::formatted::slide_hidden(app) => tl!("Show Slide"),
        _ => crate::forge::label(app, id).unwrap_or_else(|| crate::i18n::tid(id, english)),
    }
}

/// Whether the menus offer command `id` here: downloading the project as a zip is the browser's
/// way to keep a copy elsewhere (a desktop project is a folder already); committing to and
/// updating from a forge are for a project opened from one, saving to one for the others; AI's
/// entries need AI features on and a connected model; on the start page, only what needs no
/// project. All Commands lists the others all the same.
pub fn in_menus(app: &App, id: &str) -> bool {
    if app.start && !on_start_page(app, id) {
        return false;
    }
    match id {
        "project.download_zip" | "help.desktop_app" => app.session.library().is_some(),
        // The copies are of the desktop's TeX Live (#273).
        crate::keep_packages::COMMAND => !cfg!(target_arch = "wasm32"),
        "forge.commit" | "forge.pull" => app.session.forge().is_some() && !app.session.live_shared(),
        "project.sync" => crate::sync::has_remote(app),
        "forge.save_to_github" => app.session.forge().is_none() && crate::forge_save::offered(app, texcraft_engine::forge::Service::GitHub),
        "forge.save_to_gitlab" => app.session.forge().is_none() && crate::forge_save::offered(app, texcraft_engine::forge::Service::GitLab),
        "forge.save_to_gitea" => app.session.forge().is_none() && crate::forge_save::offered(app, texcraft_engine::forge::Service::Gitea),
        "git.add_remote" => app.session.forge().is_none(),
        id if AI_COMMANDS.contains(&id) => crate::ai::offered(app),
        id if is_advanced(id) => app.prefs.advanced,
        "edit.new_slide" | "edit.move_slide_up" | "edit.move_slide_down" | "edit.hide_slide" | "view.slide_overview" => {
            crate::formatted::slides_shown(app)
        }
        _ => true,
    }
}

/// The guide's page for getting the desktop app (in the browser: the desktop app reaches
/// Overleaf and other git servers, folders, and a TeX Live of its own).
pub(crate) fn desktop_app(app: &mut App) {
    app.ctx.open_url(egui::OpenUrl::new_tab(guide_page("index.html#download")));
}

/// Downloads the project as a zip file (in the browser; with a `path`, writes it there) and says
/// so on the status line.
fn download_zip(app: &mut App, params: &serde_json::Value) {
    let Some(done) = app.run("project.download_zip", params.clone()) else { return };
    let file = done["path"].as_str().unwrap_or_default();
    let said = if done["download"].as_bool() == Some(true) {
        tl!("Downloading {file}.").replace("{file}", file)
    } else {
        tl!("Saved to {path}.").replace("{path}", file)
    };
    app.view.status = Some((said, false));
}

/// Exports to `format`: asks where (a native picker, or a typed path), then runs `build.export`.
/// The PDF is the last build's (`save_pdf`).
pub(crate) fn export(app: &mut App, format: texcraft_engine::Export, layout: Option<texcraft_engine::ExportLayout>) {
    if format == texcraft_engine::Export::Pdf {
        return run(app, "build.save_pdf");
    }
    // In the browser there is no file to choose: the shell downloads what the export makes.
    if app.session.library().is_some() {
        let name = app.export_name(format);
        if let Some(done) = app.run("build.export", json!({"format": format, "layout": layout, "path": name, "background": true})) {
            export_started(app, &done);
        }
        return;
    }
    if app.native_pickers {
        return app.request_pick(Pick::Export(format, layout));
    }
    let prompt = Prompt {
        title: tl!("Export As"),
        label: tl!("The file to write the export to"),
        value: String::new(),
        action: tl!("Export"),
        command: "build.export",
        // On its thread, as from the system's file dialog: the window shows the export running.
        params: Box::new(move |v| json!({"format": format, "layout": layout, "path": v, "background": true})),
        focus: true,
    };
    app.view.dialog = Some(Dialog::Prompt(prompt));
}

/// `build.export` without a `path`: [`export`] to the format `params` name.
fn ask_export(app: &mut App, params: &serde_json::Value) {
    match serde_json::from_value(params["format"].clone()) {
        Ok(format) => export(app, format, serde_json::from_value(params["layout"].clone()).unwrap_or_default()),
        Err(_) => app.view.status = Some((tl!("Name the format to export to.").to_owned(), true)),
    }
}

/// After `build.export`: an export started on its thread is said on the status line, which says
/// again when it ends (`App::draw`).
pub(crate) fn export_started(app: &mut App, done: &serde_json::Value) {
    if done["started"] != true {
        // Made at once: a zip in the browser.
        return export_done(app, done);
    }
    let Ok(format) = serde_json::from_value::<texcraft_engine::Export>(done["format"].clone()) else { return };
    let label = crate::preview::export_label(format, serde_json::from_value(done["layout"].clone()).unwrap_or_default());
    app.view.status = Some((tl!("Exporting as {format}…").replace("{format}", label), false));
}

/// Says what an export that ended wrote, and for a zip of the sources what was added to it from
/// outside the project, or what the document needs that is not in it.
pub(crate) fn export_done(app: &mut App, done: &serde_json::Value) {
    let path = done["path"].as_str().unwrap_or_default();
    let added: Vec<&str> = done["added"].as_array().into_iter().flatten().filter_map(|a| a["file"].as_str()).collect();
    let said = if done["download"] == true {
        tl!("Downloading {file}.").replace("{file}", path)
    } else if added.is_empty() {
        tl!("Exported to {path}.").replace("{path}", path)
    } else {
        tf!("Exported to {path}, with files from your TeX folders: {files}.", path = path, files = added.join(", "))
    };
    app.view.status = Some((said, false));
    crate::export_report::open(app, done);
}

/// The kind of build output `params` names (`{"output": "pdf"}`), as listed by `build.outputs`.
fn output_kind(app: &mut App, params: &serde_json::Value) -> Option<&'static str> {
    let asked = params.get("output").and_then(serde_json::Value::as_str).unwrap_or_default();
    let kind = texcraft_engine::OUTPUT_KINDS.into_iter().find(|k| *k == asked);
    if kind.is_none() {
        app.view.status = Some((tl!("Name the build output: pdf, pdfx, synctex or log.").to_owned(), true));
    }
    kind
}

/// Saves one of the last build's files: downloaded in the browser, else where the user chooses.
pub(crate) fn save_output(app: &mut App, params: &serde_json::Value) {
    let Some(kind) = output_kind(app, params) else { return };
    if let Some(path) = params.get("path").and_then(serde_json::Value::as_str) {
        return app.save_output(kind, path);
    }
    let Some(name) = app.session.outputs().into_iter().find(|o| o.kind == kind).map(|o| o.name) else {
        app.view.status = Some((tl!("The last build made no file of this kind: compile the project first.").to_owned(), true));
        return;
    };
    if app.session.library().is_some() {
        app.save_output(kind, &name);
    } else if app.native_pickers {
        app.request_pick(Pick::SaveOutput(kind));
    } else {
        let prompt = Prompt {
            title: tl!("Save Build Output As"),
            label: tl!("The file to write it to"),
            value: name,
            action: tl!("Save"),
            command: "build.save_output",
            params: Box::new(move |v| json!({"output": kind, "path": v})),
            focus: true,
        };
        app.view.dialog = Some(Dialog::Prompt(prompt));
    }
}

/// Shows the saved copy of one of the build's files in the system's file manager.
fn show_output(app: &mut App, params: &serde_json::Value) {
    if let Err(reason) = enabled(app, "view.show_output") {
        app.view.status = Some((reason, true));
        return;
    }
    let Some(kind) = output_kind(app, params) else { return };
    match app.session.saved_output(kind) {
        Some(path) => {
            let path = path.to_path_buf();
            app.view.status = Some((tl!("Showing {path} in its folder.").replace("{path}", &path.display().to_string()), false));
            app.reveals.push(path);
        }
        None => app.view.status = Some((tl!("Save it first: the build keeps its files in memory.").to_owned(), true)),
    }
}

/// Whether the system's terminal can be opened in the project's folder, or why not.
fn terminal_enabled(app: &App) -> Result<(), String> {
    let why = match app.terminal {
        _ if app.session.library().is_some() => tl!("A web page cannot open a terminal, and the project is in the browser, not in a folder."),
        crate::TerminalHost::Unavailable => tl!("This window cannot open the system's terminal."),
        crate::TerminalHost::Sandboxed => {
            tl!("TeXCraft's Flatpak cannot open a terminal: its sandbox lets it start no program outside it. The AppImage can.")
        }
        crate::TerminalHost::Available if app.session.dir().is_none() => tl!("Save the project first: the terminal opens in its folder."),
        crate::TerminalHost::Available => return Ok(()),
    };
    Err(why.to_owned())
}

/// `view.open_terminal`: the system's terminal in the project's folder, or in the folder of it
/// `path` names (a file's folder, for a file).
fn open_terminal(app: &mut App, params: &serde_json::Value) {
    let opened = terminal_enabled(app).and_then(|()| terminal_folder(app, params));
    app.view.status = Some(match opened {
        Ok(dir) => {
            let said = tl!("Opening a terminal in {folder}.").replace("{folder}", &dir.display().to_string());
            app.terminals.push(dir);
            (said, false)
        }
        Err(reason) => (reason, true),
    });
}

/// The folder on disk that `params` names in the project (`{"path": …}`), the project's without one.
fn terminal_folder(app: &App, params: &serde_json::Value) -> Result<std::path::PathBuf, String> {
    let mut dir = app.session.dir().cloned().unwrap_or_default();
    let asked = match params.get("path") {
        None => "",
        Some(path) => path.as_str().ok_or_else(|| tl!("The path is the name of a file or a folder of the project.").to_owned())?,
    };
    if !asked.is_empty() {
        let path = texcraft_engine::project::ProjectPath::new(asked).map_err(|e| e.to_string())?;
        let project = app.session.project();
        let inside = format!("{}/", path.as_str());
        if project.get(&path).is_some() {
            if let Some((folder, _)) = path.as_str().rsplit_once('/') {
                dir.push(folder);
            }
        } else if project.paths().any(|p| p.as_str().starts_with(&inside)) || app.session.empty_folders().any(|f| *f == path) {
            dir.push(path.as_str());
        } else {
            return Err(tl!("There is no file or folder {path} in the project.").replace("{path}", path.as_str()));
        }
    }
    if dir.is_dir() {
        Ok(dir)
    } else {
        Err(tl!("The folder {folder} is not on the disk: save the project first.").replace("{folder}", &dir.display().to_string()))
    }
}

fn ask(app: &mut App, title: &'static str, label: &'static str, action: &'static str, command: &'static str) {
    let prompt = Prompt { title, label, value: String::new(), action, command, params: Box::new(|v| json!({"path": v})), focus: true };
    app.view.dialog = Some(Dialog::Prompt(prompt));
}

/// The typed Save As (no native picker on the desktop), its path started with `value`.
pub(crate) fn ask_save_as(app: &mut App, value: String) {
    ask(app, tl!("Save Project As"), tl!("The folder to write the project's files to"), tl!("Save"), "project.save_as");
    if let Some(Dialog::Prompt(p)) = &mut app.view.dialog {
        p.value = value;
    }
}

/// Asks for a project folder: with a native picker, or a typed path.
pub(crate) fn pick_project(app: &mut App) {
    if app.session.library().is_some() {
        // The start page lists the browser's projects.
        app.start = true;
    } else if app.native_pickers {
        app.request_pick(Pick::OpenProject);
    } else {
        ask(app, tl!("Open Project Folder"), tl!("The folder that holds the project's files"), tl!("Open"), "project.open");
    }
}
