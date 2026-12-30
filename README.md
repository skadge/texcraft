<p align="center">
  <img src="assets/app-icon/hicolor/256x256/apps/io.gitlab.severin_lemaignan.TeXCraft.png" width="128" height="128" alt="TeXCraft icon: an engraved blackbird on a gold tile">
</p>

<h1 align="center">TeXCraft</h1>

<p align="center">
  <b>An open-source LaTeX editor that shows the PDF as you type, written in Rust.</b>
</p>

<p align="center">
  A project of files, a source editor and the PDF side by side, rebuilt as you type by
  <a href="https://gitlab.com/severin-lemaignan/retex">retex</a>, a TeX engine written in Rust.
  It runs natively on Linux, macOS and Windows, and in the browser.
</p>

<p align="center">
  <a href="https://app.texcraft.online/"><img alt="Open the editor in your browser" src="https://img.shields.io/badge/%E2%96%B6%20open%20in%20your%20browser-texcraft-2563eb?style=for-the-badge"></a>
  &nbsp;
  <a href="#downloads"><img alt="Download for Linux, Windows or macOS" src="https://img.shields.io/badge/download-Linux%20%C2%B7%20Windows%20%C2%B7%20macOS-555555?style=for-the-badge"></a>
</p>

<p align="center">
  <img alt="Status: early development" src="https://img.shields.io/badge/status-early%20development-d6bc25?style=flat-square">
  <img alt="Written in pure Rust" src="https://img.shields.io/badge/pure-Rust-a08a10?style=flat-square&logo=rust&logoColor=white">
  <img alt="Runs on Linux, macOS, Windows and the web" src="https://img.shields.io/badge/runs%20on-Linux%20%C2%B7%20macOS%20%C2%B7%20Windows%20%C2%B7%20Web-555555?style=flat-square">
  <img alt="Engine: retex" src="https://img.shields.io/badge/engine-retex-555555?style=flat-square">
  <img alt="MCP server for agents" src="https://img.shields.io/badge/agents-MCP%20server-555555?style=flat-square">
  <img alt="License: MIT OR Apache-2.0" src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-555555?style=flat-square">
</p>

<br>

<p align="center">
  <img src="docs/images/editor-magazine.jpg" alt="TeXCraft with a magazine open: its files in the side panel, magazine.tex in the editor, and the cover in the PDF pane, a lion drawn in tiny lettering over a photograph of Barcelona" width="100%">
  <br><sub>A magazine with OpenType fonts, photographs, TikZ and MetaPost: retex's <code>samples/magazine</code></sub>
</p>

<p align="center">
  <a href="#a-look-around">A look around</a> ·
  <a href="#features">Features</a> ·
  <a href="#downloads">Downloads</a> ·
  <a href="#the-engine">The engine</a> ·
  <a href="#building-from-source">Building from source</a> ·
  <a href="#agents-and-scripts">Agents and scripts</a> ·
  <a href="#status-and-contributing">Status and contributing</a> ·
  <a href="#license-and-credits">License</a>
</p>

## A look around

<table>
<tr>
<td width="50%" valign="top">
  <img src="docs/images/formatted.png" alt="The Formatted view of the example paper: headings, a formula, references as chips and a table, beside the same page of the PDF" width="100%">
  <p align="center"><sub><b>Formatted view</b>: the same file without the markup, with formulas and tables you edit in place</sub></p>
</td>
<td width="50%" valign="top">
  <img src="docs/images/paper-dark.png" alt="The dark theme with a two-column research paper: its sections in the outline, the source with a preview of the formula at the caret, and the PDF" width="100%">
  <p align="center"><sub><b>Dark theme</b>, with a preview of the formula at the caret</sub></p>
</td>
</tr>
<tr>
<td width="50%" valign="top">
  <img src="docs/images/slides.png" alt="A beamer talk in the Formatted view: slide 2 as a card with its title and bullet points, beside the PDF of the same slide" width="100%">
  <p align="center"><sub><b>Slides</b>: a beamer talk as cards, beside the PDF</sub></p>
</td>
<td width="50%" valign="top">
  <img src="docs/images/references.png" alt="A .bib file as a table of six references with authors, titles, years and citation counts; the selected one has a form for its fields below" width="100%">
  <p align="center"><sub><b>References</b>: a <code>.bib</code> file as a table</sub></p>
</td>
</tr>
<tr>
<td width="50%" valign="top">
  <img src="docs/images/review.png" alt="Comments on a project: a thread between Ben and Ada about a sentence of the abstract, and a comment on a chart, outlined on the PDF page" width="100%">
  <p align="center"><sub><b>Comments</b>, on the text or on the PDF</sub></p>
</td>
<td width="50%" valign="top">
  <img src="docs/images/log-dark.png" alt="The build log: an undefined command, a misspelt reference and a misspelt citation, each with its line and, for the last two, the name probably meant" width="100%">
  <p align="center"><sub><b>Build log</b>: what went wrong, where, and often how to fix it</sub></p>
</td>
</tr>
<tr>
<td colspan="2" valign="top">
  <img src="docs/images/start.png" alt="The start page: six projects as cards with their first page, and New Project, Open Folder, Import and the templates on the right" width="100%">
  <p align="center"><sub><b>Start page</b>: your projects and the templates</sub></p>
</td>
</tr>
</table>

## Features

**Writing**
- A source editor made for LaTeX: completion of commands, labels and citations, errors marked in the text with quick fixes, search and replace across the project, folding, several carets, colour schemes and Vim key bindings.
- A formatted view of the same file, where you edit text, headings, lists, figures and tables without seeing the markup. Each edit is a small change to the source.
- Spell checking that skips commands, maths and code; on the desktop, English grammar checking too.
- `.bib` files as a table you can sort, search and edit. References can be added from a DOI or an arXiv number.
- Beamer slides shown as cards that you edit in place and drag into order.

**The PDF**
- It is rebuilt as you type, and keeps its place. Ctrl+click goes from the source to the PDF and back.
- Find text in it, zoom up to 10000 %, or move it to a second screen.
- Present slides with a presenter view on your screen (notes, next slide, timer, laser pointer, marker), and videos that play on the slides.
- Errors and warnings are explained in words, with a link to the line.

**Output**
- Export to DOCX, ODT, PPTX, ODP, HTML, EPUB and Markdown; an equation or a TikZ figure can be saved as SVG.
- PDF/X for print, with bleed, crop marks and pre-flight checks.
- PDF/UA, a tagged PDF for screen readers, checked as it is built.

**Projects and collaboration**
- A project is a folder on your disk, or kept in your browser. Its history is a git repository: compare versions and restore them.
- Sync with GitLab or GitHub, gitlab.com, github.com or your own server; from the desktop, also with Overleaf and other git servers.
- Comments on the text or on the PDF, and suggested changes, saved with the project.
- Live collaboration (experimental): several people write in the same files at once, through the project's repository on GitLab or GitHub, in the browser and on the desktop.
- 26 templates: journal and conference articles, theses, slides, posters, CVs and letters.

**AI, if you want it (desktop)**
- Nothing shows until you connect a model, a service or one on your own computer. Settings list what each kind of request sends, with a switch for each.
- It can explain an error, rewrite a passage, draft a table or a diagram, or answer questions about the project.

The interface is in English, German, Spanish, French, Italian, Dutch and Portuguese. It works from the keyboard and with a screen reader, and has a layout for phones. The [user guide](https://texcraft.online/guide/) explains every part of it; in the app it is Help › User Guide (F1).

## Downloads

| | |
|---|---|
| **Browser** | [app.texcraft.online](https://app.texcraft.online/): nothing to install and no account. The engine runs in the page, and projects stay in your browser. |
| **Linux** (x86_64) | An AppImage (needs glibc 2.35 or newer: Ubuntu 22.04, Debian 12, Fedora 36 and later) and a Flatpak bundle. |
| **Windows** (x86_64) | A zip. |
| **macOS** (Apple Silicon or Intel) | An app, one for each. |

All of them are on the [releases page](https://github.com/skadge/texcraft/releases). What changed in each release is in [CHANGELOG.md](CHANGELOG.md).

The Windows and macOS builds are not signed, so the system objects the first time you start them:
- on Windows, choose More info › Run anyway;
- on macOS, try to open the app once, then choose Open Anyway in System Settings › Privacy & Security. Before macOS 15, a right-click on the app and Open is enough.

An organisation can run the browser version for its own people: see [Hosting TeXCraft](#hosting-texcraft).

## The engine

TeXCraft typesets with [retex](https://gitlab.com/severin-lemaignan/retex), a reimplementation of LuaLaTeX in Rust that runs inside the editor.

- **No TeX installation needed.** The desktop app carries the TeX Live packages that common documents use, and these build without a network. Other packages are downloaded from TeX Live when a document needs them; the desktop app asks the first time. An installed TeX Live is used first (2025 or 2026).
- **No external programs.** BibTeX, biber, makeindex and minted's highlighting are built in, and run as many times as the document needs.
- **More image formats.** `\includegraphics` takes SVG (without Inkscape or `-shell-escape`), WebP, GIF, TIFF and JPEG 2000, besides PNG, JPEG and PDF; on the desktop also JPEG XL.
- **Documents that run other programs**, as pyluatex's do, work on the desktop once you allow it for the project. It is off by default.

What TeXCraft uses of retex, and asks of it, is in [`docs/retex-changes.md`](docs/retex-changes.md).

## Building from source

You need Rust 1.95 (`rust-toolchain.toml` selects it) and a C compiler. On Debian and Ubuntu, install these first:

```sh
sudo apt install build-essential pkg-config libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev \
  libxrandr-dev libxi-dev libgl1-mesa-dev libfontconfig1-dev libgtk-3-dev
```

Then:

```sh
git clone https://gitlab.com/severin-lemaignan/texcraft
cd texcraft

cargo xtask texlive-bundle                                        # TeX Live packages beside the programs
cargo run --release -p texcraft                                   # start page
cargo run --release -p texcraft -- examples/article               # open a project folder
cargo run --release -p texcraft-cli -- compile examples/article   # build without a window
cargo xtask ci                                                    # fmt, clippy, tests, layering, wasm32 build
```

- `texlive-bundle` copies `retex-core-2026.tar.xz`, the built-in packages, into `target/debug/` and `target/release/` (`--out DIR` for another folder). Without it, TeXCraft uses your TeX Live, or downloads what it needs.
- The interface's font, Inter, comes from [storytold/craft-fonts](https://github.com/storytold/craft-fonts), which is optional: clone it into `./craft-fonts`. Without it, egui's own fonts are used.

The code is in `crates/{project, buffer, latex, compile, preview, history, forge, gitwire, review, templates, vim, wasi, engine, ui-egui, mcp}` and `apps/{texcraft, texcraft-cli, texcraft-web}`. The egui interface is a crate of its own, and nothing below it depends on egui (`cargo xtask layers` checks this). [`docs/design.md`](docs/design.md) describes the interface's look, and [`docs/releasing.md`](docs/releasing.md) how a release is made.

## Agents and scripts

`texcraft-cli compile` builds a project without a window. `texcraft-cli mcp` is an MCP server that gives an agent the editor's commands, limited to the folders you name. For example, with Claude Code:

```sh
claude mcp add texcraft -- /path/to/texcraft-cli mcp --automation-read-root /work/thesis --automation-write-root /work/thesis
```

It refuses to start without both folders. An open window can be driven too: start it with `texcraft --control` ([`docs/control-protocol.md`](docs/control-protocol.md)).

## Status and contributing

TeXCraft is young and changes quickly, with a release every few days. It is used daily on Linux, and users have tested it on Windows and macOS. Some new features have only been through TeXCraft's own tests so far.

Being worked on: live collaboration, which is new and experimental, more of the formatted view, grammar checking and AI in the browser, and translations reviewed by native speakers. [`docs/ROADMAP.md`](docs/ROADMAP.md) lists what is done and what is planned.

Please report problems and ideas in the [GitHub issues](https://github.com/skadge/texcraft/issues). The main repository is on [GitLab](https://gitlab.com/severin-lemaignan/texcraft), mirrored on [GitHub](https://github.com/skadge/texcraft). The rules for contributors, human or not, and the checks to run are in [`AGENTS.md`](AGENTS.md).

## Hosting TeXCraft

A university, a research institution or anyone else can run TeXCraft's browser app for their own
people: it is a folder of static files. [HOSTING_TEXCRAFT.md](HOSTING_TEXCRAFT.md) explains how to
serve it, how to choose the forges it offers (`texcraft.toml`: your own GitLab, with or without
gitlab.com and github.com), how to register it on your forge, how to host the TeX Live packages it
downloads, and how to set up the desktop app on managed computers.

## License and credits

TeXCraft is dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option. Copyright (c) 2026 the TeXCraft contributors. Required notices are in [NOTICE](NOTICE).

The typesetting engine and language server are [retex](https://gitlab.com/severin-lemaignan/retex) (CC0-1.0). The interface builds on the Craft shared libraries ([storytold/craft-libs](https://github.com/storytold/craft-libs), MIT OR Apache-2.0) and egui.

Bundled fonts, icons and other assets keep their own open licenses; each one is listed with its author, source and license in [ATTRIBUTION.md](ATTRIBUTION.md). The screenshots show retex's samples and TeXCraft's own example project and templates, all CC0-1.0.

The app icon (an engraved blackbird on TeXCraft gold, `#d6bc25`) is the project owner's original artwork; its palette and files are in [`assets/app-icon/`](assets/app-icon/README.md).
