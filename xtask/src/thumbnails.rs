//! `cargo xtask template-thumbnails [ID]`: each template's thumbnail, the first page of its PDF.
//!
//! Every template of the catalogue (or the one named) is fetched as the app fetches it (TeX
//! Live's need the network), built with `texcraft-cli compile`, and its first page rendered by
//! texcraft-preview at twice the size the gallery's cards show it. A page taller than the cards'
//! 16:9 picture (a paper) keeps its top, where its title is; a slide is whole. The result is
//! written to `templates/thumbnails/<id>.png`, which `crates/templates` compiles in.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

/// The thumbnail's width in pixels: twice the card's picture, for screens at 2×.
const WIDTH: u32 = 304;
/// Its tallest: the 16:9 of a slide at that width.
const HEIGHT: u32 = WIDTH * 9 / 16;
/// The page is rendered this many times larger, then averaged down, for smooth edges.
const OVERSAMPLE: u32 = 3;

/// The release `texcraft-cli`, built first (in `CARGO_TARGET_DIR` when it is set).
fn cli() -> Result<PathBuf, String> {
    super::run(env!("CARGO"), &["build", "--release", "-q", "-p", "texcraft-cli"])?;
    let target = std::env::var_os("CARGO_TARGET_DIR").map(PathBuf::from).unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../target"));
    Ok(target.join("release").join(if cfg!(windows) { "texcraft-cli.exe" } else { "texcraft-cli" }))
}

pub(crate) fn run(only: Option<&str>) -> Result<(), String> {
    let catalog = texcraft_templates::Catalog::builtin().map_err(|e| e.to_string())?;
    let scratch = std::env::temp_dir().join(format!("texcraft-thumbnails-{}", std::process::id()));
    let store = texcraft_templates::Store::new(scratch.join("store"));
    let cli = cli()?;
    let out_dir = super::root().join("templates/thumbnails");
    std::fs::create_dir_all(&out_dir).map_err(|e| format!("{}: {e}", out_dir.display()))?;
    let mut failed = Vec::new();
    for t in catalog.templates().iter().filter(|t| !t.is_example() && only.is_none_or(|id| t.id == id)) {
        match thumbnail(&cli, &store, t, &scratch, &out_dir) {
            Ok(path) => eprintln!("ok {} ({})", t.id, path.display()),
            Err(e) => {
                eprintln!("FAIL {}: {e}", t.id);
                failed.push(t.id.clone());
            }
        }
    }
    let _ = std::fs::remove_dir_all(&scratch);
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
    let [w, _] = doc.page_sizes().first().copied().ok_or("the PDF has no page")?;
    let big = doc.render(0, (WIDTH * OVERSAMPLE) as f32 / w).map_err(|e| format!("{e:?}"))?;
    let (width, height, rgb) = shrink(&big, OVERSAMPLE, HEIGHT * OVERSAMPLE);
    let path = out_dir.join(format!("{}.png", t.id));
    write_png(&path, width, height, &rgb)?;
    Ok(path)
}

/// `image`'s top `max_height` rows at most, each `k`×`k` square of pixels averaged into one, as
/// RGB (the page is opaque: rendered on white).
fn shrink(image: &texcraft_preview::Image, k: u32, max_height: u32) -> (u32, u32, Vec<u8>) {
    let width = image.width / k;
    let height = image.height.min(max_height) / k;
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
