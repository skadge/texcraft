# Changelog

What changed in each release of TeXCraft, for the people who use it. The day-by-day record is the
progress log in [docs/progress.md](docs/progress.md), what comes next in
[docs/ROADMAP.md](docs/ROADMAP.md); how a release is made is in
[docs/releasing.md](docs/releasing.md).

## 0.45.2 (2027-01-02)

Invitations to projects on GitHub, answered in TeXCraft.

- **Invitations from GitHub are accepted in TeXCraft.** The start page shows who invited you to which project, with Accept and Open and Decline, and joining a project by its link offers to accept its invitation first, instead of failing until you had accepted it on GitHub. Nothing is accepted without you. Settings › Collaborators turns the start page's check off. GitLab, Gitea and Forgejo have no such step.
- The LaTeX packages that come with the desktop app (retex-data 2026.4.0) no longer include two fonts that TeXCraft never used, one of which has no published source, and the licence of every file among them is now recorded. Your documents come out the same.

## 0.45.1 (2027-01-01)

Saving a project online in one dialog, settings that are easier to find, and the packages a document uses kept with it.

- **Keep Packages with the Project** (#273), in File › Project Tools: copies the classes and packages your document uses into the project's `packages` folder. Builds use those copies first, so a book you reprint in a few years is typeset with the same packages, on any computer. Run it again to add the packages you use since, or to update them all. Fonts and the LaTeX kernel still come from TeX Live. Needs the desktop app; the project then also builds that way in the browser.
- Lua files of packages in a search folder are found by builds, instead of TeX Live's.
- A message about a file in a search folder outside the main document's folder leads to that file.
- **Save Project Online is one dialog**, from the File menu and from **Add Remote Server** in the History panel: your connections are shown as cards, as for a new project, and Add a Connection… adds one and comes back. A project that has a remote already keeps it, and gets the new one beside it; Sync then goes to the new one.
- **The File menu is shorter and in order**: starting, saving, the PDF and exports, this project, then online. Pre-flight Checks, Word Count, Keep Packages and Open Terminal are in **Project Tools**; Link to a Repository is in Save Project Online's dialog (and in All Commands, as everything is).
- **Project Settings are easier to find**: the Settings button at the bottom left offers Project Settings and TeXCraft Settings. Project Settings now looks like Settings, in three pages: Building, Writing, and Remote Servers, which shows where the project is kept online, unlinks it, and adds a server as the History panel does. Sync goes to one server at a time: with several, **Sync with This Remote** chooses it.
- **Settings › Accounts is easier to read** (#287): each account's buttons come right under its name, coloured by what they do, and the name and email for versions each have their own line.
- **Making a repository on a Gitea or Forgejo server works after signing in.** The sign-in did not ask for the permission these servers want for it (`write:user`, which also covers your account's settings: they have no narrower one). If you signed in to such a server before, remove TeXCraft there once, under Settings › Applications › Authorized OAuth2 applications, and sign in again. For an organisation's repository, use a personal access token.

## 0.45.0 (2026-12-31)

Write together: several people in the same document at the same time, in the browser and on the desktop. What you type goes between you encrypted, through public relays; no server of ours is involved. This is the first release with live collaboration, after six betas. It is experimental: keep a copy of important work, and tell us how it goes with Give Feedback on GitHub, at the top of the Live Session panel.

### Working together live

- **Share the Project.** One button shares a project through its repository on GitLab or GitHub, or makes a private one for a project that has none. Everyone needs an account there. Only those you invite can open the project; the link alone lets nobody in.
- **Write in the same files at the same time.** You see the others' cursors in their colours, who is there and where they are, and can follow someone. There is a chat, and comments and suggestions reach everyone as they are made.
- **Can Edit or Can View**: choose for each person, and change it later from their row.
- **Work offline or at different times.** What you wrote alone joins the others' text when you are back online. The project is saved to its repository by itself, in ordinary commits that people who use git alone can pull.
- **Files renamed or deleted while someone writes in them** lose nothing: the text goes with a renamed file, and a deleted one can be brought back from the panel.
- **A list of your collaborators** (Settings › Collaborators), with their user names on GitLab, GitHub and others, completes names when you invite.
- **One person on two devices is one person**, and Follow goes with them.
- **Projects on Overleaf:** Overleaf keeps a single branch of a project, so it cannot hold a live one. The panel says so, and offers to share a copy on GitLab or GitHub (#280).

### GitLab, GitHub and git

- **Sign In with GitHub works in the browser**, with no token to make and paste, and the sign-in is renewed by itself. Its end passes once through TeXCraft's server, which keeps nothing.
- **One place to sync** for a project opened from a forge: a menu beside Sync has a commit with your own message, taking in the others' changes, and the project's page.
- **The history says who made each version** also when git has no name for them, as for some versions made on Overleaf: their email is shown (#277).

### Building and the build log

- **Back to PDF is a button in words** while the build log is in the PDF's place (#284).
- **Fonts kept in the project are found from the build log** (#271): when a build does not find a font that is in a folder of the project, the message offers to search that folder, as for a class or a package.
- **Layout issues have their own group**, and messages are grouped by what the engine says they are about.
- **Undefined references are said where they are**, and a `.bib` file that is not found is named at the line that asks for it (on the desktop).
- A style of the project's own is no longer said to be downloaded from TeX Live (#282), and the warning about an old TeX Live shows once instead of three times (#283).
- A hint's popup has its fix once when the same hint shows twice on a line (#278).

### Exports

- **Formulas can be edited in exports to Word and LibreOffice** (#265); one with a part that cannot be converted is still a picture. Cross-references are fields the word processor updates, and end notes and margin notes are notes.
- **Slides exported to PowerPoint and LibreOffice are closer to the PDF**: the lines, formulas, listings and tables are in place, with the tables' colours and each list's own labels.
- **Notes in an EPUB** are numbered from 1 in each chapter (#274).

### The app

- **Back to your project from the start page**, with a button at its top or Escape.
- The menus on the start page have only what works without a project (#268).
- Links open in your desktop's own browser on Linux, also when no default was ever chosen.

### Engine

- **retex 2.15.1.** Among its changes: tables in Arabic, Hebrew and Persian documents have their columns in the right order, and a font's opacity is written to the PDF.

### If you tried the betas

- Projects shared from beta.3 on go on working. One shared from beta.1 or beta.2 must be shared again, after deleting the branch `texcraft-live` of its repository.
- **In the browser, open https://app.texcraft.online from now on**, and sign in once more there. Projects on GitLab or GitHub open from there. A project kept only in the browser at https://beta.texcraft.online stays stored there and is not copied: write to info@texcraft.online if you need one back.

### Known limits

- Live projects need GitLab or GitHub: not yet a Gitea or Forgejo server from the Live panel, nor Overleaf.
- A GitHub organisation may have to approve TeXCraft before its members can open its repositories.
- In the browser, GitHub Enterprise Server, and github.com on a site that hosts its own TeXCraft, still take a personal access token.
- In rare cases, the text of a commit made outside TeXCraft may come in twice: when it conflicts with the live text and the conflict goes away by itself on one side while the other side merges it.
- A `git pull` in a terminal, in the folder of a live project that is open, may add the others' text twice: use Sync.
- A deleted figure, or any file that is not text, cannot be brought back from the Live panel, and an empty folder is not shared until it has a file in it.
- A browser tab left in the background for more than a minute may look gone to the others until you come back to it.
- Two people who settle the same conflict at the same moment both have their choice kept.
- What is new in this release is in English in every language for now.

## 0.45.0-beta.6 (2026-12-30)

A list of the people you work with, one person on several devices, fonts kept in the project, and tables in right-to-left documents. In the browser it is at https://beta.texcraft.online.

### What to try

- **Please try:** inviting someone from your collaborators, and opening the same shared project in the desktop app and in a browser.
- Projects shared from beta.3 on go on working.

### Working together

- **A list of your collaborators** (#272), in Settings › Collaborators: the people you work with and their user names on GitLab, GitHub and others, several for one person. Those you invite to, or meet in, shared projects are added by themselves; add, name, edit and remove them there. When you invite someone, names and user names complete from it, also for people you know on another forge only: TeXCraft then asks for their user name on this one. Their names and pictures come from the forges, never from Gravatar; in the browser, only GitHub lets its pictures be shown.
- **Someone on two devices is one person in a live session**: with a project open in the desktop app and in a browser, on the same account of the forge, you see your other device under yourself, and the others see you once, on 2 devices. Following someone goes with them from one device to the other.
- **Share the Project signs you in first when it has to** (#266). On a project whose forge you were not signed in to, it only said so on the status line. It now goes to the sign-in, then shares the project.
- **The Live panel of a project not shared yet** has just the button to share it (#267). Joining someone else's project is on the start page.
- **Messages in the Live panel have a background of their own** (#269).
- **The invitation card's Add and Cancel are side by side** under the choice of access, and they and the choice have icons (#270).

### Fonts and other files

- **Fonts kept in the project are found from the build log** (#271). When a build does not find a font whose file is in a folder of the project, the message offers to add that folder to the project's search folders, as for a missing class or package. Settings › Building lists the font folders too.

### The app

- **Links open in your desktop's own browser on Linux**, also when no default was ever chosen. Some opened Chromium on a desktop whose browser is Firefox.
- **The menus on the start page** have only what works without a project (#268): new, open, recent and import, all commands, settings, the theme, and help.

### Engine

- **retex 2.15.0.** Tables in Arabic, Hebrew and Persian documents have their columns and the text of their cells in the right order. Slides exported to PowerPoint and LibreOffice keep the lines of the PDF, and their formulas, listings and tables are in place.

### Known limits

- A GitHub organisation may have to approve TeXCraft before its members can open its repositories.
- In the browser, GitHub Enterprise Server, and github.com on a site that hosts its own TeXCraft, still take a personal access token.
- In rare cases, the text of a commit made outside TeXCraft may come in twice: when it conflicts with the live text and the conflict goes away by itself on one side while the other side merges it.
- A deleted figure, or any file that is not text, cannot be brought back from the Live panel.
- An empty folder is not shared until it has a file in it.
- A browser tab left in the background for more than a minute may look gone to the others until you come back to it.
- A `git pull` in a terminal, in the folder of a live project that is open, may add the others' text twice: use Sync.
- In the chat, what you wrote on your other device shows as from someone else with your name. Devices on beta.5 or older still show as separate people.
- Two people who settle the same conflict at the same moment both have their choice kept.
- Not yet: sharing from the Live panel onto a Gitea or Forgejo server; asking to join from the link; direct connections between copies.

## 0.45.0-beta.5 (2026-12-29)

The web editor keeps running when you switch tabs, layout issues have their own group in the build log, and formulas can be edited in exports to Word and LibreOffice. In the browser it is at https://beta.texcraft.online.

### What to try

- **Please try:** exporting a document with formulas and cross-references to Word or LibreOffice, and editing them there.
- **If you use https://beta.texcraft.online,** reload it to have this version: beta.2 to beta.4 stop when their tab is hidden.
- Live collaboration is as in beta.3: projects shared from it go on working.

### Fixes

- **Switching to another browser tab no longer stops the web editor** (since beta.2). It stopped as soon as its tab was hidden, and had to be reloaded.

### The build log

- **Layout issues have their own group in the build log.** Lines that stick into the margin, tables, images and slides that do not fit, and stretched lines (overfull and underfull boxes) are together under Layout issues. Most of them were among Other messages.
- **Build messages are grouped by what the engine says they are about,** and no longer by their wording, so fewer are in the wrong group. For agents, layout issues' `category` is now `layout` (it was `boxes`).

### Exports and PDF

- **Formulas can be edited in exports to Word and LibreOffice** (#265). They were pictures; one with a part that cannot be converted still is.
- **Exports to Word and LibreOffice keep more:** cross-references are fields the word processor updates, and end notes and margin notes are notes.
- A font's opacity (fontspec's `Opacity`) is written to the PDF.

### Engine

- **retex 2.14.6.**

### Known limits

- A GitHub organisation may have to approve TeXCraft before its members can open its repositories.
- In the browser, GitHub Enterprise Server, and github.com on a site that hosts its own TeXCraft, still take a personal access token.
- In rare cases, the text of a commit made outside TeXCraft may come in twice: when it conflicts with the live text and the conflict goes away by itself on one side while the other side merges it.
- A deleted figure, or any file that is not text, cannot be brought back from the Live panel.
- An empty folder is not shared until it has a file in it.
- A browser tab left in the background for more than a minute may look gone to the others until you come back to it.
- A `git pull` in a terminal, in the folder of a live project that is open, may add the others' text twice: use Sync.
- Two people who settle the same conflict at the same moment both have their choice kept.
- Not yet: sharing from the Live panel onto a Gitea or Forgejo server; asking to join from the link; direct connections between copies.

## 0.45.0-beta.4 (2026-12-29)

Signing in to GitHub in the browser, with no token to make. In the browser it is at https://beta.texcraft.online.

### What to try

- **Please try:** signing in to GitHub at https://beta.texcraft.online (Import… › GitHub › Sign In with GitHub), then importing a repository, a private one too, and syncing it.
- Live collaboration is as in beta.3: projects shared from it go on working.

### GitHub in the browser

- **Sign In with GitHub works in the web editor**, as it does for GitLab: you let TeXCraft in on GitHub's page and come back signed in, to the dialog you left. There is no token to make and paste; you can still use one.
- The end of the sign-in passes once through TeXCraft's server, which keeps nothing. Your files go directly between your browser and GitHub.

### The start page

- **Back to your project from the start page.** When you open the start page from a project, a button at its top, or Escape, takes you back to it.

### Known limits

- A GitHub organisation may have to approve TeXCraft before its members can open its repositories.
- In the browser, GitHub Enterprise Server, and github.com on a site that hosts its own TeXCraft, still take a personal access token.
- In rare cases, the text of a commit made outside TeXCraft may come in twice: when it conflicts with the live text and the conflict goes away by itself on one side while the other side merges it.
- A deleted figure, or any file that is not text, cannot be brought back from the Live panel.
- An empty folder is not shared until it has a file in it.
- A browser tab left in the background for more than a minute may look gone to the others until you come back to it.
- A `git pull` in a terminal, in the folder of a live project that is open, may add the others' text twice: use Sync.
- Two people who settle the same conflict at the same moment both have their choice kept.
- Not yet: sharing from the Live panel onto a Gitea or Forgejo server; asking to join from the link; direct connections between copies.

## 0.45.0-beta.3 (2026-12-29)

Files renamed, deleted and created while others write in them. The test that plays two and four people over a bad network now does all of this too. In the browser it is at https://beta.texcraft.online.

### Before you start

- **Projects shared from beta.1 or beta.2 must be shared again:** delete the branch `texcraft-live` of their repository first. Everyone in a project needs beta.3.

### What to try

- **Please try:** renaming a file while someone writes in it; deleting one, and bringing it back; two people creating a file with the same name.

### Files

- **Renaming a file while someone writes in it** no longer loses what they write: it goes with the file, and so do their tab, their caret and the comments.
- **A file deleted while someone writes in it** can be brought back from the Live panel, with their text.
- **Two files created under one name at the same time** are both kept, one of them as `intro-2.tex`.
- A commit made outside TeXCraft to a file that was renamed or deleted live is no longer lost.
- Copies no longer end up with different texts when a commit made outside comes in while someone writes.

### Known limits

- In rare cases, the text of a commit made outside TeXCraft may come in twice: when it conflicts with the live text and the conflict goes away by itself on one side while the other side merges it.
- A deleted figure, or any file that is not text, cannot be brought back from the Live panel.
- An empty folder is not shared until it has a file in it.
- A browser tab left in the background for more than a minute may look gone to the others until you come back to it.
- A `git pull` in a terminal, in the folder of a live project that is open, may add the others' text twice: use Sync.
- Two people who settle the same conflict at the same moment both have their choice kept.
- Not yet: sharing from the Live panel onto a Gitea or Forgejo server; asking to join from the link; direct connections between copies.

## 0.45.0-beta.2 (2026-12-29)

Live collaboration made solid. A new test plays two and four people at once over a bad network, with pages reloaded, connections lost and commits made with git meanwhile. What it found is fixed, with the eleven issues reported on beta.1. In the browser it is at https://beta.texcraft.online.

### What to try

- **Please try:** writing together for a long time; losing the connection, or reloading the page, in the middle of a sentence; pressing Sync on both sides; a commit on GitHub or GitLab itself while others write; changing your name.
- Everyone in a project should use beta.2: beta.1 does not answer when another copy asks it to save.

### Working together

- **Sync saves for everyone** (#260). Whoever presses it, one copy makes one commit with everybody's changes, so pressing it on both sides no longer makes a conflict.
- **One place to sync** (#259). The second commit button at the end of the top bar is gone. A menu beside Sync has Commit to GitHub… (with your own message), Update from GitHub, and the project's page.
- **Inviting comes first** (#255). Invite Someone… is a button under the people. The link, which lets in only those you invited, is offered once someone is.
- **Joining asks for your name** and email when you have not given them (#256).
- **Reloading the page no longer shows you twice** (#258), and closing it tells the others at once.
- **A new name reaches everyone** (#261), your earlier comments included (#262).
- **Shared projects have a mark** on the start page, and say GitHub or GitLab rather than "In this browser" (#257).
- **A conflict that is over is no longer announced** (#264).
- **A resolved comment folds again** with a click or Show Less (#263).
- **The buttons of an import that failed** stay inside its card (#254).

### Nothing lost, nothing doubled

- Text written while offline, or just before a page was reloaded, is no longer lost, and an older copy no longer undoes what the others wrote.
- Commits made outside TeXCraft come in once, whoever takes them in.
- Comments and others' cursors stay on their words in texts with accented letters.
- Comments and chat messages no longer disappear when the connection drops.
- Signing in again reaches a live project that is already open.

### Known limits

- In rare cases, the text of a commit made outside TeXCraft may come in twice: when it conflicts with the live text and the conflict goes away by itself on one side while the other side merges it.
- A browser tab left in the background for more than a minute may look gone to the others until you come back to it.
- A `git pull` in a terminal, in the folder of a live project that is open, may add the others' text twice: use Sync.
- Two people who settle the same conflict at the same moment both have their choice kept.
- Not yet: sharing from the Live panel onto a Gitea or Forgejo server; asking to join from the link; direct connections between copies.

## 0.45.0-beta.1 (2026-12-28)

The beta of working together live, now on top of 0.44.1: everything in it (the presenter view and videos on slides, e-books, the zip of a project's sources, retex 2.14.4), with the Live panel, sharing and joining of 0.38.0-beta.1. In the browser it is at https://beta.texcraft.online.

### What to try, and what is known

- **Please try:** sharing a project and inviting someone; joining from the Projects page with a link; editing the same file together; changing someone's access from their row; Follow. And exporting, or presenting, while someone else is typing.
- **Nothing new in live collaboration itself** since 0.38.0-beta.1.
- **Undefined references are said where they are.** "There were undefined references" and "Please (re)run Biber" no longer mark `\end{document}` when each missing reference is listed. A `.bib` file that is not found, which leaves every citation undefined, is named at the line that asks for it (on the desktop).
- **Not yet:** sharing a project from the Live panel onto a Gitea or Forgejo server; asking to join from the link, New Link, and direct connections between copies.
- **Kept apart, as before:** in the browser the beta keeps its own projects and sign-ins; on the desktop the beta's AppImage shares the release's settings.

## 0.44.1 (2026-12-28)

On Linux, a PDF or an export could be saved without its extension: this is fixed. More documents build without a download, beamer's slides among them.

### Fixes

- **Saved files keep their extension** (Linux). Save PDF As… and the exports suggested a name without its extension, and saved the file under that name: `main` instead of `main.pdf`. A file you saved this way is complete: rename it to add the extension. TeXCraft now also adds the extension to a name typed without it, and asks before that replaces another file.
- **Videos on slides keep their shape.** Some MP4 videos were drawn too narrow, between black bands, while presenting.
- `noaudio` in the link to a video (`\href{run:clip.mp4?noaudio}{…}`) plays it without its sound.

### Engine

- **retex 2.14.4**, with 47 more LaTeX packages built into the desktop apps: beamer, the KOMA-Script classes, caption, natbib, mathtools, multirow, todonotes, algorithms and others. Documents that use them build offline, with no TeX Live installed.
- **Better exports**: a footnote split between two pages stays in one piece, words hyphenated at the end of a line no longer have a space in them, and more of the document's fonts are kept.

### Contact

- You can write to us at info@texcraft.online, which is also in Help › About TeXCraft.

### Known limits

- Those of 0.44.0: the presenter view and videos on slides are for the desktop, HEVC (H.265) videos do not play, and what was new in 0.44 is in English in every language for now.

## 0.44.0 (2026-12-28)

Give a talk from TeXCraft: a presenter view on your screen while the slides are on the projector, videos that play on the slides, a laser pointer and a marker. Also a zip of the project's sources, and the keyboard shortcuts of other editors. Live collaboration stays in the beta, which moves to 0.45.

### Presenting

- **A presenter view** (#76). With a second screen connected, Play puts the slides on it, and your window shows the current slide, the next one, the elapsed time and large buttons. Swap Screens exchanges the two. With one screen, a presentation is as before.
- **Your notes under the slide.** The text of beamer's `\note` is shown on your screen only, in large type. A PDF made with notes beside or between the slides shows the audience the slides alone.
- **Videos play on the slides** (#246), whether they were added with `\movie`, with `\includemedia`, or with a `run:` link as for pdfpc. Click a video to play or pause it; on your screen each one also has a slider to go to any moment. The formats are H.264, VP8, VP9 and AV1.
- **All the slides at a glance**: Tab shows them on your screen, to jump to any of them, while the audience keeps seeing the current one.
- **A laser pointer** (L) **and a marker** (D), which draws on the slide in four colours, over the videos too.

### Export

- **Project sources (.zip)**: the files of a project in one zip, to send to someone or to a publisher: documents, figures, bibliographies, and the styles it uses from your own TeX folders. If the document needs a file that cannot go in, TeXCraft names it and says why.
- **File › Export to…** has the formats of the PDF pane's Export button.
- **Save PDF As…** no longer waits for a first build: it compiles the document if needed.

### Keyboard

- **Import your shortcuts** from VS Code, a JetBrains IDE, TeXstudio or Kile (#86), in Settings › Shortcuts. You see what changes first, and can undo it.
- **Shortcut schemes**: start from the default shortcuts of one of these editors instead of TeXCraft's.

### Fixes

- In the formatted view, formulas that are typeset while you write no longer make the text jump.

### Engine

- **retex 2.14.3**: documents closer to LuaLaTeX's, more packages that use Lua libraries, biblatex 3.19, and old-style digits and small capitals that can be searched and copied. In the browser, builds with LuaLaTeX or pdfLaTeX chosen list their errors and warnings again.

### Known limits

- The presenter view and videos on slides are for the desktop: the browser presents on one screen, without videos.
- Videos in HEVC (H.265) do not play.
- The presenter view was tested on simulated screens, and videos not yet on Windows and macOS. Please report what does not work with your projector.
- What is new in this release is in English in every language for now.

## 0.43.0 (2026-12-27)

Web pages and e-books come in two layouts: a simple one that adapts to the reader, and one that stays close to the PDF. Live collaboration stays in the beta, which moves to 0.44.

### Export

- **Two layouts for web pages and e-books.** The PDF's Export menu lists each twice. "Web page (.html)" and "E-book (.epub)" are simple: small files with the structure of the document, in the reader's own fonts and sizes. "Web page (.html, faithful layout)" and "E-book (.epub, faithful layout)" keep the document's fonts, sizes, spacing and colours. The faithful layout is what TeXCraft 0.42 exported.
- **More is kept in exports**: right-to-left text, Indic scripts, code listings and coloured boxes. Spaces, headings and small capitals are closer to the document.
- **In the browser, an export downloads its own files only.** A second export in the same visit used to download a zip that also held the earlier ones.

### Engine

- **retex 2.13.0**, which makes these exports, and builds most documents about a tenth faster.

### Known limits

- EPUB export is still experimental: the files pass the EPUB checker, but have not been tried on an e-reader yet.
- Some formulas are still pictures in web pages and e-books: arrays with rules, horizontal braces, boxed formulas, and those in less common fonts.
- The names of the two faithful layouts are in English in every language for now.

## 0.42.0 (2026-12-26)

Export a document as an e-book, better web pages and word-processor files, and the interface's translations brought up to date. Live collaboration stays in the beta, which moves to 0.43.

### Export

- **Export to EPUB**: E-Book (.epub) in the PDF's Export menu, on the desktop and in the browser. The book has a file per chapter or section, a table of contents, footnotes, your document's fonts, and formulas that scale with the text.
- **Formulas in exported web pages are real formulas** (MathML), no longer pictures: they can be searched, copied and read by screen readers.
- **Links inside the document are kept** in OpenDocument, Word, web page and Markdown exports, those of `\autoref`, `\cref`, `\nameref` and `\cite` included.
- **Exports follow the document more closely**: two-column articles, tables of contents, headings set by packages such as titlesec, and the alternative texts of images. Code keeps its indentation in Markdown.

### Interface

- **The translations are up to date** in German, Spanish, French, Italian, Dutch and Portuguese: everything added since 0.39 was still in English. They are drafted with an AI model; corrections from native speakers are welcome (#220).

### Engine

- **retex 2.12.1**, which rewrites the exports above and converts transparent text and included PDF files to PDF/X in more cases.

### Known limits

- EPUB export is new and still experimental: the files pass the EPUB checker, but have not been tried on an e-reader yet.
- Some formulas are still pictures in web pages and e-books: arrays with rules, horizontal braces, boxed formulas, and those in less common fonts.
- In the browser, a second export in the same visit downloads a zip that also holds the earlier ones, as before. Reloading the page starts afresh.

## 0.41.0 (2026-12-25)

A link in the PDF shows where it leads before you follow it, and the browser app keeps its TeX packages up to date. Live collaboration stays in the beta, which moves to 0.42.

- **A link in the PDF shows where it leads** (#245): with the pointer on a citation, a figure's number or any other link within the document, the part of the page it leads to shows beside it. It works from the keyboard too, with Tab. Links to the web show their address, as before, and nothing pops up during a presentation.
- **The browser app updates its TeX packages** (#243). A browser that had already downloaded some kept them as they were on its first visit, so a package fixed in TeX Live stayed broken there. TeXCraft now checks once per visit, and downloads again only the packages that changed.
- **The Windows and macOS apps are no longer called experimental**, now that quite a few people have used them. They are still unsigned, so the system asks before the first start.

### Known limits

- The preview shows the page's full width, so both columns of a two-column paper, and does not mark the exact place the link leads to.

## 0.40.2 (2026-12-24)

The AppImage starts on more Linux systems, and relative folders in `TEXINPUTS` are found.

- **The AppImage starts on systems without `libxkbcommon-x11`** (#194), such as a basic Ubuntu 22.04, where it quit at once. It now carries the few display libraries that some systems lack, and uses only those yours does not have. The guide said Ubuntu 22.04 was too old for it; it is not.
- **Relative folders in `TEXINPUTS` that lead outside the project are found** (#244), such as `../styles//`, when building and exporting. They are read from the main document's folder, as on the command line.

### Known limits

- Relative folders in `BIBINPUTS` that lead outside the project are not found yet, and the formatted view's formulas do not use `TEXINPUTS`.

## 0.40.1 (2026-12-24)

Colour schemes for the source, and colours of your own; the text between matching brackets shaded; tabs in the order you drag them to; find in the PDF, and zoom up to 10000 %; documents that run programs, such as pyluatex's, once you allow it; your terminal opened in the project's folder; an app for Intel Macs. Live collaboration stays in the beta, which moves to 0.41. (0.40.0 was tagged but never published.)

### Editing

- **Colour schemes for the source** (#222), in Settings › Appearance › Syntax colours: TeXCraft's own, Warm, Forest, Berry, Classic, Soft, High Contrast, Colour-Blind Friendly and One Accent, each for the light and the dark theme. Any colour can be changed over a scheme, and one that is hard to read is flagged.
- **The text between matching brackets is shaded** (#224) when the caret is beside one of them, across lines too. A bracket without a match gets a dashed box. Matching now follows LaTeX: `\{`, comments, `[0,1)` and `\left( … \right.` are read as they should be.
- **Tabs can be reordered** (#228): drag one along the bar, or use Ctrl+Shift+Page Up and Page Down (Cmd on a Mac).
- **Headings with optional titles are read everywhere** (#242): memoir's `\chapter[contents][page header]{title}`, and arguments on lines of their own, in the outline, the breadcrumbs, the folds and the formatted view.

### PDF and builds

- **Find in the PDF** (#231): Ctrl/Cmd+F with the PDF focused, or Edit › Find in the PDF, marks every match and steps through them with Enter. It finds words split over two lines, and words with ligatures or accents.
- **The PDF zooms up to 10000 %** (#230), and stays sharp without taking more memory.
- **Documents that run programs** (#195), as pyluatex's do (LaTeX's shell escape): File › Project Settings… › Running programs allows it for one project. It is off by default, since such a document can run anything on your computer: allow it only where you trust every file. The status bar shows when it is on. `texcraft-cli compile` has `--shell-escape`.

### Window and platforms

- **Open Terminal in Project Folder** (#234), in the File menu, and Open Terminal Here on a folder or file of the file tree, open your system's terminal there.
- **Emoji show again in the browser**, and on a computer without an emoji font: they were empty boxes since 0.38.0.
- **An app for Intel Macs** (#235), on the GitHub releases beside the Apple Silicon one; experimental and unsigned like it.

### Known limits

- The Intel Mac app starts on a test machine, but nobody has used its window yet.
- Open Terminal has not been tried on a Mac or on Windows yet. It is not in the Flatpak, and neither are documents that run programs.
- Fit Width and Fit Page stop at 400 %.

## 0.39.0 (2026-12-23)

The resize cursor shows again at the window's edges on Linux; a gentler text zoom, up to 72 points; the breadcrumbs and the outline read headings as the document does; the outline can move the PDF alone; matches ticked one by one in Replace; facing pages keep their side; MacTeX found on macOS. Live collaboration stays in the beta, which moves to 0.40.

### Editing

- **A gentler text zoom** (#233): `Ctrl` with the mouse wheel changes the text's size by about 7 % a notch instead of 22 %, and the line under the pointer stays there. The largest size is now 72 points instead of 22.
- **A mouse selection starts where the button went down** (#223), no longer a character or two further.
- **Breadcrumbs and the outline read headings as the document does** (#217): `\index`, `\label` and references are left out, the text other commands show is kept, and no heading goes blank. Breadcrumbs use the body text size; long ones end in `…`, with the full title on hover.
- **Sections restart in each chapter** (#241) in the outline and the formatted view, whatever the document's class; formulas, figures and tables too.
- **A long heading no longer pushes the file map out of the window** (#218).

### Find and search

- **The find bar's buttons are beside its field** (#225): Previous Match, Next Match and Close, no longer at the far end of a wide editor.
- **One button folds or unfolds every file of the search results** (#226).
- **Matches of an unticked file can be ticked one by one** (#227) before Replace; a file's box shows a dash when only some are ticked.

### PDF and builds

- **The outline can move the PDF alone** (#221): Ctrl+click a heading (Cmd on a Mac), or Shift+Enter, without opening its file.
- **Facing pages keep their side** when shown one spread at a time (#239).
- **An `\includeonly` build no longer sets the usual page count** (#238), also when the `\includeonly` is in a file the preamble reads.
- **retex 2.11.1**: Lua callbacks that were accepted but never called now are; fonts give Lua their math data; the PDF shown while a rebuild goes on no longer lacks its last pages.

### Window, accounts and platforms

- **The resize cursor shows again at the window's edges on Linux** (#240) after the window was moved by its title bar or resized once.
- **MacTeX is found on macOS** (#236), BasicTeX too, without `PATH`.
- **Use a Token… on a server already added** (#167) asks for that server's token, instead of opening another service's page.

### Known limits

- The MacTeX detection has not been tried on a Mac yet.

## 0.38.0 (2026-12-19)

Settings of a project's own; Vim mode fixes (Ctrl+W, Ctrl+Z, history, search as you type); build messages in groups; files copied and pasted in the file tree; your email in versions; the Flatpak with the host's TeX Live and the keychain; a long document no longer fills the memory; and TeXCraft now runs on the Craft suite's shared interface. Live collaboration stays in the beta, which moves to 0.39.

### Projects

- **File › Project Settings…** (#206): a project can set its own main document, engine, kind of PDF, spelling language, indentation and reflow width. They are kept with this copy only (`.retex/texcraft-project.toml` in its folder, or with the project in the browser), never in its versions or shared; each row says whether the value is the project's or yours, with Reset beside it. Set as Main Document is now remembered. Agents use `project.settings` and `project.reset_settings`.
- **Copy, Paste and Duplicate in the file tree** (#211), also Ctrl/Cmd+C and V on a row; a name already taken gets " copy".
- **Your email in versions** (#205): from the repository's git configuration, then Settings › Review › Your email, then your own git configuration; asked once when none has one. Each connection in Settings › Accounts can have its own name and email, used for projects on that server.

### Editing and Vim

- **Ctrl+W no longer closes the file in Vim mode** (#219); **Ctrl+Z and Ctrl+Shift+Z undo and redo** in every Vim mode.
- **Up and Down recall earlier commands and searches** on Vim's `:` line and in `/` and `?` (#214); **search as you type** after `/` and `?` (#201).
- **Smart case in every search** (#216): lower case finds any case, a capital letter makes it match case.
- **Undo takes back one change again** in Vim mode (#204), and **each tab keeps its caret and scroll** (#207).
- **Input methods:** Escape while composing cancels only the composition, and text being composed is kept when the editor loses the keyboard (#219).
- **Too many tabs** are shortened, then scrolled with arrow buttons and the wheel (#213).
- **The outline shows the whole document** again with a main file of `\input`s (#203).

### Builds, PDF and history

- **Build messages grouped by category** (#208): overfull and underfull boxes, references, citations, missing files… each a line with its count; groups with an error start open.
- **Compile shows the PDF again** in place of the build log (#209), and the button always reads Compile (#210).
- **A long document no longer fills the memory**: the PDF keeps only the pages near the view (#196), and retex 2.10.11 keeps fewer resume points.
- **History:** clicking a line of a version's changes shows it in the editor (#200).
- **retex 2.11.0**: a format build that fails no longer leaves the build waiting.

### The Craft suite's interface

- **TeXCraft runs on the suite's UI runtime** (craft-libs `5fa6906`); its own keys stay as they were.
- **Keyboard Shortcuts** is now the suite's dialog (Settings › Shortcuts › Change Shortcuts…, or Help › Keyboard Shortcuts): an edit applies at once, OK keeps it, and Cancel or Escape now puts the shortcuts back.
- **Drop-downs** with fixed choices are the suite's: the chosen entry is checked, the arrow keys step through the choices without opening the list, and Escape closes only the list.
- **Confirmations and the unsaved-changes question** are the suite's prompt in a wide window, with the answers in the platform's order (Don't Save first on Linux).
- **Closing with unsaved work** keeps the window open while TeXCraft asks; the Save dialog on Linux comes from the desktop portal; a window larger than the screen opens maximized.
- **The window's buttons follow the desktop's layout** while TeXCraft runs (#198).

### Packages and platforms

- **TeX Live packages beside the programs**: the desktop packages carry `retex-core-2026.tar.xz` as a separate, unchanged file, no longer compiled in; without it TeXCraft says so and where it looked.
- **Flatpak:** it uses the TeX Live installed on the host (#197), and keeps tokens in the system keychain (#215).
- **Help › Report a Problem…** opens the issue tracker on GitHub (#202); **Overleaf's token** has a button to the page where it is made (#199); the first-steps strip is gone (#212).
- **Translations** catch up: about 1,170 strings in German, Spanish, French, Italian, Dutch and Portuguese.

### Known limits

- The suite's prompt and drop-downs use slightly smaller text and tighter margins than TeXCraft's own.
- Tabs, the file tree, the status bar, the problems list, the palette and Settings are still TeXCraft's own components: [docs/craft-libs.md](docs/craft-libs.md) says why.
- On macOS, the menu keys and the title bar drag under the new runtime have not been tried yet.

## 0.38.0-beta.1 (2026-12-17)

The beta of working together live, now on top of 0.37.0: everything in that release (comments on
the PDF that follow the text, Settings in groups and sections, the files git does not track shown in
the file tree, Gitea and Forgejo servers, the engine's loading shown in the browser), with the Live
panel, sharing and joining of 0.37.0-beta.2. In the browser it is at https://beta.texcraft.online.

### What to try, and what is known

- **Please try:** sharing a project and inviting someone; joining from the Projects page with a
  link; editing the same file together; changing someone's access from their row; Follow. And
  comments made on the PDF during a live session.
- **New with this beta:** your name and key are on the General page of Settings, at the top of the
  new sidebar. Members of a project on a Gitea or Forgejo server are listed and invited as on
  GitLab and GitHub (tried only against a test server so far).
- **Not yet:** sharing a project from the Live panel onto a Gitea or Forgejo server; asking to join
  from the link, New Link, and direct connections between copies.
- **Kept apart, as before:** in the browser the beta keeps its own projects and sign-ins; on the
  desktop the beta's AppImage shares the release's settings.

## 0.37.0 (2026-12-16)

Comments on the PDF itself; Settings reorganised; the files git does not track shown in the file tree; the outline follows every `\input`; the formatted view's text as wide as you like; the browser shows the engine loading and offers a way out.

### Comments on the PDF

- **Comment on a place or an area of the PDF** (#186): right-click a page › Add Comment Here, or Comment on the Selected Text; hold Shift and drag around a figure for an area; Shift+F10 or Ctrl/Cmd+Alt+M from the keyboard. The comment is an ordinary one on the source line that made that place, in the margin and the list with replies and Resolve, and a marker shows it on the page (its area framed). Choosing the marker opens the comment.
- **The marker follows the text**: when a later build moves the line, the marker moves with it, to another page if need be. Agents use `review.comment_on_pdf`.

### Settings

- **Settings in groups, with sections that fold**: the pages under Interface, Writing and Projects, each with its icon; a title and a summary on each page; every setting with its name on the left, its control on the right and its explanation under it; the search lists the pages it found, with how many.
- **Shortcuts is a page of Settings**, under Interface.
- **The formatted view's text width** (#188): it now grows with the pane, and View › Text Width (or Settings › Editor) offers Narrow, Automatic, Wide and Full.

### Git and Sync

- **The file tree shows the files git does not track** (#179), dimmed and in italics, and says why; Add to Git in a file's or folder's menu adds them (never an ignored one).
- **Sync with Overleaf is no longer blocked by files git does not track** (#189); when a pull would write over one, Sync names it.

### Editing

- **The outline shows chapters from every `\input`** (#184): two on a line, inside an environment such as `appendices`, `\input name`, `\subfile`.
- **`gq` and Reflow Paragraph wrap comments** (#190), each new line a comment.
- **A command's description shows only with the pointer on it** (#191), not anywhere along its line.
- **Images in `\graphicspath` folders** show in the formatted view (#187).

### Builds and the browser

- **Text the PDF leaves blank is an error** (#193): when a font cannot be drawn, the build says which and suggests a font that looks alike, instead of reporting no problem.
- **The browser shows the engine loading** (#192), how much has arrived, retries a stalled download, and offers Reload Page when it does not load; your changes are saved before the page reloads.
- **A book is no longer stopped at page 214** after building one of its chapters (#185): the check for builds that run away counts each main file's pages apart.
- **retex 2.10.10**: the PostScript base fonts (Helvetica, Times, Courier…) are drawn in the browser and on a computer without TeX Live, which left the Europass CV blank (#193); documents that load luatexja build in the browser.

## 0.37.0-beta.2 (2026-12-13)

The beta of working together live, now on top of 0.36.2: everything in that release (the file
map, comments beside the formatted view, `texcraft.toml` for organisations, keys in the Keyboard
Shortcuts dialog that run nothing), with the Live panel, sharing and joining of 0.37.0-beta.1. In
the browser it is at https://beta.texcraft.online.

### What to try, and what is known

- **Please try:** sharing a project and inviting someone; joining from the Projects page with a
  link; editing the same file together; changing someone's access from their row; Follow. And the
  file map while someone else edits.
- **Not yet:** asking to join from the link, New Link, and direct connections between copies.
- **Kept apart, as before:** in the browser the beta keeps its own projects and sign-ins; on the
  desktop the beta's AppImage shares the release's settings.

## 0.37.0-beta.1 (2026-12-11)

The beta of working together live, now on top of 0.36.0: everything in that release, with the
Live panel, sharing and joining of 0.36.0-beta.3. In the browser it is at
https://beta.texcraft.online.

### Working together

- **Share the Project** (File menu) shares it through its repository on GitLab or GitHub, making
  one when needed; invite people as Can edit or Can view, and send them the link.
- **The Live panel**: Online or Offline with Go Online, Copy Link and Email Link; one list of the
  people who may take part and who is here, where they are, and Follow; + Invite.
- **Join a project** from the Projects page, under Work with others, by pasting the link you were
  sent.
- **Your name**, in Settings › General, is the one name for comments and live sessions.

### What to try, and what is known

- **Please try:** sharing a project and inviting someone; joining from the Projects page with a
  link; editing the same file together; changing someone's access from their row; Follow.
- **Not yet:** asking to join from the link, New Link, and direct connections between copies.
- **Kept apart, as before:** in the browser the beta keeps its own projects and sign-ins; on the
  desktop the beta's AppImage shares the release's settings.
## 0.36.8 (2026-12-15)

Git sync says what it sends and follows git used outside TeXCraft; one place for comments, the margin; folders can be renamed; the PDF holds still and keeps the keyboard.

### Git and Sync

- **A version holds only what git was told to track** (#179). In a repository TeXCraft did not make, a file found in the folder that git does not track stays out of every version until you add it with git; a file you make in TeXCraft is added to git when first saved. `.gitignore` is always respected, and the version's message names only what it holds.
- **Sync's counts and banner follow git used outside TeXCraft** (#177): after a `git pull` in a terminal, "changes to send", History's arrows and the "Every conflict is settled" banner update within seconds.
- **Hovering Sync says what it would send** (#178): the changes, the versions to receive, and the files git does not track (never sent). Agents get it from `project.sync_summary`.

### Comments and files

- **One place for comments: the margin beside the text** (#175). The Review button (Ctrl/Cmd+J) shows or hides it, also beside a file with no comments yet; its "…" menu has Comments in All Files, and Accept All, Reject All and Show suggestions in the PDF while there are suggestions. The left Review panel is used only when the editor is too narrow for a margin. The "Show comments beside the text" setting is gone.
- **Rename Folder…** in a folder's menu in the file tree (#180): the files inside move with it, their tabs and comments following. Paths written in your files (`\input{…}`) are not changed.

### PDF

- **The PDF holds still when its pane is resized** (#176): the page at the top of the view stays there.
- **Show in PDF marks one box around the line** (#171), not each piece of it.
- **The arrows and Page Up/Down keep working** (#183): the arrow keys no longer move the keyboard to the buttons above the pages.

### Fixes

- **A missing image is one message**, the error with its help, not also a warning (#182).
- **No grammar hints on paths in option lists** such as `\begin{refsection}[chapters/03_intro/refs.bib]` (#181).
- **retex 2.10.8**: Arabic justified with kashidas keeps its right-to-left order.

## 0.36.7 (2026-12-14)

Presentations take the whole screen; hovering a command says what it does; comments and line comments from a selection work as they should.

### Fixes

- **A presentation takes the whole screen** (#170): in the desktop app the window goes full screen while presenting, over the desktop's bars and docks, and back as it was afterwards.
- **Add a Comment with the comments margin closed** (#174) now opens the comment beside the selection, without losing the selection or sending the editor back to the top of the file.
- **No "French spaces" hint on an indented line** (#169): that grammar rule, about two spaces after a full stop, is off; TeX reads any run of spaces as one.

### Editing

- **Hovering a command says what it does** (#173), for about 140 common commands, instead of the package's own definition; the project's own commands still show theirs. The descriptions are in English only for now.
- **Toggle Line Comment in the context menu** of a selection (#172), to comment out or bring back whole paragraphs.

## 0.36.6 (2026-12-14)

A fix: a project opened while another was building no longer shows the other project's PDF.

### Fixes

- **The PDF beside a project is that project's.** Opening, creating or importing a project while the previous one was still building let that build finish into the new project: its PDF was shown beside an unrelated source, saved by Save PDF, and made the browser project's thumbnail. The previous project's build is now stopped, and whatever it still produces is ignored.

## 0.36.5 (2026-12-13)

TeXCraft starts on Windows with AMD graphics; Gitea and Forgejo servers beside GitLab and GitHub; the command line builds a single .tex file and can download packages.

### Fixes

- **Windows: no crash on start with AMD graphics** (#166). TeXCraft closed at once on some AMD Radeon drivers, in their OpenGL driver. On Windows it now draws with Direct3D 12 or Vulkan only. The environment variable `WGPU_BACKEND` (`dx12`, `vulkan`, `gl`) still chooses; `WGPU_BACKEND=dx12` works around the crash in 0.36.4.
- **The start page's buttons stay on one row** (#165) with the interface's own typeface, the browser's Import from Your Computer… beside New Project.

### Gitea and Forgejo

- **A Gitea or Forgejo server (1.21 or later) is a third kind of forge** (#155), beside GitLab and GitHub: add it in Settings › Accounts with its OAuth application, then import projects from it, save projects to it (File › Save Project Online), link a project to a repository on it, sync, push and pull, and open pull requests. An organisation lists it in `texcraft.toml` with `service = "gitea"`.
- Known limits: signing out cannot end the sign-in on the server (Gitea has no way to revoke it; TeXCraft says where to remove it); the browser app needs the server's `[cors]` settings to allow its address; a server under a sub-path is not supported; Gitea has no internal repositories.

### Command line

- **`texcraft-cli compile paper.tex`** builds a file as the main document of its folder, the PDF beside it; the help says what FOLDER is (#166).
- **`--missing-packages auto`** downloads TeX Live packages that are not installed; without it nothing is downloaded, and the message names the option.

## 0.36.4 (2026-12-13)

The website at texcraft.online brought up to date; the app is the same as 0.36.3.

### Website

- **A privacy-first online LaTeX editor**: a new section on what stays in your browser, what reaches a server, and running TeXCraft on your own.
- **BibTeX references in the Tabular view**: a new section, with a screenshot, on editing a `.bib` file as a table.
- **New screenshots** of the editor, with the file map.
- **Downloads** link to the GitHub releases page, which has every platform's files.

## 0.36.3 (2026-12-13)

The PDF from the keyboard, one page at a time if you like; Show in PDF finds a chapter's heading; the main document's tab marked; and the Flatpak reads an organisation's `texcraft.toml`.

### PDF preview

- **Pages from the keyboard** (#164): click a page (or reach it with Tab), then Page Down and Page Up go to the next and previous page, or pair of facing pages, or row of the overview; ↑ and ↓ scroll, and ← and → too when the page is wider than the pane.
- **One page at a time** (#163): with Show advanced tools on (Settings › Editor), Page Layout has Continuous Pages. Untick it, and Single Page shows the current page alone, the facing layouts the current pair, whatever the zoom; the keys, the page arrows, the thumbnails, links and Show in PDF put another in its place. The page overview stays continuous.
- **Show in PDF finds a chapter's heading** (retex 2.10.7): an outline entry, Show in PDF or Ctrl+click on a `\chapter` line went to the page before and marked its frame, rule and running head; it now goes to the heading.

### Editor

- **The main document's tab has a star** after its name; screen readers hear "Main document".

### Running TeXCraft for an organisation

- **The Flatpak reads `/etc/texcraft/texcraft.toml`** (#154), from the host, read-only.
- **The user guide has a Hosting TeXCraft page**, and every download link now goes to the GitHub releases page, which has every platform's files.

### Known limits

- Gitea and Forgejo are not supported yet (#155).

## 0.36.2 (2026-12-13)

A map of the file beside the source, comments beside the formatted view, and TeXCraft for organisations: a site chooses its forges, its TeX Live mirror and whether Overleaf is offered.

### Editor

- **The file map** (#156, #158, #159): at the source's right edge, the whole file drawn small, with a band over the part in view and marks for errors, warnings and notes (each its own shape), find matches, the caret's line, the selection and comments. Click it to bring that place to the middle of the editor: the line flashes, the caret stays where it was, and the map stays still while the band comes under the pointer. Drag the band, or turn the wheel over the map, to scroll. On by default; turn it off with View › Show File Map or Settings › Editor. It hides when the editor is too narrow.
- **Comments beside the formatted view** (#157): the margin of comments shows in Formatted mode too, each card beside its passage, as in the source.
- **Keys pressed in the Keyboard Shortcuts dialog run nothing** (#160): trying a new shortcut no longer also runs the command already bound to it, behind the dialog.
- With reduced motion, the flash of a line (Go to Line, a jump from the PDF, the file map) holds still and goes at once instead of fading.

### Running TeXCraft for an organisation

- **`texcraft.toml`** (#154): a university or a research institution that hosts TeXCraft, or installs it on its computers, chooses in one file which forges it offers (its own GitLab or GitHub Enterprise servers, ready to sign in to, and whether gitlab.com, github.com or servers people add are offered at all), its own TeX Live mirror for the browser app, its own applications on gitlab.com and github.com, and whether Overleaf is offered. TeXCraft then offers only those, everywhere, and reaches no other. See [HOSTING_TEXCRAFT.md](HOSTING_TEXCRAFT.md).

### Translations

- The strings every Crafting App shares (Cancel, Save, the colours…) now come from craft-i18n's shared catalog; they read the same.

### Known limits

- The Flatpak does not see `/etc/texcraft/`: use the AppImage, or the settings folder inside the Flatpak's.
- Gitea and Forgejo are not supported yet (#155).
- A comment on a figure or a display formula in Formatted mode has its card stacked under the one before, not beside it.

## 0.36.1 (2026-12-12)

Several documents in one project, an easier start page, spelling suggestions in the browser, and retex 2.10.6.

### Building

- **The document shown is the one built** (#151), as in Overleaf: while a `.tex` file with its own `\documentclass` is shown, such as a poster beside a paper, it is built and its PDF shown; any other file builds the main document again. The main document you chose stays marked in the file tree. Save PDF As… waits until the document shown is built, so one document's PDF is never saved as another's.
- **Open Settings beside the search folder offered** (#152): when a build cannot find a file the project keeps in another folder, the build log's message offers that folder and, when it is not the right one, Settings' search folders.
- **retex 2.10.6**: `\mathrm` and `\DeclareMathOperator` form ligatures, OpenType math kerns as in LuaTeX, hyperref's links split across lines have their width, a font family named gives its regular weight, and each tcolorbox listing highlighted by minted shows its own code (after Delete Build Files, for a document whose listings all showed the last one).

### Start page

- **Open Folder… beside New Project** (#150), and beside Try an Example before your first project. In the browser it is **Import from Your Computer…**: a folder or a zip file of a project.

### Spelling

- **Spelling in the browser knows today's English and offers spellings** (#153): the browser build and the desktop packages now carry SCOWL's American, British, Canadian and Australian dictionaries. Before, the browser checked against an old word list: "robotics" was misspelled, with nothing to offer.

### Known limits

- Nothing says yet, beside the PDF, that it shows a document other than the main one; the file shown is the one built.

## 0.36.0 (2026-12-11)

More of the document reads and edits as text in Formatted mode, tools for long-time LaTeX users behind Show advanced tools, facing pages in the PDF, and a new home: texcraft.online.

### Formatted mode

- **Footnotes, margin notes and endnotes are edited in place** (#119): a double-click on the marker, or Enter, opens the note under its paragraph as text, with its styles shown. Done or Escape goes back after the marker; Edit as LaTeX still opens its source.
- **Hide Commands** (#117): the eye button at the end of the toolbar, or View › Hide Commands, shows commands the view does not know as the text of their arguments, their source in a tooltip, and hides those that typeset no text (`\setmainfont`, `\setlength`…). Package commands that typeset their text as it is (`\textcolor`, `\fbox`, `\enquote`, `\uline`, `\foreignlanguage`…) always show it, and a command the document defines simply (`\newcommand{\Author}[2]{#1 \textsc{#2}}`) reads as its definition sets it.
- **Active characters** (#118): a character the document defines, with `\newunicodechar`, `\DeclareUnicodeCharacter` or an active `\def`, shows what it typesets, such as a no-break space.
- **Commented passages are tinted** in their author's colour (#135), and the caret moving into one shows its comment, as in the source.
- **Figures move by dragging** their card between blocks (#149), or with Move Figure Up and Down in the image's menu (Shift+F10). Escape cancels a drag; one undo puts a figure back.
- **Insert a Figure shows thumbnails** of the project's images (#148), and **Add an Image from Your Computer…** copies one into the project and inserts it.

### Tools for long-time LaTeX users

Settings › Editor › Show advanced tools adds them to the menus; every one is also in All Commands.

- **Reflow Paragraph** (Alt+Q) rewraps the caret's paragraph, or the selected lines, to Settings › Editor › Reflow width without changing the PDF (#123). In Vim mode, `gq` and `gw` with any motion, text object, count or Visual selection.
- **Indentation follows the file** (#122): its tabs, or the number of spaces it indents by; Settings › Editor › Indentation can set a tab or a number of spaces instead. Tab, Shift+Tab, Vim's `>` and `<`, and the new Indent Lines and Unindent Lines use it.
- **Insert › Environments** wraps the selection in, or inserts, an alignment, a quotation, a figure or table environment, verse, tabular or verbatim (#127). Format › Description List sits after Bulleted and Numbered List.
- **Customize Toolbar…** (a right click on the toolbar, or View) chooses the source's and Formatted mode's toolbar buttons from every command (#128).
- **Search › Only Open Files** searches and replaces in the files open in tabs (#125).

### The PDF

- **Facing pages** (#131): Page Layout offers Single Page, Facing Pages as in a printed book (the first page alone on the right), Facing Pages with even pages on the right, and Page Overview, the old Two Pages.

### And also

- **The project's top folder can be a search folder** (#133), for a document in a subfolder that uses a class kept at the top.
- **A reference's row has a menu** in a `.bib` file's Tabular view (#145): Show in Source, Copy Citation, Duplicate, Delete Reference.
- **Word Count** fits its rows in a narrow window and counts characters, with and without spaces (#146).
- **Breadcrumbs** line up with the file's name (#147).
- **The project's title** no longer covers the menus in a narrow window.
- **texcraft.online**: the website and guide are at https://texcraft.online, the app at https://app.texcraft.online, the beta at https://beta.texcraft.online, and TeX packages come from texlive.texcraft.online. The old address keeps the 0.35.2 app at `/edit/`, so projects kept in the browser there can be downloaded and opened at the new address.

### Known limits

- Projects kept in the browser stay at the address they were made at: download them from the old address's `/edit/` and open them in the new app.
- Figures inside other environments, or on slides, do not move by dragging yet.
- Hide Commands shows a command the document defines with a complex body as its name, as before.

## 0.36.0-beta.3 (2026-12-10)

The third beta of working together live: the Live panel redesigned (GitHub #116), and joining a
project easy to find. In the browser it is at https://severin-lemaignan.gitlab.io/texcraft/beta/.
It also has the fixes of the next release (#111 to #115).

### Working together

- **The Live panel, redesigned** (#116):
  - A status card on top says Online (and how many are here) or Offline, with **Go Online**, and
    holds **Copy Link** and **Email Link**. A lost connection says Reconnecting…, with **Try Now**.
  - **One list of people**: who may take part and who is here, together. Each row says where the
    person is (file and line) or that they are not here, with **Follow**. A row's ⋯ menu changes
    their access (Can edit, Can view) or removes them.
  - **+ Invite** opens a small card: the user name (people you worked with before are suggested),
    Can edit or Can view, and Add. Once added, the card offers the link to send them.
  - Sync Now, Go Offline, your name and the project's page on its forge are in the panel's ⋯
    menu.
- **Join a project** (#116): on the Projects page, under Work with others, paste the link you were
  sent and choose Join; pasting a link anywhere on the page joins too. In the Live panel of a
  project not shared yet, Join a project comes first.
- **Your name is set in Settings** only. Without one, the Live panel says so with **Open
  Settings**, and sharing waits.

### Also

- **Search folders** (#111): a project's own packages and classes in a folder of it (`style/`)
  are found once the folder is one of its search folders, kept in the project's `latexmkrc`
  (Settings › Building, or **Add style/ to Search Folders** in the build log). Now on the desktop
  too.
- **Documents that choose pdfLaTeX build again** (#112), and a build that fails without a message
  says which step failed.
- **The .bib editor's tools are in its toolbar** (#113), in Source as in Tabular, with the search
  in Tabular.
- **The slide overview in the source view** (#114): the button is there in both views, and a slide
  chosen opens in the view you came from.
- **Stale build files** (#115): when a build's errors are in its own files (an `.aux` left by an
  earlier build), the build log offers **Delete Build Files and Compile**. In the browser, Delete
  Build Files now works.
- retex 2.10.4.

### What to try, and what is known

- **Please try:** joining from the Projects page with a link; inviting someone and sending the
  link from the card; changing someone's access from their row; Follow.
- **Not yet:** asking to join from the link, New Link, and direct connections between copies.
- **Kept apart, as before:** in the browser the beta keeps its own projects and sign-ins; on the
  desktop the beta's AppImage shares the release's settings.


## 0.36.0-beta.2 (2026-12-09)

The second beta of working together live, reworked from the first testers' reports (GitHub #106 to
#110). In the browser it is at https://severin-lemaignan.gitlab.io/texcraft/beta/. It also has
everything in 0.35.1, and the Overleaf import of the next release (#105).

### Working together

- **One GitLab sign-in** (#106) asks once to read and write. Sharing a project or committing no
  longer asks a second time. A sign-in made by beta.1 or an earlier version can only read; the
  first commit offers **Sign In Again**, once.
- **Back where you were after GitLab's sign-in** (#106). In the browser, signing in sends the page
  to GitLab. On the way back, the project, the Live panel and the dialog you were in (Save to
  GitLab and Share, Commit, Import a Project, Settings) reopen with what you had typed. Edits not
  yet saved are not kept: the browser still warns before leaving.
- **The Live panel, simpler** (#109):
  - The project's link comes first: **Copy Link**, and **Send by Email**.
  - A live project goes online by itself. Go Offline stays off until you choose Go Online.
  - "Saved automatically, last at…" with a small **Sync Now** replaces the two save buttons.
  - The people on the project, and Invite. People you invited before are offered as you type.
  - Much less text.
- **One name** (#108) for comments and live sessions, in **Settings › General** (the Review tab is
  gone). Sharing waits until there is a name, and says so beside the Share button (#107).
- **Inviting a user name the forge does not know** (#110) says "No user … on GitLab." beside the
  field.

### Also

- **Import from Overleaf** asks for an Overleaf git token first, with how to make one, then the
  project (#105). The token is checked on the project, where Overleaf can check it.
- retex 2.10.3.

### What to try, and what is known

- **Please try:**
  - signing in to GitLab in the browser from Share the Project, and coming back to the dialog;
  - inviting someone, then Copy Link and Send by Email;
  - a live project going online when opened, with someone else in it.
- **Not yet:** asking to join from the link, New Link, and direct connections between copies, as
  in beta.1.
- **Removed:** joining a live project from a nearby computer through the Live panel. Sessions on a
  local network remain, under On a Local Network.
- **Kept apart, as in beta.1:** in the browser the beta keeps its own projects and sign-ins; on the
  desktop the beta's AppImage shares the release's settings.


## 0.36.0-beta.1 (2026-12-08)

The first beta of TeXCraft: working on a project together, live. A beta is for trying what comes
next before it reaches everyone. In the browser it is at
https://severin-lemaignan.gitlab.io/texcraft/beta/; the release stays at /edit/. The Beta badge
beside TeXCraft's mark, and Help › Report a Problem…, open a new issue with the version filled in.

### Working together

- **File › Share the Project…** shares the open project:
  - A project already on GitLab or GitHub is shared at once.
  - A project on neither is offered **Save to GitLab and Share** or **Save to GitHub and Share**.
    That makes a private repository, saves the project to it and shares it. Everyone who works on
    the project needs an account on that forge.
- **The Live panel:**
  - It lists the project's people. Invite someone by their forge user name as **Can Edit** or
    **Can View** (they watch and edit nothing). Removing someone takes their access away on the
    forge.
  - It copies the project's link. Opening the link opens the project and joins it, in the browser
    as on the desktop. Without a sign-in, the link opens Import a Project at the right forge, and
    the project opens once you have signed in.
- **Editing together:** everyone's typing reaches the others as it happens, and nothing typed at
  once is lost. Each person's caret and selection show in their colour with their name. The top
  bar has a badge per person (click it to follow them), and the Live panel has a chat.
- **Go Online:** sessions meet over the internet through public relays, encrypted, with no server
  of ours. This works between desktop apps, browsers, or both.
- **Working apart:** with nobody else online, the project's repository is the meeting place. Each
  copy saves its work there at checkpoints (after a pause in typing, at most every 15 minutes
  while typing, on leaving), and work done apart merges with nothing lost. Commits pushed with
  plain git are merged in too.
- **Agents** have the same through the `live.*` and `session.*` commands.

### Also

- **Signing in to GitHub** asks for one classic token with the `repo` scope. It covers every
  project, yours and those you are added to, and the dialog says how to make it.

### What to try, and what is known

- **Please try:**
  - sharing a project and inviting someone;
  - opening the link in a browser and in the desktop app;
  - typing together;
  - one person working offline, then both meeting again.
- **Not yet:**
  - Someone with the link who is not on the project cannot ask to join. They send their user name
    to whoever sent the link.
  - New Link, to stop old links from working.
  - Direct connections between copies: everything goes through the relays.
- **Tried only in tests:** a browser and a desktop app in one session.
- **The beta is kept apart:**
  - In the browser, the beta keeps its own projects and sign-ins, separate from the release's.
    Sign in again there.
  - On the desktop, the beta's AppImage shares the release's settings.
  - The Flatpak bundle replaces an installed release.
## 0.35.2 (2026-12-10)

The editor's tools match Overleaf's (docs/ui-parity.md), with tab management, search folders and build fixes.

### The editor's tools, as in Overleaf

- **New menus.** A Format menu has the text styles, lists, indentation and paragraph styles (#139). A View menu has the layouts, focus mode, the side panel, comments, the build log, text sizes, presentation, PDF pages and zoom, and the theme; switches show a check while on (#144). Comment moved to Insert (#140).
- **File › Word Count…** (#141) counts the document's words through the files it includes: in the text, in headings, and in captions and footnotes, with its headings, floats and formulas. With text selected, the selection's counts come first.
- **The toolbar:**
  - Undo and Redo, greyed out when there is nothing to undo or redo (#121).
  - Headings from Body Text to Subparagraph (#129).
  - A Symbols button (#136).
  - Add Comment (#137).
  - The Table button opens a grid to choose the table's rows and columns (#138).
- **Breadcrumbs** above the source show the headings the caret is under; click one to go to a heading beside it (#142).
- **Formula preview:** with the caret in a formula in the source, it shows typeset above the caret (#143). The browser version does not typeset formulas yet.
- **Overleaf's shortcuts** (#134). Focus mode is now Ctrl+Shift+M, and Inline Formula is Ctrl+Alt+E (Ctrl+Shift+Enter still works). Ctrl+Shift+K deletes the line. Ctrl+U and Ctrl+Shift+U change the case of the selection. Ctrl+D stays the key for another caret.
- **Settings › Editor › Show advanced tools** keeps the menus to an editor's usual tools, and adds the rest when on: Title and Sentence Case, Part heading, Small Caps, Slanted, Superscript and Subscript (#124, #126). Every command stays in All Commands, with its shortcut.

### Tabs

- **Close Other Tabs, Close Tabs to the Right, Close All Tabs, Reopen Closed Tab** (Ctrl+Shift+T) from a tab's right-click menu and the File menu (#120). A middle click closes a tab, and the mouse wheel over the tabs shows the one before or after (#130, #132).

### Building

- **Search folders** (#111): a project's own packages and classes in one of its folders, such as `style/`, are found once the folder is added in Settings › Building › Search folders. The setting is kept in the project's `latexmkrc`, as latexmk and Overleaf read it.
- **Documents that choose pdfLaTeX build again** (#112). retex 2.10.4.
- **A stale `.aux` no longer leaves a project stuck** with a hundred errors (#115).

### And also

- **Import from Overleaf** starts with Overleaf's token, explained step by step (#105).
- **A `.bib` file's tools** are in its toolbar, in both its views (#113).
- **The slide overview** opens from the source view too, and goes back there (#114).

### Known limits

- Word Count does not count a word written with an accent command (`caf\'e`); a word typed with its accent is counted. A word split by markup (`\textbf{im}portant`) counts as two.
- Insert › Table makes a 2 × 2 table; the toolbar's grid chooses the size.

## 0.35.1 (2026-12-08)

The Tabular view of `.bib` files reworked from the first feedback (GitHub #100, #101, #102–#104).

### Bibliographies

- **The Source view colours a `.bib` file as BibTeX** (#100): entry types, keys, field names,
  values and the text between entries each in their colour, and the LaTeX in a value
  (`{\sc Jigsaw}`, `{\"o}`) coloured as LaTeX. A half-typed entry keeps its colours, and an
  unclosed brace colours no further than the next entry.
- **The Tabular view's form is below the table** (#102), at the pane's full width, with a divider
  between them. The selected row stays in view when the table gets shorter. The buttons for the
  whole reference (Show in Source, Copy Citation, Duplicate, Delete Reference) are at the top of
  the form.
- **The form reads more easily** (#103):
  - Its text boxes stand out from its background.
  - The Type and Add a Field pickers look like buttons.
  - In a wide pane, the labels form a column beside their boxes.
  - The fields the type needs are under "Needed fields", the others under "Other fields". A needed
    field that is missing says so in its empty box.
- **The type picker lists the common types first** (#104): Article, In Proceedings, Book, In
  Collection, PhD Thesis, Master's Thesis, Report, Misc, Online (biblatex) and Unpublished, then the
  others by name. Two types with the same name say which is which.

### Problems in the text

- **A click on a problem's marker in the gutter opens its line's problems** (#101). The popup is
  the one Quick Fix opens, listing every problem on the line, errors first, then warnings, then
  hints, each with its fixes. Each marker is a button for the keyboard and screen readers.
- **A right-click on a problem** no longer opens its popup over the context menu.
- **retex 2.10.2:** the hint that hyperref is loaded too early underlines the package's whole name,
  and has a quick fix that moves `\usepackage{hyperref}` after the packages that must come first.

### Also

- **Signing in to GitHub with a token** asks for one classic token with the `repo` scope, made once
  for every project, and says how to make it.
- **Help › Report a Problem…** opens a new issue with the version and system filled in.
- **Updates** read GitLab's list of releases, ready for the beta channel. A release copy is only
  ever offered releases.

### Known limits

- The Tabular form's background and its text boxes differ only slightly in the light theme.
- In a narrow pane, the Tabular view's summary ("12 references · 4 cited") can overlap the search
  box.

## 0.35.0 (2026-12-07)

A first look at bibliographies: a `.bib` file can be read and edited as a table (GitHub #98).

### A Tabular view of .bib files

- The toolbar's switch reads Source and Tabular for a `.bib` file. Tabular shows its references
  as a table: key, authors, title, year, type, and how many times the project cites each. Click
  a column's header to sort by it; the search keeps the references whose key, authors, title,
  type or year contain what you type, with accents and TeX commands read as letters
  (`G{\"o}del` is found as "Gödel"). Keys the project cites that no `.bib` file has end the
  table, each opening its first citation.
- The selected reference is a form beside the table: its type, its key, the fields its type needs
  (marked) and its other fields, each as written with how it reads under it; authors one per
  line. A change is written when you leave the box (Enter, Tab or a click elsewhere); Escape
  drops it. A new key also changes the citations of the old one in the project's `.tex` files
  and the cross-references in its `.bib` files. Add a Field and each field's remove button,
  New Reference, Duplicate, Delete Reference, and BibTeX pasted into the table (Ctrl+V) add
  and remove references. Undo and Redo work in the table.
- Each change touches only the characters it needs, and new fields and entries are laid out as
  the file's own. An entry that cannot be read to its end is marked with the reason and not
  edited.
- **Tools › Regenerate Keys…** gives references keys made from a pattern, such as
  `{author:lower}{year}{word:lower}` (`lamport1978time`). The parts are `{author}`, `{authors}`,
  `{initials}`, `{year}`, `{yy}`, `{word}`, `{words2}`, `{words3}` and `{type}`, each with
  `:lower`, `:upper` or `:title`. The dialog lists each old and new key with the citations it
  changes, and a box to keep any of them; with a reference selected, it can change that one
  alone. Keys and their citations are renamed together. The pattern is remembered, and new
  references take their keys from it.
- **Tools › Add from DOI or arXiv…** (also in New Reference's menu) takes DOIs, arXiv
  identifiers or links to either, several at once, looks them up at doi.org, Crossref or
  arXiv, and shows each reference with its key before Add writes it. A reference the file
  already has is named, with Show It, instead of being added twice. Only the identifiers are
  sent.
- Agents have the same through the `bib.*` commands: `bib.entries`, `bib.set_field`,
  `bib.set_type`, `bib.rename`, `bib.add`, `bib.duplicate`, `bib.remove`, `bib.paste`,
  `bib.regenerate_keys`, `bib.fetch`, `bib.fetched` and `bib.add_from`.

### Fixes

- Exporting (to PowerPoint or another format) works again on the desktop: it failed with
  retex's message that the process's TeX Live was already chosen (GitHub #99).

### Known limits

- Find Duplicates, Remove Uncited References, Sort the File, a list of the file's problems and
  Cite in the Document are still to come.
- A looked-up reference is shown as one line (key, type, title, authors, year) before it is
  added, not in the full form.
- In the browser, arXiv or doi.org may not answer a web page; the lookup then says it works in
  the desktop app.
- After Regenerate Keys or a renamed key, Undo takes back the change of each file separately,
  and citations outside the project keep the old keys.
- The lookups were tested against a stand-in for the three services, not yet against the real
  ones by hand.

## 0.34.2 (2026-12-06)

Fixes and tidying from a first round of use of 0.34.

### Editing

- In the formatted view, a right-click opens the text's menu again: it opened and closed at once
  (GitHub #91). The menu also has Bold and Italic now, and on a grammar problem its message,
  its replacements, Ignore and Turn Off This Rule, as the source's menu has.
- Manage Snippets no longer grows taller and taller once open until nothing can be seen
  (GitHub #92).

### Panels

- The symbol palette has its own Close (×) in its title row (GitHub #93).
- The Review panel has a "Show comments beside the text" switch: once hidden, the comments in
  the margin could only come back from All Commands (GitHub #94).
- The outline folds or unfolds every section with one button, as the file list does, instead of
  a menu with two entries (GitHub #95).
- The History panel no longer has an Unlink… button. Unlink from the Repository… stays in All
  Commands, and its question now says what it does: the project's git remote is removed, as
  `git remote remove` does, and neither the project nor the repository changes (GitHub #96).

### Settings

- Settings › Editor is grouped under Typing, Spelling and Grammar, the font sample sits under
  the font size it shows, and the kinds of grammar rules no longer each repeat the same
  explanation (GitHub #97).

### Known limits

- These changes were tested in the test suite, not yet by hand on every system; the macOS
  title bar layout from 0.34.1 is still untried on a Mac.

## 0.34.1 (2026-12-06)

(0.34.0 was not released: its Windows and macOS builds failed. This is that release, with them
fixed.)

### Snippets

- Your own pieces of LaTeX, kept with your preferences for every project (GitHub #83, #85).
  A snippet can say where the selection goes, where the caret ends, and have numbered fields
  with defaults and the clipboard's text. Insert one from Insert › My Snippets, from a shortcut
  you give it, or by typing its abbreviation and picking it in the completion list; in the
  source, Tab and Shift+Tab step through its fields. Insert › My Snippets › Manage Snippets…
  makes, edits, reorders and deletes them, and New Snippet from Selection… makes one from the
  selected text. Import and export, and the command palette's entries, will come later.

### Editing

- Ctrl+H opens Replace on Windows and Linux; on a Mac it stays ⌥⌘F (GitHub #89).
- Edit › Line Comments: Comment Out Lines, Uncomment Lines and Toggle Line Comment (Ctrl+/,
  ⌘/ on a Mac) (GitHub #87).
- Edit › Replace in Project (Ctrl+Shift+H) opens Search with Replace shown. Untick a file or a
  match to leave it as it is; Replace All replaces only the ticked ones (GitHub #88).
- In the formatted view, margin notes and endnotes show as small markers, as footnotes do, and
  open in the in-place editor (GitHub #79).
- Switching between Source and Formatted keeps the passage you were reading in view
  (GitHub #77).

### Files

- A folder's menu in the file tree has Delete Folder…, which asks first and says how many files
  go with it (GitHub #82).
- A project with a long file tree starts with its folders folded, except the one holding the open
  file; the Files header has Collapse All Folders and Expand All Folders (GitHub #80, #81).

### Window

- Who draws the title bar now follows the rule shared by the Craft apps: TeXCraft's own top bar
  with its buttons in the order and on the side your desktop uses (GNOME, KDE), the system's
  frame on tiling desktops, and `TEXCRAFT_TITLEBAR=app` or `=system` to choose. The macOS
  layout, under the window's own buttons, is untried.
- The window opens at the size and place it was left, maximized if it was. On Wayland, which
  does not tell windows where they are, only its size and maximized state come back.
- Settings › Appearance › Theme › System now follows the desktop's light or dark setting on
  Linux, also as it changes.

### Fixes

- `\include` of a file in a subfolder builds in the window, as it did with the command line
  (GitHub #78; retex 2.9.3).
- Saving a project, exports and TeXCraft's own files can no longer leave a half-written file
  after a crash or a full disk.
- In the browser, Download PDF and exports no longer risk being cancelled by the browser.

## 0.33.0 (2026-12-04)

### Presentations

- The PDF of a presentation has Play (from the first slide, Shift+F5) and Play from Here (from the
  slide in view, F5) in its toolbar (GitHub #70). Presenter view on a second monitor will come
  later (GitHub #76).
- The PDF shows each slide once, at its last step, with a "3 steps" badge that unfolds its steps
  in place. Previous and Next Page skip folded steps, and presenting still plays every step
  (GitHub #71). Steps are not folded when the slides are in other files (`\input`).
- A slide set in a group with its own settings
  (`{\setbeamertemplate{background}{…} \begin{frame}…\end{frame}}`) is now a slide card like the
  others. Its settings are folded under its handle (GitHub #72).
- The slide overview has an eye on each tile that hides a slide, or shows it again, in one click.
  A hidden slide is crossed with faint stripes (GitHub #74).
- The slide overview zooms with the text: Ctrl with the wheel, or the text size commands
  (GitHub #75).

### Git

- On the desktop, a project whose remote is an SSH address is pulled and pushed with git's own
  command line, using your SSH keys and agent, and no token is asked for. For an HTTPS remote, the
  credentials git already keeps are used before a token is asked for (GitHub #73). This needs git
  installed. Clone and Link to a Repository still go over HTTPS.

### Fixes

- Slides after a code sample showing `\end{document}` were lost. Some markup between slides also
  lost slides or added false ones: a definition holding `\begin{frame}`, a group of settings around
  several slides, and a slide turned off by `\iffalse`. All slides are now kept (GitHub #67).
- In the Formatted view, a space typed right after a command's argument (`\code{lualatex}|and`)
  now shows: it goes after the brace instead of inside it (GitHub #68).
- A build that makes pages without end (beamer looping on a typo) is stopped, with an error that
  says where and why, instead of filling the memory (GitHub #69). Browser builds are not watched
  yet.

## 0.32.1 (2026-12-02)

### Fixes

- A main file with spaces in its name (`Robots with personality.tex`) failed at once with "file
  `Robots` not found", on the desktop and in the browser. It builds now (retex 2.9.1)
  (GitHub #64).
- Slides: Insert › Table, Insert › Figure and a dropped image land inside the slide, where the
  caret is or under the pointer, instead of after the slide (GitHub #65).

### Slides

- An eye at the top right of each slide in the Formatted view hides it, and shows it again
  (GitLab #61).
- In the Formatted view of a presentation, a click on a page of the PDF shows its slide, and the
  PDF follows when the caret moves to another slide (GitHub #66).

## 0.32.0 (2026-11-30)

### A website

- TeXCraft has a website at <https://texcraft-893d51.gitlab.io/>, which says what it does today,
  with screenshots and the downloads. The browser editor moves to
  <https://texcraft-893d51.gitlab.io/edit/>, and the user guide stays at `/guide/`. Projects, sign-ins
  and the TeX files kept by the browser are unaffected (same site).

### Pre-flight checks

- **File › Pre-flight Checks…** (also at the end of the Export menu, and from the checks' count in
  the status bar) lists every check of the last print or accessible build, not only its problems:
  for a PDF/X, the standard's rules and the print checks (image resolution, total ink, small text,
  overprint, thin lines, safety margin and bleed, bitmap fonts…); for PDF/UA, the accessibility
  checks. They are grouped by category with their counts; each check is marked passed, note,
  warning, failed or not checked (with the reason), by shape as well as colour, and each problem
  links to its line in the source and its place in the PDF. Run Checks builds the output again.
  The list comes from retex itself (retex 2.9.0), on the desktop and in the browser.

### Slides

- **The slide overview** (Ctrl+Alt+O, the grid button in the Formatted toolbar): every slide as a
  small page, from the last build when it is current, with the sections between them. Drag a slide
  or press Alt+arrow to move it, Enter to open it (GitLab #59).
- **Hide Slide / Show Slide**, in the slide's menu and Insert › Slides: the slide is left out of
  the PDF (`\begin{frame}<0>`) and its card is marked Hidden (GitLab #61).
- A new slide's content can be typed in the Formatted view, not only its title (GitLab #58).
- Figures on a slide are drawn at their real width with their caption, and Edit Figure is a small
  button over the picture (GitLab #57). "Longer than the slide" now follows an estimate of how
  beamer sets the frame: the built-in decks no longer show it on slides that fit.
- Adding or moving a slide, and editing a figure or table, start the automatic build like typing
  does (GitLab #60).

### The start page

- On a wide screen, your projects are on the left and starting a new project on the right, with
  the templates no longer cut off at the bottom (GitHub #62).
- Projects can be searched (Ctrl+F or `/`), ordered by recent change or by name, and shown as
  cards or as a list that shows where each project is and when it changed; the list is the default
  beyond 12 projects. The desktop now remembers up to 200 projects (GitHub #63).

### Smaller changes

- The PDF's Page Layout menu: One Page is one page across at any zoom, also in a wide window
  (GitLab #62); Page Thumbnails is a tick box (GitLab #63).
- Settings: a setting's explanation no longer hides under a wide control; History's Restore button
  wraps instead of being cut off.
- Screen readers: content behind a dialog is no longer reachable, list rows and template cards say
  "selected" without "not checked", and decorative icons are hidden.
- retex 2.9.0.

### Known limits

- Several slides cannot be selected at once in the slide overview yet.

## 0.31.0 (2026-11-29)

### Presentations

- **Slides in the Formatted view** are cards of the same size, at the presentation's proportions
  (beamer's `aspectratio`, 4:3 without it, as beamer). A slide longer than the page grows rather
  than cutting its text, with a dashed line where the slide would end and "Longer than the slide".
- **New Slide** under a slide (when you point at it or the caret is in it) and after the last one,
  the caret in the new slide's title.
- **Reorder slides** by dragging their "SLIDE n" handle, also past a section heading, or with
  Alt+Up and Alt+Down (also in the slide's menu and Insert › Slides). Each move can be undone.
  Agents get `slide.list`, `slide.insert` and `slide.move`.
- **minted works**: code is highlighted by TeXCraft's engine itself, with no Python and no program
  started (retex 2.8.0).

### Templates

- The New Project gallery has three tabs: Article templates, Presentation templates and Other
  documents. Each card shows the template's pages and its title only; what it is for, who it is
  from and its licence are shown once you choose it. A presentation's card shows its title slide
  and a slide from inside, one under the other.
- Five new presentation templates of our own, all 16:9: Minimal, Dark slides for a talk,
  Academic, Bold, and Slides with code (with minted).

### The browser: no TeX tree of its own, pdfLaTeX that works

- The browser version no longer carries its own copy of TeX files: like retex's own page, it
  downloads the TeX Live packages a document needs from the package server and keeps them in the
  browser for later visits, even across updates of TeXCraft. pdfLaTeX documents now build in the
  browser.
- The engine prepares itself in two steps while you look around: when the page opens, the format
  your project needs and the packages of a usual article (a first visit downloads about 21 MB and
  is ready after about 20 seconds; a later visit restores them and downloads nothing); then, once
  the editor has been idle for 10 seconds, the other format. A build you ask for meanwhile never
  waits for that second step. The status bar says what it is doing.
- In the browser, a shortcut such as Ctrl+B or Ctrl+D runs TeXCraft's command only, no longer the
  browser's own as well (bookmarks). Shortcuts the browser keeps for itself (Ctrl+T, Ctrl+W,
  Ctrl+N) cannot be taken by a page.

### The Formatted view

- Ctrl+click (⌘+click on a Mac) on a word shows its place in the PDF, as in the Source view, and
  Show in PDF uses the Formatted view's caret (also in its context menu).
- Fixes found by its random-edit testing: Backspace on an item nested in an empty one left an
  empty item; a frame title whose brace is not closed showed nothing; an empty line after a frame
  or list without `\end`, or before a frame's first block, sent typed text to the wrong place; the
  caret after cutting a paragraph's first word under a heading.
- Toolbar tooltips are no longer doubled ("Link" above "Link (Ctrl+K)").

### Smaller changes

- The Projects page keeps each thumbnail's proportions (slides were stretched), and a two-line
  project name no longer covers its location.
- The desktop's built-in TeX packages add microtype, titlesec, fancyhdr, enumitem, booktabs,
  fancyvrb, listings, tcolorbox, cleveref, csquotes and biblatex (retex-data 2026.1.0), and a
  pdfLaTeX document in the T1 encoding without `lmodern` keeps its text (retex 2.7.3).

### Known limits

- In the browser, a package outside those prepared ahead still pauses its document's first build
  once while it downloads.
- Slides in included files are not shown as cards yet, and slides cannot be deleted or duplicated
  from their card yet.

## 0.30.0 (2026-11-28)

### AI Chat

- The AI panel is a conversation: your messages and the model's replies, the message box at the
  bottom (Enter sends). With text selected it is about the selection, otherwise about the file or
  the whole project. The changes the model proposes are suggestions to Apply or Dismiss, each one
  undoable. Quick Actions beside Send: Clearer, Shorter, More Formal, Fix Grammar and Spelling,
  Review This Section, Check Grammar.
- A right-click offers Make with AI… (with Text, to write prose at the caret, first) and, on a
  selection, Edit with AI…, which opens the chat with it.
- AI entries were greyed out, without a word, for a kind of request not yet agreed to (a
  connection from before 0.12.1, or another model chosen): it now asks to agree before it sends,
  and an entry that cannot run says why (skadge/texcraft#60).

### The PDF

- A Page Layout menu on the PDF's toolbar, beside the editor and in the PDF's own window: page
  thumbnails, one page or two side by side, kept apart for each place. The current page is framed
  in the accent colour when more than one is in view. The PDF's own window opens with thumbnails
  and two pages, and has the main window's frame and buttons (skadge/texcraft#57, #58, #59).

### Sync

- The button says where it syncs, with the service's mark: "Sync with Overleaf", "Sync with
  GitLab", "Sync with git.example.org". What waits is said beside it ("1 change to send"), and
  "All changes saved" fades a few seconds after the save (skadge/texcraft#61).

## 0.29.0 (2026-11-28)

### Conflicts, passage by passage

- When your version and another's changed the same passage (a Sync with GitLab, GitHub or
  Overleaf, a Pull, a link to a repository, or a file changed outside TeXCraft), the conflict
  view shows each such passage with Yours and Theirs, the words each changed marked, and Keep
  Yours, Take Theirs, Keep Both or Edit for each; F9 and Shift+F9 go between them. Keep All Mine
  and Take All Theirs stay one click away. The file changes only when its last passage is
  settled, as one step to undo, and nothing is sent until then.

### A quicker first build

- The typesetting engine is prepared while the window or the page opens (the LaTeX format, the
  TeX files), and the status bar says so ("Preparing the typesetting engine… building the LaTeX
  format"): the first build then takes the time of the next. In the browser, a first build a few
  seconds after the page opens took 14 to 17 s, and now about 3 s.

## 0.28.0 (2026-11-28)

### Accent colour

- Settings › Appearance › Accent colour: the desktop's (GNOME's and KDE's through the desktop
  portal, Windows', macOS'; followed when it changes), TeXCraft's blue, or one of ten colours of
  ours. Whichever it is, buttons, selections, links and the keyboard's focus keep their contrast
  in the light and dark themes.

### Overleaf

- The Overleaf card takes the project's address as the browser shows it
  (https://www.overleaf.com/project/…), and the git address Overleaf offers to copy, with its
  `git@`, which it refused.

### Formatted view

- A title page shows its subtitle and institute; a letter its sender's address and signature.
- The view no longer moves while formulas are typeset after a document opens, nor when typing
  near the end of a long document.
- The table toolbar keeps the keyboard in the cell, and no longer covers a table at the top of
  the view; Bold in a table cell styles that word only.
- A formula at a line's start, a numbered list in a bulleted one, a proof's ∎, and tables on a
  phone read as they should.

## 0.27.1 (2026-11-28)

### Files changed outside TeXCraft (desktop)

- **A save no longer overwrites a file changed outside TeXCraft.** Every save wrote every file
  of the project, so an edit made meanwhile by another program (an editor, an agent, a git
  command) was lost at the next automatic save, in any file. A save now writes only the files
  TeXCraft changed, and never one that changed outside since TeXCraft last read or wrote it.
- Changes made outside are noticed while the project is open: a file with no unsaved edits is
  reloaded in place, the caret and the lines on screen staying where they were, and Undo still
  undoes only your own edits; with unsaved edits, the two are merged word by word (a version of
  yours is made first); when both changed the same words, a bar above the editor offers Keep Mine,
  Take Theirs or Show Both, and the side not kept stays in a version. Files added or deleted
  outside join or leave the project.

## 0.27.0 (2026-11-28)

### Web

- Sign-ins are remembered in the browser: every tab of TeXCraft sees them, and they last across
  visits (GitLab's renewing itself). Settings › Accounts › Remember sign-ins in this browser, on
  by default; off keeps them in one tab, for a shared computer. A sign-in, a sign-out or a
  disconnection in one tab shows in the others.
- Package downloads in Chrome: the first request after a long build could fail at once in
  Chrome, and the package was then taken as unreachable for ten minutes; it is tried again.

## 0.26.3 (2026-11-28, not published: a test failed under load)

- The desktop prepares the typesetting engine while its window opens (the LaTeX format, the
  built-in packages, the default fonts' data), so the first build is as quick as the next.
- Web: a Print build writes its PDF/X, and the builds after it no longer stop with "the
  typesetting engine stopped" (retex 2.6.2, #56).
- Web: Help › Get the Desktop App, a line at the start page's end, and Import's desktop-only
  pages lead to the desktop app.
- Help › First Steps opens the guide's Getting started page (and shows the hint above the editor
  again); from the start page it seemed to do nothing.

## 0.26.2 (2026-11-28)

- retex 2.6.1: a pdfLaTeX document builds in the browser and from the built-in packages; its
  format has the hyphenation patterns that are installed, and another language's are downloaded
  when a document asks for them.

## 0.26.1 (2026-11-28)

0.26.0's changes, below, with all their packages: 0.26.0's Flatpak job stopped after building, so
its packages were not published (its web editor was).

## 0.26.0 (2026-11-28, web only)

Link a project to a repository that exists, and more of the formatted view.

### Link to a Repository

- File › Link to a Repository… (also in the History panel and All Commands): an existing project
  linked to a repository that already exists, on GitLab, GitHub, your own server, Overleaf or any
  git address. Before anything changes, it says what will happen: an empty repository receives
  the project's history; one with versions of its own is merged with it, and a file both have is
  yours to choose, kept or taken. Never forced; a version is made first. Unlink… removes the link
  and changes neither side. In the browser, GitLab and GitHub.

### Formatted view

- A click on a formula selects it; Enter or a double-click opens its editor.
- Typing over whole list items, Enter over a selection, and a word typed over a selection are
  each one undo step.
- Bold pressed again on the word at the caret no longer merges it with the next word.
- A paragraph break inside a group keeps its closing brace out of a comment; text typed before a
  paragraph's leading comments goes where the text starts.

### Web

- When the engine points to its log, the build log shows the log's end instead of its path.

## 0.25.0 (2026-11-28)

A consistency pass over the whole window (docs/ux-review-2.md).

- Every dialog has one header, with Close at the end of its title's row, and its main action on
  the right of its footer.
- Settings fills the window's height in every section, and says which section is shown to screen
  readers.
- The PDF pane's separate download button is gone: Export › Download PDF and File › Save PDF As…
  do it. Its controls are named as their commands (Fit Width, Build Log).
- The Compile menu ends with Build Settings…, the spelling menu with Spelling Settings…; Ask AI's
  Open Settings opens AI.
- Settings › AI's switches are setting rows like the others.
- Settings › Appearance: Dim the PDF in the dark theme.
- The side panel keeps the width it was given in every section; badges are visible in the dark
  theme; empty panes and panels have one shape.
- The citation, cross-reference and figure pickers fit a phone, with Close.

## 0.24.1 (2026-11-28)

The same TeXCraft as 0.24.0, built by a faster release pipeline: the build caches stay on the
runner, the Flatpak packages the AppImage's binaries instead of building them again, and the
packages build while the checks run.

## 0.24.0 (2026-11-27, AppImage only: its web and Flatpak jobs ran out of time)

A new project can start on GitLab or GitHub.

### New project

- After choosing a template, Where to Keep It: this computer (a folder) or this browser, or
  GitLab, GitHub, or your own server among your connections (Settings › Accounts), your default
  chosen first. On a forge, TeXCraft makes the repository (the name checked as you type, the
  owner, private by default), then the project with the template as its first commit, sent and
  ready to Sync; on the desktop, in a folder of your choice. A taken name is said before
  anything is made; a send that fails keeps the project and offers to try again.
- Add a Connection… right from that step.

### Web

- The browser's TeX tree is built on retex's bundle, with the other packages it had on top.

## 0.23.0 (2026-11-27, web and AppImage only: its Flatpak build was stopped for 0.24.0)

TeX Live's common packages built in, and one place for your accounts.

### Packages built in

- The desktop app carries 64 packages of TeX Live 2026 (retex 2.6's bundle: the article class
  with the AMS packages, graphics, hyperref, babel's English, TikZ, fontspec and unicode-math
  with Latin Modern): common documents typeset with no TeX Live installed and no network. A
  package the bundle lacks is downloaded as Settings › Building › Missing packages says.
- The browser's TeX tree can be built on the same bundle (`cargo xtask tree-site --bundle`).

### Accounts

- Settings › Accounts lists every connection: GitLab and GitHub, your own GitLab and GitHub
  Enterprise servers, Overleaf and other git servers, each with who is signed in, where the
  sign-in is kept, and Sign In Again, Allow Commits, Set as Default, Replace…, Disconnect… and
  Remove Server…. Add a Connection… offers the same cards as Import a Project.
- Import a Project opens on your default connection; Save Project to GitLab or GitHub lists your
  connections, the default first. Sign-ins kept by earlier versions are listed as they are.

## 0.22.0 (2026-11-27, not published: its packages were stopped for 0.23.0)

Missing packages on the desktop asked about once, and more of the formatted view.

### Missing packages on the desktop

- Settings › Building › Missing packages: Download automatically (from TeX Live's own repository
  for the year of your TeX Live), Install them myself (the build says which package and how), or
  Don't download. The first time a package is missing, TeXCraft asks, keeps the answer, and says
  where to change it. Before, the desktop downloaded without asking.
- A build that stopped on a missing package says so in the status bar ("Failed: epigraph is not
  installed"), instead of "Failed with 0 errors".

### Formatted view

- Bold, Italic or Code pressed with nothing selected waits for the text you type, instead of
  leaving an empty `\textbf{}` in the source.
- Slide overlays read in words ("From slide 3"); a letter shows "encl:" and "cc:"; the
  bibliography is headed as the class prints it; the contents' names and `\today` follow the
  document's language.
- Commands defined in the main file work in its included files.
- Up and Down leave a title or heading that wraps; Select All across a slide's subtitle and a
  list, a label inside bold, and more fixed.

### Web

- A page opened before an update says TeXCraft was updated and to reload, instead of failing
  every build; the site keeps the previous version's engine for pages already open.

## 0.21.1 (2026-11-27)

### Fixes

- Web: after the first build, a build could stop with "the typesetting engine stopped:
  JsValue(WebAssembly.Exception)" (seen with slides) until the page was reloaded (#56). Such a
  build is now built again from the start, as a reload did; the engine's own message is kept, to
  find the cause.

## 0.21.0 (2026-11-27)

The formatted view reads slides, theses, reports, letters, CVs and homework as documents, and
many more of its edits are fixed.

### Documents shown as text

- Slides: each frame is a card with its title; lists, columns and blocks are text to edit;
  overlays (`\pause`, `<2->`) are small marks.
- A title page, a bibliography (numbered entries with their keys), a letter's recipient, and
  the table of contents, lists of figures, page breaks and `\today` as named marks.
- A call of the document's own simple commands (`\cventry`, `\exercise`) shows its text to edit,
  styled as the command sets it.
- Lists with options such as `[label=(\alph*)]` are lists, numbered as the label says.

### Editing

- Find and Replace open over the formatted view and search the text it shows, also across bold
  or italic; a replacement keeps the style.
- "LaTeX" and the other logos are deleted whole with one Backspace.
- A heading made from a list item leaves the list first.
- Pressing Bold and going elsewhere no longer leaves an empty `\textbf{}`; typing never lands in
  a `%` comment; a display formula in a heading or caption is refused, with the reason.
- Text being composed with an input method shows at the caret.
- On a phone, Bold, Italic and Code stay on the toolbar.
- Delete Row leaves the caret in a cell, and many more carets stay where the text is.

## 0.20.1 (2026-11-27)

0.20.0's changes, below: 0.20.0's release stopped at a test, so it was not published.

## 0.20.0 (2026-11-27, not published)

The browser downloads the LaTeX packages it lacks, and many fixes to the formatted view.

### Packages in the browser

- A package the browser's TeX tree lacks is downloaded during the build, once, from a copy of
  TeX Live of the tree's year (texlive.skadge.org by default), and kept across visits and
  TeXCraft updates. The status line names the package being downloaded, the build log lists what
  was downloaded, and says why when the server refuses or can't be reached.
- Settings › Building › Package server: TeXCraft's server, another server, or Off.

### Formatted view

Found by a new test that edits real documents at random and checks each step:

- The caret stays on its line after a trailing space, `~`, `^` or `\`, and in tables with a
  caption above and a label below.
- Text typed after a list, a heading's label or a figure's caption goes into it, not after its
  `\end{…}` or `\label` (which turned a figure into source).
- Commands no longer run into the next word (`\itemword`, `\dotsword`), and deleting a styled
  word, a heading's text or whole items leaves no empty `\textbf{}`, `\section{}` or `\item`.
- A paste goes where it lands: a list is no longer pasted into a heading.
- A new table or equation goes where the caret is (not into the preamble, after the document
  or after the list).
- Empty paragraphs, theorems, quotes, titles and captions keep a line to type on.
- Merged cells, a typed no-break space, Shift+Tab on a described item and Backspace on `~`
  behave as they should.

## 0.19.1 (2026-11-27)

0.19.0's Linux packages, a search in Settings, updates from within TeXCraft, and fixes. 0.19.0's
release stopped at its check, so its Linux packages were not published; they are in this one.

### Updates

- TeXCraft looks for a new release once a day (Settings › Appearance › Check for updates; it asks
  gitlab.com and sends nothing about you) and Help › Check for Updates…. The notice in the status
  bar opens What's New. An AppImage updates itself (the download checked against the release's
  checksums, the old file kept until the new one starts); Flatpak updates come through Flatpak;
  on Windows and macOS the new download is offered; the browser offers to reload.

### Settings

- A search across every section, by name and description, in your language or English (#54);
  each section opens at its top (#55).

### Fixes

- After a Sync from the browser, the badge no longer says a change is waiting (#53).
- A PDF page zoomed far is drawn at the largest size the graphics card takes, instead of failing.
- The tip of the day's button is named as the tip's, apart from the button of the same label.

## 0.19.0 (2026-11-26, Linux packages not published)

Merges that see words, a switch for AI, pdfLaTeX when a document needs it, and fixes from the
third round of testing (#43–#52).

### Working with others

- Sync, Pull and the GitLab and GitHub updates merge lines both sides changed word by word: two
  people editing different sentences, or different words, of one paragraph no longer conflict.
- Tokens typed when importing are kept (the system's keychain; the tab in the browser) and used for
  the next import, push, pull and Sync; Settings › Accounts lists them, with Replace… and Forget
  (#51).
- Importing shows a card on the start page with what is happening, and Cancel (#49); the
  repository list says it is being fetched, then how many there are (#50).
- Automatic versions in every repository, your own too, without filling its history: while not
  yet sent anywhere, the next automatic version replaces the last one made in the same session.

### Building

- pdfLaTeX is chosen when the document asks for it (a `% !TEX program = pdflatex` line, or a
  pdfTeX-only command such as `\pdfmapfile`), and the build log says why (#52).
- retex 2.5.2: SVG images keep a sans-serif or monospaced font when theirs is missing (#5), and
  fixes to the DOCX, ODT and HTML exports.

### The formatted view

- Deleting whole list items removes them (#48); the list buttons start a list on an empty line
  (#47); the caret sits right in empty items (#46); three dots typed become an ellipsis (#45).
- Elsevier's front matter (title, authors and affiliations, notes, abstract, keywords) as a title
  block (#44); accented letters (`\'e`, `\"o`, `\c{c}`…) shown as letters; every author shown.

### AI

- Settings › AI › Use AI features: off hides every AI feature and nothing is sent (#43).

## 0.18.0 (2026-11-26)

Import a Project: one dialog for every place a project can come from.

- File › Import a Project… (Ctrl+Shift+O) and Import… on the start page: cards for GitLab, GitHub,
  Overleaf, your own GitLab server, any git address over HTTPS, a folder and a zip file.
- On the desktop a project from GitLab, GitHub, Overleaf or a git address is cloned into a folder
  of yours, with its whole history and its remote set, so Sync works at once. It goes into your
  Documents folder, or the one you chose last.
- Overleaf: paste the project's git clone address (or the whole `git clone` line) and an Overleaf
  git token; Remember on this computer keeps the token in the system's keychain (Settings ›
  Accounts › Git servers to forget it).
- A git address is checked as you type: public or needing a sign-in, its branches, an SSH address
  offered over HTTPS.
- In the browser, GitLab and GitHub come in through their web APIs; Overleaf and other git servers
  do not answer web pages, and their cards say so and offer the desktop app or a zip.
- The cards show GitLab's, GitHub's and Overleaf's marks, their owners' trademarks, to name the
  service each connects to.
- The phone's Back button reads right in every language.

## 0.17.0 (2026-11-26)

Saving by itself and one-click Sync, and fixes from the second round of testing (#27–#42).

### Saving and Sync

- Changes are saved by themselves shortly after you stop typing (and when the window loses the
  focus or the project closes); the top bar says "All changes saved". Settings › Editor › Save
  automatically turns it off.
- Versions are made at moments that matter, not at every save: after a few quiet minutes, when the
  project closes, before a pull, a restore or Accept All, and on File › Save; each says what
  changed. History › Name This Version… gives one a name.
- ⇅ Sync beside the project's name, when it has a remote: one click makes a version, brings in the
  remote's changes, then sends yours; the counts show what waits on each side (#34).
- Overleaf projects cloned with git are recognised and synced with an Overleaf git token (#35).
- The History panel's Push and Pull are real buttons, with less text around them.

### Fixes from testing

- A folder with one very large file opens: that file is listed and left alone, and sizes read in
  MB (#28).
- British English spelling from the system's region or polyglossia's variant (#36); the spelling
  language in the status bar, to switch (#37).
- In the formatted view a double click selects a word and a triple click the paragraph;
  Ctrl+double-click shows the source (#38).
- Ctrl and the wheel change the text's size (#33).
- "Apply this fix everywhere in this file (n places)" fixes only that kind of hint (#42).
- A smaller tip of the day and a one-line newcomer hint (#27, #29); the Compile button grey with a
  spinner while it compiles by itself (#32).
- Clicking the outline also scrolls the PDF (#30); the outline folds (#31).
- The PDF bar: Back to Fit (#41), the own-window button at the end (#40); in the PDF's window,
  pages side by side and page thumbnails (#39).

## 0.16.0 (2026-11-26)

Fixes from testing (#16–#26), shorter menus with a list of all commands, a toolbar that fits,
and one outline for the whole document.

### In the browser and on a phone

- Typing works in the formatted view after clicking in it (#24).
- On a phone, a finger's drag scrolls the text, the formatted view, the PDF and the file list; a
  long press selects (#26).
- A first build fetches what its packages need before it starts, and says so ("Downloading LaTeX
  packages: 12 of 34 files…"), instead of stopping and starting again for each file (#16).
- The PDF can be downloaded (File › Download PDF, and a button beside Export) (#22).
- Unsaved changes are kept in this browser, and the question says so (#23).
- Print PDFs work there: the colour profiles are in the browser's TeX files (#20).

### Menus and commands

- Shorter menus, each command in one place (#25), and Edit › All Commands… (Ctrl+Shift+P): every
  command, searched as you type, with its shortcut.
- The source toolbar fits beside the PDF: formulas and references each in one drop-down, and the
  citation and cross-reference pickers in the source too.
- The Outline shows the whole document, through its included files, numbered as in the PDF, the
  shown file's part marked.

### Building and the PDF

- Hide Like This on a warning hides that kind of message, in this project or in all of them (#21).
- Ctrl and the wheel (or a pinch) zoom the PDF around the pointer (#19); the middle button drags
  it (#18).
- The spelling popup is small: a few spellings and Add to Dictionary (#17).

### Behind the scenes

- The interface tests no longer fail now and then (tests that started a build by themselves).

## 0.15.0 (2026-11-26)

The formatted view reads like the PDF and edits more of the document; first steps for new users;
build errors where they start, and versions that say what changed.

### The formatted view

- Cross-references and citations show what the PDF shows ("(2)", "Figure 1", "[Knuth, 1984]"),
  from the last build; before one, the key with a "?" and why. Headings, captions, theorems and
  numbered formulas carry their numbers; labels are a small tag, not text.
- An included file's text is shown in place under its name, with Edit Here.
- Parts the view shows as LaTeX are edited in place, as source; formulas open an editor with
  their typeset preview (desktop).
- Tables: a header row, merging and splitting cells, a caption and a label. Figures: resized by a
  handle, captioned in the view, placed and labelled from their menu.
- The toolbar also shows `\emph` and declarations such as `\bfseries`.

### First steps

- Try an Example: a short paper of our own that shows what TeXCraft does.
- Template cards say what each template is for, who it is from, its licence in words, and whether
  it works offline. An empty start page says what to do first.
- A tip of the day on the start page, each with a button to try it (can be turned off).
- A dismissible strip pointing to the formatted view, the build log and the user guide.

### Building and history

- An error in an included file (an environment left open, a brace never closed) is reported where
  it starts, with where TeX noticed it linked too; the build log's button says its count.
- Each saved version says what changed: the files and, for LaTeX files, the sections ("Edited
  Introduction and Results (main.tex); added figures/plot.png").

### Keyboard and screen readers

- Tab follows the order things are shown in the top bar, the panels' headers, the toolbar and the
  rail; Settings and Keyboard Shortcuts on the rail are buttons, not tabs.
- The question about unsaved changes says what is about to replace the project.

## 0.14.0 (2026-11-26)

TeXCraft on a phone, projects kept for good in the browser, and what an in-depth review of the
interface found.

### On a phone

- Every dialog fits the screen: it takes the whole window, with Close at the top and its buttons in
  a bar at the bottom that stays visible. Settings is a list of its sections, the template gallery
  one column of cards.
- The start page fits, with New Project first; the status bar keeps to the build's state.

### In the browser

- TeXCraft asks the browser to keep your projects for good, and the start page says whether it
  does and how much room is used and left.
- A save the browser refuses (its storage is full) leaves the project unsaved and says what to do;
  File › Download Project as Zip keeps a copy on your computer.

### From the interface review

- Export stays visible beside the PDF's page and zoom buttons in longer languages; the layout
  switch and the toolbars use the commands' own names; "1 errors" and other counts read right.
- Grammar no longer flags every indented line.
- The export formats are named by their files (DOCX, PPTX).
- The full review, and what it planned, is in docs/ux-review.md and the roadmap.

### Languages

- The six translations brought up to date, and the English made easier to translate (whole
  sentences instead of pieces, words told apart where they have two meanings).

## 0.13.0 (2026-11-26)

TeXCraft in six more languages, grammar checking, a user guide, and the formatted view as a real
way to write.

### Writing in the formatted view

- Its own toolbar: paragraph style (body text, headings following the document's class), bold,
  italic, code, bulleted and numbered lists with indent and outdent, link, footnote, citation
  and cross-reference (pickers of the project's bibliography and labels), formulas, table and
  figure; each with a shortcut, and the toolbar shows what is at the caret.
- Typing across structure: Enter on an empty list item ends the list, Tab and Shift+Tab nest
  items, Backspace at the start of a heading or an item makes it text again, pasted lists become
  lists.
- Spellings in the view's own menu; a citation shows its author and year, Ctrl+click on a
  reference goes to its label.

### Grammar (desktop)

- English grammar checked as you write, offline, by Harper: a double underline (spelling stays
  wavy), the explanation and replacements in the menu, Ignore and Turn Off This Rule, groups of
  rules in Settings › Editor. F7 goes to the next spelling or grammar problem.
- Check Grammar with AI, for any language, with the connected model.

### Languages

- The interface in German, Spanish, French, Italian, Dutch and Portuguese (Portugal), chosen in
  Settings › Appearance or following the system. These first translations were drafted with an
  AI model and have not been reviewed by native speakers yet: corrections are welcome.
- Times ("3 days ago"), dates, sizes and numbers written the way the language does.

### Help

- A user guide, online at texcraft-893d51.gitlab.io/guide/ and from Help › User Guide (F1).

Known limits:

- Grammar checking is not in the browser build yet (it would add about 10 MB to the page).
- The guide needs a connection; an offline copy comes with a later release.

## 0.12.2 (2026-11-26)

0.12.1 with one fix for the web editor; 0.12.1 was not published (its release was stopped for
this one).

- In the browser, a new project from a built-in template (article, thesis, slides, letter, CV,
  homework) failed with "This template has not been fetched yet".

## 0.12.1 (2026-11-25, not published)

0.12.0 with two fixes, and AI assistance that no longer asks before every request. 0.12.0's
Linux packages were not published (its release check failed on the first fix below); its
Windows and macOS builds and the web editor have the git bug.

### Fixes

- Pull, Push and Save to GitHub/GitLab failed on a computer where git has no name and email set
  ("Could not update reflog"): TeXCraft is now the fallback name, as for commits.
- Copy and paste work with other programs in every text field and in the editor: Ctrl+V into
  Settings, dialogs and the find bar; on Linux, middle-click paste and the selection offered to
  other programs. Edit › Cut, Copy, Paste and Select All act on the field that had the keyboard.

### AI assistance (desktop)

- No dialog before a request: Settings › AI lists what may be sent, with a switch for each kind
  of request, and connecting agrees to the ones switched on; another model or address asks again
  (#15).
- The instructions sent for each kind are in Settings › AI › Prompts, to change or reset.
- The token is shown as you type it (Hide the token to mask it), and every AI feature has the same
  icon.

## 0.12.0 (2026-11-25, Linux packages not published)

Save a project to GitHub or GitLab, push and pull, folders and zip files, and fixes from testing.

### Git and forges

- File › Save Project to GitHub… / to GitLab…: creates the repository (yours or a group's,
  private by default), sets it as the project's `origin` and pushes the whole history. In the
  browser the files go in as one first commit.
- Push and Pull for project folders in the History panel, with real git over HTTPS: what is to
  push and to pull, a fast-forward or a merge of text files, a refusal in words when the remote
  has commits you don't.
- The Open dialog suggests your projects as you type and lists the branches, the default chosen.
- Self-managed GitLab servers and GitHub Enterprise Server can be added for signing in (Settings ›
  Accounts), and the desktop trusts the system's certificates.

### Projects and files

- Dropping a folder imports it with its structure; dropping a zip asks whether to unzip it
  (unsafe names and zip bombs refused). On the start screen, a folder opens and a zip becomes a
  new project. File › Import a Zip File….

### AI assistance (desktop)

- Make with AI inserts at the caret, Undo takes it out (#13).
- Agreeing to send text is asked once per kind of request and kept; Settings › AI lists what was
  agreed, with Withdraw (#15).
- Ask AI to Change This…: an instruction of your own on a selection, such as "flesh out these
  bullet points" (#14).

### Fixes

- The editor gets the keyboard back after Go to Line (#3); the margin's Hide button works while a
  comment is written (#6).
- Export is a full button, and says "Exporting…" while a file is made (#8, #10); the Compile
  button says Auto-Compile when it compiles automatically (#9); `:w` in Vim saves and compiles
  (#11).
- A failed save of the preferences is said on the status line, and an idle window saves them.
- The browser has the bibliography styles of the common publishers (#4), and SVG figures show
  their text in the editor (#5).
- A narrow window or a phone gets a layout of its own: the files in a drawer, Source and PDF as
  tabs, one Menu button; text on phones should no longer be garbled (#12).

Known limits:

- Nothing of the push, pull and Save to GitHub/GitLab has been used against the real services
  yet; the narrow layout has not been tried on a phone.
- SVG figures still use a serif font in the PDF in the browser (a retex change).

## 0.11.0 (2026-11-25)

Sign in to GitLab and GitHub, and more AI assistance.

### Git forges

- Sign in with GitLab (on the desktop and in the browser) or GitHub (on the desktop) instead of
  pasting a personal access token. TeXCraft asks only to read at first, and for the right to
  commit at the first commit. On the desktop the sign-in is kept in the system's keychain; in the
  browser, for as long as the tab is open. Settings › Accounts shows who is signed in, and signs
  out. A personal access token still works, and is the way for other GitLab or GitHub servers.

### AI assistance (desktop)

- Insert › Make with AI…: a table, an equation, a TikZ diagram or a figure from a description,
  typeset and shown before it is offered as a suggestion.
- Insert › Add a Reference with AI…: a BibTeX entry drafted from a title or DOI, marked as a draft
  to check (models invent references).
- Ask AI: questions about the open file or the whole project, with the lines it mentions as links.
- Review This Section with AI: remarks left as comments on the passages they quote.

Known limits:

- GitHub sign-in is not available in the browser (GitHub's sign-in does not answer web pages); a
  token works there.
- No AI in the browser yet.

## 0.10.0 (2026-11-25)

AI assistance, spell checking, a symbol palette, and a keyboard and screen-reader pass.

### AI assistance (desktop)

- Off until you connect a model in Settings › AI: any OpenAI-compatible service, or one on your
  own computer (llama.cpp, Ollama, vLLM). The token is kept in the system's keychain.
- Before anything is sent, TeXCraft shows exactly what would go, and where, and asks once per
  kind of request. A project can turn AI off for itself.
- Explain on a build message: a plain explanation, and a proposed fix as a suggestion to accept
  or reject.
- Rewrite with AI (clearer, shorter, more formal, grammar, translated) on a selection, as a
  suggestion; a rewrite that would change labels, references, citations or formulas is refused.
- Optional next words as you type, in grey, taken with Tab.

### Writing

- Spell checking that skips commands, keys, formulas and code, in the document's language (from
  babel or polyglossia): English everywhere, other languages with an installed Hunspell
  dictionary. Spellings in the text's menu, Add to Dictionary, F7 for the next one.
- A symbol palette (Insert › Symbols…, or Ω on the toolbar), searchable, inserting inside a
  formula or as one.

### Building

- Search in the raw log, and the build's output files (PDF, print PDF, SyncTeX, log) to save.

### Accessibility

- Every panel and dialog has been walked through by keyboard: dialogs take the keyboard and give
  it back, menus opened from the keyboard start on their first entry, the Tab order follows the
  reading order, and F6 moves between regions from anywhere.

Known limits:

- No AI in the browser yet.
- A screen-reader pass by a person is still to come.

## 0.9.0 (2026-11-25)

GitHub projects, tables and figures in the formatted view, and the macOS menu bar.

### Git forges

- Projects on GitHub open, commit, update and merge as GitLab projects do, with a personal access
  token (File › Open from GitLab or GitHub…). A branch you cannot push to gets a new branch and a
  pull request.

### The formatted view

- Tables (`tabular`) show as grids: edit a cell in place, Tab to the next, and add or remove rows
  and columns, set a column's alignment or the rules (none, all, booktabs) from the table's
  toolbar. A table the grid cannot show faithfully stays as source and says why.
- Figures have an Edit Figure… dialog: image, width, placement, caption and label. On the desktop,
  an image dropped on the view becomes a figure.

### macOS

- The menus are in the macOS menu bar, with the app menu (About, Settings, Quit). Built and
  compiled for macOS, not yet tried on a Mac: please report how it behaves.

Known limits:

- Merging and splitting table cells, `tabularx` and `longtable` are not in the grid yet.
- Signing in to GitLab or GitHub (instead of a token) comes later.

## 0.8.0 (2026-11-25)

Projects from GitLab, editing in the formatted view, and more of the window.

### GitLab

- File › Open from GitLab… opens a project of gitlab.com or another GitLab instance with a
  personal access token (kept for the session only, never written anywhere). Edit and build it,
  then File › Commit to GitLab… commits the changes to its branch.
- TeXCraft keeps up with the branch: File › Update from GitLab, and a quiet check every two
  minutes, take in what others committed, merging line by line; for files changed on both sides
  in the same place, you choose to keep yours or take theirs. A protected branch, or one you
  cannot push to, gets a new branch and a merge request instead. Comments are committed with the
  project.

### Writing

- The formatted view can be edited: type, delete, split paragraphs, add list items, and make
  text bold, italic or a heading from the toolbar, each change a small edit of the source, undone
  as in the source view. Formulas and other parts shown as source still open their source.

### The window

- F10, or Alt alone, reaches the menus from the keyboard.
- Focus mode (Ctrl+Shift+Enter) hides the menus, the rail and the side panel.
- The PDF can go to its own window (desktop).

Known limits:

- GitLab only, with a personal access token; signing in with GitLab, GitHub, and folders kept in
  step with a repository come later.
- In the formatted view, typing in another script's input method shows only the committed text.

## 0.7.0 (2026-11-25)

Suggested changes, history in the browser, and folding.

### Reviewing

- Suggest mode (Edit › Suggest Changes, Ctrl+Shift+E, or the Suggest switch above the editor):
  what you type is a suggestion instead of a change, shown struck through and underlined in your
  colour, with a card in the margin to accept or reject it, one by one or all at once, and to reply
  to it. Builds show the text as it is, or with the suggestions applied when you ask. Agents
  suggest through `review.suggest`.

### Projects

- Browser projects keep their history too: each save that changes something is a version, listed
  in the History panel, compared and restored as on the desktop.

### Editing

- Folding: sections, environments and the preamble fold from the gutter or with Ctrl+Shift+[ and
  Ctrl+Shift+] (`zc`, `zo`, `za`, `zM`, `zR` in Vim), and open again when the caret lands inside.
- Several carets: Alt+click adds one, Ctrl+D adds the next occurrence of the selection; typing,
  deleting and moving act at all of them, as one step to undo.

Known limits:

- In Suggest mode, completion and hover are off for files showing suggestions.
- Commands other than typing, deleting and moving act at the first caret only.

## 0.6.0 (2026-11-25)

Formulas typeset in the formatted view, a better PDF preview, and PDFs for screen readers and for
print. 0.6.0 also brings everything listed under 0.5.0, whose Linux packages were never
published (a test failed in CI).

### The PDF

- The preview draws pages in the background, follows links (to a page, or to the web after a
  safety check), lets you select and copy text, has zoom presets (Ctrl+0 for 100 %), and shows the
  PDF a page at a time in a presentation mode (F5).
- Accessible PDFs (PDF/UA) and print PDFs (PDF/X-4 or PDF/X-1a, with bleed and crop marks), from
  Settings › Building or the Compile button's menu. Their checks (missing alternative text, image
  resolution, ink coverage…) have their own filters in the build log, each linked to its source
  line, and print checks to their place on the page; a print build starts with "Ready for print"
  or the number of problems.

### Writing

- The formatted view shows formulas typeset by retex with the document's own preamble, on the
  desktop; editing one formula typesets only that one again.

Known limits:

- Formulas are typeset on the desktop only; the browser shows their source.
- An accessible build does not use the build worker's preamble snapshot yet, so its rebuilds are
  slower.

## 0.5.0 (2026-11-25, not published)

Every project now has a history, kept in git, and TeXCraft exports to Word, PowerPoint and
more. First experimental builds for Windows and macOS.

### Projects and history

- Every project is a git repository, as on online LaTeX editors: a folder that is not in one
  becomes one on its first save, and each save is a version. A folder already in a repository is
  used as it is, and TeXCraft commits there only when asked.
- A History panel lists the versions, shows what changed in each file, and restores a file or
  the whole project.
- Go to File (Ctrl+P), new folders, and moving files by dragging them onto a folder.
- Search and replace across the whole project (Ctrl+Shift+F), results grouped by file.
- Six templates of TeXCraft's own (article, thesis, slides, letter, CV, homework), built in: no
  download, offline and in the browser.
- A file deleted, renamed or moved in TeXCraft no longer comes back when the project is reopened
  (#2).

### Writing and building

- Export from the PDF pane: Word, OpenDocument, PowerPoint (first for beamer slides), HTML,
  Markdown and SVG, on the desktop and in the browser.
- A menu on right-click in the text (also Shift+F10): cut, copy, paste, add a comment, quick fix,
  show in PDF.
- In Vim mode, a Visual selection can be commented.
- The page being built shows beside the PDF too.

### In the browser

- A project's second visit builds without waiting for TeX files one by one.
- The engine's files are named after their contents, so an update never leaves an old engine in
  the browser.

### Windows and macOS (experimental)

- A Windows zip and a macOS app (Apple Silicon) are attached to the release on the GitHub mirror.
  They are not signed and have had little testing: please report what goes wrong.

Known limits:

- History is kept on the desktop only; browser projects keep their latest version.
- In the browser, a document that needs a package outside the site's TeX tree does not build.

## 0.4.0 (2026-11-24)

The browser version is now self-contained and keeps your work: projects, templates and the TeX
files all come from TeXCraft's own site, and stay in the browser between visits.

### In the browser

- Projects are kept in the browser: save a project under a name, and the start page lists the
  projects of this browser to open or delete. Comments are kept with them, and the page asks before
  you leave it with unsaved changes.
- Templates work in the browser: they are served with the browser version, and a template makes a
  named project.
- The TeX files come from TeXCraft's own site: the common classes and packages, and those of every
  template. What a visit downloads, and the engine's format, are kept for the next visit: a later
  first build takes a few seconds instead of 10 to 20.
- The dark theme applies to the whole window (only the borders turned dark before).
- A file dropped on the window from Firefox is added (Firefox could leave the drop empty); a drop
  that brings no file says so.

### Everywhere

- Click the project's name in the top bar to rename it (or to name and save an untitled project).
- Drag an image from the project's files onto the source to insert `\includegraphics` there, or use
  Insert in Document from the image's menu (the file list's menu now opens from the keyboard too).
- The build log's messages can be selected and copied, one by one or all at once.
- The comments beside the text can be hidden, from the margin or the View commands.
- retex 2.5.0: a quick fix adds the `\usepackage` a command needs, and hints about `.bib` files
  are more precise (capitals in titles only for styles that lowercase them, malformed ISBNs). In
  the browser, the whole project is built (files outside the main document's folder are found) and
  draft images work.

Known limits in the browser:

- A document that needs a package outside the site's tree fails to build; the desktop app
  downloads it.
- Tried in Chrome; the TeX tree and templates of this release not yet in Firefox.

## 0.3.0 (2026-11-24)

The browser version builds PDFs. TeXCraft's own build of retex's engine runs in the browser, with
no server, and the PDF appears beside the source as on the desktop.

### In the browser

- Compiling works: the engine runs in the background of the page, and the TeX files a document
  needs are downloaded from retex's site as it reads them. The first build after opening the page
  takes 10 to 20 seconds; later builds take well under a second.

Known limits in the browser:

- Each visit downloads the TeX files and makes the engine's format again: nothing is kept between
  visits yet.
- Projects are not kept in the browser yet: the start page cannot create a project, start one from a
  template or list recent ones. Work in the untitled project, add files with Add Files or by
  dropping them, and keep copies of your files.
- Only the TeX files retex's site carries are available (the common classes and packages); a
  document that needs another package fails to build.
- Only the main document's folder is built: files outside it are left out, and the log says so.
- Draft images are not available: images are drawn in full, and the log says so.
- Tried in Chrome and Firefox.

### Everywhere

- retex 2.4.1: OpenType features defined from Lua (`addfeature`) now substitute and ligate as with
  lualatex; completion, hover, definitions and fixes come from retex 2.4's language server.

## 0.2.2 (2026-11-23)

The first release (0.1.0, 0.2.0 and 0.2.1 were tagged but never published). TeXCraft is a LaTeX editor: a project
of files, a source editor and the PDF side by side, rebuilt when typing pauses by [retex](https://gitlab.com/severin-lemaignan/retex),
a TeX engine written in Rust. It is early software: expect rough edges, and keep your projects under
version control.

Linux packages: an AppImage and a Flatpak bundle (x86_64). On macOS and Windows, build it from
source (README, Quick start).

### Last additions

- While a build runs more than one pass, the PDF pane shows the PDF of the pass before, marked
  "Draft · pass 1", instead of waiting for the last pass; its references may show as "??" until
  the build ends.
- Stop Compiling no longer restarts the build helper: the next build after a Stop is as fast as
  any other.
- Double-clicking the last paragraph of a file included with `\input` opens that file, not the
  main document; Show in PDF from a line of the preamble no longer marks text further down that
  the line did not write.
- In the dark theme, a recent project without a PDF has a dark placeholder; the start page lines up
  its rows; the line from a comment to its passage no longer crosses the text.

### Projects and the window

- A project is a folder on your disk. A start page offers New Project, Open Folder and your recent
  projects as cards with the first page of their last PDF; File › Open Recent lists them too.
- New Project opens a gallery of 15 publishers' templates (Elsevier, IEEE, ACM, APS, AAS, MNRAS,
  Nature, ACS, APA, ASME, moderncv, Europass, tikzposter) with search, categories, source and
  licence. A template is downloaded from TeX Live the first time it is used, checked against TeX
  Live's signed package database, and kept for offline use.
- Project files with folders and the main document marked, the outline, tabs, and files added by
  Add Files or by dropping them on the window.
- A short menu bar (File, Edit, Insert, Help); every command has a shortcut you can change in
  Keyboard Shortcuts.
- Light and dark themes. The window draws its own title bar, with minimize, maximize and close in
  the top bar; Settings › Appearance › System title bar brings the system's frame back.
- Dialogs ask before unsaved changes are lost.

### The source editor

- TeXCraft's own editor: LaTeX highlighting, line numbers, error markers, grouped undo, input
  methods, and an accessible text node for screen readers.
- Find and replace with match case, regular expressions, whole words and in-selection; Replace All
  is one undoable step. Go to Line.
- Completions as you type from retex's language server: labels in references, and the commands,
  environments and citations of the document once it has been built. Hover and the lint's hints are
  there for agents.
- An Insert menu and a toolbar for the usual markup.
- Undo takes back only your own changes: an edit made outside TeXCraft or by a peer stays.

### Vim

- Vim key bindings, chosen in Settings: modes, motions, operators, text objects (LaTeX environments
  and inline math included), search, `:s`, registers, marks and macros. The mode shows in the status
  bar.

### Building

- A build starts when typing pauses and once when a project opens; the PDF keeps its place across
  builds.
- The desktop app builds through retex's worker, which keeps the preamble between builds: on a
  document with a heavy preamble a rebuild after an edit takes under a second instead of about five.
- Builds report their progress (the page, the pass) and can be stopped.
- The build log shows each error and warning as a card with retex's explanation and help, and links
  to its line. Errors are underlined on their exact span in the editor, with retex's quick fixes.
- Settings › Building chooses the engine (from the document, LuaLaTeX or pdfLaTeX), stopping at the
  first error and draft images, also from the Compile button's menu. Delete Build Files clears the
  build folder.
- TeX Live: TeXCraft uses an installed TeX Live 2025 or 2026. A package the document needs and the
  installed TeX Live lacks is downloaded; without a TeX Live at all, retex makes a tree of its own in
  its cache and downloads packages as documents need them (this needs the network the first time).
- What retex brings: SVG, JPEG XL, WebP, GIF and TIFF images in `\includegraphics`; BibTeX, biber and
  makeindex built in; minted without Python.

### The PDF

- The preview with zoom, fit to width and pages.
- Source and PDF navigation: a double-click or Ctrl+click in the PDF opens the line that made it;
  Edit › Show in PDF (Ctrl+Alt+J; Cmd+Alt+J on macOS) marks the caret's line in the PDF. A line reached from the PDF, the
  log or the outline flashes in the editor.

### The formatted view

- A Source/Formatted switch above the editor shows a `.tex` file as a document: headings, styled
  text, lists, figure cards with their images, chips for references and citations, typographic
  quotes and dashes. Formulas and anything it does not know show as their source.
- It is read-only in this release: double-click any part to edit its source.

### Review

- Comments: select text and choose Edit › Comment (Ctrl+Alt+M; Cmd+Alt+M on macOS; or `:comment` in Vim). Threads sit in
  a margin beside their passage, take replies, can be resolved, reopened, edited and deleted by their
  author, filtered, and visited with F8 and Shift+F8. A narrow editor shows them in the Review panel.
- Comments are kept in the project (`.texcraft/review/`, one file per thread) and follow the text as
  it is edited.

### Agents

- Every command of the menus can be run over a JSON control channel of the open window
  (`texcraft --control`, docs/control-protocol.md) and by an MCP server,
  `texcraft-cli mcp --automation-read-root DIR --automation-write-root DIR`, which refuses to start
  without both folders and stays inside them.
- `texcraft-cli compile FOLDER` builds a project without a window.

### The browser

- A browser build (`apps/texcraft-web`) with a loading screen that shows the download's progress, and
  files added through the browser's file picker or by dropping them.

### Known limits

- The browser build does not build documents yet: retex does not run in the browser, so Compile says
  the engine is not available there.
- The formatted view is read-only. Suggested changes, spell checking, history and working together
  are not there yet.
- The interface is in English only.
- The Flatpak does not see a TeX Live installed on the host: it uses retex's own tree, downloaded
  into its sandbox as documents need it, so its first build needs the network.
- The AppImage needs glibc 2.36 or newer (Debian 12, Ubuntu 24.04, Fedora 37 and later; not Ubuntu 22.04).
- Only x86_64 Linux packages are built; the packages are not signed.
