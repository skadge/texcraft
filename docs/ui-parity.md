# UI parity

> **Last reviewed:** 2026-12-10 · **Last updated:** 2026-12-10 · **Change:** major (first version) · **Target:** Overleaf's editor, as of 2026-12

How closely TeXCraft's tools match Overleaf's, the editor most of our users come from. The rule:
**every tool Overleaf's editor offers has its equivalent in TeXCraft's normal mode**, with Settings ›
Editor › Show advanced tools off. TeXCraft may offer more in normal mode, such as Word export,
slides, snippets or pre-flight checks. But advanced or niche LaTeX tools go behind the switch, so
the toolbars and menus stay as approachable as Overleaf's. Vim mode, search folders, regex
search, git remotes and linking, and the raw log stay outside the switch.

Evidence is the code on `main` at c169602 and the user guide. Overleaf is known from its
documentation and from a behaviour specification written by watching it, kept outside the
repository (clean room, AGENTS.md rule 23). This page names tools by what they do; it doesn't
copy Overleaf's wording. Overleaf's account, billing and AI-subscription features are out of
scope.

**Overall ≈ 75%** (estimated). Every core tool has an equivalent. Most gaps are toolbar
buttons, shortcuts, and a few settings and editor aids.

| Area | Status | % | Evidence and gaps |
|---|---|---:|---|
| Editor toolbar | Undo and Redo (greyed out with nothing to undo or redo, #121; the first to give way in a narrow pane), headings, Bold, Italic, Formula, Symbols (its own button, the first to give way in a narrow pane, #136), Link, Cross-Reference, Citation, Figure, Table, lists, Source/Formatted switch, Suggest Changes, Find | 70% | `editor.rs` `GROUPS`, `formatted_bar.rs`. Gaps: Formatted mode's paragraph styles are Body Text and Heading 1–3, where Overleaf lists Section to Subparagraph. No Add a Comment button (#137). Table inserts a fixed table, with no rows × columns picker (#138). |
| Menu bar | File, Edit, Insert, Help | 60% | `ui_cmd.rs` `MENU_BAR`. Gaps: no Format menu (Bold, Italic, lists, indentation and paragraph styles are under Insert, #139). Comment is under Edit › Review, not Insert (#140). No Word count (#141). No View menu (#144): the view commands are in the top bar's layout switch, the rail, the PDF toolbar and All Commands. |
| Keyboard shortcuts | Find, comment lines, Bold, Italic, Select All, Tab and Shift+Tab indent, compile, completion; Overleaf's keys as second shortcuts where ours differ: Ctrl+Y redo (Windows, Linux), Ctrl+Shift+L go to line, Ctrl+J review panel, Ctrl+Shift+A suggest changes, Ctrl+Shift+C add a comment; Ctrl+U uppercase, Ctrl+Shift+U lowercase; Delete Line on Ctrl+Shift+K (Vim mode keeps its own Ctrl keys) | 100% | `ui_cmd::ALSO`. Ctrl+Shift+M is Focus Mode, as there (Inline Formula moved to Ctrl+Alt+E). A difference kept on purpose: Ctrl+D adds the next occurrence as a caret here, and Delete Line is Ctrl+Shift+K. |
| Editor context menu | Cut, Copy, Paste, Select All, Show in PDF, Add a Comment, spelling suggestions, Add to Dictionary | 75% | `editor.rs` `context_menu`. Gaps: Paste without formatting, Delete, Suggest Changes. |
| Formatted (visual) mode | Headings, styles, lists, figures, tables with their own toolbar, formulas, comments and suggestions | 80% | `formatted*.rs`. Gaps: the heading names above, and #117–#119. |
| Find and replace | Find bar, project search, regex, case, whole word | 100% | `find_bar.rs`, `search.rs`. Regex and search folders go beyond. |
| Files and tabs | New file and folder, upload, rename, delete, main document, tabs, binary file view | 95% | Gap: a setting to show or hide the editor tabs. Close Others, Reopen Closed and the tab wheel go beyond (#120, #130, #132). |
| Compile and PDF | Compile, auto-compile, draft, stop on first error, log with entries and raw log, PDF zoom, fit, presentation, source ↔ PDF, PDF in its own window | 90% | Overleaf's compiler and TeX Live choices don't apply: TeXCraft has one engine, retex. |
| Review and comments | Comments, suggestions, accept and reject all, review panel | 85% | Gap: the shortcuts above. |
| History | History panel with versions and compare | 80% | Git history. Not compared item by item. |
| Settings | Auto-close brackets, spelling language, dictionary, main document, Vim keys, auto-compile, draft, stop on first error | 70% | `settings.rs`. Gaps: non-blinking cursor; show or hide editor tabs; the main bibliography file, where new references go; Emacs keys (to decide). |
| Editor aids | Outline, folding, completion, diagnostics in the margin | 70% | Gaps: breadcrumbs (the section path at the caret, #142), and a preview of the formula at the caret (#143). |
| Export | PDF, source zip, Word, OpenDocument, HTML, Markdown and others (`build.export`; the Export menu on the PDF toolbar) | 100% | Word export was in TeXCraft before this review (#8). |
| Advanced tools | Settings › Editor › Show advanced tools, off by default | beyond | Shipped: Capitalize Each Word and Sentence case (#124); Insert › Heading › Part (#129; Chapter stays in normal mode); Small Caps, Slanted, Superscript and Subscript in Insert › Text Style (#126); UPPERCASE and lowercase are in normal mode, as in Overleaf. Planned: Indent lines with a tab or N spaces (#122; Tab and Shift+Tab already indent), hard wrap (#123), search only in open tabs (#125), Insert › Environment (#127), toolbar customisation (#128). |

To keep in mind: a new tool that only some LaTeX users need, such as a niche environment,
text style or source-formatting aid, goes behind Show advanced tools. A tool most writers need
goes in normal mode, even when Overleaf lacks it.
