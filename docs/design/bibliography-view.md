# The bibliography view: a `.bib` file as a table of references

> **Status:** agreed; steps 1 to 3 done but for `bib.problems` and Cite in the Document; step 4: Regenerate Keys and Add from DOI or arXiv done, the other tools next · **Issue:** #98 · **Written:** 2026-12-06

A `.bib` file opens, like a `.tex` file, with the toolbar's switch between two views; for a
`.bib` file they are **Source** and **Tabular**. Tabular shows the file's references as a table, one row per entry, and the
selected entry's fields below it as a form. It edits the file, nothing else: TeXCraft is not a
reference manager (no library of its own, no PDFs, no notes, no folders), and the `.bib` text stays
the one truth. Every change from the view is an edit of that text, of the few characters it needs,
so undo, saving, history, collaboration and git diffs work as they do for typing in the source. The
design is our own.

## What it looks like

```
┌ Source │ Tabular ┐   [🔍 Search references        ]  [+ New Reference] [Tools ▾] [⋯]
├────────────────────────────────────────────────────────────┬───────────────────────────┤
│ Key ▾         Authors          Title           Year Type Cited│ Article               [▾] │
│ knuth1984     Knuth            The TeXbook     1984 Book   2  │ Key   holt2004how         │
│ lamport1978   Lamport          Time, Clocks …  1978 Art.   0  │ ───────────────────────── │
│▌holt2004how   Holt, Quelch, …  How global …    2004 Art.   1  │ Author  Douglas B. Holt … │
│ …                                                            │ Title   How global …      │
│ ⚠ smith2020   cited in intro.tex, not in this file            │ Journal Harvard Business… │
│                                                              │ Year    2004              │
│                                                              │ + Add a field             │
│ 124 references · 98 cited · 1 problem                        │ Cited in intro.tex:12     │
└──────────────────────────────────────────────────────────────┴───────────────────────────┘
```

The sketch above is the first layout (0.35.0). Since #113 the tools are in the toolbar, after the
switch, in Source as in Tabular (Source no longer shows the LaTeX tools): **New Reference** (a menu
of types), **Add from DOI or arXiv** and **Regenerate Keys**, one button each; in the table they
act on the selected reference, in Source on the reference the caret is in, and what they add is
selected in the table or put under the caret in Source. At the toolbar's end the table has its
search (Find gives it the keyboard) and what the file holds in words; Source has Find and Replace,
and the Suggest switch. Since #102 the form is below the table, with the
pane's width, and a divider between them that egui remembers as it does the other panes'; the
table keeps the selected row in view when it gets shorter. The form's labels make a column beside
their boxes when it is wide enough, and are above them when not; the fields the type needs and the
others are under headings of their own, a line between them and the buttons for the whole reference (#103).
When the pane is too short for both, the form replaces the table, with Back.

## The table

- **Columns:** Key (first), Authors (family names: "Lamport", "Holt, Quelch and Taylor",
  "Jannach et al." past three), Title, Year, Type and Cited (how many times the project cites it,
  0 shown muted). Journal or book (the venue) can be added from the ⋯ menu. Values are shown as read: `{\"o}` as ö, braces and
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

Each field is a text box holding the value **as written in the file** (decided), LaTeX and all
(`Schr{\"o}dinger`), with how it reads under it when the two differ (Schrödinger). Long fields
(abstract, note) are several lines. Author and editor get a list editor: one name per line, read
back with " and "; a name that cannot be split is kept as typed. A change is written when the box
loses the keyboard or Enter is pressed, as one undoable edit.

Below the fields: **Cited in** (each place, a link to it), and the actions **Copy Citation**
(`\cite{key}`), **Cite in the Document** (inserts at the caret of the `.tex` file last shown),
**Duplicate**, **Show in Source**, **Delete Reference**.

Renaming the key changes its citations too (below). Undo takes back the change of the file shown:
the `.bib` file's key; the citations in each `.tex` file are taken back in that file (each file
keeps its own undo history).

## Tools

The **Tools** menu of the view works on the selected references, or on all of them when none is
selected; each tool shows what it will change before changing it, and is one undoable change.

### Regenerate Keys

Gives references keys made from a **pattern**, and changes every citation of each old key to the
new one: in each `.tex` file of the project (`\cite{old}`, every key of `\cite{a,old,b}`, the
`natbib` and `biblatex` citation commands, `\nocite`), and the `crossref`, `xref` and `xdata`
fields of the `.bib` files that name it. Citations in files outside the project cannot be changed,
which the preview says.

The pattern is text with **parts** in braces, our own syntax:

| Part | Gives | For Lamport, "Time, Clocks, and the Ordering…", 1978 |
|---|---|---|
| `{author}` | the first author's family name (an editor's when no author) | Lamport |
| `{authors}` | two authors' family names, or the first and `EtAl` past two | Lamport |
| `{initials}` | the authors' family initials, up to four | L |
| `{year}`, `{yy}` | the year, or its last two digits | 1978, 78 |
| `{word}`, `{words2}`, `{words3}` | the title's first significant words (not "a", "the", "on"…) | Time, TimeClocks |
| `{type}` | the entry's type | article |

Each part takes `:lower`, `:upper` or `:title` (`{author:lower}{year}{word:lower}` gives
`lamport1978time`). Text outside braces is kept (`{author}_{year}`). Keys are folded to letters,
digits and the pattern's own punctuation (`ö` gives `o`, `ß` gives `ss`, spaces and braces dropped).
Two references given the same key get `a`, `b`, … after it; a key already used by a reference not
being regenerated is never taken.

The dialog: the pattern (with the last ones used offered), and a preview table **Old key → New
key · Citations changed**, one row per reference whose key changes, each with a box to leave it
as it is; with a reference selected, the dialog offers it alone or all of them (the table selects
one reference at a time). **Regenerate** applies the ticked rows. The pattern is kept with the preferences; New
Reference suggests keys from it too.

### Add from DOI or arXiv

A field taking a DOI (`10.1145/359545.359563`), an arXiv identifier (`2101.00001`,
`hep-th/9901001`, with or without its version) or a link to either (`https://doi.org/…`,
`https://arxiv.org/abs/…`); several, one per line, are added together. The reference is fetched,
shown in the form as it will be added (its key from the key pattern), and **Add** writes it after
the selected reference. One already in the file (the same DOI or arXiv identifier) is selected
instead of added again.

- **DOI:** the DOI's registry is asked for the reference as BibTeX (doi.org's content negotiation),
  falling back to Crossref's metadata for DOIs whose registry gives none.
- **arXiv:** arXiv's API gives the preprint's metadata (title, authors, year, abstract, primary
  category); it is written as an `@misc` with `eprint`, `archiveprefix = {arXiv}` and
  `primaryclass`, and the published version's `doi` and `journal` when arXiv lists one.
- **What is sent:** only the identifier, to that service; nothing about the project. The first
  use says so and where it goes. Offline, or when the service does not answer, the field says why
  and nothing is added.
- **In the browser:** the same where the service allows a page to ask it (CORS); where it does
  not, the field says that this source works in the desktop app only (AGENTS.md rule 15).

`bib.fetch {ids, path?, wait?}` gives the entries without adding them (with `path`, the key each
would get there, or the reference that has it already); without `wait`, it runs in the background
and `bib.fetched` gives its results. `bib.add_from {path, ids | results, after?}` adds them, from
identifiers or from what `bib.fetch` gave. In the dialog, each reference shows as a line (its key,
type, title, authors and year), not yet in the form.

### Other tools (proposed)

- **Find Duplicates:** references with the same DOI, or the same title and year once folded;
  each pair side by side, with Keep Both or Merge (the fields of one, the other's key's citations
  changed to it).
- **Remove Uncited References…:** the references nothing in the project cites, listed, each with
  a box (a `.bib` file shared with other documents keeps them: the box is off by default then).
- **Sort the File:** reorders the entries in the file by key (or by the table's sort), the one
  tool that moves text; asked first.

## Adding references

- **Add from DOI or arXiv** (the toolbar, above, and the New Reference menu).
- **New Reference**: a type, then the form with its needed fields; a key is suggested from the
  first author and year (`holt2004`, `holt2004a` if taken) and can be changed.
- **Paste BibTeX**: pasting `@article{…}` text anywhere in the view adds those entries (keys
  already in the file are offered a new key, never overwritten).
- **Make with AI › Reference** (exists) adds to the file shown.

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

**Where the parser lives:** retex-bib. Its biber reader (`biber::bib`) read what the view must
show, but for running biber, not for editing; it lacked the following, which retex 2.10.0 added
(retex #75: `retex_bib::syntax`, public `names` and `latex`, `types`):

1. **Positions.** It keeps each entry's line only. The view needs byte ranges (the editor's buffer
   is UTF-8; the reader walks `char`s): of each entry, its type, its key, and each field's name and
   value with its delimiters, and the text between entries.
2. **The value as written.** It keeps values with white space collapsed, `@string` macros
   expanded, `#` concatenations joined and delimiters dropped. The view needs the source text of
   the value, and its pieces when it is a concatenation, beside the read value.
3. **Everything else in the file as items:** `@string`, `@preamble`, `@comment` and the text
   outside entries, kept with their ranges so nothing is lost or touched.
4. **Errors by entry.** It reports a message with a line and the keys of entries that failed; the
   view needs the range of the entry that failed and where.
5. **Public names and decoding.** Name splitting (`names::parse_list_with`: family, given, prefix,
   suffix, "and others") and LaTeX decoding (`latex::decode`) are `pub(crate)`; the Authors
   column, the search and key patterns need them, and a folding to ASCII for keys (`sort_text`
   comes close).
6. **The types' fields.** Which fields each type needs and usually has, for BibTeX's standard
   types and biblatex's: biber takes these from the document's `.bcf` at run time, so there is no
   table of them yet. A small static table, in retex-bib.

So: a `retex_bib::syntax` module (a lossless reader with ranges, items 1 to 4, tested by
round-tripping every `.bib` fixture byte for byte) and items 5 and 6 made public. It writes
nothing: the edits are made by TeXCraft on the ranges. Finding citations to change uses
retex-lsp's index, which already finds the citations of a key with their places.

## For agents and the automation interface

Every action of the view is a command (AGENTS.md rule 14):

| Command | Params | What |
|---|---|---|
| `bib.entries` | `{path, query?}` | The references: key, type, fields as written and as read, line, problems. |
| `bib.set_field` | `{path, key, field, value}` | Sets a field (`null` removes it). |
| `bib.add` | `{path, type, key?, fields, after?}` | Adds a reference; returns its key. |
| `bib.remove` | `{path, key}` | Removes a reference. |
| `bib.set_type` | `{path, key, type}` | Changes its type. |
| `bib.rename` | `{path, key, to}` | Renames its key and every citation of it. |
| `bib.regenerate_keys` | `{path, pattern, keys?, apply?}` | The keys the pattern gives (old, new, citations changed); with `apply`, renames them. |
| `bib.paste` | `{path, text}` | Adds the entries of BibTeX text. |
| `bib.fetch` | `{ids, path?, wait?}` | The entries for DOIs and arXiv identifiers, fetched, not added. |
| `bib.fetched` | `{path?}` | The results of a `bib.fetch` run in the background, once it has ended. |
| `bib.add_from` | `{path, ids \| results, after?}` | Fetches and adds them (or adds what `bib.fetch` gave). |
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

1. **retex-bib:** `syntax` with ranges, names and decoding public, the types' fields; a retex
   release. Done: retex 2.10.0.
2. **Read:** the table (columns, sort, search) and the form read-only, Show in Source, Cited in,
   the problems. `bib.entries`, `bib.problems`.
3. **Edit:** the form's fields, type and key (renaming its citations), Add a field, New,
   Duplicate, Delete, Paste BibTeX, the other commands.
4. **Tools:** Regenerate Keys and Add from DOI or arXiv first; then Find Duplicates, Remove
   Uncited References, Sort the File.
5. **Later:** a project-wide view of all the project's references.

## Decisions (2026-12-06)

1. The parser is in retex-bib (what it lacks is listed above).
2. Fields are edited as written in the file, LaTeX and all.
3. Columns: Key first, then Authors, Title, Year, Type and Cited.
4. For a `.bib` file the views are Source and **Tabular**.
5. Tools: Regenerate Keys, which renames the citations of the keys it changes, and Add from DOI
   or arXiv, first.
