//! `cargo xtask template-thumbnails [ID | --all]`: each template's thumbnail, a page of its PDF.
//!
//! Without an argument only the templates that changed since their thumbnails were made are
//! rendered: `templates/thumbnails/sources.toml` keeps a hash of what each was made from (its
//! catalogue entry, its files when they are ours, the render's size); a template whose hash
//! matches is skipped, and the records and images of templates gone from the catalogue are
//! dropped. `ID` renders that one, `--all` every one.
//!
//! Every template of the catalogue (or the one named) is fetched as the app fetches it (TeX
//! Live's need the network), built with `texcraft-cli compile`, and a page rendered by
//! texcraft-preview at twice the size the gallery's cards show it: its first, or its
//! `thumbnail_page` when the first says little (a journal's graphical abstract). The page is
//! whole, at its own shape: a slide 304 pixels wide, a paper or a poster 360 high. The result is
//! written to `templates/thumbnails/<id>.png`, which `crates/templates` compiles in. A template
//! with a `preview_page` also gets that page, as `<id>.preview.png`.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

/// The thumbnail's widest, in pixels: twice the card's picture, for screens at 2×.
const WIDTH: u32 = 304;
/// Its tallest: twice the card's tallest picture.
const HEIGHT: u32 = 360;
/// The page is rendered this many times larger, then averaged down, for smooth edges.
const OVERSAMPLE: u32 = 3;

/// The release `texcraft-cli`, built first (in `CARGO_TARGET_DIR` when it is set).
fn cli() -> Result<PathBuf, String> {
    super::run(env!("CARGO"), &["build", "--release", "-q", "-p", "texcraft-cli"])?;
    let target = std::env::var_os("CARGO_TARGET_DIR").map(PathBuf::from).unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../target"));
    Ok(target.join("release").join(if cfg!(windows) { "texcraft-cli.exe" } else { "texcraft-cli" }))
}

/// Which templates to render.
pub(crate) enum Which<'a> {
    /// Those whose record in `sources.toml` no longer matches (new or changed).
    Changed,
    /// Every one.
    All,
    /// This one, whatever its record says.
    One(&'a str),
}

impl<'a> Which<'a> {
    pub(crate) fn from_arg(arg: Option<&'a str>) -> Self {
        match arg {
            None => Which::Changed,
            Some("--all") => Which::All,
            Some(id) => Which::One(id),
        }
    }
}

/// The record of what each thumbnail was made from, beside them.
const SOURCES: &str = "sources.toml";

/// What `t`'s thumbnails depend on, hashed: its catalogue entry (with its source, its pages and,
/// for TeX Live's, the package it comes from), its files when they are ours, and the render's size.
fn source_hash(t: &texcraft_templates::Template) -> String {
    let mut bytes = serde_json::to_vec(t).unwrap_or_default();
    bytes.extend(format!("{WIDTH}x{HEIGHT}x{OVERSAMPLE}").as_bytes());
    for (path, data) in t.builtin_files() {
        bytes.extend(path.as_bytes());
        bytes.extend((data.len() as u64).to_le_bytes());
        bytes.extend(&data);
    }
    format!("{:016x}", super::fnv(&bytes))
}

/// The records of `sources.toml`: `id = "hash"` lines.
fn read_sources(path: &Path) -> std::collections::BTreeMap<String, String> {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    text.lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| (k.trim().trim_matches('"').to_owned(), v.trim().trim_matches('"').to_owned()))
        .collect()
}

fn write_sources(path: &Path, records: &std::collections::BTreeMap<String, String>) -> Result<(), String> {
    let mut text = String::from(
        "# What each thumbnail was made from (`cargo xtask template-thumbnails`): a hash of the\n\
         # template's catalogue entry, its files when they are TeXCraft's, and the render's size.\n\
         # A template whose hash no longer matches is rendered again.\n",
    );
    for (id, hash) in records {
        text.push_str(&format!("\"{id}\" = \"{hash}\"\n"));
    }
    std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
}

pub(crate) fn run(which: Which<'_>) -> Result<(), String> {
    let catalog = texcraft_templates::Catalog::builtin().map_err(|e| e.to_string())?;
    let out_dir = super::root().join("templates/thumbnails");
    std::fs::create_dir_all(&out_dir).map_err(|e| format!("{}: {e}", out_dir.display()))?;
    let sources = out_dir.join(SOURCES);
    let old = read_sources(&sources);
    let templates: Vec<_> = catalog.templates().iter().filter(|t| !t.is_example()).collect();
    if let Which::One(id) = which
        && !templates.iter().any(|t| t.id == id)
    {
        return Err(format!("there is no template `{id}`"));
    }
    // Records of templates no longer in the catalogue go, with their images.
    let mut records: std::collections::BTreeMap<String, String> =
        old.iter().filter(|(id, _)| templates.iter().any(|t| &t.id == *id)).map(|(k, v)| (k.clone(), v.clone())).collect();
    for id in old.keys().filter(|id| !records.contains_key(*id)) {
        for name in [format!("{id}.png"), format!("{id}.preview.png")] {
            let _ = std::fs::remove_file(out_dir.join(name));
        }
        eprintln!("dropped {id} (no longer in the catalogue)");
    }
    let wanted: Vec<_> = templates
        .iter()
        .filter(|t| match which {
            Which::All => true,
            Which::One(id) => t.id == id,
            Which::Changed => old.get(&t.id) != Some(&source_hash(t)) || !out_dir.join(format!("{}.png", t.id)).is_file(),
        })
        .collect();
    for t in templates.iter().filter(|t| !wanted.iter().any(|w| w.id == t.id)) {
        eprintln!("skipped {} (unchanged)", t.id);
    }
    let mut failed = Vec::new();
    if !wanted.is_empty() {
        let scratch = std::env::temp_dir().join(format!("texcraft-thumbnails-{}", std::process::id()));
        let store = texcraft_templates::Store::new(scratch.join("store"));
        let cli = cli()?;
        for t in wanted {
            match thumbnail(&cli, &store, t, &scratch, &out_dir) {
                Ok(path) => {
                    records.insert(t.id.clone(), source_hash(t));
                    eprintln!("rendered {} ({})", t.id, path.display());
                }
                Err(e) => {
                    eprintln!("FAIL {}: {e}", t.id);
                    failed.push(t.id.clone());
                }
            }
        }
        let _ = std::fs::remove_dir_all(&scratch);
    }
    write_sources(&sources, &records)?;
    if failed.is_empty() { Ok(()) } else { Err(format!("no thumbnail for: {}", failed.join(", "))) }
}

fn thumbnail(
    cli: &Path,
    store: &texcraft_templates::Store,
    t: &texcraft_templates::Template,
    scratch: &Path,
    out_dir: &Path,
) -> Result<PathBuf, String> {
    let dir = store.fetch(t).map_err(|e| e.to_string())?;
    let pdf = scratch.join(format!("{}.pdf", t.id));
    let built = Command::new(cli)
        .args(["compile", &dir.display().to_string(), "--output", &pdf.display().to_string()])
        .output()
        .map_err(|e| format!("texcraft-cli: {e}"))?;
    if !built.status.success() || !pdf.is_file() {
        let log = String::from_utf8_lossy(&built.stderr);
        return Err(log.lines().filter(|l| l.contains("error")).take(5).collect::<Vec<_>>().join("\n"));
    }
    let bytes = std::fs::read(&pdf).map_err(|e| format!("{}: {e}", pdf.display()))?;
    let doc = texcraft_preview::Document::open(Arc::new(bytes)).map_err(|e| format!("{e:?}"))?;
    let path = out_dir.join(format!("{}.png", t.id));
    page(&doc, t.thumbnail_page.unwrap_or(1).saturating_sub(1) as usize, &path)?;
    let preview = out_dir.join(format!("{}.preview.png", t.id));
    match t.preview_page {
        Some(n) => page(&doc, n.saturating_sub(1) as usize, &preview)?,
        None if preview.exists() => std::fs::remove_file(&preview).map_err(|e| format!("{}: {e}", preview.display()))?,
        None => {}
    }
    Ok(path)
}

/// Page `index` (from 0) of `doc`, rendered and written to `path`.
fn page(doc: &texcraft_preview::Document, index: usize, path: &Path) -> Result<(), String> {
    let [w, h] = doc.page_sizes().get(index).copied().ok_or_else(|| format!("the PDF has no page {}", index + 1))?;
    // As large as fits WIDTH × HEIGHT, at the page's own shape.
    let scale = (WIDTH as f32 / w).min(HEIGHT as f32 / h) * OVERSAMPLE as f32;
    let big = doc.render(index, scale).map_err(|e| format!("{e:?}"))?;
    let (width, height, rgb) = shrink(&big, OVERSAMPLE);
    write_png(path, width, height, &rgb)
}

/// `image` with each `k`×`k` square of pixels averaged into one, as RGB (the page is opaque:
/// rendered on white).
fn shrink(image: &texcraft_preview::Image, k: u32) -> (u32, u32, Vec<u8>) {
    let width = image.width / k;
    let height = image.height / k;
    let mut rgb = Vec::with_capacity((width * height * 3) as usize);
    for y in 0..height {
        for x in 0..width {
            let mut sum = [0u32; 3];
            for dy in 0..k {
                for dx in 0..k {
                    let i = (((y * k + dy) * image.width + x * k + dx) * 4) as usize;
                    for (c, s) in sum.iter_mut().enumerate() {
                        *s += u32::from(image.rgba.get(i + c).copied().unwrap_or(255));
                    }
                }
            }
            rgb.extend(sum.iter().map(|s| (s / (k * k)) as u8));
        }
    }
    (width, height, rgb)
}

fn write_png(path: &Path, width: u32, height: u32, rgb: &[u8]) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::High);
    let mut writer = encoder.write_header().map_err(|e| format!("{}: {e}", path.display()))?;
    writer.write_image_data(rgb).map_err(|e| format!("{}: {e}", path.display()))
}
