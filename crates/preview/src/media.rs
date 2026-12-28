//! The videos a page places, and what the document asks of each: read from the page's annotations,
//! never opened or run here. Three ways a video gets on a slide:
//!
//! - a Movie annotation (ISO 32000-1 §12.5.6.17 and §13.4), as beamer's `\movie` writes it: a file
//!   beside the PDF. Its `autostart` is a second, invisible annotation whose page-open action plays
//!   the movie by its title (§12.6.4.9).
//! - a link that launches a file (§12.6.4.5) with options after a `?`, the convention of pdfpc's
//!   manual and of the pdfpc-movie package's: `talk.mp4?autostart&loop&noprogress&start=2&stop=5`,
//!   and `noaudio`.
//!   Any launch link is reported; whether its file is a video is for the caller to find out, from
//!   the file. Nothing is ever launched.
//! - a RichMedia annotation (Adobe Supplement to ISO 32000, BaseVersion 1.7, ExtensionLevel 3,
//!   §9.6), as `\includemedia` writes it: the file is inside the PDF, and the options are the
//!   player's variables (`FlashVars`), as media9's manual lists them.

use craft_pdf::syntax::Pdf;
use craft_pdf::syntax::object::{Array, Dict, Name, Object, ObjectIdentifier, Rect, Stream};

use crate::links::to_page;

/// At most this many annotations are looked at on a page, and assets in one of them.
const MAX_ANNOTATIONS: usize = 4096;
const MAX_ASSETS: usize = 256;
/// The largest file taken out of a PDF, once decoded.
const MAX_EMBEDDED: usize = 1 << 30;

/// Where a video's file is.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum MediaFile {
    /// A path as the PDF writes it (not checked), from the PDF's folder.
    Path(String),
    /// A file inside the PDF ([`crate::Document::embedded`]).
    Embedded(EmbeddedFile),
    /// An address on the network. TeXCraft fetches none.
    Web(String),
    /// A RichMedia annotation whose file is not in the PDF: the name it gives.
    NotEmbedded(String),
}

/// A file inside a PDF.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EmbeddedFile(ObjectIdentifier);

/// How the document says a video is on its page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Placed {
    Movie,
    /// A link that launches a file: a video only if its file is one.
    Launch,
    RichMedia,
}

/// How the document asks for a video to be played.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MediaOptions {
    /// Plays when its page is shown, without a click.
    pub autostart: bool,
    pub repeat: bool,
    /// No progress bar.
    pub no_progress: bool,
    pub muted: bool,
    /// The part to play, in seconds from the file's start.
    pub start: Option<f64>,
    pub stop: Option<f64>,
}

/// A video on a page.
#[derive(Debug, Clone, PartialEq)]
pub struct Media {
    /// Left, top, right, bottom, in points from the page's top left corner as displayed.
    pub rect: [f32; 4],
    pub placed: Placed,
    pub file: MediaFile,
    /// The file's name, for people.
    pub name: String,
    pub options: MediaOptions,
}

/// The videos of page `index` of `pdf`, and its links that launch a file.
pub(crate) fn media(pdf: &Pdf, index: usize) -> Vec<Media> {
    let Some(page) = pdf.pages().get(index) else { return Vec::new() };
    let Some(annots) = page.raw().get::<Array<'_>>(b"Annots") else { return Vec::new() };
    let annots: Vec<Dict<'_>> = annots.iter::<Dict<'_>>().take(MAX_ANNOTATIONS).collect();
    let opened = played_on_opening(&annots);
    let mut out = Vec::new();
    for annot in &annots {
        let kind = annot.get::<Name<'_>>(b"Subtype");
        let found = match kind.as_ref().map(AsRef::as_ref) {
            Some(b"Movie") => movie(annot, &opened).map(|(f, o)| (Placed::Movie, f, o)),
            Some(b"Link") => launch(annot).map(|(f, o)| (Placed::Launch, f, o)),
            Some(b"RichMedia") => rich_media(annot).map(|(f, name, o)| (Placed::RichMedia, (f, name), o)),
            _ => None,
        };
        let (Some((placed, (file, path), options)), Some(rect)) = (found, annot.get::<Rect>(b"Rect")) else { continue };
        let (x0, y0) = to_page(page, rect.x0, rect.y0);
        let (x1, y1) = to_page(page, rect.x1, rect.y1);
        let name = path.rsplit(['/', '\\']).next().unwrap_or(&path).to_owned();
        out.push(Media { rect: [x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)], placed, file, name, options });
    }
    out
}

/// The contents of a file inside `pdf`.
pub(crate) fn embedded(pdf: &Pdf, file: EmbeddedFile) -> Option<Vec<u8>> {
    let stream = pdf.xref().get::<Stream<'_>>(file.0)?;
    stream.decoded_within(MAX_EMBEDDED).ok().map(std::borrow::Cow::into_owned)
}

type Found = ((MediaFile, String), MediaOptions);

/// The titles of the movies the page plays when it opens.
fn played_on_opening(annots: &[Dict<'_>]) -> Vec<Vec<u8>> {
    let on_open = |annot: &Dict<'_>| {
        let actions = annot.get::<Dict<'_>>(b"AA")?;
        let action = [b"PO".as_slice(), b"PV"].iter().find_map(|k| actions.get::<Dict<'_>>(k))?;
        let is = |key: &[u8], value: &[u8]| action.get::<Name<'_>>(key).is_some_and(|n| n.as_ref() == value);
        // Play is the default operation.
        let plays = is(b"S", b"Movie") && (is(b"Operation", b"Play") || !action.contains_key(b"Operation"));
        plays.then(|| string(&action, b"T")).flatten()
    };
    annots.iter().filter_map(on_open).collect()
}

fn movie(annot: &Dict<'_>, opened: &[Vec<u8>]) -> Option<Found> {
    let path = file_name(&annot.get::<Dict<'_>>(b"Movie")?.get::<Object<'_>>(b"F")?)?;
    let mut options = MediaOptions { autostart: string(annot, b"T").is_some_and(|t| opened.contains(&t)), ..MediaOptions::default() };
    if let Some(a) = annot.get::<Dict<'_>>(b"A") {
        // Back and forth (Palindrome) is not played backwards: it starts again.
        options.repeat = a.get::<Name<'_>>(b"Mode").is_some_and(|m| matches!(m.as_ref(), b"Repeat" | b"Palindrome"));
        options.muted = a.get::<f64>(b"Volume").is_some_and(|v| v <= 0.0);
        options.start = seconds(&a, b"Start");
        options.stop = seconds(&a, b"Duration").map(|d| options.start.unwrap_or(0.0) + d);
    }
    Some((located(path), options))
}

/// A time of a movie's activation: `[value, units a second]`. A number alone is in the file's own
/// units, which are not known here.
fn seconds(dict: &Dict<'_>, key: &[u8]) -> Option<f64> {
    let mut parts = dict.get::<Array<'_>>(key)?.iter::<f64>().collect::<Vec<_>>().into_iter();
    let (value, scale) = (parts.next()?, parts.next()?);
    time(value / scale)
}

fn time(seconds: f64) -> Option<f64> {
    (seconds.is_finite() && seconds >= 0.0).then_some(seconds)
}

fn launch(annot: &Dict<'_>) -> Option<Found> {
    let action = annot.get::<Dict<'_>>(b"A")?;
    if action.get::<Name<'_>>(b"S")?.as_ref() != b"Launch" {
        return None;
    }
    let written = file_name(&action.get::<Object<'_>>(b"F")?)?;
    let written = written.strip_prefix("run:").unwrap_or(&written);
    let (path, asked) = written.split_once('?').unwrap_or((written, ""));
    let mut options = MediaOptions::default();
    for (key, value) in variables(asked) {
        match key {
            "autostart" => options.autostart = true,
            "loop" => options.repeat = true,
            "noprogress" => options.no_progress = true,
            "noaudio" => options.muted = true,
            "start" => options.start = value.parse().ok().and_then(time),
            "stop" => options.stop = value.parse().ok().and_then(time),
            _ => {}
        }
    }
    Some((located(path.to_owned()), options))
}

fn rich_media(annot: &Dict<'_>) -> Option<(MediaFile, String, MediaOptions)> {
    let content = annot.get::<Dict<'_>>(b"RichMediaContent")?;
    let mut files = Vec::new();
    if let Some(assets) = content.get::<Dict<'_>>(b"Assets") {
        assets_of(&assets, 0, &mut files);
    }
    let instance = content
        .get::<Array<'_>>(b"Configurations")
        .and_then(|c| c.iter::<Dict<'_>>().next())
        .and_then(|c| c.get::<Array<'_>>(b"Instances")?.iter::<Dict<'_>>().next());
    let asked = instance.and_then(|i| string(&i.get::<Dict<'_>>(b"Params")?, b"FlashVars")).map(|v| text(&v)).unwrap_or_default();
    let mut options = MediaOptions::default();
    let mut source = None;
    for (key, value) in variables(&asked) {
        let on = value == "true";
        match key {
            "source" | "src" => source = Some(value.to_owned()),
            "autoPlay" => options.autostart = on,
            "loop" => options.repeat = on,
            "hideBar" => options.no_progress = on,
            "muted" => options.muted |= on,
            "volume" => options.muted |= value.parse::<f64>().is_ok_and(|v| v <= 0.0),
            _ => {}
        }
    }
    // The player starts by itself only once its annotation is active, which is on a click unless
    // the page's opening does it.
    let condition =
        annot.get::<Dict<'_>>(b"RichMediaSettings").and_then(|s| s.get::<Dict<'_>>(b"Activation")).and_then(|a| a.get::<Name<'_>>(b"Condition"));
    options.autostart &= condition.is_some_and(|c| matches!(c.as_ref(), b"PO" | b"PV"));
    // Not a player of a video (a 3D scene, another application) when it names no file to play.
    let name = source?;
    let file = match files.iter().find(|(n, _)| *n == name) {
        Some((_, id)) => MediaFile::Embedded(*id),
        None if on_the_web(&name) => MediaFile::Web(name.clone()),
        None => MediaFile::NotEmbedded(name.clone()),
    };
    Some((file, name, options))
}

/// The files of a RichMedia annotation, by the names its player knows them by (a name tree).
fn assets_of(node: &Dict<'_>, depth: usize, out: &mut Vec<(String, EmbeddedFile)>) {
    if depth > 8 || out.len() >= MAX_ASSETS {
        return;
    }
    if let Some(names) = node.get::<Array<'_>>(b"Names") {
        let mut items = names.iter::<Object<'_>>();
        while let (Some(key), Some(spec)) = (items.next(), items.next()) {
            let (Object::String(key), Object::Dict(spec)) = (key, spec) else { continue };
            let file = spec.get::<Dict<'_>>(b"EF").and_then(|ef| [b"F".as_slice(), b"UF"].iter().find_map(|k| ef.get_ref(k)));
            if let Some(file) = file
                && out.len() < MAX_ASSETS
            {
                out.push((text(key.as_bytes()), EmbeddedFile(file.into())));
            }
        }
    }
    for kid in node.get::<Array<'_>>(b"Kids").iter().flat_map(Array::iter::<Dict<'_>>).take(MAX_ASSETS) {
        assets_of(&kid, depth + 1, out);
    }
}

/// `a=1&b&c=2`, taken apart.
fn variables(asked: &str) -> impl Iterator<Item = (&str, &str)> {
    asked.split('&').map(|part| {
        let (key, value) = part.split_once('=').unwrap_or((part, ""));
        (key.trim(), value.trim())
    })
}

fn on_the_web(path: &str) -> bool {
    // Two letters and more before `://`: `C:/` is a drive.
    path.split_once("://").is_some_and(|(scheme, _)| scheme.len() > 1 && !scheme.eq_ignore_ascii_case("file"))
}

fn located(path: String) -> (MediaFile, String) {
    let file = if on_the_web(&path) { MediaFile::Web(path.clone()) } else { MediaFile::Path(path.clone()) };
    (file, path)
}

/// The name in a file specification (§7.11.3): a string, or a dictionary with one.
fn file_name(spec: &Object<'_>) -> Option<String> {
    match spec {
        Object::String(s) => Some(text(s.as_bytes())),
        Object::Dict(d) => string(d, b"UF").or_else(|| string(d, b"F")).map(|b| text(&b)),
        _ => None,
    }
}

fn string(dict: &Dict<'_>, key: &[u8]) -> Option<Vec<u8>> {
    dict.get::<craft_pdf::syntax::object::String<'_>>(key).map(|s| s.as_bytes().to_vec())
}

/// A string's text: UTF-16 when marked so (§7.9.2.2), otherwise UTF-8, as TeX engines write file
/// names, or one character a byte.
fn text(bytes: &[u8]) -> String {
    if let Some(utf16) = bytes.strip_prefix(b"\xFE\xFF") {
        let units: Vec<u16> = utf16.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
        return String::from_utf16_lossy(&units);
    }
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    std::str::from_utf8(bytes).map_or_else(|_| bytes.iter().copied().map(char::from).collect(), str::to_owned)
}
