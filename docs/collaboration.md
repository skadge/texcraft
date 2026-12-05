# Working together: live editing and review

> **Status:** plan, 2026-11-22, decisions settled (§9); live editing over a git repository revised 2026-12-04 (§5.3–§5.7, decisions 7–9). Review (comments, suggestions) is built; live editing is not. It details the "Comments and working together" part of [`ROADMAP.md`](ROADMAP.md). The ordered work is in [`collaboration-roadmap.md`](collaboration-roadmap.md).

Overleaf's two collaborative features are the ones people choose it for:
- several people typing in the same project at once;
- reviewing: comments on a passage, and suggested changes the author accepts or rejects.

TeXCraft needs both. It should also keep what makes it TeXCraft: a desktop app that works offline, projects that are ordinary folders (often git repositories), and no server of ours if we can avoid one.

## 1. What exists to build on

**In the suite (craft-libs `main`, 33be356, and craft-contrib):**

| Piece | State | What TeXCraft takes from it |
|---|---|---|
| RFC-0020, live collaboration | Accepted. Its contracts (a live-session contract, presence, invites, a conversation contract, the `Texts` API) are not in craft-libs yet. | The contract shapes and the hard constraints (§4). Text through a mature CRDT behind `Texts`, not `craft-crdt`. Chat belongs to the host, never the editor. |
| `craft-cloud` (RFC-0024) | In craft-libs: `Files`, `Sharing`, `Contacts`, `Notifications`, `Accounts`, `Conversations`, each optional. | Cloud projects, sharing with named people, notifications of comments and mentions. |
| `craft_ui::presence` | In craft-libs: a row of badges, one colour per peer derived from its id. | The top bar's "who is here", and the same colour for each peer's caret. |
| `craft_ui::share` | In craft-libs: the suite's share dialog behind a `ShareBackend`. | Share with named people when a cloud backend exists. Inviting through the repository's forge is TeXCraft's own (§5.3). |
| `craft-suite-account` (RFC-0025) | In craft-libs. | Accounts, when a backend wants them. Live editing must not require one. |

Nothing in the suite covers comments, suggestions or review. That part is new. If it proves general, it should move to craft-libs (rule 9).

**In retex:** nothing to build on or stay compatible with. retex has no live editing and may never have it (operator, 2026-12-05), so TeXCraft's protocol, document layout and links are its own.

**In TeXCraft:**
- `texcraft-buffer` has transactions, grouped undo and marks that follow edits, designed for this.
- `file.edit` with several edits (plan phase 2, item 1) is still to do. It is the first prerequisite.
- SyncTeX navigation exists, so a comment made on the PDF can be anchored in the source.

## 2. Principles

1. **The `.tex` files stay the truth.** Live editing and review never put anything in the sources the author did not type. Review data lives beside them (§6.3), not as `\todo` markup.
2. **It works alone, then with others.** Review is useful with nobody else online: comment, suggest, resolve, commit. Live editing is a layer on top of it.
3. **No server of ours.** One online backend holds the shared state and decides who takes part: the project's forge (GitLab or GitHub), which a live project requires (§5.9). Live, peers meet through public relays and talk directly, encrypted end to end (§5.2).
4. **Two seams, so backends can change.** The backend (shared state and permissions, §5.9) and the live transport (§5.2) are traits. The session's logic (merging, the committer, coming back) is written once above them.
5. **Contracts first, engines behind them** (RFC-0020). TeXCraft depends on traits shaped like the suite's. The CRDT, the transport and the store are replaceable.
6. **Nobody's typing disappears** (RFC-0020's recovery rule). Text that cannot be placed, and a comment whose passage was deleted, are kept and shown, never dropped.
7. **Everything goes through commands** (rule 14). Agents can review: list, comment, suggest, resolve. An AI reviewer posting comments through MCP is a first-class use.

## 3. What the user sees

**Live editing:**
- **Joining.** Share › Invite to the Project adds someone to the project's git repository and gives a link to send them (§5.3). Opening it in TeXCraft opens the project and joins whoever is editing it.
- **Who is here.** The top bar shows the presence badges (`craft_ui::presence`), each with the file and line the person is on. Clicking a badge follows that person.
- **Others' carets and selections** appear in their colour, with their name on a small flag that fades when idle. The file tree marks files others have open.
- **The PDF.** Each participant builds their own PDF (the engine is deterministic, so everyone gets the same one). Others' places can show as marks in the PDF, through SyncTeX.
- **Undo** undoes only your own changes.
- **Status.** A clear state in the status bar: connected, reconnecting, offline with changes kept, or alone ("Nobody else is here. Your changes are saved to the repository.").

**Review** (works alone, live, or through git):
- **Comments.**
  - Select text and choose Comment (Cmd+Alt+M; `:comment` in Vim). In formatted mode, the same on the shown text. In the PDF, select a region or double-click with Alt: the comment anchors on the source passage SyncTeX finds, and keeps the region as a fallback.
  - A margin beside the editor shows the threads aligned with their passages, which are highlighted. In a narrow window it becomes a Review panel on the right.
  - A thread has replies, @mentions (notified through `craft-cloud` when a backend exists), resolve and reopen, and edit or delete of one's own messages.
- **Suggested changes.**
  - In Suggest mode (a toggle beside Source/Formatted; `:set suggest`), typing does not change the file. It records suggestions: insertions underlined in the author's colour, deletions struck through, in place.
  - Each suggestion has Accept and Reject. Accept All and Reject All work per file and per author.
  - Accepting applies the edit as an ordinary undoable change.
  - "Preview with suggestions" builds the PDF with them applied, through the build's overlay of unsaved files, without touching the sources.
- **Navigating.**
  - Next and previous comment or suggestion.
  - A filter: open, resolved, mine, mentioning me, by author.
  - Counts in the status bar and per file in the tree.
  - Everything reachable by keyboard and announced (rule 21).
- **History.** Resolved threads stay, folded, with who resolved them. Review can be exported: a list (Markdown or PDF), or comments as PDF annotations on the built PDF, through craft-libs' `xfdf` for readers outside TeXCraft.

## 4. The suite's hard constraints, applied

RFC-0020's constraints were written for a relay. With peers and no server, they become:

| RFC-0020 | In TeXCraft |
|---|---|
| A document is served by one relay. | A session is one room, keyed by a stable project id (never a path). Relays only carry encrypted frames. |
| Sequence state is reconciled with a persistent counter on join. | Text is lock-free CRDT, so it needs no sequencing. The durable state is each copy's document on disk (§5.4) and the updates on the repository's live branch (§5.5). A joining peer syncs by state vectors (yrs sync step 1 and 2), which is idempotent. |
| CRDT replica ids are granted by the relay, never self-assigned. | Without a relay, ids are random 64-bit values per session, as Yjs does. Collisions are improbable but not impossible, so we detect a clash on join (two peers announcing the same id) and re-key. This departs from the RFC; the departure goes in the contracts PR. |
| Opaque frames pass through unparsed. | Frames are encrypted end to end, so relays cannot parse them anyway. |
| Structural commands win over text in removed scopes. | Deleting or renaming a file while someone types in it: the delete wins everywhere, and the typist's text is kept locally as a recoverable copy and shown to them. |

## 5. Live editing: the design

### 5.1 The CRDT: yrs

**yrs** (MIT), the Rust port of Yjs, is the recommended engine behind the `Texts` contract:
- **Its updates are compact binary values with a state-vector sync,** which suit both a live session (send what the other lacks) and files on a branch (apply whatever was not applied yet; applying twice changes nothing).
- **Its relative positions** (`StickyIndex`) anchor carets, selections, comments and suggestions so they follow concurrent edits.
- **Its `UndoManager`** tracks origins, which gives each person an undo of their own changes.
- **It has awareness** (Yjs's presence state) and builds for wasm32, so the web build runs the same code.
- **RFC-0020 names it** among the mature libraries. A differential test against a second engine (loro) is part of the contracts work (§9).

**The project as one document:**
- `files`: a map from path to `Y.Text` for text files. Binary files (figures) are not merged: the map holds the SHA-256 of their contents, the bytes are sent whole to the peers that lack them, and replacing a file is a new hash, last writer wins.
- `review`: comment threads and suggestions (§6.1).
- `meta`: main document, project settings that are shared (the build options), the project id.

**The buffer stays the editor's model.** Local transactions go to the CRDT as yrs edits. Remote updates come back as ordinary transactions on the buffer, marked remote, so undo, marks, the lint and the build keep working unchanged. This is where `file.edit` (phase 2) is needed: edits, not whole texts.

### 5.2 Transport and discovery

Live data goes between the copies, never through the repository (§5.8 lists what goes where). Behind the `Transport` trait:
- **One network, or one machine** (built, L1): one copy hosts on a TCP port and the others connect to its address; the host passes every message on to the others. Later, mDNS finds the host by itself (L4).
- **Anywhere** (L5): the steps below.

**Finding each other over the internet.** The forge tells who may take part; it cannot carry anything live (no forge offers a real-time channel). Public relays introduce the copies, then the copies talk directly:
1. **The room.** Everyone who can read the repository reads the room key from the live branch's `room.json` (§5.5). From it each copy derives, with HKDF-SHA256, the **room id** (a random-looking value that names the room to relays, unlinkable to the project) and the **frame key** (AES-256-GCM, RustCrypto `aes-gcm`). Only the room id is ever seen by a relay.
2. **The meeting relays.** `room.json` lists the relays the project meets on, chosen when it is first shared: three public Nostr relays by default (WebSocket servers anyone may use, many run for free; the `nostr` crate). A project can list its own relay instead; running one is a single small program.
3. **Arriving.** A copy subscribes on each relay to events tagged with the room id, and publishes a *here* event: an ephemeral event (Nostr kinds 20000–29999, which relays pass on and do not store) whose encrypted content is its peer id, name and member fingerprint, signed with its member key (§5.3). It publishes it again every 30 seconds while in the room, and a *bye* when it leaves, so copies whose connection dropped find each other again.
4. **Connecting.** Each copy already in the room answers a newcomer with a WebRTC offer, encrypted and addressed to it; the newcomer answers; the candidates (addresses) follow the same way. Public STUN servers tell each copy its public address. The data channel opens directly between the two: from then on the relays carry nothing for that pair.
   - Desktop: `str0m` (MIT/Apache-2.0, sans-IO WebRTC in Rust). Browser: the browser's own `RTCPeerConnection` through web-sys.
   - Every pair connects (a mesh), up to 8 people in a room; more join as watchers through one of them.
   - Each copy sends its own edits and presence to each of the others. Updates from different people can arrive in different orders; yrs holds an update whose predecessors have not arrived, and a copy that holds one asks for what it lacks (a state-vector exchange, as when joining), so all copies converge.
5. **When no direct channel opens** within 10 seconds (both behind symmetric NATs, 10–25% of pairs): the pair's frames go through the relays themselves, encrypted, as ephemeral events. Slower and rate-limited, but enough for text and carets. A TURN server is an option a project can list in `room.json`.
6. **What relays and STUN servers learn:** the room id, the addresses of the copies, when they are online and how much they send. Not the project, the names, the text or the carets.

**Encryption.** Every frame is encrypted with the frame key, whatever the transport (on one network too, from L4).

### 5.3 Who may join: the repository decides

A live project is a git repository on a forge (the *primary repository*). Write access to it is the permission to edit live; read access is the permission to watch. TeXCraft keeps no permission list of its own that the repository does not hold.

- **Inviting.** Share › Invite to the Project: A types B's user name on the forge (searched through its API). TeXCraft adds B to the repository through the API: on GitLab, a project member with the Developer role; on GitHub, a collaborator with write access, which B accepts on GitHub (the dialog says so). It then shows the link to send to B.
- **A forge is required** (decision 10): GitLab (gitlab.com or a self-managed instance) or GitHub, whose APIs add members and say what access someone has. A project on another git host is pushed and pulled as now, but cannot be shared live; the Share dialog says so.
- **The link** is `texcraft://join#repo=<https address>&branch=<branch>`, or the web build's address with the same fragment. The desktop app registers the scheme. The link holds no secret: it says where the project is, and is useless without access to the repository, so it can be sent by any means.
- **The room key** (256 bits, random) is made when the project is first shared and kept on the live branch (§5.5). Whoever can read the repository can derive the room's public name (HKDF) and decrypt its frames; nobody else can. For a private repository that is exactly its members. Relays see only the public name and encrypted frames.
- **Writers.** Each person's key (the ed25519 key made on first use, R1) is listed in `members/<fingerprint>.json` on the live branch, with their display name and forge user name. A person adds their own entry on first joining, by pushing it: only someone with write access can. Peers accept edits only in frames signed by a listed key, and fetch the list again when an unknown key announces itself.
- **Removing someone.** The Share dialog removes them on the forge (through the API where there is one), then moves the project to a new room key and deletes their member file. They keep what they already had, as with any clone; the dialog says so plainly.
- **Someone with the link who is not on the project** (§5.7).

### 5.4 Every copy keeps its shared document

- **Each participant keeps the project's yrs document on disk,** in the user's data folder, keyed by the project id: not in the project folder and not in git's working tree. It is written after each batch of changes (debounced, with an append log, so a crash loses at most the last second) and loaded when the project opens.
- **Editing alone, offline, or with nobody else present is a session of one.** Edits go into the document, and the sources are written from it as now. Nothing changes for the user.
- **Files changed outside TeXCraft.** On load, each file on disk is compared with the text the document last wrote. A difference is applied as an external edit (a diff against that text), as R4 and §5.5 do for others' commits.
- **A loaded document takes a new client id** (as Yjs does), so a crash that lost its last updates never reuses a clock.
- **The document is created once per project,** by whoever first shares it, and published on the live branch. Every other copy starts from it. Two documents created separately from the same text would merge into the text twice, so TeXCraft never does that: a project that has a live branch always starts from the branch.

### 5.5 The repository as the meeting place

When people are not online together, the primary repository carries the CRDT's updates as well as the sources, so their work merges in the CRDT, without conflicts.

- **The live branch,** `texcraft-live`, an orphan branch of the primary repository beside the sources' branch (an ordinary branch, so the forges' web APIs can write it and the browser build can use it). It holds:
  - `room.json`: the format version, the project id, the room key;
  - `members/<fingerprint>.json`, one per person (§5.3);
  - `updates/<fingerprint>/<seq>.bin`: the yrs updates written by that person (each encoded against what they last wrote), each recording the commit of the sources' branch its text corresponds to.
- **Each person writes only their own files,** so pushes to the live branch never conflict: a refused push is retried after a fetch, and the trees merge since they touch different files. Applying an update twice does nothing, so a copy applies every file it has not applied yet. Now and then a person replaces their own files with one compacted update.
- **The sources' branch stays ordinary:** readable history, usable by co-authors who only use git. The live branch is what TeXCraft adds so that its users never see a conflict among themselves.
- **The committer.** In a session, the earliest joiner still present commits (recomputed when someone leaves); someone alone is their own committer. At each *checkpoint* (§5.8: after 5 minutes without typing, every 15 minutes while typing goes on, when someone leaves, when the project closes, and when someone asks for a version), the committer commits the sources to their branch (a message naming the participants) and the document's updates since its last checkpoint to the live branch, and pushes both. The others do not commit; their edits reach the committer through the session. Offline, the commits stay local and are pushed when the network returns.
- **Coming back.** On opening the project or reconnecting, TeXCraft fetches both branches and applies every update it has not seen. The merge happens in the CRDT, so it has no conflicts. Then it writes the merged sources. When the sources' branch has diverged (local commits made offline, others' commits pushed meanwhile), a returning copy publishes its offline work before anything else: a merge commit whose parents are both heads and whose tree is the merged document's text, pushed with its updates. If the push is refused because someone committed meanwhile, it fetches, applies, and tries again. Only then does it take its place in the session (as a committer or not).
- **Commits made outside TeXCraft** (a co-author using git only, or the forge's web editor) are the commits on the sources' branch that no update file points to. They are applied as external edits, three-way against the last commit the document wrote. Only these can conflict, and a conflict is shown with both versions kept (as C12 does).
- **Two people editing one sentence while apart.** The CRDT keeps both edits, interleaved, and drops neither. After merging offline work, TeXCraft marks the passages both sides changed ("changed by A and by B while apart") in the review margin, so somebody reads them.

### 5.6 The walk-through

This is the acceptance test of live editing, step by step:

1. **A starts the project:** a new repository on GitLab or GitHub, or Save Project to GitLab or GitHub (C10).
2. **A invites B:** Share › Invite to the Project, B's user name. B is added to the repository. The live branch is created (room key, A's member file, the document's first state). A gets the link and sends it to B.
3. **B joins:** B opens the link. TeXCraft signs B in to the forge if needed, clones the repository, reads the live branch, pushes B's member file, starts from the branch's document and joins the room. A's copy accepts B once it has fetched the list. They write together; A, the earlier joiner, commits.
4. **B leaves, then A leaves.** A carries on alone, then leaves with its last commit and updates pushed.
5. **B comes back alone.** B's copy fetches and applies A's last updates. Nobody is in the room ("Nobody else is here. Your changes are saved to the repository."). B edits, as its own committer, and pushes.
6. **Meanwhile A edits offline.** A's copy commits locally and keeps its updates locally.
7. **A comes back.** A's copy fetches B's commits and updates, merges them in the CRDT, publishes its offline work (merge commit and updates), and joins the room. If B is there, B's copy receives A's offline edits through the session too (the state-vector exchange). Both copies have the same text, and passages both changed are marked.
8. **The work continues** with B as the committer, since B joined first.

### 5.7 Someone with the link who is not on the project

- **A private repository:** C cannot clone it. TeXCraft says so: "This project is private. Ask its owner to add you; your GitLab user name is c-name", with the name copyable. Nothing leaks, since the link holds no secret, and without a server C has no way to knock.
- **A public repository, or read access without write** (a GitLab Reporter, GitHub read): C can clone and can read the room key, but cannot push a member file, so peers refuse C's edits. C joins as a **watcher**:
  - the text and the others' carets live, the editor read-only and saying why;
  - C's badge shown to the others as watching;
  - "Ask to Edit" copies a message to send to the owner, with C's user name;
  - "Work on a Copy" forks the repository and proposes changes through a merge request (C5).
- **A public repository's room** reveals only carets and the seconds of text not yet pushed, since the sources are pushed publicly every 10 seconds anyway.
- **Watchers' comments** are not accepted live (they could not push them either); they go through a fork and a merge request until a cloud backend exists.

### 5.8 What goes where, and how often

Git is not a real-time channel, so nothing live goes through it. Three places hold data; what each holds and how often it is written:

| What | Where | When | Who writes it |
|---|---|---|---|
| Edits as they are typed (yrs updates) | Between the copies (§5.2) | As typed, within about 50 ms | Everyone who may edit |
| Carets, selections, file shown, whom one follows | Between the copies | When they change, at most 20 times a second | Everyone |
| The chat | Between the copies; each copy keeps the session's messages in memory | As sent | Everyone |
| The kept document (§5.4) | The person's data folder, never the project | About 1 second after a change | Each copy, its own |
| The sources | The repository, sources' branch: an ordinary commit | At a checkpoint | The committer |
| The document's updates since the last checkpoint | The repository, live branch: `updates/<fingerprint>/<seq>.bin` | At the same checkpoint, in the same push | The committer, each to their own files |
| The room key and the meeting relays | The repository, live branch: `room.json` | Once, when the project is first shared; again when someone is removed | Whoever shares or removes |
| A member's entry | The repository, live branch: `members/<fingerprint>.json` | Once per person, on first joining | That person |

**A checkpoint** is the automatic version TeXCraft already makes (C9), plus the live branch: after 5 minutes without typing, every 15 minutes while typing goes on, when someone leaves the session, when the project closes, and when someone asks for a version. In a two-hour session of steady typing that is about eight pushes of each branch, by one person.

**Reading the repository** (a fetch of both branches, a few requests when nothing changed):
- when the project opens, and when joining a session;
- when the network comes back after being away;
- at each checkpoint, before pushing; and when a push is refused because someone pushed first.

Never on a timer otherwise: anyone working at the same time is in the room (§5.2) and their work arrives live; anyone who worked while you were away published it at their checkpoints, and you read it on opening or rejoining.

### 5.9 The backend seam

A live project needs one online backend for what must outlive a session: who may take part, and the shared state between sessions. The forge is the first; others can be added later without touching the session's logic:

| Seam | Its job | First implementation | Possible later |
|---|---|---|---|
| **Backend** (`texcraft_collab::Backend`) | Who one is there and one's access (none, read, write); the room (`room.json`) and members; the updates not yet applied; publishing one's updates and a checkpoint of the sources, refused when someone published first; changes made outside TeXCraft | A forge-hosted git repository: a clone on disk, fetched and pushed over HTTPS (`texcraft-gitwire`); the forge's API for access and members | A server of a deployment's own (accounts, storage and a relay in one); a WebDAV folder; the forge's web API alone, for the browser build |
| **Transport** (`texcraft_collab::Transport`) | Live messages between the copies in a room | TCP on one network (built) | Nostr and WebRTC (L5); a server's WebSocket |

The session above them is the same for every backend: the kept document, applying updates, the committer and checkpoints, coming back from offline, the merge commit (for a backend with git history) and the review of passages changed while apart. Tests run it over an in-memory backend and a git repository behind the fake git server (`texcraft_gitwire::fake`).

## 6. Review: the design

### 6.1 The model

A **thread**:
- an id;
- an anchor;
- messages, each with an author, time (`chrono`), text with @mentions, and edited and deleted marks;
- a state: open, or resolved by someone at some time.

A **suggestion**:
- an id, an author and a time;
- an anchor (the range it replaces; empty for a pure insertion);
- the replacement text;
- a state: open, accepted or rejected, by whom;
- optionally a thread, for discussing it.

Authors are display names plus a stable per-person key (an ed25519 public key made on first use and kept in the preferences), so names can repeat without confusion. With a backend, an account identity can replace it.

### 6.2 Anchors

- **Live:** a pair of yrs `StickyIndex` values in the file's text. They follow every concurrent edit.
- **Saved:** a quote selector, the standard way to re-find a passage in a changed text:
  - the exact text;
  - 32 characters of context before and after;
  - the line as a hint;
  - for PDF comments, also the page and rectangle.
- **Re-anchoring on load:**
  - first the exact text with its context near the hint;
  - then the exact text alone;
  - then a fuzzy match above a threshold.
  - A thread that cannot be placed goes to an "Unanchored" list with its quote. It is never dropped.
- **Editing outside TeXCraft.** Someone who edits a file in another editor and commits changes the text under the anchors. Re-anchoring on the next load is what makes this survive.

### 6.3 Where review data lives

Live, it is in the project's CRDT document (`review`), so everyone sees comments as they are written. Saved, it is in the project, beside the sources:
- **`.texcraft/review/<thread-id>.json`**, one file per thread or suggestion. One file each means two people commenting on different passages never conflict in git. A thread's file changes only when that thread does.
- **The format is documented**, with a version number. It is small JSON a script can read, so a project's review survives TeXCraft.
- **The build never reads `.texcraft/`.**
- **Projects that should not carry review data** can keep it outside the folder instead (a setting): in the user's data folder, keyed by the project id, and then not shared through git.

### 6.4 In the interface

- **In the editor:**
  - highlighted passages;
  - markers in the gutter;
  - suggestions drawn inline (insertions underlined, deletions struck through) and kept out of the text the build sees.
- **In formatted mode,** the same on the shown text, once formatted editing exists (phase 3).
- **In the PDF,** comment markers at their places through SyncTeX, so a reviewer can read the PDF and see the threads.
- **The margin** shows threads beside their passages, shifted to avoid overlaps, with a line to the highlight. Selecting a highlight selects its thread and the reverse. It folds into a panel when the pane is narrow.
- **Commands for agents and automation:**
  - `review.list`, `review.comment`, `review.reply`, `review.resolve`, `review.reopen`, `review.delete`;
  - `review.suggest`, `review.accept`, `review.reject`;
  - `review.export`;
  - `session.share`, `session.join`, `session.leave`, `session.peers`.

## 7. Phases

The ordered work, with each milestone's deliverables and tests, is in [`collaboration-roadmap.md`](collaboration-roadmap.md). Review (R1–R6) comes first; live editing (L1–L6) builds on it. Asynchronous review over git is how many papers are actually written, so review is worth shipping before any live editing.

## 8. Tests and quality

- **Convergence.** Random concurrent edit traces on 2 to 5 replicas, delivered in random orders with duplicates and drops, must give identical texts, review maps and anchors. Run as property tests with a fixed seed list.
- **Differential.** yrs against loro on the same traces, as RFC-0020 asks of any engine.
- **Recovery cases**, named in RFC-0020:
  - delete a file while another peer types in it;
  - replay after a restart;
  - a snapshot that already contains the operations being replayed;
  - reconnecting with the same identity.
- **Re-anchoring.** Mutation sweeps on real documents, checking that anchors either land on their quote or go to Unanchored, never somewhere wrong.
- **Interface.** kittest tests for the margin, suggest mode and accepting, with screenshots for the look. The accessibility tree is checked for threads and suggestions.
- **Network.** A loopback transport and an in-process relay for tests. Real-relay tests are manual and listed in the release checklist.

## 9. Decisions

Settled by the operator on 2026-11-22; the roadmap in [`collaboration-roadmap.md`](collaboration-roadmap.md) follows them:
1. **RFC-0020:** follow its principles, contract shapes and constraints, so moving to the suite's contracts later is easy; TeXCraft does not write the craft-libs contracts PR now.
2. **The CRDT:** yrs.
3. **Servers:** none to maintain. A small relay may be hosted for testing only; production runs on peers and public infrastructure.
4. **Review data:** `.texcraft/review/`, next to the sources and added to git.
5. **Identity:** no accounts to start; display names with per-person keys.
6. **Order:** review first. It is useful on its own, outside collaboration.

Added by the operator on 2026-12-04, for the walk-through of §5.6:

7. **Every copy keeps its shared document** on disk (§5.4), so offline work and work done while others are away merge in the CRDT.
8. **The repository is the permission** (§5.3): write access to the primary repository is the right to edit live, read access the right to watch. The invite link holds no secret. This replaces "the link is the permission".
9. **The repository is the meeting place** when nobody else is online (§5.5): CRDT updates travel on a `texcraft-live` branch beside the sources, and TeXCraft users never get a git conflict among themselves.

Added by the operator on 2026-12-05:

10. **A forge is required for live projects:** one online backend (GitLab or GitHub to start) holds the shared state and the permissions. Other backends come behind the same seam (§5.9).
11. **No compatibility with retex.** retex has no live editing; TeXCraft's protocol, document layout and links are its own.
12. **Git only at checkpoints** (§5.8): live data goes between the copies; the repository is written at the automatic versions' pace, not every few seconds.
