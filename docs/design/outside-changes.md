# Files changed outside TeXCraft

> **Status:** built (next release) · **Roadmap:** P11 (docs/ROADMAP.md) · **Written:** 2026-11-28

A project folder is also open in other programs: another editor, git, a script, or an AI agent
that rewrites a file several times a second while the user types in TeXCraft. TeXCraft must never
overwrite what they wrote, should take their changes in by itself, and must never move the text
the user is looking at. This note is the desktop's; a browser project lives in the browser's
library, which nothing else writes.

This design is our own, from docs/design.md and the merge of C12 (`texcraft_forge::merge`).

## The baseline

For each file of the project, the session keeps its **baseline**: the file as TeXCraft last read
it from the folder or wrote it there (its text for a text file, a hash for any other, with its
size and modification time). The baseline answers two questions without guessing:

- *Did TeXCraft change the file?* Its contents in the session differ from the baseline.
- *Did something else change it?* The folder's file differs from the baseline.

The baseline replaces the session's list of the files it put in the folder (issue #2's
`on_disk`): its keys are that list.

## Saving never overwrites

A save in the project's own folder writes only the files TeXCraft changed. Before writing one it
reads the folder's file again:

| The folder's file | What the save does |
|---|---|
| as the baseline | writes the session's contents; they become the baseline |
| as the session's contents already | writes nothing; the baseline follows |
| anything else (changed, made, or deleted outside) | takes the outside change in first (below), and writes only what that leaves to write |

Files TeXCraft did not change are never written, so an outside change to any of them survives
every save. Save As into another folder writes every file: that folder is not the project's yet.

## Seeing changes while the project is open

The window looks at the project's folder (`project.check_outside`) every second while it has the
keyboard focus or a build runs, and every three seconds otherwise (the user watching an agent in
a terminal still sees its changes arrive). A look
is cheap: one walk of the folder reading sizes and modification times; a file is read only when
its size or time moved (or changed in the last two seconds, below the clock's resolution), and
its contents decide. No dependency is added: a file-system watcher (`notify`) would save the walk
but brings a crate, platform back-ends and its own debouncing, and a poll of a project's few files
costs microseconds.

A change is taken in only once it is **settled**: the same size, time and contents at two looks
in a row. A program writing a file in pieces, or several times a second, is followed to its last
write and never read half-written. A rename into place (write a temporary file, rename it over
the old one) is a change like any other; temporary files (hidden ones, which start with a dot)
are never part of the project.

Files made in the folder outside join the project; files deleted there leave it, unless TeXCraft
has unsaved changes to them (below).

## Taking a change in

A change is applied to the session as an edit with origin `external` (`Origin::External`): the
smallest set of changes from the old text to the new one, found by line and then by character
(`similar`), not a replacement of the whole text. So the editor applies it without entering the
undo history (the history is rebased: undo takes back only the user's own edits), the caret and
the selection keep their place in the text, comments' anchors follow, and the formatted view
updates in place.

The editor keeps its view on the same text: before it takes in edits it did not make, it marks
the first line shown and how far into it the view starts, and afterwards it scrolls so that line
is there again. An edit above the view does not push the text down; one below it changes
nothing.

| The file in TeXCraft | The change outside | What happens | Said |
|---|---|---|---|
| no unsaved changes | changed | reloaded, as above | "main.tex changed outside TeXCraft: reloaded" |
| unsaved changes | changed elsewhere in the file | merged three-way (the baseline, yours, theirs) word by word; their changes come in as above, yours stay to be saved | "main.tex changed outside TeXCraft: merged with your changes" |
| unsaved changes | changed in the same words | **in conflict**: nothing changes in your text and nothing is written | "main.tex changed here and outside TeXCraft: choose what to keep" |
| no unsaved changes | deleted | closed and removed from the project | "main.tex was deleted outside TeXCraft" |
| unsaved changes | deleted | in conflict | as above |
| — | a new file | added to the project | "notes.tex was added outside TeXCraft" |

Before a merge is applied, a version of the project as it was in TeXCraft is made (automatic, as
Sync makes one first), so both sides stay in the history.

The status line says what happened, through its live region (polite): a change made away from
the caret is announced and never takes the keyboard.

## Conflicts

A file in conflict keeps your text and is not saved until it is settled; the top bar's save state
says "Not saved" with why, and closing asks. A bar above the editor of the file in conflict says
so and offers three buttons, as Sync's dialog offers them per file (its words, "Keep mine" and
"Take theirs", are reused):

- **Keep Mine**: your text stays and is saved over theirs. A version of theirs is made first.
- **Take Theirs**: the file becomes theirs, as one undoable edit. A version of yours is made first.
- **Show Both**: each passage in conflict gets both texts between git's markers (`<<<<<<< yours`,
  `=======`, `>>>>>>> outside TeXCraft`), with their other changes merged in, as one undoable
  edit, for the user to edit; the file is then saved as edited.

It is a bar and not a dialog because the conflict arrives while the user types: a dialog would
take the keyboard away. The bar is reached with Tab like the find bar, and its buttons are named
with the file. If the file changes outside again while in conflict, the merge is tried again with
the new text, and the conflict goes by itself when it now merges.

Agents settle a conflict with `file.resolve_outside {path, keep: "mine" | "theirs" | "both"}`;
`project.check_outside` answers what it took in and what is in conflict, and `project.inspect`
lists the files in conflict.

The state of a conflict holds the passages the merge found (`texcraft_forge::merge::Passage`), so
C12's next step, settling a conflict passage by passage, plugs in where Show Both is.

## Agents and builds

Agents driving the window (the control protocol) edit through commands, not the folder: their
edits are the session's, written by the next save as any other, and never look like outside
changes. An agent with a session of its own (`texcraft-cli mcp`) writes the folder, so the window
sees its saves as outside changes, and its own saves never overwrite the window's: the same
baseline guards them. A build reads the session's files, so a build after a change outside uses it.
