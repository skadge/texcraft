//! Commits beside the project's own: a branch whose tree is exactly the files given (the live
//! branch of docs/collaboration.md §5.5, which is not checked out), its files read back, and a
//! merge commit of the project joining another line of history.

use gix::ObjectId;
use gix::bstr::BString;
use gix::objs::tree::EntryKind;
use gix::refs::transaction::PreviousValue;

use super::{Folder, History};
use crate::{Person, Result, Snapshot};

impl History {
    /// Commits a tree of exactly `files` (paths from the repository's top, `/`-separated) with
    /// `parents` (full ids), and points `reference` (`refs/heads/texcraft-live`) at it, whatever it
    /// pointed at before. The work tree, the index and HEAD are not touched.
    pub fn commit_files(
        &self,
        reference: &str,
        files: &[(String, Vec<u8>)],
        parents: &[String],
        message: &str,
        time: chrono::DateTime<chrono::Utc>,
    ) -> Result<String> {
        let mut tree = Folder::default();
        for (path, bytes) in files {
            let id = git!("A file cannot be written into the repository", self.repo.write_blob(bytes))?.detach();
            tree.put(path.as_bytes(), EntryKind::Blob.into(), id);
        }
        let root = match self.write_folder(&tree)? {
            Some(r) => r,
            None => git!("A tree cannot be written", self.repo.write_object(gix::objs::Tree::empty()))?.detach(),
        };
        let parents = parents.iter().map(|p| self.parse(p)).collect::<Result<Vec<ObjectId>>>()?;
        let person = self.configured_person().unwrap_or_else(|| Person::new("TeXCraft", ""));
        let signature =
            gix::actor::Signature { name: person.name.into(), email: person.email.into(), time: gix::date::Time::new(time.timestamp(), 0) };
        let commit = gix::objs::Commit {
            tree: root,
            parents: parents.into(),
            author: signature.clone(),
            committer: signature,
            encoding: None,
            message: BString::from(message),
            extra_headers: Vec::new(),
        };
        let id = git!("The commit cannot be made", self.repo.write_object(&commit))?.detach();
        git!("A ref cannot be written", self.repo.reference(reference, id, PreviousValue::Any, message))?;
        Ok(id.to_string())
    }

    /// Every file of commit `commit`'s tree, from the repository's top, whatever the project
    /// loads or hides.
    pub fn tree_files(&self, commit: &str) -> Result<Vec<(String, Vec<u8>)>> {
        let id = self.parse(commit)?;
        let tree = self.commit_tree(id)?;
        let mut all = std::collections::BTreeMap::new();
        self.flatten(Some(tree), "", &mut all)?;
        let mut out = Vec::new();
        for (path, (mode, id)) in all {
            if mode.is_blob() {
                out.push((path.to_string(), self.blob(id)?));
            }
        }
        Ok(out)
    }

    /// Commits `snapshot` with HEAD and `other` (a full id) as parents: the project's history and
    /// another line of it joined, with the project's files as the snapshot holds them. Made even
    /// when the tree is HEAD's, since the join is what it records. Returns the commit's id.
    pub fn commit_merge(
        &self,
        snapshot: &Snapshot,
        other: &str,
        message: &str,
        author: Option<&Person>,
        time: chrono::DateTime<chrono::Utc>,
    ) -> Result<String> {
        let built = self.build(snapshot)?;
        let Some(head) = built.head else { return Err("There is no commit to join another history to.".to_owned()) };
        let other = self.parse(other)?;
        let person = match author {
            Some(p) => p.clone(),
            None => self.configured_person().unwrap_or_else(|| Person::new("TeXCraft", "")),
        };
        let signature =
            gix::actor::Signature { name: person.name.into(), email: person.email.into(), time: gix::date::Time::new(time.timestamp(), 0) };
        let mut buf = gix::date::parse::TimeBuf::default();
        let sig = signature.to_ref(&mut buf);
        let id = git!("The commit cannot be made", self.repo.commit_as(sig, sig, "HEAD", message, built.root, [head, other]))?.detach();
        self.write_index(built.root)?;
        Ok(id.to_string())
    }

    /// Moves the checked-out branch to commit `id` (a full id) without touching the files: the
    /// next commit is made on top of it, with the snapshot it is given. For a branch that is
    /// behind its remote, when the project's files already hold what the remote has.
    pub fn move_head(&self, id: &str, message: &str) -> Result<()> {
        let oid = self.parse(id)?;
        let head = git!("The repository's HEAD cannot be read", self.repo.head())?;
        let name = match head.referent_name() {
            Some(n) => n.as_bstr().to_string(),
            None => "HEAD".to_owned(),
        };
        git!("A ref cannot be written", self.repo.reference(name.as_str(), oid, PreviousValue::Any, message))?;
        self.write_index(self.commit_tree(oid)?)
    }
}
