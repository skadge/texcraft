# TeXCraft design language

> **Last updated:** 2026-11-22 · **Change:** first version

TeXCraft keeps the arrangement users of online LaTeX editors know:
- files on the left, the source in the middle, the PDF on the right;
- the build button above the PDF, the log in the PDF's place;
- a rail of sections at the far left.

The drawing is our own. The aim is a calm, precise tool: a quiet frame around two documents (the source and the paper), with colour reserved for meaning (the action, errors, warnings, success).

Every value below is a token in `crates/ui-egui/src/theme.rs`. Widgets never use a literal colour or size.

## Principles

1. **The documents are the brightest things on screen.** The frame (top bar, rail, panels, toolbars) sits one step back from the editor and the paper, separated by hairlines rather than boxes.
2. **One accent.** It marks the primary action (Compile), the current selection and keyboard focus. Errors, warnings and success have their own colours and always come with an icon or a word.
3. **Quiet until needed.** Row actions appear on hover and focus. Counts appear only when not zero. A panel with nothing to show says what would appear there and how to get it.
4. **Exact alignment.** Everything sits on a 4 px grid, and toolbars share one height so their baselines line up across the window.
5. **Honest controls.** A feature that does not work yet is either absent or shown disabled with the reason in its tooltip. It never fakes success.

## Colour

Two themes, light and dark, following the system by default. Neutrals are slightly cool and low in chroma.

| Token | Light | Dark | Use |
|---|---|---|---|
| `frame` | `#F4F5F7` | `#17191C` | Top bar, rail, side panel, toolbars |
| `surface` | `#FFFFFF` | `#1E2024` | Editor, dialogs, cards |
| `canvas` | `#E6E8EC` | `#2A2D32` | Behind the PDF pages |
| `raised` | `#FFFFFF` | `#25282D` | Menus, popovers, tooltips |
| `separator` | `#E1E4E8` | `#2C3036` | Hairlines between regions (decorative) |
| `control_border` | `#727985` | `#7D8490` | Outlines of fields and buttons (3:1) |
| `text` | `#1B1E23` | `#E7E9EC` | Body text |
| `text_muted` | `#5B626C` | `#A2A8B1` | Secondary text, inactive icons |
| `accent` | `#2557D6` | `#7AA7FF` | Primary action, selection, focus |
| `accent_muted` | `#4A5B8B` | `#8FA3CC` | The accent, quieter: marks that point without calling (the tip of the day) |
| `on_accent` | `#FFFFFF` | `#0D1830` | Text on the accent |
| `accent_soft` | accent at 10 % | accent at 16 % | Selected rows, active toggles |
| `error` | `#B0261A` | `#FF8A80` | Errors |
| `warning` | `#7F5200` | `#F2C45A` | Warnings |
| `success` | `#17683B` | `#6FD39A` | A clean build |

Hover is the text colour at 6 % over the surface, and pressed is 10 %. Selection in text is the accent at 22 % (light) or 30 % (dark).

Contrast is checked by a test:
- Text tokens reach 4.5:1 on `frame`, `surface` and `raised`.
- The accent, which is also the links' colour, reaches 4.5:1, on `canvas` too.
- `control_border` reaches 3:1.
- `separator` is decorative and exempt.

Syntax colours are tuned per theme and reach 4.5:1 on `surface` and on `bracket_span` (`#EAF3F4`, `#253338`), the shade between the bracket at the caret and its match. The user can change each, and the shade, per theme (Settings › Appearance › Syntax colours, `syntax_colors::COLORS`); one that falls short is kept and flagged there in words.

### The accent from another colour

The values above are TeXCraft's. Settings › Appearance › Accent colour can give another base colour
instead: the desktop's (the default, when the desktop shares one), or one of a palette of our own
(`accent::PALETTE`, kept by name in the preferences so it can be retuned). `accent::derive` makes
every accent token from it, for each theme:

1. In OKLCH, each of `accent` and `accent_muted` takes the base's hue (turned as far as TeXCraft's
   token is from TeXCraft's blue), its chroma in the same proportion as TeXCraft's token to the
   blue, and TeXCraft's token's lightness moved by as much as the base is lighter or darker than
   the blue. Colours sRGB cannot show lose chroma, never hue or lightness.
2. The lightness then moves, the least it can, until the rules hold:
   - the accent, as text and links, 4.5:1 on `frame`, `surface`, `raised`, `canvas`, a hovered row
     and a selected one;
   - `on_accent` (white, or a deep shade of the accent, whichever reads better) 4.5:1 on the
     accent, also hovered and pressed;
   - `text` 4.5:1 on a selected row (`accent_soft`), selected text (`selection`) and the accent's
     badge tint;
   - the focus ring and an active field's outline 3:1;
   - `accent_muted` 4.5:1 on the same surfaces as the accent.
3. `accent_soft` and `selection` are the accent at TeXCraft's alphas.

When no lightness serves (none has been found yet), TeXCraft's tokens are kept. TeXCraft's blue
goes through the same steps and comes out as the table's values. A test runs hostile colours
(pale yellow, near-white, near-black, pure red, green and blue, mid grey) and the palette through
every rule in both themes.

## Type

| Role | Face | Size / line | Weight |
|---|---|---|---|
| Interface | Inter | 13 / 18 px | Regular; SemiBold for titles |
| Small labels, counts, status bar | Inter | 12 / 16 px | Regular |
| Dialog titles | Inter | 16 / 22 px | SemiBold |
| Source | Monospace | 13.5 / 21 px | Regular |
| Formatted view text | Source Serif 4 | 16 / 26 px, about 70 characters to the line | Regular, Italic; Semibold for headings (30 to 16 px by level) and bold |

Faces come from storytold/craft-fonts through the optional `CRAFT_FONTS_DIR`: Inter and Source Serif 4 from its Latin catalog, and Liberation Mono for code until craft-fonts offers a face drawn for code (to be proposed there). Without the checkout, egui's bundled faces are used and every size stays the same.

## Space and shape

- The grid unit is 4 px. Gaps are 4, 8, 12, 16 or 24 px.
- Radii: 6 px for controls, 8 px for menus, cards and dialogs, fully round for badges and the build button.
- Fixed heights:

  | Element | Height |
  |---|---|
  | Top bar | 44 px |
  | Pane headers and toolbars | 36 px |
  | Tabs | 32 px |
  | Status bar | 24 px |
  | Rail | 48 px wide, 36 px buttons |
  | File rows | 26 px |
  | Page thumbnails | 96 px wide |
  | File map | 80 px wide, 2 px per row of text |

- Icons are 16 px in toolbars and rows and 18 px on the rail. All are from the Lucide set, drawn with a 1.75 px stroke and tinted with `text_muted`, or with `text` when active.
- Menus and popovers float on `raised` with a 1 px `separator` border and a soft shadow (0 6 20 px, black at 14 % light, 40 % dark).

## Regions

```
┌──────────────────────────────────────────────────────────────────────────────┐
│ ◆ File Edit Insert View Build Help        project ▾        [⊟ ⊞ ⊡] │ – □ × │ top bar 44
├──┬───────────────┬─────────────────────────────┬─────────────────────────────┤
│▣ │ FILES     + ⋯ │ main.tex  intro.tex ×       │ (▶ Compile ▾)  ≣ 2   ⤓   │ 36
│  │ ▾ sections    │ Source │Formatted   B I ∑ … │      ‹ 1 / 3 ›   − 100% + │
│◫ │   intro.tex   ├─────────────────────────────┼─────────────────────────────┤
│  │ main.tex  ●   │  1 \documentclass{article}  │   ┌───────────┐             │
│  │ refs.bib      │  2 \usepackage{amsmath}     │   │  paper    │             │
│  │───────────────│  …                          │   │           │             │
│  │ OUTLINE       │                             │   └───────────┘             │
│⚙ │ 1 Introduction│                             │                             │
├──┴───────────────┴─────────────────────────────┴─────────────────────────────┤
│ ● Compiled 0.4 s · 0 errors        Ln 12, Col 4 · LaTeX · retex             │ status 24
└──────────────────────────────────────────────────────────────────────────────┘
```

- **Top bar.**
  - On the left: the app mark and the menus.
  - In the centre: the project name, with its menu (rename, download source, copy) and an unsaved-changes dot.
  - On the right: the layout switch (editor and PDF, editor only, PDF only).
  - In the desktop app, the window's controls at the far right (minimize, maximize or restore, close: Lucide `minus`, `square` or `copy`, `x`), round, the close button red under the pointer. The window has no system title bar: the bar's empty space moves the window, a double-click on it maximizes or restores it, and the window's edges resize it. Settings › Appearance › System title bar gives the system's frame back instead.
  - Sharing and history buttons appear when those features exist (docs/ROADMAP.md).
- **Rail.** Files and Outline at the top; Settings and Help at the bottom.
  - The active section has an accent bar on its inner edge.
  - Clicking the active section hides the side panel.
- **Side panel.** Files, as a tree with folders that fold, a type icon per file, the main document marked, and row actions on hover. The outline sits below, in a resizable split.
- **Editor pane.**
  - Tabs, then the editor toolbar (Source/Formatted switch, formatting buttons).
  - The editor has a gutter with line numbers and markers for errors and warnings.
  - The current line has a soft band.
  - While the caret is next to a bracket, it and its match are outlined and what is between them is shaded in `bracket_span`, under the find matches and the selection. A bracket without a match has a dashed box in `warning` instead, and screen readers hear of it once the caret rests there.
  - The file map (`file_map_width`) at the source's right edge, on `surface` with a `separator` hairline on its left: the text drawn small as blocks in their syntax colours, softened; the part in view as a band of `hover` (`pressed` while dragged) outlined in `control_border`; and a column of marks at its edge: comments in their author's colour, find matches in `text_muted` (the current one longer, in `accent`), problems as a bar (`error`), a triangle (`warning`) or a dot (`note`), and the caret's line as a rule in `text`. It is for the pointer and takes no focus; it hides when the text beside it would keep less than four times its width.
- **Preview pane.**
  - A round Compile button with a menu segment: automatic build, build options, clearing build files. With the automatic build on it is Auto-Compile, outlined in the neutral style with turning arrows (a spinner while it builds): the accent stays for an action to take.
  - The log button with its count, and Download.
  - Page navigation and zoom on the right.
  - Pages sit on `canvas` with a soft shadow.
- **Log.** It replaces the pages and has a "Back to PDF" button.
  - Filter tabs with counts (All, Errors, Warnings, Notes).
  - One card per message: an icon and its severity in words, the message, the place as a link, and help when retex gives it.
  - The raw log sits at the end.
- **Status bar.**
  - On the left: the build state (with a small progress ring while building) and its last result.
  - On the right: the caret's line and column, and the engine.
- **Dividers.** 1 px lines with an 8 px grab area. The dividers next to the editor have a small collapse handle at the midpoint. The divider between editor and PDF will carry the two navigation buttons (docs/ROADMAP.md).

## Patterns

One way for each kind of thing, by construction: each is a shared helper, so a new dialog or
setting looks and behaves as the others do (docs/ux-review-2.md).

- **Dialogs** (`dialogs.rs`, `sheet.rs`). A box no wider than the window, a sheet on a phone. The
  header (`dialogs::header`, or `dialogs::title` for a dialog of one page): Back first when the
  dialog has pages (named for where it goes: "Back to sources"), the title, then anything the
  dialog keeps beside it (Settings' and the gallery's search), and Close (×) at the row's end,
  which does what Escape does. The footer (`dialogs::actions`): the one primary action
  (`dialogs::primary`, the accent, or `error` when it destroys something) right-most, the others
  (`dialogs::secondary`: Cancel, Back, Not Now) to its left, a discarding action (Don't Save) alone
  at the left end. Enter in the last field is the primary action; Escape closes; the keyboard
  starts in the dialog and goes back to what opened it. A choice of a place or a source is a grid of cards (Import, Add a Connection, Where to
  Keep It; a list on a phone); a running operation's progress takes the footer's place
  (`dialogs::progress`).
- **Settings** (`settings.rs`). A sidebar of pages (an icon and a name) under small capital
  group names, the page shown in a filled accent row; the page's title and a muted line saying
  what it holds; its settings in sections whose headings (a chevron, the name in small capitals,
  a hairline to the edge) fold them. A setting (`settings::setting`) is a row of a two-column
  form: its name (sentence case) in the first column, its control in the second with one line or
  two of help under it (all stacked on a phone), the control named after the row. On or off: a
  checkbox carrying the name, in the second column (`settings::toggle`). Two or three short choices: a segmented
  control; more, or long names: a drop-down. A choice of colours: a row of round swatches in
  the second column (`widgets::swatches`, `settings::setting_below`), each a radio button named by its
  colour, the chosen one ringed and checked, the arrows between them. A number: a slider with its value before it. The
  most used setting of a section first. A feature's quick choices elsewhere (the Compile button's
  menu, the status bar's spelling language) are the same settings, not copies, and their menu
  ends with "… Settings…", which opens the section (`settings::menu_link`).
- **States** (`widgets::state_badge`). A small pill: an icon and the state in words, on the tone's
  tint (`Tokens::tint`, stronger in the dark theme so that it is seen as much).
- **Empty states.** A pane (no file, no PDF): `widgets::pane_empty`, an icon, what is missing and
  what to do, in its middle. A side panel's section: `widgets::panel_empty`, what is missing in
  bold and what to do under it.
- **Words.** Commands, buttons, menu entries, tabs and dialog titles in title case ("Zoom Out",
  "Previous Page", "Build Log"), as the command they run is named; settings' names, options in a
  drop-down, help and tooltips that explain in sentence case. An icon button is named as its
  command. An ellipsis (…) ends a label exactly when the action asks for more before it acts
  (Save PDF As…, Settings…). The status line: what happened, as a sentence ("Saved to …"); a
  failure starts "Could not …" and says what to do; a build's state is "Compiled", "Compiled with
  2 errors", "Failed: …".

## Motion

Hover and press colours change over 80 ms, and panels fold over 140 ms. Nothing moves when the system asks for reduced motion.

## Accessibility

Each region is reachable with F6. Every control has a translated name starting with its visible label. Focus is a 2 px accent ring outside the control. Build results are announced through a live region. Colour is never the only signal.
