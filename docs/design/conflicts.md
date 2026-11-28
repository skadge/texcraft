# Settling conflicts passage by passage

> **Status:** built (next release) · **Roadmap:** C12 step 2 (docs/ROADMAP.md) · **Written:** 2026-11-28

When the same words were changed here and elsewhere, the merge of C12 (`texcraft_forge::merge`)
leaves *passages* in conflict. Until now they were settled per file: Sync's dialog (keep mine or
take theirs) and the outside-changes bar (Keep Mine, Take Theirs, Show Both). This note settles
them passage by passage, the same way whatever the other side is. The design is our own, from
docs/design.md and docs/design/outside-changes.md.

## One model

A **file in conflict** (`texcraft_engine::conflicts`) is, whatever brought it:

- where *theirs* comes from, said in words: a forge's branch ("GitLab (main)"), a git remote
  ("origin/main", "Overleaf"), or "changed outside TeXCraft";
- the base, yours and theirs (none for a file that is not text or was deleted on a side);
- the merge as **pieces** (`merge::merge_pieces`): text both sides agree on (their changes
  elsewhere in the file merged in, word by word) and **passages**, each with its base, yours and
  theirs, in the order of the file. With no base (a file added on both sides, Link to a
  Repository's first merge) the passages are where the two files differ by line;
- for each passage, how it is settled, or not yet: **Keep Yours**, **Take Theirs**, **Keep
  Both** (yours, then theirs, each ending its line), or **Edit** (a text of the user's);
- a history of these choices, for Undo and Redo inside the view.

Every source makes this model: Sync and Update from a forge (`forge.pull`, `forge.commit`), Sync
and Pull with a git remote (the merge of `texcraft-history` gives each file's base and theirs),
Link to a Repository's first merge, and a look at the folder (`project.check_outside`). The
session's own text is never changed while a file is in conflict: no markers, no half-merged
file. If the user edits it meanwhile (the bar does not stop them), the merge is made again with
the new text, and each passage keeps its choice when its three texts are the same.

## Settling

When the last passage of a file is settled, the file **is resolved**: its text becomes the
pieces with each passage's choice, as one undoable edit, and what was waiting continues as for a
file settled per file:

- *a remote's*: the next Sync, Update or Pull keeps the file as it now is, against the version of
  theirs it was settled with (`Choice::Merged(blob)`). If theirs moved again in between, the new
  change is merged into the resolved text with that version as the base, never overwritten. The
  view then offers to run what was refused again (Sync, Update, Pull) once no file is left.
- *the folder's*: the resolved text is saved over theirs, as Keep Mine saves yours.

Before resolving, a version of each side is kept, as today: Sync made one of yours before it
pulled and theirs is the remote's commit; for the folder, a version of each side is made when the
file is resolved. Until then the file is not saved, committed or pushed: Sync and Pull are refused
again over it, and a save leaves it alone.

**Undo.** Inside the view, Undo and Redo (the usual shortcuts, `conflict.undo`,
`conflict.redo`) take back and make again the last choice. Once the file is resolved, the editor's
Undo takes back the resolving edit, and the file is in conflict again with its last choice taken
back: an undo never leaves a file resolved as yours alone without saying so.

**Abandoning.** Per file, Keep All Mine and Take All Theirs stay one click (and one shortcut)
away, in the view and in the bar: the file as it is here (their change not taken), or as theirs
(yours in a version). These are the per-file commands of before (`file.resolve_outside`, Sync's
`resolve`), which now settle the same model.

## The view

A **conflict view** takes the editor's place for the file in conflict while it is open. It is
not a dialog: it opens when the user asks for it (Sync that they ran, a bar's button, the Files
panel), never under the caret while they type. A bar above the editor says a file is in conflict
("2 passages of main.tex changed here and on GitLab (main)") with Choose Passage by Passage,
Keep Mine and Take Theirs.

At the top of the view: "Conflict 2 of 5 in main.tex", who theirs is, Previous and Next
Conflict (F7 and Shift+F7), Keep All Mine, Take All Theirs, and Back to the Text. Then each
passage, in the order of the file: a line or two of the merged text before and after it (muted),
then *Yours* and *Theirs* side by side, stacked on a narrow window or a phone. Each side shows
its words as they differ from the base: what it added underlined on a tint, what it removed
struck through, so colour is never the only signal, and the sides are labelled in words. Under
them: Keep Yours, Take Theirs, Keep Both, Edit. A settled passage shows its text and how it was
settled ("Kept yours"), with its buttons still there to change it. Edit turns the passage into a
text field holding what it would be now (yours when unsettled); Done (Ctrl+Enter) settles it with
that text, Cancel (Escape) leaves it as it was.

Keyboard: F7 and Shift+F7 move focus to the next or previous passage not yet settled (then any),
and say "Conflict 2 of 5 in main.tex" through the live region; Tab goes through the passage's
buttons; each choice says what it did ("Conflict 2 of 5: took theirs") and moves on to the next
one. Every button's name carries the passage ("Keep Yours: conflict 2 of 5 in main.tex").

The Files panel marks a file in conflict with an icon and "in conflict" in its name; choosing
it opens the view.

**The formatted view.** The session's text of a file in conflict is always yours and valid
LaTeX, so the formatted view never meets markers or half-merged text and is not changed: while
the conflict view is open it takes the editor's place, whatever the editor's mode, and Back to
the Text returns to the mode the user had.

## Commands

- `conflict.list {path?}`: the files in conflict, each with its source and theirs in words,
  why, and its passages (index, base, yours, theirs, the lines around it, how settled, the text
  it would get).
- `conflict.resolve {path, passage, choice: mine|theirs|both|text, text?}` settles one passage;
  the last one resolves the file.
- `conflict.resolve_file {path, choice: mine|theirs}`: Keep All Mine or Take All Theirs.
- `conflict.undo {path}`, `conflict.redo {path}`.
- `conflict.next`, `conflict.previous` (the window's navigation, also through the control
  protocol).

The per-file commands keep working and settle the same model: Sync's, Update's and Pull's
`resolve`, and `file.resolve_outside` (with `both`, the markers of before).
