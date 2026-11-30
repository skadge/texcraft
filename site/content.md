<!-- The text of index.html, for editing. Not published: changes here are carried into index.html by hand.
     [Section] is the small label above a heading, [Caption] a picture's caption, [light theme: …] / [dark theme: …]
     the two variants of the first caption. TeX, LaTeX and the acronyms are set as logos and small caps in the page. -->

# TeXCraft

A LaTeX editor for the desktop and the browser, with its own TeX engine written in Rust. The PDF sits beside the source and is rebuilt as you type.

[Open the editor in your browser](edit/) [Download for Linux, Windows, macOS](https://gitlab.com/severin-lemaignan/texcraft/-/releases)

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
Linux; Windows and macOS (experimental); in a browser tab

Licence  
MIT or Apache 2.0

*[Caption]* The files and outline, the source and the PDF sit side by side. [light theme: This is the example project that comes with TeXCraft.] [dark theme: This is a paper from retex’s samples, in the dark theme.]

*[Section]* The engine

## retex, the new TeX engine at the core of TeXCraft

TeXCraft typesets with [retex](https://gitlab.com/severin-lemaignan/retex), a reimplementation of LuaLaTeX in Rust that runs inside the editor. It reads the same LaTeX packages and fonts as TeX Live: on retex’s test corpus, 640 of 647 documents written for LuaLaTeX come out with every page identical to LuaLaTeX’s. A pdfLaTeX mode is there for documents that need it; it is newer and less complete.

- **You have nothing else to install.** The desktop app carries the packages of common documents and builds them offline. Any other package is downloaded from TeX Live the first time a document needs it, or taken from an installed TeX Live of the same year.
- **The PDF is rebuilt while you type.** The engine keeps the preamble between builds. On retex’s magazine sample, a rebuild after an edit in the body takes 0.3 to 0.8 s, against about 5 s without it.
- **Bibliographies and code are made in the same build.** BibTeX, biber and makeindex are part of the engine and run as often as the document needs. minted highlights code without Python or `-shell-escape`.
- **The source and the PDF lead to each other.** Double-click in the PDF to reach the line; Ctrl+Alt+J shows the line on its page.
- **Messages say what went wrong.** Each error or warning in the build log explains the problem and how to fix it, with a link to its line. Completion, hover help and quick fixes come from retex’s language server.

| Document                                     | LuaLaTeX | retex  |
|----------------------------------------------|----------|--------|
| One-page article, one pass                   | 0.62 s   | 0.16 s |
| 3-page ACM article with BibTeX, full build   | 19.2 s   | 2.9 s  |
| 30-page proposal with biblatex, full build   | 25.8 s   | 8.3 s  |
| The pgf/Ti*k*Z manual (1323 pages), one pass | 260 s    | 122 s  |

Build times measured by the retex project, on its benchmark documents

*[Caption]* Over its corpus of 647 documents, a full build with retex is a median 2.5 times faster. These figures come from retex’s [README](https://gitlab.com/severin-lemaignan/retex#features).

*[Section]* Editing

## Edit the source, or the document as it reads

Each file can be edited in two views, switched with *Source* and *Formatted* above the text. Both edit the same file, share one undo history and keep the PDF beside them.

Formatted  
Headings, paragraphs, lists, figures and captions are shown as they read. Tables are edited as a grid, with rows, columns, merged cells and booktabs rules; formulas are typeset on the desktop. Each change is written back as a small edit to the LaTeX source.

Source  
The source editor is made for LaTeX: completion and hover help, folding, several carets, find across the project and an outline numbered as in the PDF. Vim key bindings are one setting away.

*[Caption]* Here the example article is open in the Formatted view. The preamble is folded away; a section kept in its own file is marked where it starts.

*[Section]* Slides

## Each slide of a beamer deck becomes a card you can edit and move

In the Formatted view a beamer presentation becomes a column of equal cards in the deck’s aspect ratio, so a slide that holds too much shows where it would be cut, marked *Longer than the slide*.

- **New Slide** appears under the slide you point at, and after the last one.
- Drag a slide by its handle, or move it with Alt+↑ and Alt+↓.
- Present the PDF full screen with F5, or export the deck to PPTX or ODP.

*[Caption]* This deck comes from the *Dark slides for a talk* template: each card is a frame, and its handle moves it.

*[Section]* Output

## The same source makes a PDF for the screen, for print, or for any reader

The kind of PDF is chosen from the Compile button’s menu, with its details in Settings, rather than written into the preamble.

For print  
PDF/X-4 or PDF/X-1a, with bleed and crop marks. A preflight check runs with the build and lists what a printer would refuse, or says *Ready for print*.

Accessible  
A tagged PDF/UA file, with the accessibility findings in the build log.

Other formats  
The Export menu writes DOCX, OpenDocument text, PPTX, OpenDocument presentations, HTML, Markdown and SVG. retex describes these conversions as experimental: check the result before you send it.

*[Caption]* The print settings are on the left; the build log gives the preflight’s verdict.

### Images and fonts work as they come

`\includegraphics` takes SVG files directly, without Inkscape or a shell escape, and WebP, GIF, TIFF, JPEG 2000 and, on the desktop, JPEG XL, as well as PNG, JPEG and PDF. OpenType fonts work through fontspec, colour emoji included; Ti*k*Z and MetaPost run inside the engine.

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

New Project opens a gallery in three tabs: articles, presentations and other documents. Eleven templates are TeXCraft’s own and work offline and in the browser: an article, a thesis, a letter, a CV, homework, five beamer decks in 16:9 and an example project. Fifteen more come from TeX Live, as their publishers maintain them.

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

## Every project is a git repository

A project is a folder with its history. Versions are made as you work and when you save, each saying what changed; the History panel lists them, lets you name one, and restores a file or the whole project. None of this needs a server.

- **Sync** with GitLab, GitHub, Overleaf (on the desktop) or any git server over HTTPS. The button says what is waiting: *1 change to send*.
- **Conflicts** are settled passage by passage: keep yours, take theirs, keep both, or edit the passage.
- **Review** with comments on passages and suggested changes, kept in the project and shared through git like the text.

*[Caption]* The History panel lists the versions, each saying what changed; the names are invented for the picture.

*[Section]* Writing help

## Writing help stays out of your markup

### Spelling and grammar

Spelling skips commands, mathematics and code, in American, British, Canadian and Australian English, and on the desktop in any language with a Hunspell dictionary. Grammar is checked offline, in English, on the desktop.

### References and symbols

The citation picker searches the project’s `.bib` files by key, author or title. The symbol palette finds a symbol by name and says which package it needs.

### An assistant is there if you want one

On the desktop, AI features stay off until you connect a model of your choice, a service or one running on your own computer. You agree to each kind of request before anything is sent, and can see what was sent.

*[Section]* Platforms

## TeXCraft runs on your computer, or in a browser tab

Browser  
It is the same editor, with the engine running in the page: no server builds your document, and projects stay in your browser’s storage. A first visit downloads about 21 MB of TeX files and is ready in about 20 seconds (measured in Chrome; your connection will change this); later visits start from the cache. Grammar, AI features, typeset formulas in the Formatted view, JPEG XL and Overleaf sync are desktop only for now.

Linux  
TeXCraft comes as an AppImage and a Flatpak bundle, for x86‑64. This is where TeXCraft is used every day.

Windows, macOS  
Experimental builds exist, not signed yet: a zip for Windows x86‑64 and an app for Apple silicon.

Agents  
`texcraft-cli mcp` gives an agent every command of the menus, confined to the folders you name.

The interface works from the keyboard, announces build results to screen readers, follows the system’s light or dark theme and is translated into German, Spanish, French, Italian, Dutch and Portuguese.

*[Caption]* This is the other theme: TeXCraft follows the system’s choice, or the one set in Settings.

## Try it

TeXCraft is young and changes quickly; the [changelog](https://gitlab.com/severin-lemaignan/texcraft/-/blob/main/CHANGELOG.md) says what each release brought and the [user guide](guide/) explains every part of it.

[Open the editor in your browser](edit/) [Linux downloads](https://gitlab.com/severin-lemaignan/texcraft/-/releases) [Windows and macOS (experimental)](https://github.com/skadge/texcraft/releases)
