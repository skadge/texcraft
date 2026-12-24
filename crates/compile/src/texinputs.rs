//! The person's own `TEXINPUTS` for a build (#244). Builds run in a copy of the project, so an
//! entry that leaves the project (`../styles//`) would be searched beside the copy: it is made
//! absolute, from the main document's real folder, where a TeX run finds it. The other entries
//! stay as written: those of the project are searched in the copy, which has the unsaved edits.

use std::path::Path;

/// What a build of the document `main` (its path in the project) takes in place of the
/// environment's `TEXINPUTS`, for a project in the folder `project`; `None` when that is right
/// as it is.
pub(crate) fn for_build(project: Option<&Path>, main: &str) -> Option<String> {
    let value = std::env::var("TEXINPUTS").ok()?;
    let project = std::path::absolute(project?).ok()?;
    resolved(&value, project.to_str()?, main, cfg!(windows))
}

/// `value` with its entries that leave the project made absolute; `None` when there is none.
fn resolved(value: &str, project: &str, main: &str, windows: bool) -> Option<String> {
    let sep = if windows { ';' } else { ':' };
    // Windows takes no `..` after a verbatim path's prefix.
    let project = project.strip_prefix(r"\\?\").filter(|p| windows && p.as_bytes().get(1) == Some(&b':')).unwrap_or(project);
    let project = project.trim_end_matches(|c| is_slash(c, windows));
    let folder = main.rsplit_once('/').map_or("", |(folder, _)| folder);
    let base = if folder.is_empty() { project.to_owned() } else { format!("{project}/{folder}") };
    // kpathsea has no way to write these in a folder's name.
    if base.contains([sep, '$', '{', '}']) {
        log::warn!("TEXINPUTS: folders relative to {base} cannot be searched, for a character in its name");
        return None;
    }
    let depth = folder.split('/').filter(|part| !part.is_empty()).count();
    let mut changed = false;
    let entries: Vec<String> = value
        .split(sep)
        .map(|entry| {
            let (only_listed, path) = entry.strip_prefix("!!").map_or(("", entry), |path| ("!!", path));
            if !leaves(path, depth, windows) {
                return entry.to_owned();
            }
            changed = true;
            format!("{only_listed}{base}/{path}")
        })
        .collect();
    changed.then(|| entries.join(&sep.to_string()))
}

fn is_slash(c: char, windows: bool) -> bool {
    c == '/' || windows && c == '\\'
}

/// Whether the relative `path`, from a folder `depth` folders down in the project, goes above
/// the project's folder.
fn leaves(path: &str, mut depth: usize, windows: bool) -> bool {
    let drive = windows && path.as_bytes().get(1) == Some(&b':');
    if drive || path.starts_with(|c| is_slash(c, windows) || matches!(c, '~' | '$')) {
        return false;
    }
    for part in path.split(|c| is_slash(c, windows)) {
        match part {
            "" | "." => {}
            ".." if depth == 0 => return true,
            ".." => depth -= 1,
            _ => depth += 1,
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::resolved;

    #[test]
    fn entries_that_leave_the_project_are_searched_from_its_real_folder() {
        let unix = |value, main| resolved(value, "/home/me/paper", main, false);
        assert_eq!(unix(".:../styles//:", "main.tex").as_deref(), Some(".:/home/me/paper/../styles//:"));
        assert_eq!(unix(":!!./../a:/abs/../b", "main.tex").as_deref(), Some(":!!/home/me/paper/./../a:/abs/../b"));
        // From a main document in a folder, `..` is still the project, and the copy has it.
        assert_eq!(unix("../styles:../../shared:", "text/main.tex").as_deref(), Some("../styles:/home/me/paper/text/../../shared:"));
        for same in ["", ":", "./style//:", "a/../b:", "/abs//:", "~/../x:", "$HOME/../x:"] {
            assert_eq!(unix(same, "main.tex"), None, "{same}");
        }
    }

    #[test]
    fn windows_paths_have_both_slashes_and_drives() {
        let windows = |value, project| resolved(value, project, "main.tex", true);
        assert_eq!(windows(r".;..\styles//;", r"C:\me\paper").as_deref(), Some(r".;C:\me\paper/..\styles//;"));
        assert_eq!(windows("../styles;", r"\\?\C:\me\paper").as_deref(), Some(r"C:\me\paper/../styles;"));
        assert_eq!(windows(r"C:\a\..\..\b;\\server\..\c;.\d;", r"C:\me\paper"), None);
    }

    #[test]
    fn a_project_folder_kpathsea_cannot_be_given_leaves_the_path_alone() {
        assert_eq!(resolved("../styles:", "/home/me/a:b", "main.tex", false), None);
        assert_eq!(resolved("../styles:", "/home/me/${x}", "main.tex", false), None);
    }
}
