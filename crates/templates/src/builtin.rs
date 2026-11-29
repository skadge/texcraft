//! TeXCraft's own templates, embedded at build time from `templates/builtin/<id>/` (CC0-1.0):
//! offered offline and in the browser with no download.

/// Every file of every built-in template: the template's id, the file's path in the project, its
/// bytes.
static FILES: &[(&str, &str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/builtin.rs"));

/// Each template's thumbnails: the file's name without `.png` (`<id>` or `<id>.preview`) and the
/// PNG's bytes.
static THUMBNAILS: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/thumbnails.rs"));

/// The thumbnail named `name` (`<id>` or `<id>.preview`), if there is one.
pub fn thumbnail(name: &str) -> Option<&'static [u8]> {
    THUMBNAILS.iter().find(|(t, _)| *t == name).map(|(_, bytes)| *bytes)
}

/// The files of built-in template `id` (path in the project, bytes), or none for another id.
pub fn files(id: &str) -> Vec<(String, Vec<u8>)> {
    FILES.iter().filter(|(t, _, _)| *t == id).map(|(_, path, bytes)| ((*path).to_owned(), bytes.to_vec())).collect()
}
