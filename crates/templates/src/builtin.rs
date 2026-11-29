//! TeXCraft's own templates, embedded at build time from `templates/builtin/<id>/` (CC0-1.0):
//! offered offline and in the browser with no download.

/// Every file of every built-in template: the template's id, the file's path in the project, its
/// bytes.
static FILES: &[(&str, &str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/builtin.rs"));

/// Each template's thumbnail: its id and the PNG's bytes.
static THUMBNAILS: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/thumbnails.rs"));

/// The thumbnail of template `id`, if it has one.
pub fn thumbnail(id: &str) -> Option<&'static [u8]> {
    THUMBNAILS.iter().find(|(t, _)| *t == id).map(|(_, bytes)| *bytes)
}

/// The files of built-in template `id` (path in the project, bytes), or none for another id.
pub fn files(id: &str) -> Vec<(String, Vec<u8>)> {
    FILES.iter().filter(|(t, _, _)| *t == id).map(|(_, path, bytes)| ((*path).to_owned(), bytes.to_vec())).collect()
}
