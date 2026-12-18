//! A save whose file reached its place counts as written, even when craft-atomic could not flush
//! the folder after the rename (its `NotFlushed`): the document must not stay unsaved while its
//! file is on disk. A write that did not happen is still an error.

use std::fs::File;
use std::io;
use std::path::Path;

use craft_atomic::{AtomicFs, NewFilePermissions, RealFs, RenameRetry};

/// The real file system, whose folder flush fails (a file system that refuses it).
struct NoFolderFlush;

impl AtomicFs for NoFolderFlush {
    fn create_new(&self, path: &Path, permissions: NewFilePermissions) -> io::Result<File> {
        RealFs.create_new(path, permissions)
    }
    fn sync(&self, file: &File) -> io::Result<()> {
        RealFs.sync(file)
    }
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        RealFs.rename(from, to)
    }
    fn hard_link(&self, from: &Path, to: &Path) -> io::Result<()> {
        RealFs.hard_link(from, to)
    }
    fn remove(&self, path: &Path) -> io::Result<()> {
        RealFs.remove(path)
    }
    fn sync_dir(&self, _dir: &Path) -> io::Result<()> {
        Err(io::Error::other("this folder cannot be flushed"))
    }
    fn set_permissions(&self, file: &File, perms: std::fs::Permissions) -> io::Result<()> {
        RealFs.set_permissions(file, perms)
    }
    fn set_group(&self, file: &File, gid: u32) -> io::Result<()> {
        RealFs.set_group(file, gid)
    }
}

fn scratch(name: &str) -> io::Result<std::path::PathBuf> {
    let dir = std::env::temp_dir().join(format!("texcraft-written-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

#[test]
fn a_write_in_place_whose_folder_was_not_flushed_counts_as_written() -> io::Result<()> {
    let dir = scratch("flush")?;
    let file = dir.join("main.tex");
    let raw = craft_atomic::atomic_write_custom(&NoFolderFlush, RenameRetry::platform(), &file, b"new");
    // Only where folders are flushed (Unix) does the flush fail.
    if cfg!(unix) {
        assert!(raw.as_ref().is_err_and(craft_atomic::written_but_not_flushed), "{raw:?}");
    }
    assert!(texcraft_project::written(raw).is_ok());
    assert_eq!(std::fs::read(&file)?, b"new");
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn a_write_that_did_not_happen_is_still_an_error() -> io::Result<()> {
    let dir = scratch("missing")?;
    let file = dir.join("no such folder").join("main.tex");
    assert!(texcraft_project::write_file(&file, b"new").is_err());
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}
