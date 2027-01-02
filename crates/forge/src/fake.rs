//! A forge in memory, for tests: one project, its branches and commits, answering the API's calls
//! that [`crate::GitLab`] makes as gitlab.com does (pagination, raw blobs, commits with actions,
//! error statuses), those [`crate::GitHub`] makes as github.com does (trees, blobs in base64,
//! the Git Data API's blobs, trees, commits and references, pull requests), or those
//! [`crate::Gitea`] makes as Gitea 1.24 does (trees in pages, the contents API's commits with
//! each file's blob id checked, branches made at a commit, pull requests). No test reaches the
//! network.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};

use base64::Engine as _;
use serde_json::{Value, json};

use crate::{Address, GITHUB_COM, Request, Response, Sending, Service, Transport};

/// A file of a commit: its mode (`100644`, `120000` for a symbolic link, `160000` for a
/// submodule) and its object id.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    mode: String,
    id: String,
}

#[derive(Debug, Clone)]
struct Commit {
    parent: Option<String>,
    message: String,
    files: BTreeMap<String, Entry>,
    /// Its tree's id (GitHub's API names trees).
    tree: String,
}

#[derive(Debug, Default)]
struct State {
    service: Service,
    instance: String,
    path: String,
    token: String,
    default_branch: Option<String>,
    can_push: bool,
    branches: BTreeMap<String, String>,
    commits: BTreeMap<String, Commit>,
    blobs: BTreeMap<String, Vec<u8>>,
    per_page: usize,
    link_header: bool,
    fail: Option<Response>,
    requests: Vec<String>,
    last_actions: Vec<Value>,
    /// The paths the last commit request named.
    last_paths: Vec<String>,
    /// Trees made by GitHub's API, by id: their files.
    trees: BTreeMap<String, BTreeMap<String, Entry>>,
    /// Branches whose rules (GitHub's rulesets) refuse this user's commits, although the branch
    /// does not say it is protected.
    rules: std::collections::BTreeSet<String>,
    /// Whether GitHub says its tree is truncated.
    truncated: bool,
    /// A commit someone else makes just before the next commit request: branch, path, bytes.
    race: Option<(String, String, Vec<u8>)>,
    counter: u64,
    /// Branches no one can commit to.
    protected: std::collections::BTreeSet<String>,
    merge_requests: Vec<FakeMergeRequest>,
    /// The projects the instance lists: those the user reaches (its own first), and public ones
    /// only a search finds.
    listed: Vec<FakeListed>,
    /// The signed-in account's name (GitHub's login, GitLab's username).
    user: String,
    /// Its organisations (GitHub) or groups (GitLab): id and path.
    groups: Vec<(u64, String)>,
    /// Repositories that exist already, by path, besides the fake's own.
    taken: std::collections::BTreeSet<String>,
    /// The bodies of the requests that made repositories.
    created: Vec<Value>,
    /// The instance's other users, by login (their id is their place plus 100).
    users: Vec<String>,
    /// Their profiles, by login: their name and their picture's address ([`Fake::set_profile`]).
    profiles: BTreeMap<String, (String, String)>,
    /// The pictures, by address.
    pictures: BTreeMap<String, Vec<u8>>,
    /// The repository's members besides the account: login and access level (GitLab's: 30
    /// writes; GitHub's collaborators are 30 once they accept).
    members: BTreeMap<String, u64>,
    /// GitHub's invitations not accepted yet.
    invited: BTreeMap<String, u64>,
    /// GitHub's invitations to the account itself ([`Fake::invite_account`]), as its API lists
    /// them, and the repositories it accepted or declined.
    received: Vec<Value>,
    answered: Vec<(String, bool)>,
}

/// A project the fake lists or finds.
#[derive(Debug, Clone, PartialEq, Eq)]
struct FakeListed {
    path: String,
    visibility: String,
    activity: String,
    default_branch: Option<String>,
    /// The user is a member (GitLab), owns it or collaborates on it (GitHub).
    member: bool,
}

/// A merge request (a pull request on GitHub) opened on the fake.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FakeMergeRequest {
    pub iid: u64,
    pub source: String,
    pub target: String,
    pub title: String,
}

/// The fake instance; clones share it.
#[derive(Clone)]
pub struct Fake {
    state: Arc<Mutex<State>>,
}

/// The fake as a GitLab ([`Fake::new`]).
pub type FakeGitLab = Fake;

fn id_of(text: &str) -> String {
    texcraft_history::store::blob_id(text.as_bytes()).unwrap_or_default()
}

impl Fake {
    /// A GitLab: project `path` (`group/project`) on `instance` (`https://gitlab.example`), whose
    /// API accepts `token`, with a branch `main` holding `files`.
    pub fn new(instance: &str, path: &str, token: &str, files: &[(&str, &[u8])]) -> Self {
        Self::with(Service::GitLab, instance, path, token, files)
    }

    /// A GitHub: repository `path` (`owner/repository`) on github.com, whose API accepts
    /// `token`, with a branch `main` holding `files`.
    pub fn github(path: &str, token: &str, files: &[(&str, &[u8])]) -> Self {
        Self::with(Service::GitHub, GITHUB_COM, path, token, files)
    }

    fn with(service: Service, instance: &str, path: &str, token: &str, files: &[(&str, &[u8])]) -> Self {
        let state = State {
            service,
            instance: instance.to_owned(),
            path: path.to_owned(),
            token: token.to_owned(),
            default_branch: Some("main".to_owned()),
            can_push: true,
            per_page: 100,
            link_header: true,
            ..Default::default()
        };
        let fake = Self { state: Arc::new(Mutex::new(state)) };
        fake.list(path, "private", "2026-11-20T10:00:00Z", Some("main"));
        let changes: Vec<(&str, Option<&[u8]>)> = files.iter().map(|(p, b)| (*p, Some(*b))).collect();
        fake.push("main", &changes);
        fake
    }

    /// A Gitea (or Forgejo): repository `path` (`owner/repository`) on `instance`, whose API
    /// accepts `token`, with a branch `main` holding `files`.
    pub fn gitea(instance: &str, path: &str, token: &str, files: &[(&str, &[u8])]) -> Self {
        Self::with(Service::Gitea, instance, path, token, files)
    }

    /// An account named `user` on `instance` (github.com for GitHub) with no repository yet,
    /// whose API accepts `token`: repositories are made on it ([`crate::create`]), and the first
    /// one made becomes the fake's project.
    pub fn account(service: Service, instance: &str, user: &str, token: &str) -> Self {
        let instance = if service == Service::GitHub { GITHUB_COM } else { instance };
        let state = State {
            service,
            instance: instance.to_owned(),
            token: token.to_owned(),
            can_push: true,
            per_page: 100,
            link_header: true,
            user: user.to_owned(),
            ..Default::default()
        };
        Self { state: Arc::new(Mutex::new(state)) }
    }

    /// Another user of the instance, who can be found and added (`crate::members`).
    pub fn add_user(&self, login: &str) {
        self.lock().users.push(login.to_owned());
    }

    /// The public profile of `login`: their name, and their picture at `url`.
    pub fn set_profile(&self, login: &str, name: &str, url: &str, picture: &[u8]) {
        let mut s = self.lock();
        s.profiles.insert(login.to_owned(), (name.to_owned(), url.to_owned()));
        s.pictures.insert(url.to_owned(), picture.to_vec());
    }

    /// The repository's members besides the account, with their access level; GitHub's invited
    /// collaborators appear once they accept ([`Fake::accept`]).
    pub fn members(&self) -> BTreeMap<String, u64> {
        self.lock().members.clone()
    }

    /// The GitHub invitations not accepted yet.
    pub fn invited(&self) -> Vec<String> {
        self.lock().invited.keys().cloned().collect()
    }

    /// `by` invites the account to `repo` (GitHub), to write (`write`) or to read (`read`).
    pub fn invite_account(&self, id: u64, repo: &str, by: &str, permissions: &str, expired: bool) {
        self.lock()
            .received
            .push(json!({"id": id, "repository": {"full_name": repo}, "inviter": {"login": by}, "permissions": permissions, "expired": expired}));
    }

    /// The invitations the account answered: the repository, and whether it accepted.
    pub fn answered(&self) -> Vec<(String, bool)> {
        self.lock().answered.clone()
    }

    /// `login` accepts GitHub's invitation.
    pub fn accept(&self, login: &str) {
        let mut s = self.lock();
        if let Some(level) = s.invited.remove(login) {
            s.members.insert(login.to_owned(), level);
        }
    }

    /// An organisation (GitHub) or a group (GitLab) the account can make repositories in.
    pub fn add_group(&self, id: u64, path: &str) {
        self.lock().groups.push((id, path.to_owned()));
    }

    /// A repository that exists already at `path` (`owner/name`).
    pub fn take(&self, path: &str) {
        self.lock().taken.insert(path.to_owned());
    }

    /// The bodies of the requests that made repositories, in order.
    pub fn created(&self) -> Vec<Value> {
        self.lock().created.clone()
    }

    /// The fake's project's path (the repository made last, for an account).
    pub fn path(&self) -> String {
        self.lock().path.clone()
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The project's address.
    pub fn address(&self) -> Address {
        let s = self.lock();
        Address { instance: s.instance.clone(), path: s.path.clone(), service: s.service }
    }

    /// A transport to this instance.
    pub fn transport(&self) -> Box<dyn Transport> {
        Box::new(self.clone())
    }

    /// Someone commits to `branch`: each path's new bytes, or none to delete it. The commit's id.
    pub fn push(&self, branch: &str, changes: &[(&str, Option<&[u8]>)]) -> String {
        let mut s = self.lock();
        let parent = s.branches.get(branch).cloned();
        let mut files = parent.as_ref().and_then(|p| s.commits.get(p)).map(|c| c.files.clone()).unwrap_or_default();
        for (path, bytes) in changes {
            match bytes {
                Some(bytes) => {
                    let id = texcraft_history::store::blob_id(bytes).unwrap_or_default();
                    s.blobs.insert(id.clone(), bytes.to_vec());
                    files.insert((*path).to_owned(), Entry { mode: "100644".to_owned(), id });
                }
                None => {
                    files.remove(*path);
                }
            }
        }
        new_commit(&mut s, branch, parent, files)
    }

    /// Adds an entry that is not a file to `branch` (a symbolic link `120000`, a submodule
    /// `160000`), in a commit of its own.
    pub fn push_entry(&self, branch: &str, path: &str, mode: &str) -> String {
        let mut s = self.lock();
        let parent = s.branches.get(branch).cloned();
        let mut files = parent.as_ref().and_then(|p| s.commits.get(p)).map(|c| c.files.clone()).unwrap_or_default();
        let id = id_of(&format!("{mode} {path}"));
        s.blobs.insert(id.clone(), b"target".to_vec());
        files.insert(path.to_owned(), Entry { mode: mode.to_owned(), id });
        new_commit(&mut s, branch, parent, files)
    }

    /// Gives file `path` of `branch` git's mode `mode` (`100755`: executable), in a commit of its
    /// own.
    pub fn chmod(&self, branch: &str, path: &str, mode: &str) -> String {
        let mut s = self.lock();
        let parent = s.branches.get(branch).cloned();
        let mut files = parent.as_ref().and_then(|p| s.commits.get(p)).map(|c| c.files.clone()).unwrap_or_default();
        if let Some(e) = files.get_mut(path) {
            e.mode = mode.to_owned();
        }
        new_commit(&mut s, branch, parent, files)
    }

    /// The mode of file `path` at `branch`'s head.
    pub fn mode(&self, branch: &str, path: &str) -> Option<String> {
        let s = self.lock();
        s.branches.get(branch).and_then(|c| s.commits.get(c)).and_then(|c| c.files.get(path)).map(|e| e.mode.clone())
    }

    /// The files of `branch` at its head: paths and bytes.
    pub fn files(&self, branch: &str) -> BTreeMap<String, Vec<u8>> {
        let s = self.lock();
        let Some(commit) = s.branches.get(branch).and_then(|c| s.commits.get(c)) else { return BTreeMap::new() };
        commit.files.iter().filter_map(|(p, e)| Some((p.clone(), s.blobs.get(&e.id)?.clone()))).collect()
    }

    /// The commit at `branch`'s head.
    pub fn head(&self, branch: &str) -> Option<String> {
        self.lock().branches.get(branch).cloned()
    }

    /// The parent of commit `id`.
    pub fn parent(&self, id: &str) -> Option<String> {
        self.lock().commits.get(id).and_then(|c| c.parent.clone())
    }

    /// The paths the last commit request named: its actions' (GitLab), its tree's entries'
    /// (GitHub).
    pub fn last_paths(&self) -> Vec<String> {
        self.lock().last_paths.clone()
    }

    /// Whether GitHub answers that its trees are truncated (too many entries).
    pub fn set_truncated(&self, on: bool) {
        self.lock().truncated = on;
    }

    /// The actions of the last commit requested (GitLab).
    pub fn last_actions(&self) -> Vec<Value> {
        self.lock().last_actions.clone()
    }

    /// The requests answered so far, as `METHOD url`.
    pub fn requests(&self) -> Vec<String> {
        self.lock().requests.clone()
    }

    /// Entries per page of the tree.
    pub fn set_per_page(&self, n: usize) {
        self.lock().per_page = n.max(1);
    }

    /// Whether the next page of the tree is given in a `Link` header (else only `X-Next-Page`).
    pub fn set_link_header(&self, on: bool) {
        self.lock().link_header = on;
    }

    /// Whether the token's user can commit to the branches.
    pub fn set_can_push(&self, on: bool) {
        self.lock().can_push = on;
    }

    /// Protects `branch`: the token's user cannot commit to it (other branches stay open).
    pub fn protect(&self, branch: &str) {
        self.lock().protected.insert(branch.to_owned());
    }

    /// Gives `branch` a rule that refuses the user's commits when the branch is moved, which the
    /// branch does not show (GitHub).
    pub fn rule(&self, branch: &str) {
        self.lock().rules.insert(branch.to_owned());
    }

    /// The merge requests opened so far.
    pub fn merge_requests(&self) -> Vec<FakeMergeRequest> {
        self.lock().merge_requests.clone()
    }

    /// The names of the branches.
    pub fn branches(&self) -> Vec<String> {
        self.lock().branches.keys().cloned().collect()
    }

    /// Every request is answered with `status`, these headers (names in lower case) and this body
    /// from now on.
    pub fn fail_with(&self, status: u16, headers: &[(&str, &str)], body: &str) {
        let headers = headers.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect();
        self.lock().fail = Some(Response { status, headers, body: body.as_bytes().to_vec(), too_large: false });
    }

    /// Lists project `path` among those the user reaches: its visibility (`private`, `internal`,
    /// `public`), its last activity (RFC 3339) and its default branch. Listed after those listed
    /// before, as the forge lists the less recently active ones.
    pub fn list(&self, path: &str, visibility: &str, activity: &str, default_branch: Option<&str>) {
        let listed = FakeListed {
            path: path.to_owned(),
            visibility: visibility.to_owned(),
            activity: activity.to_owned(),
            default_branch: default_branch.map(str::to_owned),
            member: true,
        };
        self.lock().listed.push(listed);
    }

    /// A public project the user is no member of: only a search finds it.
    pub fn list_public(&self, path: &str) {
        let listed = FakeListed {
            path: path.to_owned(),
            visibility: "public".to_owned(),
            activity: "2020-01-01T00:00:00Z".to_owned(),
            default_branch: Some("main".to_owned()),
            member: false,
        };
        self.lock().listed.push(listed);
    }

    /// Requests are answered normally again.
    pub fn heal(&self) {
        self.lock().fail = None;
    }

    /// Just before the next commit request (GitLab), or the next move of a branch (GitHub),
    /// someone else commits `bytes` to `path` on `branch`.
    pub fn race(&self, branch: &str, path: &str, bytes: &[u8]) {
        self.lock().race = Some((branch.to_owned(), path.to_owned(), bytes.to_vec()));
    }
}

/// A commit of `files` on `parent`, on no branch.
fn make_commit(s: &mut State, parent: Option<String>, files: BTreeMap<String, Entry>) -> String {
    make_commit_saying(s, parent, files, "")
}

fn make_commit_saying(s: &mut State, parent: Option<String>, files: BTreeMap<String, Entry>, message: &str) -> String {
    s.counter += 1;
    let id = id_of(&format!("commit {}", s.counter));
    let tree = make_tree(s, files.clone());
    s.commits.insert(id.clone(), Commit { parent, message: message.to_owned(), files, tree });
    id
}

fn make_tree(s: &mut State, files: BTreeMap<String, Entry>) -> String {
    s.counter += 1;
    let id = id_of(&format!("tree {}", s.counter));
    s.trees.insert(id.clone(), files);
    id
}

fn new_commit(s: &mut State, branch: &str, parent: Option<String>, files: BTreeMap<String, Entry>) -> String {
    let id = make_commit(s, parent, files);
    s.branches.insert(branch.to_owned(), id.clone());
    id
}

/// Someone else's commit, made just before the request that `race` waits for.
fn run_race(s: &mut State) {
    if let Some((branch, path, bytes)) = s.race.take() {
        let parent = s.branches.get(&branch).cloned();
        let mut files = parent.as_ref().and_then(|p| s.commits.get(p)).map(|c| c.files.clone()).unwrap_or_default();
        let id = texcraft_history::store::blob_id(&bytes).unwrap_or_default();
        s.blobs.insert(id.clone(), bytes);
        files.insert(path, Entry { mode: "100644".to_owned(), id });
        new_commit(s, &branch, parent, files);
    }
}

fn decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(b) = s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(b);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn json_response(status: u16, value: &Value) -> Response {
    Response {
        status,
        headers: vec![("content-type".to_owned(), "application/json".to_owned())],
        body: value.to_string().into_bytes(),
        too_large: false,
    }
}

fn message(status: u16, text: &str) -> Response {
    json_response(status, &json!({"message": text}))
}

fn query(url: &str) -> BTreeMap<String, String> {
    url.split_once('?')
        .map(|(_, q)| q.split('&').filter_map(|kv| kv.split_once('=')).map(|(k, v)| (k.to_owned(), decode(v))).collect())
        .unwrap_or_default()
}

impl State {
    /// What needs no token: a picture (which none should be sent to), and a profile.
    fn public(&self, request: &Request, token: bool) -> Option<Response> {
        let at = |url: &&String| request.url.strip_prefix(url.as_str()).is_some_and(|rest| rest.starts_with(['?', '&']));
        if let Some((_, picture)) = self.pictures.iter().find(|(url, _)| at(url)) {
            return Some(if token {
                message(400, "a token was sent for a picture")
            } else {
                Response { status: 200, headers: Vec::new(), body: picture.clone(), too_large: false }
            });
        }
        let api = Address { instance: self.instance.clone(), path: String::new(), service: self.service }.api();
        let login = match self.service {
            Service::GitLab => request.url.strip_prefix(&format!("{api}/users?username=")),
            Service::GitHub | Service::Gitea => request.url.strip_prefix(&format!("{api}/users/")),
        };
        let login = decode(login?);
        let (name, url) = self.profiles.get(&login)?;
        let id = self.users.iter().position(|u| *u == login).map(|i| i as u64 + 100);
        Some(json_response(
            200,
            &match self.service {
                Service::GitLab => json!([{"id": id, "username": login, "name": name, "avatar_url": url}]),
                Service::GitHub => json!({"id": id, "login": login, "name": name, "avatar_url": url}),
                Service::Gitea => json!({"id": id, "login": login, "full_name": name, "avatar_url": url}),
            },
        ))
    }

    fn answer(&mut self, request: &Request) -> Response {
        self.requests.push(format!("{} {}", request.method, request.url));
        if let Some(failure) = &self.fail {
            return failure.clone();
        }
        let auth = request.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("authorization")).map(|(_, v)| v.as_str());
        if let Some(public) = self.public(request, auth.is_some()) {
            return public;
        }
        if auth != Some(format!("Bearer {}", self.token).as_str()) {
            return message(401, if self.service == Service::GitHub { "Bad credentials" } else { "401 Unauthorized" });
        }
        if self.service == Service::GitHub {
            return self.github(request);
        }
        if self.service == Service::Gitea {
            return self.gitea(request);
        }
        let api = format!("{}/api/v4", self.instance);
        if request.method == "GET" && request.url == format!("{api}/user") {
            return json_response(200, &json!({"id": 7, "username": self.user, "name": self.user}));
        }
        if request.method == "GET" && request.url.starts_with(&format!("{api}/groups?")) {
            let groups: Vec<Value> = self.groups.iter().map(|(id, path)| json!({"id": id, "full_path": path})).collect();
            return json_response(200, &Value::Array(groups));
        }
        if request.method == "POST" && request.url == format!("{api}/projects") {
            return self.gitlab_create(request);
        }
        if request.method == "GET" && request.url.starts_with(&format!("{api}/users?")) {
            let q = query(&request.url);
            let found: Vec<Value> = self
                .users
                .iter()
                .enumerate()
                .filter(|(_, u)| q.get("username").is_some_and(|n| n == *u) || q.get("search").is_some_and(|n| u.contains(n.as_str())))
                .map(|(i, u)| json!({"id": i as u64 + 100, "username": u, "name": u}))
                .collect();
            return json_response(200, &Value::Array(found));
        }
        if request.url.starts_with(&format!("{}/api/v4/projects?", self.instance)) {
            return self.gitlab_projects(request);
        }
        // A repository that exists already, looked up by its path.
        if request.method == "GET" && self.taken.iter().any(|p| request.url == format!("{api}/projects/{}", crate::encode(p))) {
            let level = if self.can_push { 40 } else { 20 };
            return json_response(
                200,
                &json!({"id": 43, "path_with_namespace": decode(&request.url[api.len() + "/projects/".len()..]), "permissions": {"project_access": {"access_level": level}}}),
            );
        }
        let prefix = format!("{}/api/v4/projects/{}", self.instance, crate::encode(&self.path));
        let Some(rest) = request.url.strip_prefix(&prefix) else { return message(404, "404 Project Not Found") };
        let route = rest.split('?').next().unwrap_or_default();
        match (request.method, route) {
            ("GET", "") => json_response(
                200,
                &json!({
                    "id": 42,
                    "path_with_namespace": self.path,
                    "default_branch": self.default_branch,
                    "web_url": format!("{}/{}", self.instance, self.path),
                    "permissions": {"project_access": {"access_level": if self.can_push { 40 } else { 20 }}, "group_access": null},
                }),
            ),
            ("GET", "/members/all") => {
                let mut all = vec![json!({"id": 7, "username": self.user, "access_level": 50})];
                all.extend(self.members.iter().map(|(u, l)| json!({"username": u, "access_level": l})));
                json_response(200, &Value::Array(all))
            }
            ("POST", "/members") => {
                let body = serde_json::from_slice::<Value>(request.body.as_deref().unwrap_or_default()).unwrap_or(Value::Null);
                let Some(login) = body["user_id"].as_u64().and_then(|id| self.users.get((id as usize).wrapping_sub(100))).cloned() else {
                    return message(404, "404 User Not Found");
                };
                if self.members.contains_key(&login) {
                    return message(409, "Member already exists");
                }
                self.members.insert(login.clone(), body["access_level"].as_u64().unwrap_or_default());
                json_response(201, &json!({"username": login}))
            }
            ("PUT", r) if r.starts_with("/members/") => {
                let id = r["/members/".len()..].parse::<usize>().unwrap_or_default();
                let body = serde_json::from_slice::<Value>(request.body.as_deref().unwrap_or_default()).unwrap_or(Value::Null);
                let member = self.users.get(id.wrapping_sub(100)).and_then(|login| self.members.get_mut(login));
                match (member, body["access_level"].as_u64()) {
                    (Some(level), Some(new)) => {
                        *level = new;
                        json_response(200, &json!({"id": id, "access_level": new}))
                    }
                    (None, _) => message(404, "404 Not Found"),
                    (Some(_), None) => message(400, "access_level is missing"),
                }
            }
            ("DELETE", r) if r.starts_with("/members/") => {
                let id = r["/members/".len()..].parse::<usize>().unwrap_or_default();
                match self.users.get(id.wrapping_sub(100)).cloned() {
                    Some(login) if self.members.remove(&login).is_some() => Response { status: 204, ..Default::default() },
                    _ => message(404, "404 Not Found"),
                }
            }
            ("GET", r) if r.starts_with("/repository/branches/") => {
                let name = decode(&r["/repository/branches/".len()..]);
                match self.branches.get(&name) {
                    Some(commit) => {
                        let can_push = self.can_push && !self.protected.contains(&name);
                        json_response(
                            200,
                            &json!({"name": name, "commit": {"id": commit}, "can_push": can_push, "protected": self.protected.contains(&name)}),
                        )
                    }
                    None => message(404, "404 Branch Not Found"),
                }
            }
            ("GET", "/repository/branches") => {
                let all = self.branch_list(|name, commit, protected| json!({"name": name, "commit": {"id": commit}, "protected": protected, "default": self.default_branch.as_deref() == Some(name)}));
                self.page(request, all)
            }
            ("GET", "/repository/tree") => self.tree(request),
            ("GET", r) if r.starts_with("/repository/blobs/") && r.ends_with("/raw") => {
                let id = &r["/repository/blobs/".len()..r.len() - "/raw".len()];
                match self.blobs.get(id) {
                    Some(bytes) if bytes.len() as u64 > request.max_body => Response { status: 200, too_large: true, ..Default::default() },
                    Some(bytes) => Response { status: 200, headers: Vec::new(), body: bytes.clone(), too_large: false },
                    None => message(404, "404 Not Found"),
                }
            }
            ("POST", "/repository/commits") => self.commit(request),
            ("GET", r) if r.starts_with("/repository/commits/") => match self.commits.get(&r["/repository/commits/".len()..]) {
                Some(c) => json_response(
                    200,
                    &json!({"id": &r["/repository/commits/".len()..], "message": c.message, "parent_ids": c.parent.iter().collect::<Vec<_>>()}),
                ),
                None => message(404, "404 Commit Not Found"),
            },
            ("POST", "/merge_requests") => self.merge_request(request),
            _ => message(404, "404 Not Found"),
        }
    }

    fn tree(&self, request: &Request) -> Response {
        let q = query(&request.url);
        let Some(commit) = q.get("ref").and_then(|r| self.commits.get(r).or_else(|| self.branches.get(r).and_then(|c| self.commits.get(c)))) else {
            return message(404, "404 Tree Not Found");
        };
        // Folders are listed too, as GitLab does with `recursive=true`.
        let mut entries: BTreeMap<String, Value> = BTreeMap::new();
        for (path, e) in &commit.files {
            let mut at = 0;
            while let Some(i) = path[at..].find('/') {
                let dir = &path[..at + i];
                entries
                    .entry(dir.to_owned())
                    .or_insert_with(|| json!({"id": id_of(dir), "name": dir, "type": "tree", "path": dir, "mode": "040000"}));
                at += i + 1;
            }
            let kind = if e.mode == "160000" { "commit" } else { "blob" };
            entries.insert(path.clone(), json!({"id": e.id, "name": path.rsplit('/').next(), "type": kind, "path": path, "mode": e.mode}));
        }
        let all: Vec<Value> = entries.into_values().collect();
        let page: usize = q.get("page").and_then(|p| p.parse().ok()).unwrap_or(1).max(1);
        let start = (page - 1) * self.per_page;
        let items: Vec<Value> = all.iter().skip(start).take(self.per_page).cloned().collect();
        let mut response = json_response(200, &Value::Array(items));
        let more = start + self.per_page < all.len();
        let next = if more { (page + 1).to_string() } else { String::new() };
        response.headers.push(("x-next-page".to_owned(), next.clone()));
        if more && self.link_header {
            let base = request.url.split("&page=").next().unwrap_or(&request.url);
            response.headers.push(("link".to_owned(), format!("<{base}&page={next}>; rel=\"next\", <{base}&page=1>; rel=\"first\"")));
        }
        response
    }

    fn commit(&mut self, request: &Request) -> Response {
        run_race(self);
        let Ok(body) = serde_json::from_slice::<Value>(request.body.as_deref().unwrap_or_default()) else { return message(400, "bad JSON") };
        let (Some(branch), Some(commit_message), Some(actions)) =
            (body["branch"].as_str(), body["commit_message"].as_str(), body["actions"].as_array())
        else {
            return message(400, "branch, commit_message and actions are required");
        };
        self.last_actions = actions.clone();
        self.last_paths = actions.iter().filter_map(|a| a["file_path"].as_str().map(str::to_owned)).collect();
        if !self.can_push || self.protected.contains(branch) {
            return message(403, "403 Forbidden - You are not allowed to push into this branch");
        }
        let parent = match (body["start_sha"].as_str(), self.branches.get(branch)) {
            (Some(_), Some(_)) => {
                return message(400, &format!("A branch called '{branch}' already exists. Switch to that branch in order to make changes"));
            }
            (Some(start), None) if self.commits.contains_key(start) => start.to_owned(),
            (Some(_), None) => return message(404, "404 Commit Not Found"),
            (None, Some(head)) => head.clone(),
            // An empty project takes a first commit on a new branch.
            (None, None) if self.branches.is_empty() => String::new(),
            (None, None) => return message(400, "You can only create or edit files when you are on a branch"),
        };
        let mut files = self.commits.get(&parent).map(|c| c.files.clone()).unwrap_or_default();
        for a in actions {
            let path = a["file_path"].as_str().unwrap_or_default().to_owned();
            let content = || -> Option<Vec<u8>> {
                let c = a["content"].as_str()?;
                if a["encoding"].as_str() == Some("base64") {
                    base64::engine::general_purpose::STANDARD.decode(c).ok()
                } else {
                    Some(c.as_bytes().to_vec())
                }
            };
            match a["action"].as_str() {
                Some("create") | Some("update") => {
                    let exists = files.contains_key(&path);
                    if a["action"] == "create" && exists {
                        return message(400, "A file with this name already exists");
                    }
                    if a["action"] == "update" && !exists {
                        return message(400, "A file with this name doesn't exist");
                    }
                    let Some(bytes) = content() else { return message(400, "content is missing") };
                    let id = texcraft_history::store::blob_id(&bytes).unwrap_or_default();
                    self.blobs.insert(id.clone(), bytes);
                    files.insert(path, Entry { mode: "100644".to_owned(), id });
                }
                Some("delete") => {
                    if files.remove(&path).is_none() {
                        return message(400, "A file with this name doesn't exist");
                    }
                }
                Some("move") => {
                    let from = a["previous_path"].as_str().unwrap_or_default();
                    let Some(mut entry) = files.remove(from) else { return message(400, "A file with this name doesn't exist") };
                    if let Some(bytes) = content() {
                        entry.id = texcraft_history::store::blob_id(&bytes).unwrap_or_default();
                        self.blobs.insert(entry.id.clone(), bytes);
                    }
                    if files.contains_key(&path) {
                        return message(400, "A file with this name already exists");
                    }
                    files.insert(path, entry);
                }
                _ => return message(400, "unknown action"),
            }
        }
        let parent = Some(parent).filter(|p| !p.is_empty());
        let id = make_commit_saying(self, parent.clone(), files, commit_message);
        self.branches.insert(branch.to_owned(), id.clone());
        json_response(201, &json!({"id": id, "parent_ids": parent.into_iter().collect::<Vec<_>>()}))
    }
}

impl State {
    fn merge_request(&mut self, request: &Request) -> Response {
        let Ok(body) = serde_json::from_slice::<Value>(request.body.as_deref().unwrap_or_default()) else { return message(400, "bad JSON") };
        let (Some(source), Some(target), Some(title)) = (body["source_branch"].as_str(), body["target_branch"].as_str(), body["title"].as_str())
        else {
            return message(400, "source_branch, target_branch and title are required");
        };
        if !self.branches.contains_key(source) || !self.branches.contains_key(target) {
            return message(404, "404 Branch Not Found");
        }
        if !self.can_push {
            return message(403, "403 Forbidden");
        }
        let iid = self.merge_requests.len() as u64 + 1;
        self.merge_requests.push(FakeMergeRequest { iid, source: source.to_owned(), target: target.to_owned(), title: title.to_owned() });
        json_response(201, &json!({"iid": iid, "web_url": format!("{}/{}/-/merge_requests/{iid}", self.instance, self.path)}))
    }
}

/// GitHub's answers.
impl State {
    fn github(&mut self, request: &Request) -> Response {
        if request.url.starts_with("https://api.github.com/user/repos?") {
            let all: Vec<Value> = self.listed.iter().filter(|l| l.member).map(github_repo).collect();
            return self.page(request, all);
        }
        const INVITATIONS: &str = "https://api.github.com/user/repository_invitations";
        if request.method == "GET" && request.url.starts_with(&format!("{INVITATIONS}?")) {
            return self.page(request, self.received.clone());
        }
        if let Some(id) = request.url.strip_prefix(&format!("{INVITATIONS}/")).and_then(|id| id.parse::<u64>().ok()) {
            let Some(at) = self.received.iter().position(|i| i["id"] == id) else { return message(404, "Not Found") };
            let repo = self.received.remove(at)["repository"]["full_name"].as_str().unwrap_or_default().to_owned();
            self.answered.push((repo, request.method == "PATCH"));
            return Response { status: 204, ..Default::default() };
        }
        if request.url.starts_with("https://api.github.com/search/repositories?") {
            return self.github_search(request);
        }
        if request.method == "GET" && request.url == "https://api.github.com/user" {
            return json_response(200, &json!({"login": self.user, "name": self.user}));
        }
        if request.method == "GET" && request.url.starts_with("https://api.github.com/search/users?") {
            let q = query(&request.url).get("q").cloned().unwrap_or_default();
            let items: Vec<Value> = self.users.iter().filter(|u| u.contains(q.as_str())).map(|u| json!({"login": u})).collect();
            return json_response(200, &json!({"total_count": items.len(), "items": items}));
        }
        if request.method == "GET" && request.url.starts_with("https://api.github.com/user/orgs") {
            let orgs: Vec<Value> = self.groups.iter().map(|(id, path)| json!({"id": id, "login": path})).collect();
            return json_response(200, &Value::Array(orgs));
        }
        if request.method == "POST" && (request.url == "https://api.github.com/user/repos" || request.url.starts_with("https://api.github.com/orgs/"))
        {
            return self.github_create(request);
        }
        if request.method == "GET" && self.taken.iter().any(|p| request.url.eq_ignore_ascii_case(&format!("https://api.github.com/repos/{p}"))) {
            return json_response(
                200,
                &json!({"id": 4343, "full_name": &request.url["https://api.github.com/repos/".len()..], "permissions": {"push": self.can_push, "pull": true}}),
            );
        }
        let prefix = format!("https://api.github.com/repos/{}", self.path);
        let Some(rest) = request.url.strip_prefix(&prefix) else { return message(404, "Not Found") };
        let route = rest.split('?').next().unwrap_or_default().to_owned();
        let body = serde_json::from_slice::<Value>(request.body.as_deref().unwrap_or_default()).unwrap_or(Value::Null);
        let writes = request.method != "GET";
        if writes && !self.can_push {
            return message(403, "Resource not accessible by personal access token");
        }
        match (request.method, route.as_str()) {
            ("GET", "") => json_response(
                200,
                &json!({
                    "id": 4242,
                    "full_name": self.path,
                    "default_branch": self.default_branch,
                    "html_url": format!("{}/{}", self.instance, self.path),
                    "permissions": {"admin": false, "push": self.can_push, "pull": true},
                }),
            ),
            ("GET", "/collaborators") => {
                let mut all = vec![json!({"login": self.user, "permissions": {"push": true}})];
                all.extend(self.members.iter().map(|(u, l)| json!({"login": u, "permissions": {"push": *l >= 30, "pull": true}})));
                json_response(200, &Value::Array(all))
            }
            ("PUT", r) if r.starts_with("/collaborators/") => {
                let login = decode(&r["/collaborators/".len()..]);
                if !self.users.contains(&login) {
                    return message(404, "Not Found");
                }
                let body: Value = serde_json::from_slice(request.body.as_deref().unwrap_or_default()).unwrap_or_default();
                let (level, said) = if body["permission"] == "pull" { (20, "read") } else { (30, "write") };
                // A collaborator already: GitHub sets the permission given, and answers 204.
                if let Some(had) = self.members.get_mut(&login) {
                    *had = level;
                    return Response { status: 204, ..Default::default() };
                }
                self.invited.insert(login.clone(), level);
                json_response(201, &json!({"invitee": {"login": login}, "permissions": said}))
            }
            ("DELETE", r) if r.starts_with("/collaborators/") => {
                let login = decode(&r["/collaborators/".len()..]);
                self.members.remove(&login);
                Response { status: 204, ..Default::default() }
            }
            ("GET", "/branches") => {
                let all = self.branch_list(|name, commit, protected| json!({"name": name, "commit": {"sha": commit}, "protected": protected}));
                self.page(request, all)
            }
            ("GET", r) if r.starts_with("/branches/") => {
                let name = decode(&r["/branches/".len()..]);
                match self.branches.get(&name) {
                    Some(commit) => {
                        json_response(200, &json!({"name": name, "commit": {"sha": commit}, "protected": self.protected.contains(&name)}))
                    }
                    None => message(404, "Branch not found"),
                }
            }
            ("GET", r) if r.starts_with("/git/trees/") => self.github_tree(&r["/git/trees/".len()..]),
            ("GET", r) if r.starts_with("/git/blobs/") => match self.blobs.get(&r["/git/blobs/".len()..]) {
                Some(bytes) => {
                    let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
                    // In lines of 60 characters, as GitHub sends it.
                    let lines: Vec<String> = encoded.as_bytes().chunks(60).map(|l| String::from_utf8_lossy(l).into_owned()).collect();
                    let id = &r["/git/blobs/".len()..];
                    let response = json_response(200, &json!({"sha": id, "size": bytes.len(), "content": lines.join("\n"), "encoding": "base64"}));
                    if response.body.len() as u64 > request.max_body {
                        Response { status: 200, too_large: true, ..Default::default() }
                    } else {
                        response
                    }
                }
                None => message(404, "Not Found"),
            },
            ("GET", r) if r.starts_with("/git/commits/") => match self.commits.get(&r["/git/commits/".len()..]) {
                Some(c) => json_response(
                    200,
                    &json!({"sha": &r["/git/commits/".len()..], "message": c.message, "tree": {"sha": c.tree}, "parents": c.parent.iter().map(|p| json!({"sha": p})).collect::<Vec<_>>()}),
                ),
                None => message(404, "Not Found"),
            },
            ("POST", "/git/blobs") => {
                let Some(bytes) = body["content"].as_str().and_then(|c| base64::engine::general_purpose::STANDARD.decode(c).ok()) else {
                    return message(422, "Invalid request.");
                };
                let id = texcraft_history::store::blob_id(&bytes).unwrap_or_default();
                self.blobs.insert(id.clone(), bytes);
                json_response(201, &json!({"sha": id}))
            }
            ("POST", "/git/trees") => self.github_new_tree(&body),
            ("POST", "/git/commits") => {
                let (Some(tree), Some(parents)) = (body["tree"].as_str(), body["parents"].as_array()) else {
                    return message(422, "Invalid request.");
                };
                let Some(files) = self.trees.get(tree).cloned() else { return message(422, "Tree SHA does not exist") };
                let parent = parents.first().and_then(Value::as_str).map(str::to_owned);
                if parent.as_ref().is_some_and(|p| !self.commits.contains_key(p)) {
                    return message(422, "Parent SHA does not exist or is not a commit object");
                }
                let id = make_commit_saying(self, parent.clone(), files, body["message"].as_str().unwrap_or_default());
                json_response(201, &json!({"sha": id, "parents": parent.iter().map(|p| json!({"sha": p})).collect::<Vec<_>>()}))
            }
            ("PATCH", r) if r.starts_with("/git/refs/heads/") => {
                run_race(self);
                let name = decode(&r["/git/refs/heads/".len()..]);
                let Some(sha) = body["sha"].as_str().filter(|s| self.commits.contains_key(*s)).map(str::to_owned) else {
                    return message(422, "Object does not exist");
                };
                let Some(head) = self.branches.get(&name).cloned() else { return message(422, "Reference does not exist") };
                if self.protected.contains(&name) {
                    return message(422, &format!("Protected branch update failed for refs/heads/{name}."));
                }
                if self.rules.contains(&name) {
                    return message(422, "Repository rule violations found");
                }
                if body["force"] != true && !self.descends(&sha, &head) {
                    return message(422, "Update is not a fast forward");
                }
                self.branches.insert(name.clone(), sha.clone());
                json_response(200, &json!({"ref": format!("refs/heads/{name}"), "object": {"sha": sha, "type": "commit"}}))
            }
            ("POST", "/git/refs") => {
                let (Some(name), Some(sha)) = (body["ref"].as_str().and_then(|r| r.strip_prefix("refs/heads/")), body["sha"].as_str()) else {
                    return message(422, "Invalid request.");
                };
                if self.branches.contains_key(name) {
                    return message(422, "Reference already exists");
                }
                if !self.commits.contains_key(sha) {
                    return message(422, "Object does not exist");
                }
                self.branches.insert(name.to_owned(), sha.to_owned());
                json_response(201, &json!({"ref": format!("refs/heads/{name}"), "object": {"sha": sha, "type": "commit"}}))
            }
            ("POST", "/pulls") => {
                let (Some(head), Some(base), Some(title)) = (body["head"].as_str(), body["base"].as_str(), body["title"].as_str()) else {
                    return message(422, "Validation Failed");
                };
                if !self.branches.contains_key(head) || !self.branches.contains_key(base) {
                    return message(422, "Validation Failed");
                }
                let iid = self.merge_requests.len() as u64 + 1;
                self.merge_requests.push(FakeMergeRequest { iid, source: head.to_owned(), target: base.to_owned(), title: title.to_owned() });
                json_response(201, &json!({"number": iid, "html_url": format!("{}/{}/pull/{iid}", self.instance, self.path)}))
            }
            _ => message(404, "Not Found"),
        }
    }

    /// Whether commit `id` is `ancestor` or has it among its parents' parents.
    fn descends(&self, id: &str, ancestor: &str) -> bool {
        let mut at = Some(id.to_owned());
        while let Some(c) = at {
            if c == ancestor {
                return true;
            }
            at = self.commits.get(&c).and_then(|c| c.parent.clone());
        }
        false
    }

    /// A commit's or a tree's entries, folders too, as `?recursive=1` lists them.
    fn github_tree(&self, id: &str) -> Response {
        let Some(files) = self.commits.get(id).map(|c| &c.files).or_else(|| self.trees.get(id)) else { return message(404, "Not Found") };
        let mut entries: BTreeMap<String, Value> = BTreeMap::new();
        for (path, e) in files {
            let mut at = 0;
            while let Some(i) = path[at..].find('/') {
                let dir = &path[..at + i];
                entries.entry(dir.to_owned()).or_insert_with(|| json!({"path": dir, "mode": "040000", "type": "tree", "sha": id_of(dir)}));
                at += i + 1;
            }
            let kind = if e.mode == "160000" { "commit" } else { "blob" };
            entries.insert(path.clone(), json!({"path": path, "mode": e.mode, "type": kind, "sha": e.id}));
        }
        let tree: Vec<Value> = entries.into_values().collect();
        json_response(200, &json!({"sha": id, "tree": tree, "truncated": self.truncated}))
    }

    /// A tree made from `base_tree` with the entries given: a blob's id, or none to remove it.
    fn github_new_tree(&mut self, body: &Value) -> Response {
        let Some(entries) = body["tree"].as_array() else { return message(422, "Invalid tree info") };
        let mut files = match body["base_tree"].as_str() {
            Some(base) => match self.trees.get(base) {
                Some(files) => files.clone(),
                None => return message(422, "base_tree is not a valid tree oid"),
            },
            None => BTreeMap::new(),
        };
        self.last_paths.clear();
        for e in entries {
            let Some(path) = e["path"].as_str() else { return message(422, "Invalid tree info") };
            self.last_paths.push(path.to_owned());
            match e["sha"].as_str() {
                Some(sha) if self.blobs.contains_key(sha) => {
                    files.insert(path.to_owned(), Entry { mode: e["mode"].as_str().unwrap_or("100644").to_owned(), id: sha.to_owned() });
                }
                Some(_) => return message(422, "GitRPC::BadObjectState"),
                None => {
                    files.remove(path);
                }
            }
        }
        let id = make_tree(self, files);
        json_response(201, &json!({"sha": id}))
    }
}

/// A repository as GitHub's lists give it.
fn github_repo(l: &FakeListed) -> Value {
    json!({
        "full_name": l.path,
        "private": l.visibility != "public",
        "visibility": l.visibility,
        "default_branch": l.default_branch,
        "pushed_at": l.activity,
        "description": format!("The {} project", l.path),
    })
}

/// The listings: branches, projects, repositories, and their pages.
impl State {
    /// The branches in their names' order, each as `make` writes it from its name, head and
    /// whether it is protected.
    fn branch_list(&self, make: impl Fn(&str, &str, bool) -> Value) -> Vec<Value> {
        self.branches.iter().map(|(name, commit)| make(name, commit, self.protected.contains(name))).collect()
    }

    /// Page `page` of `all` (the request's `per_page` entries, no more than the fake's), with the
    /// next page's number (GitLab's `X-Next-Page`) and address (`Link`).
    fn page(&self, request: &Request, all: Vec<Value>) -> Response {
        let q = query(&request.url);
        let asked = q.get("per_page").or_else(|| q.get("limit"));
        let per_page = asked.and_then(|p| p.parse().ok()).unwrap_or(20usize).clamp(1, self.per_page);
        let page: usize = q.get("page").and_then(|p| p.parse().ok()).unwrap_or(1).max(1);
        let start = (page - 1) * per_page;
        let items: Vec<Value> = all.iter().skip(start).take(per_page).cloned().collect();
        let mut response = json_response(200, &Value::Array(items));
        let more = start + per_page < all.len();
        let next = if more { (page + 1).to_string() } else { String::new() };
        if self.service == Service::GitLab {
            response.headers.push(("x-next-page".to_owned(), next.clone()));
        }
        if self.service == Service::Gitea {
            response.headers.push(("x-total-count".to_owned(), all.len().to_string()));
        }
        if more && (self.link_header || self.service != Service::GitLab) {
            let base = request.url.split("&page=").next().unwrap_or(&request.url);
            response.headers.push(("link".to_owned(), format!("<{base}&page={next}>; rel=\"next\"")));
        }
        response
    }

    /// GitLab's projects the user is a member of, those whose name or path holds `search` (and
    /// whose namespace does, with `search_namespaces`).
    fn gitlab_projects(&self, request: &Request) -> Response {
        let q = query(&request.url);
        if q.get("membership").map(String::as_str) != Some("true") {
            return message(400, "the fake lists only the user's projects");
        }
        let search = q.get("search").map(|s| s.to_lowercase()).unwrap_or_default();
        let namespaces = q.get("search_namespaces").map(String::as_str) == Some("true");
        let all: Vec<Value> = self
            .listed
            .iter()
            .filter(|l| l.member)
            .filter(|l| {
                let path = l.path.to_lowercase();
                let name = path.rsplit('/').next().unwrap_or_default();
                search.is_empty() || name.contains(&search) || (namespaces && path.contains(&search))
            })
            .map(|l| {
                json!({
                    "path_with_namespace": l.path,
                    "visibility": l.visibility,
                    "default_branch": l.default_branch,
                    "last_activity_at": l.activity,
                    "description": null,
                })
            })
            .collect();
        self.page(request, all)
    }

    /// GitHub's search of repositories by name (`<text> in:name`, `user:<owner>`): the public
    /// ones and those the user reaches.
    fn github_search(&self, request: &Request) -> Response {
        let q = query(&request.url).get("q").cloned().unwrap_or_default().replace('+', " ");
        let (mut text, mut owner) = (String::new(), None);
        for part in q.split_whitespace() {
            match part.strip_prefix("user:") {
                Some(o) => owner = Some(o.to_lowercase()),
                None if part == "in:name" => {}
                None => text = part.to_lowercase(),
            }
        }
        let items: Vec<Value> = self
            .listed
            .iter()
            .filter(|l| {
                let path = l.path.to_lowercase();
                let (o, name) = path.split_once('/').unwrap_or_default();
                name.contains(&text) && owner.as_deref().is_none_or(|w| w == o)
            })
            .map(github_repo)
            .collect();
        json_response(200, &json!({"total_count": items.len(), "incomplete_results": false, "items": items}))
    }
}

impl State {
    /// Takes repository `path` as the fake's project, empty; a refusal when it exists already.
    fn make_repository(&mut self, path: String, body: &Value) -> bool {
        if self.taken.contains(&path) || (!self.path.is_empty() && self.path == path) {
            return false;
        }
        self.created.push(body.clone());
        self.taken.insert(path.clone());
        self.path = path;
        self.branches.clear();
        self.default_branch = Some("main".to_owned());
        true
    }

    fn github_create(&mut self, request: &Request) -> Response {
        let body = serde_json::from_slice::<Value>(request.body.as_deref().unwrap_or_default()).unwrap_or(Value::Null);
        let Some(name) = body["name"].as_str() else { return message(422, "Validation Failed") };
        let owner = match request.url.strip_prefix("https://api.github.com/orgs/").and_then(|r| r.strip_suffix("/repos")) {
            Some(org) if self.groups.iter().any(|(_, g)| g == org) => org.to_owned(),
            Some(_) => return message(404, "Not Found"),
            None => self.user.clone(),
        };
        let path = format!("{owner}/{name}");
        if !self.make_repository(path.clone(), &body) {
            return json_response(
                422,
                &json!({"message": "Repository creation failed.", "errors": [{"resource": "Repository", "code": "custom", "field": "name", "message": "name already exists on this account"}]}),
            );
        }
        if body["auto_init"] == true {
            let readme = b"# README\n";
            let id = texcraft_history::store::blob_id(readme).unwrap_or_default();
            self.blobs.insert(id.clone(), readme.to_vec());
            let files = BTreeMap::from([("README.md".to_owned(), Entry { mode: "100644".to_owned(), id })]);
            new_commit(self, "main", None, files);
        }
        json_response(
            201,
            &json!({"id": 4242, "full_name": path, "html_url": format!("{}/{path}", self.instance), "clone_url": format!("{}/{path}.git", self.instance), "default_branch": "main", "private": body["private"]}),
        )
    }

    fn gitlab_create(&mut self, request: &Request) -> Response {
        let body = serde_json::from_slice::<Value>(request.body.as_deref().unwrap_or_default()).unwrap_or(Value::Null);
        let Some(name) = body["path"].as_str().or(body["name"].as_str()) else { return message(400, "name is missing") };
        let owner = match body["namespace_id"].as_u64() {
            Some(id) => match self.groups.iter().find(|(g, _)| *g == id) {
                Some((_, path)) => path.clone(),
                None => return message(404, "404 Namespace Not Found"),
            },
            None => self.user.clone(),
        };
        let path = format!("{owner}/{name}");
        if !self.make_repository(path.clone(), &body) {
            return json_response(400, &json!({"message": {"name": ["has already been taken"], "path": ["has already been taken"]}}));
        }
        json_response(
            201,
            &json!({"id": 42, "path_with_namespace": path, "web_url": format!("{}/{path}", self.instance), "http_url_to_repo": format!("{}/{path}.git", self.instance), "default_branch": "main", "visibility": body["visibility"]}),
        )
    }
}

/// Gitea's answers.
impl State {
    fn gitea(&mut self, request: &Request) -> Response {
        let api = format!("{}/api/v1", self.instance);
        let body = serde_json::from_slice::<Value>(request.body.as_deref().unwrap_or_default()).unwrap_or(Value::Null);
        if request.method == "GET" && request.url == format!("{api}/user") {
            return json_response(200, &json!({"id": 1, "login": self.user, "username": self.user, "full_name": ""}));
        }
        if request.method == "GET" && request.url.starts_with(&format!("{api}/user/orgs")) {
            let orgs: Vec<Value> = self.groups.iter().map(|(id, path)| json!({"id": id, "username": path, "name": path})).collect();
            return json_response(200, &Value::Array(orgs));
        }
        if request.method == "GET" && request.url.starts_with(&format!("{api}/user/repos?")) {
            let all: Vec<Value> = self.listed.iter().filter(|l| l.member).map(gitea_repo).collect();
            return self.page(request, all);
        }
        if request.method == "GET" && request.url.starts_with(&format!("{api}/users/search?")) {
            let q = query(&request.url).get("q").cloned().unwrap_or_default();
            let data: Vec<Value> = self.users.iter().filter(|u| u.contains(q.as_str())).map(|u| json!({"login": u, "full_name": ""})).collect();
            return json_response(200, &json!({"ok": true, "data": data}));
        }
        if request.method == "GET" && request.url.starts_with(&format!("{api}/repos/search?")) {
            let q = query(&request.url).get("q").cloned().unwrap_or_default().to_lowercase();
            let all: Vec<Value> = self.listed.iter().filter(|l| l.path.to_lowercase().contains(&q)).map(gitea_repo).collect();
            let mut response = json_response(200, &json!({"ok": true, "data": all}));
            response.headers.push(("x-total-count".to_owned(), all.len().to_string()));
            return response;
        }
        if request.method == "POST" && (request.url == format!("{api}/user/repos") || request.url.starts_with(&format!("{api}/orgs/"))) {
            let Some(name) = body["name"].as_str() else { return message(422, "[Name]: Required") };
            let owner = match request.url.strip_prefix(&format!("{api}/orgs/")).and_then(|r| r.strip_suffix("/repos")) {
                Some(org) if self.groups.iter().any(|(_, g)| g == org) => org.to_owned(),
                Some(_) => return message(404, "The target couldn't be found."),
                None => self.user.clone(),
            };
            let path = format!("{owner}/{name}");
            if !self.make_repository(path.clone(), &body) {
                return message(409, "The repository with the same name already exists.");
            }
            return json_response(
                201,
                &json!({"id": 7, "full_name": path, "html_url": format!("{}/{path}", self.instance), "clone_url": format!("{}/{path}.git", self.instance), "default_branch": "main", "empty": true, "private": body["private"]}),
            );
        }
        if request.method == "GET" && self.taken.iter().any(|p| request.url == format!("{api}/repos/{p}")) {
            return json_response(200, &json!({"id": 8, "full_name": &request.url[api.len() + "/repos/".len()..]}));
        }
        let prefix = format!("{api}/repos/{}", self.path);
        let Some(rest) = request.url.strip_prefix(&prefix) else { return message(404, "The target couldn't be found.") };
        let route = rest.split('?').next().unwrap_or_default().to_owned();
        if request.method != "GET" && !self.can_push {
            return message(403, "user should have a permission to write to a repo");
        }
        match (request.method, route.as_str()) {
            ("GET", "") => json_response(
                200,
                &json!({
                    "id": 77,
                    "full_name": self.path,
                    "default_branch": self.default_branch.clone().unwrap_or_else(|| "main".to_owned()),
                    "empty": self.branches.is_empty(),
                    "html_url": format!("{}/{}", self.instance, self.path),
                    "owner": {"login": self.path.split('/').next().unwrap_or_default()},
                    "permissions": {"admin": false, "push": self.can_push, "pull": true},
                }),
            ),
            // Gitea's collaborators leave the owner out, and do not say what each may do.
            ("GET", "/collaborators") => {
                let all: Vec<Value> = self.members.keys().map(|u| json!({"login": u, "full_name": ""})).collect();
                json_response(200, &Value::Array(all))
            }
            ("GET", r) if r.starts_with("/collaborators/") && r.ends_with("/permission") => {
                let login = decode(&r["/collaborators/".len()..r.len() - "/permission".len()]);
                match self.members.get(&login) {
                    Some(level) => json_response(200, &json!({"permission": if *level >= 30 { "write" } else { "read" }, "user": {"login": login}})),
                    None => message(404, "The target couldn't be found."),
                }
            }
            ("GET", r) if r.starts_with("/collaborators/") => {
                let login = decode(&r["/collaborators/".len()..]);
                Response { status: if self.members.contains_key(&login) { 204 } else { 404 }, ..Default::default() }
            }
            // Added at once, no invitation; one already there gets the permission given.
            ("PUT", r) if r.starts_with("/collaborators/") => {
                let login = decode(&r["/collaborators/".len()..]);
                if !self.users.contains(&login) {
                    return message(422, "user does not exist");
                }
                let level = if body["permission"] == "read" { 20 } else { 30 };
                self.members.insert(login, level);
                Response { status: 204, ..Default::default() }
            }
            ("DELETE", r) if r.starts_with("/collaborators/") => {
                self.members.remove(&decode(&r["/collaborators/".len()..]));
                Response { status: 204, ..Default::default() }
            }
            ("GET", "/branches") => {
                let all = self.branch_list(|name, commit, protected| json!({"name": name, "commit": {"id": commit}, "protected": protected}));
                self.page(request, all)
            }
            ("GET", r) if r.starts_with("/branches/") => {
                let name = decode(&r["/branches/".len()..]);
                match self.branches.get(&name) {
                    Some(commit) => {
                        let protected = self.protected.contains(&name);
                        json_response(
                            200,
                            &json!({"name": name, "commit": {"id": commit}, "protected": protected, "user_can_push": self.can_push && !protected}),
                        )
                    }
                    None => message(404, "The target couldn't be found."),
                }
            }
            ("POST", "/branches") => {
                let Some(name) = body["new_branch_name"].as_str() else { return message(422, "[NewBranchName]: Required") };
                if self.branches.contains_key(name) {
                    return message(409, "The branch already exists.");
                }
                let from = body["old_ref_name"].as_str().unwrap_or_default();
                let Some(at) = self.commits.contains_key(from).then(|| from.to_owned()).or_else(|| self.branches.get(from).cloned()) else {
                    return message(404, "The old branch does not exist");
                };
                self.branches.insert(name.to_owned(), at.clone());
                json_response(201, &json!({"name": name, "commit": {"id": at}, "protected": false, "user_can_push": true}))
            }
            ("DELETE", r) if r.starts_with("/branches/") => {
                self.branches.remove(&decode(&r["/branches/".len()..]));
                Response { status: 204, ..Default::default() }
            }
            ("GET", r) if r.starts_with("/git/trees/") => self.gitea_tree(request, &r["/git/trees/".len()..]),
            ("GET", r) if r.starts_with("/git/blobs/") => match self.blobs.get(&r["/git/blobs/".len()..]) {
                Some(bytes) => {
                    let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
                    let id = &r["/git/blobs/".len()..];
                    let response = json_response(200, &json!({"sha": id, "size": bytes.len(), "content": encoded, "encoding": "base64"}));
                    if response.body.len() as u64 > request.max_body {
                        Response { status: 200, too_large: true, ..Default::default() }
                    } else {
                        response
                    }
                }
                None => message(400, "object does not exist"),
            },
            ("POST", "/contents") => self.gitea_contents(&body),
            ("POST", "/pulls") => {
                let (Some(head), Some(base), Some(title)) = (body["head"].as_str(), body["base"].as_str(), body["title"].as_str()) else {
                    return message(422, "[Head]: Required");
                };
                if !self.branches.contains_key(head) || !self.branches.contains_key(base) {
                    return message(404, "The target couldn't be found.");
                }
                let iid = self.merge_requests.len() as u64 + 1;
                self.merge_requests.push(FakeMergeRequest { iid, source: head.to_owned(), target: base.to_owned(), title: title.to_owned() });
                json_response(201, &json!({"number": iid, "html_url": format!("{}/{}/pulls/{iid}", self.instance, self.path)}))
            }
            _ => message(404, "The target couldn't be found."),
        }
    }

    /// A commit's or a tree's entries, folders too, in pages (`per_page`, no more than the fake's
    /// own), `truncated` while more pages follow, as Gitea lists them.
    fn gitea_tree(&self, request: &Request, id: &str) -> Response {
        let id = self.branches.get(id).map_or(id, String::as_str);
        let Some(files) = self.commits.get(id).map(|c| &c.files) else { return message(400, "sha not found") };
        let mut entries: BTreeMap<String, Value> = BTreeMap::new();
        for (path, e) in files {
            let mut at = 0;
            while let Some(i) = path[at..].find('/') {
                let dir = &path[..at + i];
                entries.entry(dir.to_owned()).or_insert_with(|| json!({"path": dir, "mode": "040000", "type": "tree", "sha": id_of(dir)}));
                at += i + 1;
            }
            let kind = if e.mode == "160000" { "commit" } else { "blob" };
            entries.insert(path.clone(), json!({"path": path, "mode": e.mode, "type": kind, "sha": e.id}));
        }
        let all: Vec<Value> = entries.into_values().collect();
        let q = query(&request.url);
        let per_page = q.get("per_page").and_then(|p| p.parse().ok()).unwrap_or(1000usize).clamp(1, self.per_page);
        let page: usize = q.get("page").and_then(|p| p.parse().ok()).unwrap_or(1).max(1);
        let start = (page - 1) * per_page;
        let items: Vec<Value> = all.iter().skip(start).take(per_page).cloned().collect();
        let tree = if items.is_empty() { Value::Null } else { Value::Array(items) };
        let truncated = self.truncated || start + per_page < all.len();
        json_response(200, &json!({"sha": id, "tree": tree, "truncated": truncated, "page": page, "total_count": all.len()}))
    }

    /// The contents API: the operations put on the branch's head as it is now (after any race),
    /// each update, deletion and move refused when its blob id is not the file's there.
    fn gitea_contents(&mut self, body: &Value) -> Response {
        run_race(self);
        let (Some(branch), Some(ops)) = (body["branch"].as_str(), body["files"].as_array()) else { return message(422, "files are required") };
        self.last_actions = ops.clone();
        self.last_paths = ops.iter().filter_map(|o| o["path"].as_str().map(str::to_owned)).collect();
        if self.protected.contains(branch) {
            return message(403, "user cannot commit to repo");
        }
        let parent = match self.branches.get(branch) {
            Some(head) => Some(head.clone()),
            None if self.branches.is_empty() => None,
            None => return message(404, &format!("branch does not exist [name: {branch}]")),
        };
        let mut files = parent.as_ref().and_then(|p| self.commits.get(p)).map(|c| c.files.clone()).unwrap_or_default();
        for o in ops {
            let path = o["path"].as_str().unwrap_or_default().to_owned();
            let bytes = o["content"].as_str().and_then(|c| base64::engine::general_purpose::STANDARD.decode(c).ok());
            let from = o["from_path"].as_str().filter(|f| !f.is_empty()).map(str::to_owned);
            let checked = from.clone().unwrap_or_else(|| path.clone());
            match o["operation"].as_str() {
                Some("create") => {
                    if files.contains_key(&path) {
                        return message(422, &format!("repository file already exists [path: {path}]"));
                    }
                    let bytes = bytes.unwrap_or_default();
                    let id = texcraft_history::store::blob_id(&bytes).unwrap_or_default();
                    self.blobs.insert(id.clone(), bytes);
                    files.insert(path, Entry { mode: "100644".to_owned(), id });
                }
                Some(op @ ("update" | "delete")) => {
                    let Some(entry) = files.get(&checked).cloned() else {
                        return message(500, &format!("object does not exist [id: , rel_path: {checked}]"));
                    };
                    if let Some(sha) = o["sha"].as_str()
                        && sha != entry.id
                    {
                        return message(422, &format!("sha does not match [given: {sha}, expected: {}]", entry.id));
                    }
                    files.remove(&checked);
                    if op == "update" {
                        if from.is_some() && files.contains_key(&path) {
                            return message(422, &format!("repository file already exists [path: {path}]"));
                        }
                        // Without contents, Gitea leaves the file empty.
                        let bytes = bytes.unwrap_or_default();
                        let id = texcraft_history::store::blob_id(&bytes).unwrap_or_default();
                        self.blobs.insert(id.clone(), bytes);
                        files.insert(path, Entry { mode: entry.mode, id });
                    }
                }
                _ => return message(422, "operation is create, update or delete"),
            }
        }
        let id = new_commit(self, branch, parent.clone(), files);
        json_response(201, &json!({"commit": {"sha": id, "parents": parent.iter().map(|p| json!({"sha": p})).collect::<Vec<_>>()}, "files": []}))
    }
}

/// A repository as Gitea's lists give it.
fn gitea_repo(l: &FakeListed) -> Value {
    json!({
        "full_name": l.path,
        "private": l.visibility == "private",
        "internal": l.visibility == "internal",
        "default_branch": l.default_branch,
        "empty": l.default_branch.is_none(),
        "updated_at": l.activity,
        "description": format!("The {} project", l.path),
    })
}

impl Transport for FakeGitLab {
    fn send(&self, request: Request) -> Sending<'_> {
        let response = self.lock().answer(&request);
        Box::pin(std::future::ready(Ok(response)))
    }
}

/// A transport that answers with the responses queued, in order (a status and a JSON body), and
/// keeps the requests: for exchanges whose answers a test writes out (signing in).
#[derive(Clone, Default)]
pub struct Script {
    answers: Arc<Mutex<std::collections::VecDeque<(u16, Value)>>>,
    sent: Arc<Mutex<Vec<Request>>>,
}

impl Script {
    pub fn new(answers: &[(u16, Value)]) -> Self {
        Self { answers: Arc::new(Mutex::new(answers.iter().cloned().collect())), sent: Arc::default() }
    }

    /// Queues one more answer.
    pub fn answer(&self, status: u16, body: Value) {
        self.answers.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push_back((status, body));
    }

    /// The requests sent so far.
    pub fn requests(&self) -> Vec<Request> {
        self.sent.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }

    /// The form fields of request `i`.
    pub fn form(&self, i: usize) -> Vec<(String, String)> {
        let body = self.requests().get(i).and_then(|r| r.body.clone()).unwrap_or_default();
        crate::oauth::parse_query(&String::from_utf8_lossy(&body))
    }

    /// A transport over this script.
    pub fn transport(&self) -> Box<dyn Transport> {
        Box::new(self.clone())
    }
}

impl Transport for Script {
    fn send(&self, request: Request) -> Sending<'_> {
        self.sent.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(request);
        let answer = self.answers.lock().unwrap_or_else(std::sync::PoisonError::into_inner).pop_front();
        let response = match answer {
            Some((status, body)) => Ok(Response { status, headers: Vec::new(), body: body.to_string().into_bytes(), too_large: false }),
            None => Err("no answer scripted".to_owned()),
        };
        Box::pin(std::future::ready(response))
    }
}
