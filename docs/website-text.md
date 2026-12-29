<!-- The text of index.html, for editing. Not published: changes here are carried into index.html by hand.
     [Section] is the small label above a heading, [Caption] a picture's caption, [light theme: …] / [dark theme: …]
     the two variants of the first caption. TeX, LaTeX and the acronyms are set as logos and small caps in the page. -->

# TeXCraft

A LaTeX editor for the desktop and the browser, with its own TeX engine written in Rust. The PDF sits beside the source and is rebuilt as you type.

[Open the editor in your browser](edit/) [Download for Linux, Windows, macOS](https://github.com/skadge/texcraft/releases)

Version 0.31.0, released 29 November 2026

Engine  
retex, in Rust, built in; LuaLaTeX and pdfLaTeX modes

Views  
Source, Formatted, and the PDF beside them

Output  
PDF, PDF/X, PDF/UA; DOCX, ODT, PPTX, ODP, HTML, Markdown, SVG

Projects  
git repositories, synced with GitLab, GitHub or Overleaf

Runs on  
Linux, Windows and macOS; in a browser tab

Licence  
MIT or Apache 2.0

*[Caption]* The files and outline, the source and the PDF sit side by side; at the source’s right edge, the file map shows the whole file small, and a click there brings that part into view. [light theme: This is the example project that comes with TeXCraft.] [dark theme: This is a paper from retex’s samples, in the dark theme.]

*[Section]* Privacy

## A privacy-first online LaTeX editor

Open TeXCraft in a browser tab and write: there is no account to make, and **your project is not stored on our server**.

- **Your files stay in your browser.** Projects, their history and your settings are kept in the browser’s own storage, on your computer. retex typesets in the page itself, so no server reads your text to build the PDF.
- **The server only serves the app.** It sends the app’s files and, when a document needs a package the app does not carry, that TeX Live package. Those requests name the package, not your text, and each package is checked against TeX Live’s signed list before it is used.
- **You can host it yourself.** The browser app is a folder of static files with no server code: put it on any web server. A `texcraft.toml` beside it chooses the forges people may use and the TeX Live mirror; [HOSTING_TEXCRAFT.md](https://gitlab.com/severin-lemaignan/texcraft/-/blob/main/HOSTING_TEXCRAFT.md) explains it step by step.
- **The desktop app works offline.** It carries its own TeX tree, uses your TeX Live if you have one, and asks before it downloads a package it lacks. Spelling and English grammar are checked on your computer.

TeXCraft has no analytics and no tracking. Clearing the browser’s data also clears the projects kept in it, so keep a copy: *Download Project as Zip*, or sync the project with a forge.

### What leaves your computer, when you ask

Sync  
A project you link to GitLab or GitHub is sent to that forge when you sync, under your own sign-in; from the browser the page talks to the forge directly. Signing in to GitHub in the browser passes once through TeXCraft's server, which keeps nothing of it. Overleaf sync is on the desktop only.

AI  
Off by default. Once you connect a model, the text each AI feature works on is sent to the provider you chose.

References  
*Add from DOI or arXiv* sends only the identifier, to doi.org or arXiv.

Updates  
The desktop app asks gitlab.com for TeXCraft’s latest release once a day; Settings turns this off. The browser app asks only its own site.

*[Section]* The engine

## retex, the new TeX engine at the core of TeXCraft

TeXCraft typesets with [retex](https://gitlab.com/severin-lemaignan/retex), a reimplementation of LuaLaTeX in Rust that runs inside the editor. It reads the same LaTeX packages and fonts as TeX Live, and generate the exact same output, **2.5x faster**.

- **Automatic package downloads.** TeXCraft uses your TeXLive distribution if
  you have one installed. If not, it **automatically downloads the required
  LaTeX packages**.
- **Baterries included**: retex includes natively BibTeX, biber, makeindex and
  minted: no separate apps, everything in the same process, **no more several
  passes to run manually**.
- **Error messages designed for human beings.** lualatex and pdflatex messages
  are notoriously hard to understand. retex has full access to your document
  internals, and can provide **human-friendly error messages**. We even offer
  solutions to common problems and **hints to improve your document**.


| Document                                     | LuaLaTeX | retex  |
|----------------------------------------------|----------|--------|
| One-page article, one pass                   | 0.62 s   | 0.16 s |
| 3-page ACM article with BibTeX, full build   | 19.2 s   | 2.9 s  |
| 30-page proposal with biblatex, full build   | 25.8 s   | 8.3 s  |
| The pgf/Ti*k*Z manual (1323 pages), one pass | 260 s    | 122 s  |

Build times measured by the retex project, on its benchmark documents

*[Caption]* Over its corpus of 647 documents, a full build with retex is a median 2.5 times faster. These figures come from retex’s [README](https://gitlab.com/severin-lemaignan/retex#features).

*[Section]* Editing

## Source or WYSIWYG, you get a native, powerful editor


- TeXCraft Desktop is a **native app** on Linux, Windows, macOS. No sluggish webview in an Electron frame. Native performances, **GPU-accelerated** when available.
- TeXCraft is faster and enable incremental compilation when possible. Result: **the PDF rebuilt while you type** and you can almost instantly see the result.
- **The source and the PDF lead to each other.** Ctrl-click in the PDF to reach the line; Ctrl+click in the editor to highlight the sentence in the PDF. Magic.

Edit either the LaTeX *Source*, or use the *Formatted* view to **compose your document in a visual editor**. Both edit the same file, share one undo history and keep the PDF beside them.

Source  
A source editor made for LaTeX: **citations and macro completion**; errors, warnings, hints directly in the code with Quick Fixes; folding; several carets; a **file map** of the whole file beside the text; **find across the project** and a document navigator numbered as in the PDF. **Vim key bindings** are one setting away.

Formatted  
Headings, paragraphs, lists, figures and captions are shown as they read. A **visual table editor**, with rows, columns, merged cells and booktabs rules; formulas are typeset on the desktop. Each change is written back as a small edit to the LaTeX source.

*[Caption]* Here the example article is open in the Formatted view. The preamble is folded away; a section kept in its own file is marked where it starts.

*[Section]* Bibliography

## Your BibTeX references, as a table you can edit

A `.bib` file opens in *Source*, as text, or in *Tabular*, which shows its references as a table, with the selected one’s details in a form below it.

- **One row per reference**: its key, authors, title, year, type, and how many times the project cites it. **Sort by any column**, and **search** keys, authors, titles and years as you type.
- **Edit a reference in its form**: its type, its key and its fields, those its type needs first. **A new key changes the citations** of the old one in your `.tex` files too.
- **Add references** with *New Reference*, by pasting BibTeX text, or **from a DOI or an arXiv identifier**.
- **Regenerate Keys** gives references keys made from a pattern such as `{author:lower}{year}`, and updates their citations.
- **Problems show in the table**: a key cited in the project that no `.bib` file has, a key used twice, an entry that cannot be read.

Every change is a small edit of the `.bib` text, the rest of the file left as you wrote it: undo, the history and git see it as if you had typed it.

*[Caption]* The references of a paper from retex’s samples in the Tabular view. The selected one’s form is below the table; the count at the top says how many the paper cites.

*[Section]* Slides

## Make LaTeX presentations fun again

Open a beamer presentation in *Formatted*, and **edit your slides visually**. TeXCraft gives you a hint to know when you are longer that the slide.

- Start from **high-quality templates** [add a link to the template section below].
- Easily add **New Slide** appears under the slide you point at, and after the last one.
- **Re-arrange your presentation by dragging slides** around.
- Hide/show specific slides.
- Present the PDF full screen with F5, or **export the deck to fully-editable PPTX or ODP**.

*[Caption]* This deck comes from the *Dark slides for a talk* template: each card is a frame, and its handle moves it.

*[Section]* Output

## TeXCraft goes beyond boring PDF output

Thanks to our retex engine, TeXCraft can generate many types of documents.

- export your articles directly to **DOCX or OpenDcoument Text (ODT)**
- export your beamer presentations to **fully editable PPTX or ODP**
- you want to integrate or modify a equation or a TikZ figure? **export directly to SVG**
- and TeXCraft can also generate **high quality HTML and Markdown files** from
  your TeX documents that include macros, glossaries, indexes,... you name it!

Compared to eg [pandoc](https://pandoc.org/) (a fantastic piece of software, by
the way!), retex is a full LaTeX engine. Because it understands and interprets
macros, complex layouts, advanced typesetting, the resulting outputs are much
more accurate.


For professional print
Not only TeXCraft can **create PDF/X-4 or PDF/X-1a compliant documents**, including
bleed and crop marks, without any additional package (`pdfx` is not needed),
but it also run **complete preflight checks** and lists what a printer would
refuse, or says *Ready for print*.

Accessible  
Generating an accessible PDF has long been a challenge with LaTeX. TeXCraft
makes it trivial: select **PDF/UA as output**, and TeXCraft creates a tagged
PDF, with the accessibility findings in the build log.


*[Caption]* The print settings are on the left; the build log gives the preflight’s verdict.

### Images and fonts work as they come

`\includegraphics` takes **SVG files natively**, without Inkscape or a shell
escape, and **WebP**, **GIF**, **TIFF**, **JPEG 2000** and, on the desktop,
**JPEG XL**, as well as PNG, JPEG and PDF. OpenType fonts work through
fontspec, colour emoji included; Ti*k*Z and MetaPost run inside the engine.

``` snippet
% no conversion step, no -shell-escape
\begin{figure}
  \centering
  \includegraphics[width=.8\linewidth]{plot.svg}
  \caption{Read as drawn.}
\end{figure}
```

*[Section]* Templates

## Twenty-six templates give you a start

New Project opens a gallery of templates.

Start your article directly with the correct template from major academic publishers. Or use one of TeXCraft custom template for presentations, CV, posters.

Elsevier · IEEE journal and conference · ACM · APS REVTeX · AAS · MNRAS · Nature · ACS · APA 7 · ASME · moderncv · Europass · tikzposter

*[Caption]* The gallery’s Presentation templates tab. Each card shows pages of the template’s own PDF.

- Example project
- Article
- CV
- Letter

&nbsp;

- Dark slides for a talk
- Bold slides
- Academic slides
- Slides with code

*[Caption]* Pages typeset by TeXCraft from its own templates, and a slide from inside each of four decks.

*[Section]* Projects

## Automatic local edit history and cloud sync

TeXCraft **automatically and transparently keep a full history of your document**, whether you are working alone on it, or collaborating remotely.

Underneath, TeXCraft uses **git** to save your edits. git is the leading
open-source version control system, and it lets you easily **revert to a
previous version**, **compare two versions**, or... **share your project with
collaborators**.

- One-click **Sync** with **GitLab**, **GitHub**, **Overleaf** (on the desktop) or any git server over HTTPS.
- **Conflicts** are settled passage by passage: keep yours, take theirs, keep both, or edit the passage.
- **Review** with comments on passages and suggested changes, kept in the project and shared through git like the text.

*[Caption]* The History panel lists the versions, each saying what changed; the names are invented for the picture.

*[Section]* Writing help

## An AI assistant, *if you want it*

We don't force AI through your troth: **AI is off by default**.

To enable it, provide an API endpoint and your personal token. Choose your
model. Then open the **in-app chat interface** and **select text or right click
anywhere to generate figures, rephrase sections, summarize paragraphs**. You
decide.


*[Section]* Platforms

## TeXCraft runs on your computer, or in a browser tab

Linux  
TeXCraft comes as an AppImage and a Flatpak bundle, for x86‑64. This is where TeXCraft is used every day.

Windows, macOS  
Not signed yet: a zip for Windows x86‑64 and an app for macOS, for Apple silicon or Intel.

Browser  
It is the same editor, with the engine running in the page: no server builds
your document, and projects stay in your browser’s storage. A first visit
downloads about 20 MB of TeX files and is ready to compile your first document;
later visits start from the cache. Grammar, AI features, typeset formulas in
the Formatted view, JPEG XL and Overleaf sync are desktop only for now.

Agents  
`texcraft-cli mcp` gives an agent every command of the menus, confined to the folders you name.

The interface works from the keyboard, announces build results to screen readers, follows the system’s light or dark theme and is translated into German, Spanish, French, Italian, Dutch and Portuguese.

*[Caption]* This is the other theme: TeXCraft follows the system’s choice, or the one set in Settings.

## Try it

TeXCraft is young and changes quickly; the [changelog](https://gitlab.com/severin-lemaignan/texcraft/-/blob/main/CHANGELOG.md) says what each release brought and the [user guide](guide/) explains every part of it.

[Open the editor in your browser](edit/) [Download for Linux, Windows, macOS](https://github.com/skadge/texcraft/releases)
