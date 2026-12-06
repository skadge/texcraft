# The bibliography view: a `.bib` file as a table of references

> **Status:** proposed · **Issue:** #98 · **Written:** 2026-12-06

A `.bib` file opens, like a `.tex` file, with the toolbar's switch between **Source** and
**Formatted**. Formatted shows the file's references as a table, one row per entry, and the
selected entry's fields beside it as a form. It edits the file, nothing else: TeXCraft is not a
reference manager (no library of its own, no PDFs, no notes, no folders), and the `.bib` text stays
the one truth. Every change from the view is an edit of that text, of the few characters it needs,
so undo, saving, history, collaboration and git diffs work as they do for typing in the source. The
design is our own.

## What it looks like

```
┌ Source │ Formatted ┐   [🔍 Search references          ]   [+ New Reference] [⋯]
├───────────────────────────────────────────────────────┬────────────────────────────────┤
│ Authors ▾          Title                 Year  Type    │ Article                    [▾] │
│ Lamport            Time, Clocks, and …   1978  Article │ Key   lamport1978              │
│ Knuth              The TeXbook           1984  Book    │ ────────────────────────────── │
│▌Holt, Quelch, …    How global brands …   2004  Article │ Author   Douglas B. Holt and … │
│ …                                                      │ Title    How global brands …   │
│                                                        │ Journal  Harvard Business Rev. │
│ ⚠ smith2020  cited in intro.tex, not in this file      │ Year     2004                  │
│                                                        │ Volume   82   Number 9         │
│                                                        │ Pages    68--75                │
│                                                        │ + Add a field                  │
│ 124 references · 3 cited · 1 problem                   │ Cited in intro.tex:12, …       │
└───────────────────────────────────────────────────────┴────────────────────────────────┘
```

When the pane is narrow, the form replaces the table, with Back; on a phone the same, full width.

## The table

- **Columns:** Authors (family names: "Lamport", "Holt, Quelch and Taylor", "Jannach et al." past
  three), Title, Year, Type, and, toggled from the ⋯ menu, Key, Journal or book (the venue) and
  Cited (how many times the project cites it). Values are shown as read: `{\"o}` as ö, braces and
  `--` as typeset, `@string` macros expanded (retex-bib's decoding).
- **Sort** by a column's header (again: the other way); the default is the file's own order, which
  is also what the source shows. The sort is a view, never a reordering of the file.
- **Search** filters as you type, across every field and the key; matches are highlighted.
- **Rows that are not references** say so: an entry the parser could not read ("Could not read
  this entry: line 41", opening the source there), a duplicate key, an entry missing a field its
  type needs. A key cited in the project and found in no `.bib` file is a row at the end, with
  **Add Reference** making an entry with that key.
- **Keyboard:** the table is a grid (arrows, Home/End, Page Up/Down, type-ahead on the sorted
  column); Enter moves into the form; Delete removes the reference, with Undo.

## The form

The selected entry's **type** (a picker: Article, Book, In Proceedings, Thesis, …, and Other with
the name typed) and **key**, then its fields:

1. the fields its type needs (an Article: author, title, journal, year), present or not, an empty
   one marked as missing;
2. the other fields it has, in the file's order;
3. **Add a field**, offering the type's usual optional fields first, any name allowed.

Each field is a text box holding the value **as written in the file**, LaTeX and all
(`Schr{\"o}dinger`), with how it reads under it when the two differ (Schrödinger). Long fields
(abstract, note) are several lines. Author and editor get a list editor: one name per line, read
back with " and "; a name that cannot be split is kept as typed. A change is written when the box
loses the keyboard or Enter is pressed, as one undoable edit.

Below the fields: **Cited in** (each place, a link to it), and the actions **Copy Citation**
(`\cite{key}`), **Cite in the Document** (inserts at the caret of the `.tex` file last shown),
**Duplicate**, **Show in Source**, **Delete Reference**.

Renaming the key asks whether to change the citations of it too ("Also change the 3 citations in
the project"), all in one undoable change.

## Adding references

- **New Reference**: a type, then the form with its needed fields; a key is suggested from the
  first author and year (`holt2004`, `holt2004a` if taken) and can be changed.
- **Paste BibTeX**: pasting `@article{…}` text anywhere in the view adds those entries (keys
  already in the file are offered a new key, never overwritten).
- **Make with AI › Reference** (exists) adds to the file shown.
- **Later, not in the first version:** from a DOI or an arXiv identifier, fetched online after
  saying where it goes (a network request, asked first).

## How edits stay small

The view works on a **lossless syntax tree** of the file: each entry's span, its type, key, and
each field's name and value spans, with the text between them (comments, blank lines, `@string`,
`@preamble`, `@comment`) kept as is. An edit changes only:

- a field's value: the characters inside its delimiters, keeping its `{…}` or `"…"`;
- a new field: inserted after the entry's last field, with that entry's indentation, `=` spacing
  and trailing-comma habit;
- a new entry: after the selected one (or at the end), in the style of the entry before it;
- a deletion: the entry and the blank line after it.

Nothing ever reformats the file, reorders it or changes a field the user did not touch. An entry
that does not parse is never edited by the view.

**Where the parser lives:** retex-bib already reads `.bib` files for biber and bibtex, but keeps no
positions. The proposal is a `retex_bib::syntax` module there (a span tree, plus the name splitting
and decoding it already has, made public), since retex is where TeXCraft's LaTeX knowledge lives
and other editors of `.bib` files would want the same. The alternative is `texcraft-latex`, kept
private to TeXCraft.

## For agents and the automation interface

Every action of the view is a command (AGENTS.md rule 14):

| Command | Params | What |
|---|---|---|
| `bib.entries` | `{path, query?}` | The references: key, type, fields as written and as read, line, problems. |
| `bib.set_field` | `{path, key, field, value}` | Sets a field (`null` removes it). |
| `bib.add` | `{path, type, key?, fields, after?}` | Adds a reference; returns its key. |
| `bib.remove` | `{path, key}` | Removes a reference. |
| `bib.set_type` | `{path, key, type}` | Changes its type. |
| `bib.rename` | `{path, key, to, citations?}` | Renames its key, and the citations of it if asked. |
| `bib.paste` | `{path, text}` | Adds the entries of BibTeX text. |
| `bib.problems` | `{path?}` | Unreadable entries, duplicate keys, missing needed fields, citations of no entry. |

## Accessibility

The table is a grid with column headers (sorted state announced); each row is named by its
authors, title and year; the form's fields are labelled by their names; problems are said in
words and an icon, not colour alone; adding, deleting and renaming are announced through the live
region.

## Out of scope

Attached PDFs and notes, groups and folders, stars and read flags, syncing with an online library,
merging duplicates across files, and a citation-style preview. Several `.bib` files are each their
own table; a combined view of all of a project's references can come later.

## Steps

1. **Read:** the syntax tree in retex-bib, the table (columns, sort, search) and the form read-only,
   Show in Source, Cited in, the problems. `bib.entries`, `bib.problems`.
2. **Edit:** the form's fields, type and key, Add a field, New, Duplicate, Delete, Paste BibTeX, the
   other commands.
3. **Later:** rename across citations, from a DOI or arXiv identifier, a project-wide view.

## Questions to settle

1. **Parser in retex-bib** (proposed) or in `texcraft-latex`?
2. **Fields edited as written** (LaTeX, with the read form under it, proposed) or as read (ö
   typed, LaTeX written back), which is friendlier but cannot round-trip math and macros?
3. **Default columns:** Authors, Title, Year, Type (proposed), or with Key and Cited shown too?
4. **The switch's name** for a `.bib` file: Formatted, as for `.tex` (proposed, one concept), or
   References?
