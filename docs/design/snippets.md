# Snippets: the user's own pieces of LaTeX

> **Status:** proposed, for review · **Issues:** #83 (snippets), #85 (a menu of one's own); import
> touches #86 · **Written:** 2026-12-06

A **snippet** is a piece of LaTeX the user keeps, with a name, and inserts by a menu, a shortcut
or the completion list. It says where the caret goes after it is inserted, and where a selection
goes when the snippet is applied to one, so that one snippet both inserts an empty environment
and wraps the selected text in it. The design is our own. TeXCraft stays lean: snippets add one
submenu, one dialog and one kind of completion entry, nothing to the toolbars.

## What a snippet is

| Part | What it is | Example |
|---|---|---|
| Name | What the menus, the palette and the completion list show | Theorem |
| Body | The LaTeX, with **marks** (below) | `\begin{theorem}⟨selection⟩\end{theorem}` |
| Shortcut | Optional; any chord the keymap accepts | Ctrl+Alt+T |
| Abbreviation | Optional; a word that offers the snippet in the completion list | `thm` |
| In the Insert menu | Whether Insert › My Snippets lists it (#85) | yes |

### Marks

Four marks, which the editor draws as chips (the user never types their syntax):

- **Selection**: the selected text goes here. With nothing selected, the caret goes here instead,
  so `\textbf{⟨selection⟩}` gives `\textbf{|}` from a caret and `\textbf{word}` from a selection.
- **Caret**: where the caret ends up. Without one, it goes after the inserted text, or to the
  selection mark when nothing was selected.
- **Field 1, 2, …** with an optional default text: places to fill in, in order. After inserting,
  the first field is selected; Tab goes to the next, Shift+Tab back, and the caret mark comes
  last. Escape, or a click elsewhere, ends the fields. Fields with the same number change
  together (`\begin{⟨1:env⟩}…\end{⟨1:env⟩}`).
- **Clipboard**: the clipboard's text.

**Stored syntax:** `${selection}`, `${caret}`, `${1}` or `${1:default}`, `${clipboard}`. Only
`${` followed by one of these words or a number is a mark, so LaTeX's `$x$` and even `${\alpha}$`
stay text. A literal `${selection}` is written `$${selection}`. This keeps snippet files readable
and close to the snippet format other editors use, which helps importing.

**Indentation:** an inserted body takes the indentation of the line it goes on, line by line, as
a pasted block does. A wrapped multi-line selection keeps its own lines and is indented one level
more when its mark stands alone on an indented line of the body.

## Using a snippet

1. **Insert › My Snippets** (#85): the snippets marked "In the Insert menu", in the user's order,
   then a separator, **Manage Snippets…** and **New Snippet from Selection…**. With none marked,
   the submenu has only the two commands, and says "Your snippets appear here." as a disabled first
   entry. The submenu is the menu of one's own that #85 asks for.
2. **Its shortcut.** Each snippet is a command (`snippet.insert` with its id), bound in the shared
   keymap. The Keyboard Shortcuts dialog lists the snippets under "My Snippets" and finds conflicts
   as it does for every other command. A snippet's shortcut set in the snippet dialog goes through
   the same keymap.
3. **The completion list.** Typing a snippet's abbreviation (`thm`) offers it, with a mark that
   tells it from LaTeX's commands ("snippet"). Choosing it replaces the abbreviation. Snippets are
   offered only from an abbreviation, never for every word, so the list stays as it is.
4. **The command palette** (`view.commands`) lists every snippet as "Insert Snippet: Theorem".
5. **The formatted view.** A snippet goes in at the caret's source position. With a selection, its
   source is wrapped (only within one paragraph, as other wrapping commands there). The caret goes
   to the caret mark or the first field; Tab between fields works in the source editor only. The
   formatted view does not step through fields: the next field is often in markup the view does
   not show. Version 1 says so on the status line when a snippet has more than one field.

Inserting is one undoable edit. In Vim mode, a snippet inserted from Normal mode switches to
Insert mode on its first field, as `c` does.

## Making and editing snippets

**Manage Snippets…** opens a dialog, a sheet over the window like Settings, rather than a page in
Settings: snippets are edited while writing and tried at once.

```
┌ Snippets ────────────────────────────────────────────────────────────────────┐
│ ┌──────────────────────────┐ ┌──────────────────────────────────────────────┐ │
│ │ Search snippets          │ │ Name          [Theorem                     ] │ │
│ ├──────────────────────────┤ │ Shortcut      [Ctrl+Alt+T  ] (Record…)       │ │
│ │ ▸ Theorem      Ctrl+Alt+T│ │ Abbreviation  [thm      ]                    │ │
│ │   Bold                   │ │ ☑ In the Insert menu                         │ │
│ │   Figure (two columns)   │ │                                              │ │
│ │   Equation, aligned      │ │ ┌──────────────────────────────────────────┐ │ │
│ │                          │ │ │\begin{theorem}[ 1: title ]               │ │ │
│ │                          │ │ │  [ selection ]                           │ │ │
│ │                          │ │ │\end{theorem}[ caret ]                    │ │ │
│ │                          │ │ └──────────────────────────────────────────┘ │ │
│ │                          │ │ Add: (Selection) (Caret) (Field) (Clipboard) │ │
│ │                          │ │                                              │ │
│ │                          │ │ Preview, with "some text" selected:          │ │
│ │                          │ │   \begin{theorem}[title]                     │ │
│ │                          │ │     some text                                │ │
│ │                          │ │   \end{theorem}|                             │ │
│ ├──────────────────────────┤ │                                              │ │
│ │ (+ New) (Duplicate) (⋯)  │ │                          (Delete Snippet…)   │ │
│ └──────────────────────────┘ └──────────────────────────────────────────────┘ │
│ (Import…) (Export…)                                                   (Done) │
└──────────────────────────────────────────────────────────────────────────────┘
```

- **The list:** a list box (one Tab stop, arrows, Home and End, type to search), in the user's
  order. Alt+Up and Alt+Down, or a drag, reorder it: that is the order of the Insert menu. Each row
  says its name and its shortcut. An empty list says what snippets are for and offers two starter
  snippets (below).
- **The body editor:** the source editor (code font, syntax colours, Vim mode if on), with marks as
  chips: a chip is one unit for the caret and Backspace, named for screen readers ("selection
  mark", "field 1: title"). The **Add** buttons insert a mark at the caret; a field asks for its
  default text in place. Typing `${` offers the marks too.
- **The preview** shows the result for a sample selection ("some text") and for none, with the
  caret drawn, so the marks need no explanation.
- Changes are kept as they are made (no Save button). Delete asks, and Undo in the dialog brings
  the snippet back. Done (or Escape) closes the dialog.
- **New Snippet from Selection…** (Insert › My Snippets, and the text's context menu) opens the
  dialog on a new snippet whose body is the selection, with the name field focused.

**Accessibility:** the dialog traps no keys. F6 moves between the list, the fields and the
buttons, and Escape leaves the body editor before it closes the dialog. Each control is named by
its visible label, and a snippet added, deleted or moved is announced.

## Where snippets are kept

- **Version 1: the user's snippets**, for every project, kept with the preferences on the
  desktop and in the browser's storage, like shortcuts.
- **Later: a project's snippets**, in `.texcraft/snippets.json` in the project, so the co-authors of
  a paper share its notation. In the list they come first, under the project's name, and a
  snippet can be moved between the two.

Two **starter snippets** come with an empty list, as examples the user can change or delete:
"Environment" (`\begin{${1:name}}${selection}\end{${1:name}}`) and "Bold" (`\textbf{${selection}}`).
Nothing else is built in: the Insert menu already has the common markup (#84).

## Import and export

- **Export…** and **Import…** read and write a JSON file of snippets: name, body in the stored
  syntax, shortcut, abbreviation, whether in the menu. Importing adds the snippets; one with a name
  already in the list is offered as "Theorem (2)". Shortcuts that clash with ones already bound
  are left unbound, and the dialog lists them.
- **The snippet JSON of code editors** (a name with `prefix`, `body` and `description`, `$1`,
  `${1:text}`, `$0`, `$TM_SELECTED_TEXT`) is a publicly documented format. Importing it maps its
  marks onto ours and refuses what has no equivalent (choices, transforms), saying which.
- **Kile's user tags** (#83 asks for it, and #86 for its shortcuts): only from a behaviour
  specification written by someone who used Kile and exported its configuration
  (standards/clean-room.md). We don't read Kile's source (GPL), nor its install. The import
  reads the file the user picks and maps its cursor and selection markers onto ours. Until that
  specification exists, Import offers the JSON formats only and says Kile is not supported yet.

## For agents and the automation interface

Engine commands, so that everything above works without the window (rule 14):
`snippet.list`, `snippet.add`, `snippet.edit`, `snippet.remove`, `snippet.move`,
`snippet.insert` (`id`, optional `path` and selection; returns the inserted range and the
fields' ranges), `snippet.import`, `snippet.export`. The snippets live in the engine
(`texcraft_engine::snippets`: parsing the marks, expanding a body against a selection, the
clipboard and an indentation), persisted by the app with the preferences. Expanding is a pure
function, which the tests check directly. The window keeps only the fields' state while the
user steps through them.

## Out of scope for version 1

- Code in snippets (dates, file names, counters), and fields that transform other fields.
- Snippets that trigger as one types, without the completion list.
- Stepping through fields in the formatted view.

## Questions for review

1. **Mark syntax in files:** the `${…}` above, or something no LaTeX can contain (`«selection»`)?
   `${…}` eases importing; `«…»` needs no escaping rule.
2. **Abbreviations:** offer snippets in the completion list from version 1, or the menu, the
   shortcut and the palette only, with abbreviations later?
3. **Project snippets:** needed in version 1 (shared notation with co-authors), or later?
4. **Starter snippets:** the two above, or none?
5. **The menu's name:** "My Snippets" (in Insert), or a top-level menu of its own when it has
   entries? A submenu keeps the menu bar as it is (#84's lean UI); a top-level menu is one click
   shorter.
