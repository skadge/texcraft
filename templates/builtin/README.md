# TeXCraft's own templates

Written for TeXCraft (2026-11-25), not taken from any other template, and dedicated to the public
domain under [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/): use them as you like.
Each folder is one template, listed in `../catalog.toml` with `source = { builtin = true }`, and
compiled into the app (`crates/templates/build.rs`), so it needs no download. Each builds with
retex; in the browser, the TeX Live packages a template uses are downloaded at its first build
(the article template's with the format, by the engine's warm-up: `crates/compile/src/warm_up.rs`).

`example/` is not a template but the example project the start page offers (Try an Example; its
catalogue category is `example`, which the gallery leaves out). Written for TeXCraft (2026-11-26)
under the same CC0-1.0 dedication: the text, the table and the TikZ figure are ours. Its one
citation is a real book, Britney C. Gallivan's *How to Fold Paper in Half Twelve Times* (2002),
whose loss formula it quotes as a fact with the reference in `references.bib`; nothing of the book
is copied. `crates/compile/tests/it/example.rs` builds it with retex and checks it is clean.

The beamer templates (`slides/`, `slides-dark/`, `slides-academic/`, `slides-bold/`,
`slides-code/`) were written for TeXCraft (2026-11-29) under the same CC0-1.0 dedication: their
colours, fonts and layouts are set in each preamble with beamer's own commands and TikZ, not
taken from another theme. `slides-code/` is adapted from retex's sample talk
(`samples/slides/slides.tex` in retex, CC0-1.0, by the same author) and uses TeX Live's
metropolis theme, which it loads and does not copy. The fonts are TeX Live's, loaded by name.

Each template's card in the gallery shows a page of its PDF, `../thumbnails/<id>.png` (its first,
or its catalogue entry's `thumbnail_page`), whole at its own shape; a template with a
`preview_page` also gets `<id>.preview.png`, which its card shows while hovered or focused. They
are made by `cargo xtask template-thumbnails`, which renders only the templates that changed since
(`../thumbnails/sources.toml` records a hash of what each was made from, and is committed with
the images); `cargo xtask template-thumbnails ID` renders one, `--all` every one. Run it after
changing a template, and commit the images and `sources.toml` with the change.
