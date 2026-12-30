# Roadmap: review and working together

> **Status:** plan, 2026-11-22; live editing revised 2026-12-04 (decisions 7–9); the browser made the primary target 2026-12-07 (decisions 13–16: W1, W2, L6 to L8 reordered). The goal and the sharing flow are the first section of [`collaboration.md`](collaboration.md). F1, R1 and R2 are done, and most of R6 through C4, C5, C8 and C12 ([`ROADMAP.md`](ROADMAP.md)); the rest is to do. The design is in [`collaboration.md`](collaboration.md); this page orders the work. Each milestone ends with something a user can use. Each lists its deliverables, its tests, and how we know it is done.

## Decisions (operator, 2026-11-22, 2026-12-04, 2026-12-05, 2026-12-07 and 2026-12-08)

| # | Question | Decision | What it means for the work |
|---|---|---|---|
| 1 | The suite's contracts (RFC-0020) | Follow RFC-0020's principles, so a later move to the suite's contracts is easy. | TeXCraft's own traits copy the RFC's shapes: a live session, `Texts`, presence, invites, conversations. Every RFC-0020 constraint and conformance case applies, as far as a serverless design allows; departures are written down where they happen. No app code names a transport or a CRDT library. Moving the traits to craft-libs is a later, separate step, not part of this roadmap. |
| 2 | The CRDT | yrs. | yrs is the one engine, behind `Texts`. A differential test against a second engine is kept as RFC-0020 asks. |
| 3 | Servers | No service to maintain. A small relay may be hosted for testing only. | Production runs on peers and public infrastructure only: public Nostr and MQTT relays for meeting, free STUN, direct connections, and the public relays themselves as the slow last resort for those who cannot connect directly. A relay we host is a test tool behind the same transport trait, never a requirement, and nothing depends on it. |
| 4 | Where review data lives | In a hidden folder next to the sources, added to git. | `.texcraft/review/`, one file per thread or suggestion, committed with the project. The build ignores it. |
| 5 | Identity | No accounts to start. | A display name and a per-person key made on first use. Accounts can be added behind the same author field later. |
| 6 | Order | Review first; it is useful on its own, without collaboration. | Milestones R1 to R6 (review) come before L1 to L6 (live editing). Review must be complete and pleasant for one person alone, with no network at all. |
| 7 | Offline work (2026-12-04) | Every copy keeps its shared document on disk. | L1 keeps the yrs document per project in the user's data folder; work done offline or alone merges in the CRDT. A project's document is created once and every other copy starts from it. |
| 8 | Who may join (2026-12-04) | The git repository decides. | Inviting adds the person to the primary repository on its forge (L3). Write access is the right to edit live, read access the right to watch. The link holds no secret; the room key lives in the repository. This replaces "the link is the permission". |
| 9 | When nobody else is online (2026-12-04) | The repository is the meeting place. | CRDT updates travel on a `texcraft-live` branch beside the sources (L2), so TeXCraft users never get a git conflict among themselves; only commits made outside TeXCraft can conflict. |
| 10 | The online backend (2026-12-05) | A forge is required for live projects. | One online backend holds the shared state and the permissions: GitLab or GitHub first, behind the `Backend` trait (design §5.9), so others can follow. Projects on other git hosts push and pull as now but are not shared live. |
| 11 | retex (2026-12-05) | No compatibility required. | retex has no live editing. The wire format, document layout and links are TeXCraft's own; L6 is TeXCraft's web build only. |
| 12 | How often git is used (2026-12-05) | Only at checkpoints. | Live data goes between the copies. The repository is written at the automatic versions' pace (design §5.8): after 5 minutes without typing, every 15 minutes of steady typing, on leaving, on closing, on asking for a version. |
| 13 | The primary target (2026-12-07) | The browser: TeXCraft replaces Overleaf, used mostly in a browser. | The sharing flow (design, first section) is the acceptance test. The browser's live backend (W1) and its place in sessions (L6) come before direct connections. |
| 14 | Sharing (2026-12-07) | One Share the Project button with a short wizard. | W2: choose a forge (saying collaborators need an account there), create the repository, sync, add people as Can Edit or Can View, copy the link. It replaces Share › Invite to the Project as the way in. |
| 15 | Someone with the link who is not on the project (2026-12-07) | They can ask to join; sending their user name to the owner is the fallback, shown from the start. | L7: join requests through the meeting relays, answered by any member who may add people when they next open the project. WebRTC moves after it (L8); the local network is not a priority. |
| 17 | Asking to join, its safety (2026-12-08) | The link's lobby secret only lets one ask; a member decides from the forge's own account details; no auto-admit for now. | The link holds the lobby secret, an exception to decision 8: it lets anyone the link reaches ask, never read or edit. A request proves no identity; the member's copy fetches the account from the forge (display name, avatar, creation date) and gently notes a recently created account, which may be a newcomer who made it for this. Answers are sealed with the lobby key, so link holders could read who was let in: accepted, since collaborators work together openly. One pending request per user name, a cap on those shown, resent at most every few minutes. "Anyone with this link may edit" is left out until a need shows. Whether the default relays keep a week-long request from unknown keys is checked in the first deployments. |
| 16 | GitHub in the browser (2026-12-07) | A pasted token, no token-exchange service. | A classic token with the `repo` scope, so one token covers every project, one's own and those one is added to; the wizard makes it short and clear (W1). |

## Overview

| Milestone | What a user gets | Depends on |
|---|---|---|
| **F1** Edits, not texts | Nothing visible: the base for everything below | Phase 2's buffer |
| **R1** Comments | Comment on any passage, threads in a margin, resolve | F1 |
| **R2** Suggested changes | Suggest mode, accept and reject, preview with suggestions | R1 |
| **R3** Review on the PDF | Comment from the PDF; comments shown on the PDF | R1, SyncTeX |
| **R4** Review that lasts | Re-anchoring after outside edits, unanchored threads, history | R1 |
| **R5** Review for others | Export as a list and as PDF annotations; review by agents | R1–R4 |
| **R6** Review with git | Open, commit and pull a repository; review travels with it | R4 |
| **L1** The shared document | Live editing between two windows on one machine; a copy kept on disk between runs | F1, R1, R2 |
| **L2** The repository as the meeting place | Taking turns and working offline through one git repository, merged without conflicts | L1, R6 |
| **L3** Invites and members | Invite by forge user name, a join link, watchers for those who may not edit | L2, C5 |
| **L4** Sessions on one network | Live editing between machines on a local network: presence, carets, follow, one committer | L3 |
| **L5** Anywhere | Live editing over the internet, with no server of ours | L4 |
| **W1** The live project in the browser | A live project's branch read and written through the forges' web APIs (which the browser already uses for projects), its document kept in the browser | L2, L3, C5 |
| **W2** Share the Project | One button and a short wizard: forge, repository, sync, people, link; browser and desktop | W1 |
| **L6** With the browser | TeXCraft's web build in sessions, through the relays | L5, W1 |
| **L7** Asking to join | A link holder not on the project asks; a member adds them when next online | W2, L6 |
| **L8** Direct connections | WebRTC between copies, desktop and browser, the relays as the fallback | L6 |

Later, outside this roadmap: cloud backends and named-people sharing (`craft-cloud`, `craft_ui::share`), one-time-key invites, notifications of mentions, and moving the traits to craft-libs.

## Crates

| Crate | Layer | What it holds |
|---|---|---|
| `texcraft-review` | L0 (pure, builds for wasm32) | The model (threads, messages, suggestions, authors), anchors (quote selectors, re-anchoring), the `.texcraft/review/` file format (read, write, version), merging two review states. No I/O: the engine reads and writes the files. |
| `texcraft-collab` | L1 | The traits shaped like RFC-0020's (`Session`, `Texts`, `Presence`, `Invites`, `Conversations`), the yrs engine behind them, the project as one shared document, the sync protocol, the encrypted envelope, invites and roles. No sockets. |
| `texcraft-net` | L1, native and web | Transports behind one trait: loopback (tests), a test relay client, local network (mDNS and TCP), WebRTC (str0m on the desktop, the browser's own on the web), meeting over Nostr and MQTT. |
| engine, ui-egui | existing | Commands (`review.*`, `session.*`), the buffer bridge, the margin, suggest mode, presence, carets. |

`cargo xtask layers` gets the new crates. Nothing below `ui-egui` depends on egui.

---

## F1: Edits, not texts

**Status:** **done** (2026-11-22). `file.edit` takes several edits in character offsets of the text before the call, with an optional `origin`; the session's edit log (`Session::edits_since`) is what the editor and the review anchors follow. `texcraft-buffer` keeps each change with its origin (`Buffer::take_edits`) and takes others' edits through `Buffer::receive`, which rebases the undo and redo histories over them. Where a peer's text lands among redone letters, when both were typed at one place, is a guess (no tombstones until the CRDT).

**Why.** Review anchors, suggestions and the CRDT all need to know what changed, not only the new text.

**Deliverables:**
- `file.edit {path, edits: [{start, end, text}]}` (character offsets, as the editor's) in the engine. `file.write` stays for whole files and computes a minimal diff.
- The buffer emits each transaction's edits with an **origin**: local typing, undo or redo, remote (a peer), review (accepting a suggestion), external (a file changed on disk, a git pull).
- Undo groups skip remote and external edits; they are undone only by their author.
- The session keeps per-file edit notifications that subscribers (review anchors, the CRDT bridge) read.
- The editor sends edits through `file.edit` instead of whole texts.

**Tests:**
- A sequence of `file.edit` calls gives the same text as applying them to a string.
- Undo after a remote edit undoes only the local change, and the remote text stays.
- `file.write` of a slightly changed text produces a small edit, not a whole replacement.

**Done when:** the editor and the agents use edits, and all existing tests pass.

---

## R1: Comments

**Status:** **done** (2026-11-22), with these limits: anchors are ranges in the session's text that follow its edit log (not buffer marks, which live in the interface); on load a passage is found at its saved range or by its exact quote nearest its line, and context and fuzzy matching wait for R4; the editor has no context menu yet, so Comment is in the Edit menu, on Cmd+Alt+M and `:comment`; the key pair is not used to sign yet. Format: [`review-format.md`](review-format.md).

**Deliverables:**
- **`texcraft-review`:**
  - `Thread { id, anchor, messages, state }`, `Message { id, author, time, text, edited, deleted }` and `Author { name, key }`.
  - `Anchor` with a live range (two marks in the buffer) and a saved quote selector (exact text, 32 characters before and after, line hint).
  - The file format: `.texcraft/review/<id>.json`, with a `version` field, documented in `docs/review-format.md`. Ids are random 128-bit values (ULIDs, time-ordered).
- **Identity:**
  - On first use, TeXCraft asks for a display name (prefilled from the system's user name) and makes an ed25519 key pair (RustCrypto, Apache-2.0/MIT), kept with the preferences.
  - A Settings entry changes the name. The key is shown as a short fingerprint.
- **Engine:**
  - Review state per project, loaded with the project and written when changed (each thread to its own file).
  - Commands: `review.list {path?, state?, author?}`, `review.comment {path, start, end, text}`, `review.reply`, `review.edit`, `review.delete`, `review.resolve`, `review.reopen`.
- **Interface:**
  - Comment (Cmd+Alt+M, the Edit menu, the editor's context menu, `:comment` in Vim) on a selection opens a composer in the margin.
  - **The margin:** a column right of the editor with each thread aligned to its passage, shifted down to avoid overlaps, and a thin line to the highlight. Selecting either selects the other. It folds into a Review panel (a rail entry) when the pane is narrower than about 760 px.
  - Highlighted passages (a soft tint of the author's colour, a stronger tint for the selected thread), and a gutter marker per thread.
  - A thread shows the author's badge (the `craft_ui::presence` colour), name, relative time, text, Reply, Resolve, and a menu with Edit and Delete for one's own messages.
  - Next and previous thread (F8 and Shift+F8); the filter (open, resolved, mine).
  - Counts in the status bar and per file in the file tree.
- **Accessibility:**
  - Each thread is a group named by its quote and author.
  - The highlight carries a description ("commented by …").
  - New replies and resolutions are announced.
  - The whole flow works by keyboard.

**Tests:**
- Review model round-trip: write, read, compare; an unknown newer `version` is refused with a message.
- Anchors follow local edits before, inside and after them (marks). A passage deleted entirely leaves an empty anchor that is flagged, not dropped.
- kittest: commenting on a selection shows the thread in the margin, Resolve folds it, the filter hides it.
- Screenshots of the margin, light and dark, checked for the look.

**Done when:** one person can comment on their own document, close and reopen it, and find the threads where they left them.

---

## R2: Suggested changes

**Status:** **done** (2026-11-25), built as below with these differences. A suggestion is a thread with a `suggestion` (author, time, replacement, outdated) rather than a separate type, so replies, filters, F8, files and the margin are the comments'; its file's `kind` is `suggestion` ([`review-format.md`](review-format.md)). The suggested text is drawn inline in **Suggest mode** only: there the editor shows the file with its suggestions in it (`texcraft_review::view`, the passage struck through and the replacement underlined) and reads each edit of that text as `review.suggest` and `review.delete` calls, instead of the view laying out virtual text; outside Suggest mode passages are struck through and insertion points marked, and the replacement is in the card. Suggest mode is a toolbar switch beside Source and Formatted, Edit › Suggest Changes (`edit.suggest_mode`, Cmd+Shift+E) and `:set suggest`. `review.suggest` takes an optional `id` to change one's own suggestion (how typing on extends one). An undo of an accept is recognised by the session (an `undo` edit that puts the passage back reopens the suggestion; a redo accepts it again), so it works for agents' undos too; an accept made while suggesting is not in the editor's undo history. Preview with suggestions is `build.suggestions {on}`, a switch in Suggest mode's line and the Review panel. Limits: suggestions an accept outdated stay outdated when it is undone; in Suggest mode completion, hover and go to definition are off; an insertion is found again on load by its offset only (R4 adds context).

**Deliverables:**
- **`texcraft-review`:** `Suggestion { id, author, time, anchor, replacement, state, thread? }`.
- **Suggest mode,** a toggle beside Source and Formatted (and `:set suggest` in Vim):
  - Typing does not change the file. It creates or extends a suggestion at the caret: consecutive typing extends the same suggestion.
  - Deleting creates a deletion suggestion over the deleted range.
  - Replacing a selection is one suggestion.
- **Drawing:**
  - Insertions are drawn in the text, underlined in the author's colour, without being in the buffer. The view lays them out as virtual text.
  - Deletions are struck through.
  - A suggestion's card in the margin shows the change ("Replace “colour” with “color”"), Accept, Reject, and Reply (which opens a thread on it).
- **Commands:** `review.suggest {path, start, end, text}`, `review.accept {id}`, `review.reject {id}`, `review.accept_all {path?, author?}` and `review.reject_all`.
  - Accepting applies the edit as one undoable change with the review origin.
  - Accept All is one undoable change.
- **Overlapping suggestions:** accepting one marks those it overlaps as outdated, shown and still rejectable, never applied silently.
- **Preview with suggestions,** a View option: the build gets the sources with the open suggestions applied as overlaid files, without writing them.
- **Building:** the normal build ignores open suggestions.

**Tests:**
- Typing in suggest mode leaves the file unchanged, and accepting gives the text as if typed.
- Accept All in a file with independent suggestions equals applying them in any order. Overlaps are reported as outdated.
- Undo of an accept restores the text and reopens the suggestion.
- kittest of suggest mode, and screenshots.

**Done when:** a co-author can suggest wording changes in a file, and the author can accept or reject each, with a correct PDF either way.

---

## R3: Review on the PDF

**Deliverables:**
- **Commenting from the PDF:** in the PDF pane, select a region (drag with Alt) or choose Comment from the context menu on a word.
  - SyncTeX's inverse search turns the region into a source range. The anchor stores the source quote and the page and rectangle.
  - When SyncTeX finds no source (a figure, a float), the thread anchors on the nearest source line and keeps the region.
- **Showing comments on the PDF:**
  - Markers in the PDF margin at each thread's place (forward search), in the author's colour.
  - Clicking one selects the thread and its passage.
  - The markers follow rebuilds.
- **A reading mode,** PDF only with the Review panel: a reviewer reads the PDF and comments without seeing the source.

**Tests:**
- Through the engine with a fake SyncTeX (as `tests/it/sync.rs`): a region gives the expected source quote, and the marker of a thread returns to its region.
- kittest: a comment made on the PDF appears in the margin of the editor.

**Done when:** a reviewer who never opens the source can comment on the PDF, and the author sees those comments on the right lines.

---

## R4: Review that lasts

**Deliverables:**
- **Re-anchoring on load:**
  - First, the exact text with its context near the line hint.
  - Then the exact text alone, nearest the hint.
  - Then the best fuzzy match: a bitap or diff score above a threshold, with an agreed tolerance for whitespace changes and moved lines.
  - A thread found by fuzzy match is marked "moved"; the margin says so until someone looks.
- **Unanchored threads:** a section at the top of the panel with each quote, the file, and Re-anchor (select a passage and attach). Never dropped.
- **Watching for outside changes:** a file changed on disk while open (another editor) is reloaded as an external edit, and anchors follow when the change is small. Otherwise they are re-found by quote.
- **History in a thread:** who resolved and reopened it, and when. Edited messages keep their previous text, shown on request.
- **Deleted text:** a thread whose passage was deleted (by its author or by accepting a suggestion) stays, marked "passage removed", with the quote.

**Tests:**
- A mutation sweep over the examples and retex's samples: random edits that keep or destroy a quote. Every anchor either lands on text equal to its quote, lands on a near match marked moved, or goes to Unanchored. None lands on wrong text.
- Outside edits: write the file from the test as another editor would; anchors follow.

**Done when:** a project edited in another editor, or rewritten heavily, keeps every comment, either in place or clearly unanchored.

---

## R5: Review for others

**Deliverables:**
- **Export:**
  - A review report as Markdown or PDF (built by retex from a generated document): threads grouped by file and section, with quotes, messages and states.
  - The built PDF with the comments as PDF text annotations, through craft-libs' `xfdf` (or direct annotation writing), for readers outside TeXCraft.
- **Importing PDF annotations:** comments a reader made on the PDF in another reader become threads, anchored through SyncTeX. A PDF reviewer needs no TeXCraft.
- **Agents (MCP):**
  - `review.*` available to agents within their roots.
  - Comments by agents carry the agent's name and are marked as written by an agent.
  - A documented "review this chapter" flow for an AI reviewer that comments and suggests, never edits.
- **Mentions:** `@name` in a message highlights it, and the filter "mentioning me" works locally. Notifications wait for cloud backends.

**Tests:**
- Export of a project with threads gives a report naming every open thread.
- The annotated PDF has one annotation per anchored thread, at its page.
- Importing an annotated PDF (a fixture made by us, with provenance) gives threads at the right source lines.
- An MCP test: an agent comments and suggests, and refuses to write outside its roots.

**Done when:** a supervisor without TeXCraft can review the PDF in their usual reader and the author gets their comments in place; an AI reviewer can leave comments and suggestions through MCP.

---

## R6: Review with git

**Deliverables** (plan phase 7 item 2, with review in it):
- **Repositories:**
  - Open a folder that is a git repository: branch, changes, last commit in the status bar.
  - Commit (message, staged files) and push.
  - Pull with a three-way merge per file, and a conflict view with a choice per hunk.
- **Library:** gitoxide (`gix`, MIT/Apache-2.0) for local repositories. HTTPS remotes with the user's credentials (credential helper); SSH through the user's agent.
- **Review files in git:**
  - `.texcraft/review/` is staged with the sources. TeXCraft adds it to the commit by default, and says so.
  - Two people reviewing different passages never conflict (one file per thread).
  - The same thread changed on both sides is merged by the review crate: messages united by id; the state from the later change; anchors re-found.
- **Forges:** GitLab and GitHub through their HTTP APIs, as retex's GitLab work does: open a project by URL, sign in with OAuth (PKCE, no secret), merge requests later.

**Tests:**
- A repository in a temporary folder: two clones review different passages, push and pull, and both see all threads.
- The same thread replied to on both sides is merged with both replies.
- A conflicting source change shows the conflict view; choosing a side gives a clean file.

**Done when:** two co-authors who never use live editing can write and review a paper through git, with comments and suggestions travelling with the repository.

---

## L1: The shared document

**Status:** the review part **done** (2026-12-05): threads and suggestions are in the project document's `review` map, one map per thread with its parts as JSON texts (`head`: state and suggestion; `anchor`: file, quote, placement; `m:<id>`: each message), each set whole by its last writer and never removed (a deleted message is marked), and the passage's ends as sticky positions. A thread is taken out only when it is deleted on a copy that had it. A suggestion accepted on two copies at once is applied once: the copy whose accept the document did not keep takes its own replacement back out. In a live project only those who may edit change the review (watchers read it). The anchors do not switch to sticky positions while a session runs, as planned below: each copy's anchors follow its edits as before, and the sticky ends place a thread that arrives from another copy.

**Deliverables:**
- **`texcraft-collab` traits,** shaped like RFC-0020's: `Session` (join, leave, state, ordered commands with scope locks and a lock-free text path), `Texts` (open a text, apply local edits, receive remote ones), `Presence` (ephemeral latest-wins state per peer and kind) and `Invites`. A `Conversations` hook stays absent for now: chat belongs to the host.
- **The yrs engine behind `Texts`:**
  - The project document: `files` (path to `Y.Text`; binary files as SHA-256 references), `review` (threads and suggestions as maps), `meta` (main file, shared build options, the project id).
  - The project id is a stable UUID kept in `.texcraft/project.json`, never a path (RFC-0020 constraint 5).
- **The kept document** (design §5.4): each copy's document in the user's data folder, keyed by the project id, written after each batch of changes with an append log, loaded on open with a new client id. Files changed on disk while the project was closed are applied as external edits.
- **The buffer bridge:** local edits (F1) become yrs edits; remote yrs updates become remote-origin buffer transactions. Live anchors switch to yrs sticky indices while a session runs, and back to marks and quotes afterwards.
- **Per-person undo** (yrs `UndoManager` tracking the local origin).
- **Structural changes:**
  - Renaming, deleting and adding files go through ordered commands with a scope lock per path (the RFC's two models).
  - Text typed into a file another peer deleted is kept as a recoverable copy and shown to its author (RFC-0020's recovery rule).
- **The sync protocol:** yrs's state-vector exchange (sync steps 1 and 2) for joining and catching up. Updates are idempotent, and replay never applies twice.
- **A loopback transport and two windows on one machine** (`--join` of a local session), for development and demos.

**Tests** (each a named conformance case from RFC-0020 where one exists):
- **Convergence:** 2 to 5 replicas, random concurrent edit traces, delivery shuffled with duplicates and drops; identical texts, review maps and anchors. Property tests with fixed seeds.
- **Differential:** the same traces through loro (dev-dependency only); identical final texts.
- **Delete while typing:** the delete wins everywhere, and the typist's text is kept locally.
- **Replay:** a snapshot plus updates already in it gives no double apply. Reconnecting with the same identity keeps it.
- **Kept document:** a copy closed and reopened, with a file changed on disk meanwhile, carries on with both changes; two copies that went apart and edited merge with nothing lost.
- **Undo:** two peers type; each undo removes only one's own text.

**Done when:** two TeXCraft windows on one machine edit the same project at once and always agree, and a copy closed and reopened carries on where it was.

---

## L2: The repository as the meeting place

The asynchronous half of the walk-through (design §5.5, §5.6 steps 4 to 8), with no network but git.

**Deliverables:**
- **The `Backend` trait** in `texcraft-collab` (design §5.9): one's access; the room and members; fetching what is new (updates not yet applied, the sources' latest checkpoint, changes made outside TeXCraft); publishing one's updates with a checkpoint, refused when someone published first. An in-memory backend for tests; the git backend over a clone and its forge as the first real one.
- **Checkpoints** (design §5.8): the automatic versions' timing (5 minutes without typing, 15 minutes of steady typing, leaving, closing, a version asked for), each a commit of the sources and the updates since the last one, pushed together.
- **The live branch** `texcraft-live`: `room.json`, `members/`, `updates/<fingerprint>/<seq>.bin`, each update recording the sources' commit it corresponds to. Written through the local repository (`gitwire`, `history`) and through the forges' web APIs (`forge`), so the browser build can use it later. Its format documented with a version, beside `review-format.md`.
- **Each person writes only their own files;** a refused push is fetched, merged (disjoint files) and retried. A person's files compacted into one update now and then.
- **The committer:** alone, one is one's own committer; at each checkpoint, a commit of the sources with the updates beside them, pushed when online, kept locally when not.
- **Coming back:** fetch both branches, apply unseen updates, write the merged sources, publish offline work as a merge commit (parents: both heads; tree: the merged text) with its updates, retrying on a refused push.
- **Commits made outside TeXCraft:** commits no update points to, applied as external edits three-way against the document's last commit; conflicts shown with both versions kept (C12).
- **Passages changed while apart** marked in the review margin after a merge.

**Tests** (two copies of one project and a bare repository in a temporary folder):
- Turns: A edits and pushes, B fetches and edits and pushes, A fetches: identical texts, no conflict.
- Apart: A edits offline (local commits), B edits and pushes, A comes back: the merge commit has both heads as parents, its tree equals the merged document, and nobody's text is lost. Both pushing at once: one is refused, retries, and both end identical.
- A commit made with plain git between them appears in both copies; one that conflicts with a TeXCraft edit shows the conflict view.
- Applying the live branch twice, or after a compaction, changes nothing.

**Done when:** two copies that take turns through one repository, each also editing offline, always merge without a conflict and lose nothing.

---

## L3: Invites and members

Steps 1 to 3 of the walk-through, and someone with the link who is not on the project (design §5.3, §5.7).

**Deliverables:**
- **`forge`:** search users; add and remove a member (GitLab: project members, Developer role; GitHub: collaborators, write access, with its invitation to accept); read one's own access to a repository.
- **Share › Invite to the Project:** a user name, added on the forge, and the link to send. Hosts without an API: the steps to do by hand, and the same link. The live branch created on the first invite: room key, the inviter's member file, the document's first state.
- **Join links:** `texcraft://join#repo=…&branch=…` and the web build's address; the desktop app registers the scheme (Linux `.desktop`, macOS Info.plist, Windows registry through the installer). Opening one signs in to the forge if needed, clones the repository, and starts from the live branch's document, never from the files alone.
- **Members:** one's own `members/<fingerprint>.json` pushed on first joining. Removing someone: on the forge, then a new room key and their file deleted, said plainly in the dialog.
- **Without write access:** a private repository says it cannot be opened and gives one's user name to send; read access without write opens the project as a watcher (read-only, Ask to Edit, Work on a Copy).
- **Commands:** `session.invite {user}`, `session.link`, `session.join {link}`, `session.members`, `session.remove {user}`.

**Tests** (with the forge test double, `forge::fake`):
- Inviting adds the member on the fake forge and creates the live branch; the link holds no key.
- Joining by the link clones, pushes one's member file and gives the same text as the inviter.
- Without access: a private repository gives the message with the user name; a read-only one opens as a watcher whose edits are refused.
- Removing a member rotates the key and deletes their file.

**Done when:** A invites B by user name from TeXCraft, B opens the link and has the project, and C, who has the link only, is told why they cannot edit.

---

## L4: Sessions on one network

**Deliverables:**
- **The encrypted envelope:**
  - Every frame encrypted with the room key from the live branch (AES-256-GCM, RustCrypto) and signed with the sender's ed25519 key.
  - The room's public name derived from the key with HKDF.
  - Peers accept edits only from keys in `members/`, and fetch the list again when an unknown key announces itself. Watchers' frames carry presence only.
- **Local transport (`texcraft-net`):**
  - mDNS announces the room's public name (never the key).
  - Peers connect over TCP with the envelope.
  - A mesh: each peer connects to every other, which is fine up to about ten.
- **Presence** (ephemeral, latest-wins per peer and kind, never saved; RFC-0020 surface 1):
  - Badges in the top bar (`craft_ui::presence`), watchers marked as such.
  - Others' carets and selections in their colour, with a name flag that fades when idle.
  - Files others have open, marked in the file tree.
  - Their place in the PDF (forward search), as a mark.
  - Follow a peer (click their badge): your view tracks their file and caret until you move.
- **The committer in a session:** the earliest joiner still present, handed over when they leave; the others do not commit.
- **Session status:** connected, reconnecting, offline with your changes kept, alone.
- **Commands:** `session.peers`, `session.follow`, `session.leave`.
- **Replica ids:** a new random 64-bit id per loaded document, as Yjs; a clash is detected on join (two peers announcing one id) and the newcomer re-keys. This departs from RFC-0020 constraint 3 (ids granted by a relay), since no relay is assumed; it is recorded as such.

**Tests:**
- The envelope round-trips. A frame with a wrong key or tampered bytes is refused; an edit signed by a key not in `members/` is refused by every peer.
- Two processes on loopback addresses with mDNS find each other, join and converge. A process killed during a session: the others continue; restarting it rejoins without double apply.
- Only the committer commits, at most once per interval; its leaving hands the role over.
- Presence is never written into the project. kittest of the presence bar and carets.

**Done when:** the whole walk-through (design §5.6) works between two laptops on the same Wi-Fi with a forge reachable.

---

## L5: Anywhere

**Status:** **in part** (2026-12-05): a live project's copies meet online through its relays, with every frame carried by them, which design §5.2 has as the fallback; direct connections (WebRTC) are not built. Built differently from below: a small Nostr client of our own (`texcraft_collab::relay`: BIP-340 signatures with `k256`, WebSocket with `tungstenite` over rustls) instead of the `nostr` crate; each session signs with throwaway keys rather than the member key, so that nothing links two sessions or a session to a person; frames are packed into ephemeral events (kind 25050, a `t` tag with the room id) of at most 16 KiB, a longer frame cut into parts, at most two events every 100 ms. There is no host: each copy asks a newcomer for its work, repeats its presence and asks for what it lacks every 20 seconds, and takes a copy silent for 60 seconds to have left; the smallest peer id commits. Default relays, checked by hand on 2026-12-05 (ephemeral events from unknown keys, 16 KiB, about 0.3–0.6 s end to end): `nos.lol`, `nostr.mom`, `relay.primal.net` (relay.damus.io rate-limits, offchain.pub accepts only keys it trusts, primal refuses ephemeral events over 32 KiB). The test relay is `texcraft_collab::relay::LocalRelay` (it checks signatures), not a binary. Not yet: changing a project's relays (they are set when it is shared), finding who is online before going online, and the check between two networks. Direct connections moved to L8 (decision 15): the deliverables below about them are L8's.

**Deliverables:**
- **Meeting over public relays:**
  - Step by step in design §5.2: the room id derived from the room key, *here* events (ephemeral, encrypted, signed) on the project's meeting relays, offers and answers addressed to each newcomer.
  - The meeting relays are listed in `room.json`: three public Nostr relays (`nostr` crate) by default, chosen when the project is first shared, changeable in the Share dialog; the app's default list is kept current per release.
- **Direct connections:**
  - WebRTC data channels with `str0m` (sans-IO) on the desktop, driven by TeXCraft's own I/O thread.
  - STUN from free public servers.
  - No TURN by default (a service to maintain); a TURN server can be configured in settings by those who have one.
- **When direct fails** (symmetric NATs): the envelope's frames go through the meeting relays themselves. This is slow and limited in size, enough for text and presence, not for large figures, which then wait for a direct path or for the repository.
- **When nobody can be reached,** the repository (L2) carries the work, so no one waits: the session status says "alone".
- **The test relay** (decision 3): a small relay binary in the repository (`xtask` or `tools/test-relay`), WebSocket, passing encrypted frames by room. Used only by tests and by the operator for trials, behind the same transport trait. Documented as not a service.

**Tests:**
- An in-process relay (the test relay's code) with two peers that cannot connect directly: frames pass and peers converge.
- Signalling over a local Nostr relay test double: offers are exchanged encrypted, and the relay never sees plaintext (asserted on its logs).
- Manual checks against real public relays and two networks (home and mobile), listed in the release checklist, with results recorded.

**Done when:** the walk-through works between two people on different networks, with no server of ours, and the app says clearly when it cannot connect.

---

## W1: The live project in the browser

**Status (2026-12-08):** in part, on `feat/live-repository`. Done: the web-API backend (`texcraft_engine::live::forge`) and the asynchronous `Backend` and `Directory`, one set of session logic for threads and the page; the live branch made from the sources' head (on GitLab as on GitHub: no orphan commit, its files replaced); checkpoints marked with a `TeXCraft-Checkpoint` line; a project opened from a forge opens live when it is; the kept document in IndexedDB; the link as the page's address, read on load and after signing in; tests over both forges' fakes. To do: accepting GitHub's invitation from the browser; the first-use check of the classic token's scope; a run in a real browser.

The browser already opens, commits, creates and links repositories through the forges' web APIs, and signs in to GitLab (C5, `docs/forges.md`). W1 is what a live project needs on top (design, first section, "What the browser has already, and what it lacks").

**Deliverables:**
- **A backend over the forges' web APIs** behind `Backend` (design §5.9), beside `Git`: the live branch's room, members and updates read through `texcraft_forge`; one's member file and updates committed to it; a checkpoint as a commit of the sources then one of the live branch, the second retried when refused. The live branch made as an orphan: GitHub's Git Data API (as Save Project to… does); on GitLab, to check, else made by the first desktop copy or from a commit of its own.
- **`Backend` and `Directory` that do not block:** asynchronous, as `texcraft_forge::Forge` is, or driven through `texcraft_forge::task`, so one session logic runs on the desktop's threads and in the page.
- **`Directory` where the browser has it,** out of the desktop's `ForgeDirectory`: search, add as Can Edit or Can View, remove, one's access, and accepting GitHub's invitation for the person joining.
- **The kept document** in IndexedDB.
- **The link in the web build:** `#repo=…&branch=…` read on load, and taken up again after signing in to GitLab.
- **GitHub's token in the browser, made once** (decision 16): a classic token with `repo` (a fine-grained one cannot reach projects one is only added to), from a link that fills it in, with three steps said in the wizard; what it gives, how to revoke it, and a new one asked for when it expires. Today's hint for a fine-grained token changes. Its first use checks that creating a repository, adding someone and accepting an invitation all work under `repo`.

**Tests:** both backends pass one set of backend tests (the web-API one over the forges' fakes, as `forge::fake` already answers); the live branch made, joined and published through the web API; a checkpoint whose second commit is refused and retried; a wasm build check.

**Done when:** in a browser, someone opens a link to a live project they were added to and has its document, with their member file on the live branch, and a checkpoint of theirs appears on both branches.

---

## W2: Share the Project

**Status (2026-12-08):** in part, on `feat/live-repository`. Done: File › Share the Project… (the project shared live at once when on a forge; else GitLab or GitHub offered, with the accounts note, a private repository made and the project shared); Can Edit and Can View (`live.invite` with `access`); people listed with their access. To do: `session.share` and `session.invite` as the commands' names, New Link (with L7's lobby), a test of the whole flow over the fakes.

**Deliverables:**
- **One button, Share the Project,** in the browser and on the desktop.
- **The wizard** for a project with no forge: GitLab or GitHub (or one's own GitLab); "Everyone who works on this project needs an account there"; sign in; a private repository created and the project synced to it.
- **People:** add by forge user name, searched, as Can Edit or Can View; list and remove, as L3.
- **The link,** copied, with New Link (a new lobby secret, L7).
- **Commands:** `session.share {forge, name?}`, `session.invite {user, access}`; L3's others unchanged.

**Tests:** over the forges' fakes: the wizard's steps leave a private repository holding the project, the live branch and the lobby; Can View gives read access only; the link has no key in it.

**Done when:** from a project made in the browser, the owner shares it in one flow and the link opens it for an added collaborator.

---

## L6: With the browser

**Status (2026-12-08):** in part, on `feat/live-repository`. Done: `texcraft_collab::relay` split into the protocol both builds share (keys, signing, packing, the inbox) and two transports, the desktop's threads and the page's WebSocket; Go Online in the browser; the Live panel shows the browser only what works there. Since 2026-12-09 (issue #109) a live project goes online by itself, in the browser and on the desktop, and the panel leads with its link. To do: both tests (a wasm test against the test relay; desktop with web through it) and a run in a real browser.

**Deliverables:**
- **TeXCraft's web build in sessions, through the relays:** the Nostr client of L5 over the browser's WebSocket (web-sys), its signatures and sealing unchanged (pure Rust), over W1's backend.

**Tests:**
- A wasm test of the transport against the test relay.
- A two-client test, TeXCraft desktop and TeXCraft web, through the test relay, run in CI where a browser is available.

**Done when:** someone in a browser and someone in TeXCraft on their desktop write together over the internet.

---

## L7: Asking to join

Design §5.7.

**Deliverables:**
- **The lobby:** its secret in `room.json` and in the link (`ask`); its public name and sealing key derived from it.
- **Ask to Join** for a link holder without access, with the fallback beside it from the start: their forge user name, to send to whoever sent the link.
- **Requests** as stored, sealed events with an expiry; members' copies read them while the project is open; "@name asks to join: Can Edit, Can View, Decline" for one who may add people, with the display name, avatar and account age fetched from the forge (not taken from the request) and a gentle note on a recently created account; one pending request per user name and a cap on those shown; the answer sealed back; the requester's copy accepts GitHub's invitation and opens the project.
- **To check in the first deployments:** whether the default relays keep a week-long request from an unknown key (decision 17).
- **Commands:** `session.ask {link}`, `session.requests`, `session.answer {user, access | decline}`.

**Tests:** over the test relay and the forges' fakes: a request answered by a member who comes online later; a declined one; a link made stale by New Link cannot ask; a request read by the relay shows only the lobby's name.

**Done when:** someone opens the link while not on the project, asks, and is editing once the owner opens the project and says yes, without sending anything by hand.

---

## L8: Direct connections

L5's direct-connection deliverables, for the desktop and the browser together.

**Deliverables:**
- **Signalling** over the meeting relays: offers, answers and candidates as plain SDP and ICE strings, sealed and addressed to one copy, so the desktop (`str0m`) and the browser (`RTCPeerConnection`) read the same messages.
- **Per pair, direct or through the relays:** direct when a data channel opens within 10 seconds, the relays otherwise and again when it drops; what arrives both ways taken once. STUN from public servers; TURN only where a project lists one.
- **Before starting:** `str0m`'s DTLS (OpenSSL or pure Rust, for the packages and Windows and macOS) and its tree against the licence allowlist. A direct connection shows each person's address to the others; design §5.2 says so, with a "through the relays only" setting.

**Tests:** desktop and headless browser over the test relay, directly; a pair behind a strict NAT (network namespaces) falling back to the relays and converging; the check between two networks by hand.

**Done when:** a desktop and a browser on different networks connect directly, and a pair that cannot still writes together.

---

## Risks

| Risk | What we do |
|---|---|
| Public relays disappear or limit use | Several kinds at once; the list in settings, updated per release; LAN and git keep working without them. |
| Users who cannot connect directly | Frames through the meeting relays (slow); TURN in settings for those who have one; git as the fallback for working together. |
| Re-anchoring lands on wrong text | Quote verification on every anchor; "moved" marking; the mutation sweep in R4 is a release gate. |
| Forge access is the permission | Only forges with a member API can invite from TeXCraft; other hosts get the steps to do by hand. GitHub's invitation must be accepted on GitHub, and the dialog says so. Removing someone rotates the room key; what they already cloned stays theirs, said plainly. |
| The live branch grows | Each person's updates compacted now and then; updates written with the commits (every 10 seconds at most), not per keystroke. Its size watched on long projects. |
| Concurrent edits of one passage while apart | The CRDT keeps both, interleaved; TeXCraft marks those passages after the merge so somebody reads them. |
| Someone edits the live branch by hand | Its format is versioned and checked on load; an update that fails to apply is reported and skipped, never guessed at. |
| yrs as a dependency | MIT, maintained, used widely. The differential test against loro catches engine defects. `Texts` keeps it replaceable. |
| Departures from RFC-0020 (self-assigned ids, no relay sequencing) | Written down where they occur (L4, L5), and revisited when the suite's contracts land. |
| Scope: review becomes a product of its own | R1–R4 are the core. Export and import (R5) and forges (R6) can slip without blocking live editing. |

## New dependencies (all to check against the licence allowlist when added)

| Crate | Licence | For |
|---|---|---|
| `yrs` | MIT | The CRDT (L1) |
| `loro` | MIT | Differential tests only (L1, dev-dependency) |
| `ed25519-dalek`, `aes-gcm`, `hkdf`, `sha2` | Apache-2.0 OR MIT / BSD-3-Clause | Keys, envelope, room names (R1, L4) |
| `ulid` | MIT | Review ids (R1) |
| `gix` | MIT OR Apache-2.0 | Git (R6) |
| `mdns-sd` | Apache-2.0 OR MIT | Local discovery (L4) |
| `str0m` | MIT OR Apache-2.0 | WebRTC on the desktop (L8) |
| `nostr` | MIT | Meeting over Nostr relays (L5) |
| `rumqttc` | Apache-2.0 | Meeting over MQTT brokers (L5) |
