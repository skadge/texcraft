use texcraft_templates::Catalog;

#[test]
fn the_builtin_catalogue_parses_and_every_template_has_its_main_file() {
    let catalog = Catalog::builtin().unwrap();
    assert!(!catalog.templates().is_empty());
    for t in catalog.templates() {
        assert!(t.project_paths().iter().any(|(_, project)| *project == t.main), "{}", t.id);
    }
}

#[test]
fn a_file_path_that_leaves_its_folder_is_refused() {
    let text = r#"
[[template]]
id = "x"
title = "x"
publisher = "x"
category = "journal"
kind = "article"
source = { texlive = "x" }
files = ["../../etc/passwd", "main.tex"]
main = "main.tex"
licence = "MIT"
"#;
    assert!(Catalog::parse(text).is_err());
}

#[test]
fn files_keep_their_layout_relative_to_the_main_files_folder() {
    let text = r#"
[[template]]
id = "x"
title = "x"
publisher = "x"
category = "report"
kind = "article"
source = { texlive = "x" }
files = ["samples/paper.tex", "samples/refs.bib", "samples/graphics/fig.png"]
main = "paper.tex"
licence = "MIT"
"#;
    let catalog = Catalog::parse(text).unwrap();
    let paths: Vec<String> = catalog.templates()[0].project_paths().into_iter().map(|(_, p)| p).collect();
    assert_eq!(paths, ["paper.tex", "refs.bib", "graphics/fig.png"]);
}

#[test]
fn every_builtin_template_is_compiled_in_and_kept_without_a_download() {
    let catalog = Catalog::builtin().unwrap();
    let builtin: Vec<_> = catalog.templates().iter().filter(|t| t.is_builtin()).collect();
    assert!(!builtin.is_empty());
    let dir = std::env::temp_dir().join(format!("texcraft-builtin-{}", std::process::id()));
    let store = texcraft_templates::Store::new(&dir);
    for t in builtin {
        let files = t.builtin_files();
        for (_, path) in t.project_paths() {
            assert!(files.iter().any(|(p, _)| *p == path), "{}: {path} is listed but not compiled in", t.id);
        }
        assert!(store.available(t), "{} is not offered offline", t.id);
        let kept = store.fetch(t).unwrap_or_else(|e| panic!("{}: {e}", t.id));
        assert!(kept.join(&t.main).is_file(), "{}: its main file was not written", t.id);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn every_template_says_what_it_is_for_and_the_example_needs_no_download() {
    let catalog = Catalog::builtin().unwrap();
    for t in catalog.templates() {
        assert!(!t.description.trim().is_empty(), "{} has no description for its card", t.id);
    }
    let examples: Vec<_> = catalog.templates().iter().filter(|t| t.is_example()).collect();
    assert_eq!(examples.len(), 1, "the start page offers one example project");
    assert!(examples[0].is_builtin(), "the example must work offline and in the browser");
}

/// A PNG's width and height, from its header.
fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let sig = bytes.get(..8)?;
    if sig != b"\x89PNG\r\n\x1a\n" {
        return None;
    }
    let w = u32::from_be_bytes(bytes.get(16..20)?.try_into().ok()?);
    let h = u32::from_be_bytes(bytes.get(20..24)?.try_into().ok()?);
    Some((w, h))
}

#[test]
fn every_template_offered_has_a_thumbnail_and_a_slides_keeps_its_widescreen_shape() {
    let catalog = Catalog::builtin().unwrap();
    let ratio = |png: &[u8], what: &str| {
        let (w, h) = png_size(png).unwrap_or_else(|| panic!("{what} is not a PNG"));
        w as f32 / h as f32
    };
    for t in catalog.templates().iter().filter(|t| !t.is_example()) {
        let png = t.thumbnail().unwrap_or_else(|| panic!("{} has no thumbnail (cargo xtask template-thumbnails {})", t.id, t.id));
        let shape = ratio(png, &t.id);
        if t.category == "slides" {
            // 16:9, within a pixel's rounding: the slide whole, not cut to another shape.
            assert!((shape - 16.0 / 9.0).abs() < 0.02, "{}'s thumbnail is not a slide's shape", t.id);
        }
        match (t.preview_page, t.preview()) {
            (Some(_), Some(preview)) => assert!((ratio(preview, &t.id) - shape).abs() < 0.02, "{}'s two pictures differ in shape", t.id),
            (Some(_), None) => panic!("{} has a preview page but no picture of it (cargo xtask template-thumbnails {})", t.id, t.id),
            (None, Some(_)) => panic!("{} has a picture of a preview page it does not name", t.id),
            (None, None) => {}
        }
    }
}
