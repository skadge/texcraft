//! Gitea's REST API (`/api/v1`), which Forgejo keeps: a repository, its branches, its trees and
//! blobs, and commits of several files at once through its contents API (Gitea 1.20 and later;
//! a new branch is made first from the commit it starts at, which needs Gitea 1.21), each answer
//! checked and its errors put in words.
//!
//! The contents API commits on top of the branch's head, whatever it is: it cannot be told to
//! commit only if the branch is still at the head the changes were made on. What it does check is
//! each file: an update, a deletion or a move names the file's blob id, and is refused when the
//! branch holds another version of it; a new file is refused when the branch has one there already.
//! So a commit made meanwhile to the same files refuses ours, and [`Made::Moved`] says to take the
//! new commits in and try again; a commit made meanwhile to other files only (GitLab's case too)
//! gets ours on top, and the sync logic sees it as a parent other than the head and takes it in.

use std::collections::BTreeMap;

use base64::Engine as _;
use serde_json::{Value, json};

use crate::forge::{Forge, Made, Target};
use crate::gitlab::is_object_id;
use crate::http::check;
use crate::{
    Address, Branch, ChangeKind, Error, FileChange, MAX_FILE, MergeRequest, ProjectInfo, Request, Response, Result, Service, Token, Transport,
    TreeEntry, encode_path,
};

/// Largest answer of the API read (a page of a tree, a repository), apart from files' contents.
const MAX_JSON: u64 = 32 * 1024 * 1024;
/// Largest answer for a blob of [`MAX_FILE`] bytes: its contents in base64, with the JSON around.
const MAX_BLOB: u64 = MAX_FILE / 3 * 4 + 64 * 1024;
/// Entries a page of a tree lists: Gitea's own most (`DEFAULT_GIT_TREES_PER_PAGE`); a server set
/// lower lists fewer, and the pages go on.
const TREE_PER_PAGE: usize = 1000;
/// Pages of a tree read at most.
const MAX_TREE_PAGES: usize = 200;

/// A client of one repository on a Gitea or Forgejo server, with the token it sends.
pub struct Gitea {
    transport: Box<dyn Transport>,
    address: Address,
    token: Token,
}

impl Gitea {
    pub fn new(transport: Box<dyn Transport>, address: Address, token: Token) -> Self {
        Self { transport, address, token }
    }

    fn repo_url(&self) -> String {
        format!("{}/repos/{}", self.address.api(), self.address.path)
    }

    fn request(&self, method: &'static str, url: String, body: Option<Vec<u8>>, max_body: u64) -> Request {
        let mut headers = vec![("Authorization".to_owned(), self.token.header()), ("Accept".to_owned(), "application/json".to_owned())];
        if body.is_some() {
            headers.push(("Content-Type".to_owned(), "application/json".to_owned()));
        }
        Request { method, url, headers, body, max_body }
    }

    /// Sends `request`; an answer that is not a success is an error about `what`.
    async fn send(&self, request: Request, what: &str) -> Result<Response> {
        let response = self.transport.send(request).await.map_err(|why| Error::Network { forge: Service::Gitea, why })?;
        check(Service::Gitea, response, what)
    }

    /// Sends `method` to `url` with `body` (none for a GET) and reads the JSON answer.
    async fn json(&self, method: &'static str, url: String, body: Option<Value>, what: &str) -> Result<Value> {
        let body = body.map(|b| serde_json::to_vec(&b)).transpose().map_err(|e| Error::Invalid(e.to_string()))?;
        let response = self.send(self.request(method, url, body, MAX_JSON), what).await?;
        if response.too_large {
            return Err(Error::Invalid(format!("the answer about {what} is too large")));
        }
        serde_json::from_slice(&response.body).map_err(|e| Error::Invalid(e.to_string()))
    }

    /// `url` when it is a page of this instance: only those are shown as the project's links.
    fn on_instance(&self, url: Option<&str>) -> Option<String> {
        url.filter(|u| u.starts_with(&format!("{}/", self.address.instance))).map(str::to_owned)
    }

    /// The repository: its id, path, default branch (none while it is empty) and page.
    pub async fn project(&self) -> Result<ProjectInfo> {
        let what = format!("repository {}", self.address.path);
        let v = self.json("GET", self.repo_url(), None, &what).await?;
        let empty = v["empty"].as_bool().unwrap_or(false);
        Ok(ProjectInfo {
            id: v["id"].as_u64().ok_or_else(|| Error::Invalid("the repository has no id".to_owned()))?,
            path: v["full_name"].as_str().unwrap_or(&self.address.path).to_owned(),
            default_branch: v["default_branch"].as_str().filter(|b| !b.is_empty() && !empty).map(str::to_owned),
            web_url: self.on_instance(v["html_url"].as_str()).unwrap_or_else(|| self.address.web_url()),
        })
    }

    /// Branch `name`: its name, the commit at its head, and whether the token's user can push to
    /// it (Gitea's `user_can_push`, which weighs both their access and the branch's protection).
    pub async fn branch(&self, name: &str) -> Result<Branch> {
        let what = format!("branch {name} in {}", self.address.path);
        let v = self.json("GET", format!("{}/branches/{}", self.repo_url(), encode_path(name)), None, &what).await?;
        let commit = v["commit"]["id"].as_str().filter(|id| is_object_id(id)).ok_or_else(|| Error::Invalid("the branch has no commit".to_owned()))?;
        Ok(Branch {
            name: v["name"].as_str().unwrap_or(name).to_owned(),
            commit: commit.to_ascii_lowercase(),
            can_push: v["user_can_push"].as_bool().unwrap_or(false),
        })
    }

    /// Every entry of `commit`'s tree, its folders' too, page after page while Gitea says the
    /// list goes on (`truncated`).
    pub async fn tree(&self, commit: &str) -> Result<Vec<TreeEntry>> {
        if !is_object_id(commit) {
            return Err(Error::Invalid(format!("{commit} is not a commit's id")));
        }
        let what = format!("files of {} at {commit}", self.address.path);
        let mut entries = Vec::new();
        let none = Vec::new();
        for page in 1..=MAX_TREE_PAGES {
            let url = format!("{}/git/trees/{commit}?recursive=1&per_page={TREE_PER_PAGE}&page={page}", self.repo_url());
            let v = self.json("GET", url, None, &what).await?;
            // A page past the end lists nothing (`null`).
            let list = match &v["tree"] {
                Value::Null => &none,
                Value::Array(list) => list,
                _ => return Err(Error::Invalid("the tree is not a list".to_owned())),
            };
            for e in list {
                let (Some(path), Some(id), Some(kind)) = (e["path"].as_str(), e["sha"].as_str(), e["type"].as_str()) else {
                    return Err(Error::Invalid("an entry of the tree has no path, id or type".to_owned()));
                };
                entries.push(TreeEntry {
                    path: path.to_owned(),
                    id: id.to_owned(),
                    kind: kind.to_owned(),
                    mode: e["mode"].as_str().unwrap_or_default().to_owned(),
                });
            }
            if !v["truncated"].as_bool().unwrap_or(false) {
                return Ok(entries);
            }
            if list.is_empty() {
                return Err(Error::Invalid("the tree says it goes on, but its next page lists nothing".to_owned()));
            }
        }
        Err(Error::TooManyFiles { forge: Service::Gitea })
    }

    /// The contents of blob `id`, checked against its id; none when it is over [`MAX_FILE`].
    pub async fn blob(&self, id: &str) -> Result<Option<Vec<u8>>> {
        if !is_object_id(id) {
            return Err(Error::Invalid(format!("{id} is not a file's id")));
        }
        let url = format!("{}/git/blobs/{id}", self.repo_url());
        let response = self.send(self.request("GET", url, None, MAX_BLOB), &format!("file {id} in {}", self.address.path)).await?;
        if response.too_large {
            return Ok(None);
        }
        let v: Value = serde_json::from_slice(&response.body).map_err(|e| Error::Invalid(e.to_string()))?;
        if v["size"].as_u64().is_some_and(|n| n > MAX_FILE) {
            return Ok(None);
        }
        let content = v["content"].as_str().ok_or_else(|| Error::Invalid(format!("file {id} has no contents")))?;
        let bytes = match v["encoding"].as_str() {
            Some("base64") => {
                let packed: String = content.chars().filter(|c| !c.is_ascii_whitespace()).collect();
                base64::engine::general_purpose::STANDARD.decode(packed).map_err(|e| Error::Invalid(format!("file {id}: {e}")))?
            }
            Some(other) => return Err(Error::Invalid(format!("file {id} comes in an encoding not known: {other}"))),
            None => return Err(Error::Invalid(format!("file {id} comes in no encoding"))),
        };
        if bytes.len() as u64 > MAX_FILE {
            return Ok(None);
        }
        let got = texcraft_history::store::blob_id(&bytes).map_err(Error::Invalid)?;
        if !got.eq_ignore_ascii_case(id) {
            return Err(Error::Invalid(format!("the contents of file {id} do not match its id")));
        }
        Ok(Some(bytes))
    }

    /// The contents API's operations for `changes`, their contents from `files` in base64. An
    /// update, a deletion and a move name the file's blob id in `ids` (the tree the changes were
    /// made on), so that Gitea refuses them when the branch holds another version of the file.
    fn operations(changes: &[FileChange], files: &[(String, Vec<u8>)], ids: &BTreeMap<String, String>) -> Result<Vec<Value>> {
        let bytes: BTreeMap<&str, &[u8]> = files.iter().map(|(p, b)| (p.as_str(), b.as_slice())).collect();
        let content = |path: &str| base64::engine::general_purpose::STANDARD.encode(bytes.get(path).copied().unwrap_or_default());
        let id = |path: &str| ids.get(path).cloned().ok_or_else(|| Error::Invalid(format!("{path} is not on the branch the commit is made on")));
        changes
            .iter()
            .map(|c| {
                Ok(match c.kind {
                    ChangeKind::Added => json!({"operation": "create", "path": c.path, "content": content(&c.path)}),
                    ChangeKind::Modified => json!({"operation": "update", "path": c.path, "content": content(&c.path), "sha": id(&c.path)?}),
                    ChangeKind::Deleted => json!({"operation": "delete", "path": c.path, "sha": id(&c.path)?}),
                    // Gitea moves a file by updating it from its old path; without contents, it
                    // would leave it empty, so they are sent again.
                    ChangeKind::Moved => {
                        let from = c.from.as_deref().unwrap_or_default();
                        json!({"operation": "update", "from_path": from, "path": c.path, "content": content(&c.path), "sha": id(from)?})
                    }
                })
            })
            .collect()
    }

    /// Commits `operations` with `message` to branch `branch`, as it is now: the commit's id and
    /// its parents' ids.
    async fn change_files(&self, branch: &str, message: &str, operations: Vec<Value>) -> Result<(String, Vec<String>)> {
        let body = json!({"branch": branch, "message": message, "files": operations});
        let body = serde_json::to_vec(&body).map_err(|e| Error::Invalid(e.to_string()))?;
        // The answer gives each file back with its contents.
        let max = (body.len() as u64).saturating_mul(2).saturating_add(MAX_JSON);
        let url = format!("{}/contents", self.repo_url());
        let response = self.send(self.request("POST", url, Some(body), max), &format!("the commit to branch {branch}")).await?;
        if response.too_large {
            return Err(Error::Invalid("the answer about the commit is too large".to_owned()));
        }
        let v: Value = serde_json::from_slice(&response.body).map_err(|e| Error::Invalid(e.to_string()))?;
        let id = v["commit"]["sha"].as_str().filter(|id| is_object_id(id)).ok_or_else(|| Error::Invalid("the commit has no id".to_owned()))?;
        let parents =
            v["commit"]["parents"].as_array().map(|a| a.iter().filter_map(|p| p["sha"].as_str().map(str::to_owned)).collect()).unwrap_or_default();
        Ok((id.to_owned(), parents))
    }

    /// The blob ids of `commit`'s files, read only when a change names one.
    async fn ids_at(&self, commit: &str, changes: &[FileChange]) -> Result<BTreeMap<String, String>> {
        if changes.iter().all(|c| c.kind == ChangeKind::Added) {
            return Ok(BTreeMap::new());
        }
        Ok(self.tree(commit).await?.into_iter().filter(|e| e.kind == "blob").map(|e| (e.path, e.id)).collect())
    }

    /// Makes branch `name` at commit `start`. A server that makes it elsewhere (one older than
    /// Gitea 1.21, which does not read the commit to start from) has the branch removed again
    /// and is refused.
    async fn create_branch(&self, name: &str, start: &str) -> Result<()> {
        let body = json!({"new_branch_name": name, "old_ref_name": start});
        let v = self.json("POST", format!("{}/branches", self.repo_url()), Some(body), &format!("the new branch {name}")).await?;
        if v["commit"]["id"].as_str().is_some_and(|id| id.eq_ignore_ascii_case(start)) {
            return Ok(());
        }
        self.delete_branch(name).await;
        Err(Error::Invalid(format!(
            "the server did not start the new branch {name} at commit {start}: it may be older than Gitea 1.21, which TeXCraft needs"
        )))
    }

    /// Removes branch `name`, as far as it can: after a new branch's commit failed.
    async fn delete_branch(&self, name: &str) {
        let url = format!("{}/branches/{}", self.repo_url(), encode_path(name));
        if let Err(e) = self.send(self.request("DELETE", url, None, MAX_JSON), &format!("removing branch {name}")).await {
            log::warn!("branch {name} could not be removed after its commit failed: {e}");
        }
    }

    /// Commits `files` (paths and bytes) as the first commit of `branch` in an empty repository
    /// (the contents API makes the branch): its id.
    pub async fn first_commit(&self, branch: &str, message: &str, files: &[(String, Vec<u8>)]) -> Result<String> {
        let changes: Vec<FileChange> = files.iter().map(|(p, _)| FileChange { path: p.clone(), kind: ChangeKind::Added, from: None }).collect();
        let operations = Self::operations(&changes, files, &BTreeMap::new())?;
        Ok(self.change_files(branch, message, operations).await?.0)
    }

    /// Opens a pull request of branch `source` into `target`.
    pub async fn create_pull_request(&self, source: &str, target: &str, title: &str) -> Result<MergeRequest> {
        let body = json!({"title": title, "head": source, "base": target});
        let what = format!("a pull request of {source} into {target}");
        let v = self.json("POST", format!("{}/pulls", self.repo_url()), Some(body), &what).await?;
        let number = v["number"].as_u64().ok_or_else(|| Error::Invalid("the pull request has no number".to_owned()))?;
        let web_url = self.on_instance(v["html_url"].as_str()).unwrap_or_else(|| format!("{}/pulls/{number}", self.address.web_url()));
        Ok(MergeRequest { iid: number, web_url })
    }

    /// Commit `id`: its message and its parents' ids.
    pub async fn commit_info(&self, id: &str) -> Result<crate::CommitInfo> {
        if !is_object_id(id) {
            return Err(Error::Invalid(format!("{id} is not a commit's id")));
        }
        let what = format!("commit {id} in {}", self.address.path);
        let v = self.json("GET", format!("{}/git/commits/{id}", self.repo_url()), None, &what).await?;
        let parents = v["parents"].as_array().map(|a| a.iter().filter_map(|p| p["sha"].as_str().map(str::to_owned)).collect()).unwrap_or_default();
        Ok(crate::CommitInfo { id: id.to_owned(), message: v["commit"]["message"].as_str().unwrap_or_default().to_owned(), parents })
    }
}

impl Forge for Gitea {
    async fn commit_info(&self, id: &str) -> Result<crate::CommitInfo> {
        Gitea::commit_info(self, id).await
    }

    fn address(&self) -> &Address {
        &self.address
    }

    async fn project(&self) -> Result<ProjectInfo> {
        Gitea::project(self).await
    }

    async fn branch(&self, name: &str) -> Result<Branch> {
        Gitea::branch(self, name).await
    }

    async fn tree(&self, commit: &str) -> Result<Vec<TreeEntry>> {
        Gitea::tree(self, commit).await
    }

    async fn blob(&self, id: &str) -> Result<Option<Vec<u8>>> {
        Gitea::blob(self, id).await
    }

    /// The files' operations name their blob ids at `head`; Gitea puts the commit on the branch's
    /// head as it is then. When it refuses the operations (a file changed, added or removed
    /// meanwhile) and the branch has moved past `head`, [`Made::Moved`] says to take its new
    /// commits in and try again; with the branch still at `head`, the refusal is the error. The
    /// branch is not checked to be at `head` at the moment of the commit: the contents API cannot
    /// say that; see the module's documentation.
    async fn commit(&self, target: Target<'_>, message: &str, changes: &[FileChange], files: &[(String, Vec<u8>)]) -> Result<Made> {
        match target {
            Target::Branch { name, head } => {
                let ids = self.ids_at(head, changes).await?;
                let operations = Self::operations(changes, files, &ids)?;
                match self.change_files(name, message, operations).await {
                    Ok((id, parents)) => Ok(Made::Commit { id, parents }),
                    // 422: a file's blob id does not match, or a new file is there already; 500:
                    // a file to update is not there any more (Gitea 1.24).
                    Err(e @ (Error::Refused { status: 409 | 422, .. } | Error::Server { status: 500, .. })) => {
                        let now = self.branch(name).await?;
                        if now.commit.eq_ignore_ascii_case(head) { Err(e) } else { Ok(Made::Moved) }
                    }
                    Err(e) => Err(e),
                }
            }
            Target::NewBranch { name, start } => {
                let ids = self.ids_at(start, changes).await?;
                let operations = Self::operations(changes, files, &ids)?;
                self.create_branch(name, start).await?;
                match self.change_files(name, message, operations).await {
                    Ok((id, parents)) => Ok(Made::Commit { id, parents }),
                    Err(e) => {
                        self.delete_branch(name).await;
                        Err(e)
                    }
                }
            }
        }
    }

    async fn request_merge(&self, source: &str, target: &str, title: &str) -> Result<MergeRequest> {
        self.create_pull_request(source, target, title).await
    }
}
