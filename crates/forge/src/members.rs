//! Who may work on a repository (docs/collaboration.md §5.3): one's own access to it, the forge's
//! users found by name, and members added and removed. A live project's permissions are its
//! repository's: write access is the right to edit live, read access the right to watch.
//!
//! GitLab: project members, added with the Developer role (30) to edit or the Reporter role (20)
//! to read; access as `permissions` says, the higher of the project's and its group's. GitHub:
//! collaborators with the `push` or the `pull` permission, who accept GitHub's invitation first;
//! access as the repository's `permissions`. Gitea (and Forgejo): collaborators with the `write`
//! or the `read` permission, added at once (no invitation); access as the repository's
//! `permissions`, as on GitHub.

use serde_json::{Value, json};

use crate::http::check;
use crate::{Address, Error, Request, Result, Service, Token, Transport, encode};

const MAX_JSON: u64 = 4 * 1024 * 1024;
const API_VERSION: &str = "2022-11-28";

/// GitLab's access levels: Reporter reads the code, Developer writes.
const GITLAB_READ: u64 = 20;
const GITLAB_WRITE: u64 = 30;

/// What someone may do with a repository.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Access {
    /// Not found, or not allowed to read it.
    None,
    /// Read it (clone, watch a live session).
    Read,
    /// Push to it (edit live).
    Write,
}

/// A user of the forge, found by name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct User {
    /// GitHub's login, GitLab's username.
    pub login: String,
    /// Their display name, when the forge gives it.
    pub name: Option<String>,
    /// What they may do with the repository, when listed as one of its people.
    pub access: Option<Access>,
}

/// What adding someone did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Added {
    /// They are a member now (GitLab).
    Member,
    /// They were invited and must accept on the forge first (GitHub).
    Invited,
    /// They had access already: it is now the access given (a way to change someone's access).
    Already,
}

/// The members of one repository, with a token.
pub struct Members {
    transport: Box<dyn Transport>,
    address: Address,
    token: Token,
}

impl Members {
    pub fn new(transport: Box<dyn Transport>, address: Address, token: Token) -> Self {
        Self { transport, address, token }
    }

    fn service(&self) -> Service {
        self.address.service
    }

    fn repo(&self) -> String {
        let api = self.address.api();
        match self.service() {
            Service::GitHub | Service::Gitea => format!("{api}/repos/{}", self.address.path),
            Service::GitLab => format!("{api}/projects/{}", encode(&self.address.path)),
        }
    }

    async fn send(&self, method: &'static str, url: String, body: Option<Value>) -> Result<crate::Response> {
        let mut headers = vec![("Authorization".to_owned(), self.token.header())];
        match self.service() {
            Service::GitLab | Service::Gitea => headers.push(("Accept".to_owned(), "application/json".to_owned())),
            Service::GitHub => {
                headers.push(("Accept".to_owned(), "application/vnd.github+json".to_owned()));
                headers.push(("X-GitHub-Api-Version".to_owned(), API_VERSION.to_owned()));
            }
        }
        let body = match body {
            Some(v) => {
                headers.push(("Content-Type".to_owned(), "application/json".to_owned()));
                Some(serde_json::to_vec(&v).map_err(|e| Error::Invalid(e.to_string()))?)
            }
            None => None,
        };
        let request = Request { method, url, headers, body, max_body: MAX_JSON };
        self.transport.send(request).await.map_err(|why| Error::Network { forge: self.service(), why })
    }

    async fn json(&self, method: &'static str, url: String, body: Option<Value>, what: &str) -> Result<Value> {
        let response = check(self.service(), self.send(method, url, body).await?, what)?;
        if response.too_large {
            return Err(Error::Invalid(format!("the answer about {what} is too large")));
        }
        if response.body.is_empty() {
            return Ok(Value::Null);
        }
        serde_json::from_slice(&response.body).map_err(|e| Error::Invalid(e.to_string()))
    }

    /// The signed-in account's name.
    pub async fn me(&self) -> Result<String> {
        let user = self.json("GET", format!("{}/user", self.address.api()), None, "the signed-in account").await?;
        let login = match self.service() {
            Service::GitHub | Service::Gitea => user["login"].as_str(),
            Service::GitLab => user["username"].as_str(),
        };
        login.map(str::to_owned).ok_or_else(|| Error::Invalid("the account has no name".to_owned()))
    }

    /// The signed-in account's access to the repository. A repository it cannot see is
    /// [`Access::None`], as the forge answers for a private one.
    pub async fn access(&self) -> Result<Access> {
        let response = self.send("GET", self.repo(), None).await?;
        if response.status == 404 {
            return Ok(Access::None);
        }
        let response = check(self.service(), response, "the repository")?;
        let v: Value = serde_json::from_slice(&response.body).map_err(|e| Error::Invalid(e.to_string()))?;
        Ok(match self.service() {
            Service::GitHub | Service::Gitea => {
                let p = &v["permissions"];
                if p["push"] == json!(true) || p["admin"] == json!(true) || p["maintain"] == json!(true) {
                    Access::Write
                } else {
                    // Seen at all: readable (a public repository, or the pull permission).
                    Access::Read
                }
            }
            Service::GitLab => {
                let p = &v["permissions"];
                let level =
                    [&p["project_access"]["access_level"], &p["group_access"]["access_level"]].iter().filter_map(|l| l.as_u64()).max().unwrap_or(0);
                if level >= GITLAB_WRITE {
                    Access::Write
                } else if level >= GITLAB_READ || v["visibility"] == json!("public") || v["visibility"] == json!("internal") {
                    Access::Read
                } else {
                    Access::None
                }
            }
        })
    }

    /// The forge's users whose name starts with or contains `query`: at most ten.
    pub async fn search(&self, query: &str) -> Result<Vec<User>> {
        let query = query.trim();
        if query.is_empty() {
            return Ok(Vec::new());
        }
        let api = self.address.api();
        let found = match self.service() {
            Service::GitHub => {
                let v = self.json("GET", format!("{api}/search/users?q={}&per_page=10", encode(query)), None, "the users").await?;
                v["items"].as_array().cloned().unwrap_or_default()
            }
            Service::GitLab => {
                let v = self.json("GET", format!("{api}/users?search={}&per_page=10", encode(query)), None, "the users").await?;
                v.as_array().cloned().unwrap_or_default()
            }
            Service::Gitea => {
                let v = self.json("GET", format!("{api}/users/search?q={}&limit=10", encode(query)), None, "the users").await?;
                v["data"].as_array().cloned().unwrap_or_default()
            }
        };
        Ok(found.iter().filter_map(|u| user_of(self.service(), u)).collect())
    }

    /// The repository's members (GitLab, with those inherited from its groups) or collaborators
    /// (GitHub, Gitea), each with what they may do.
    pub async fn list(&self) -> Result<Vec<User>> {
        if self.service() == Service::Gitea {
            return self.gitea_list().await;
        }
        let all = match self.service() {
            Service::GitHub | Service::Gitea => {
                self.json("GET", format!("{}/collaborators?per_page=100", self.repo()), None, "the collaborators").await?
            }
            Service::GitLab => self.json("GET", format!("{}/members/all?per_page=100", self.repo()), None, "the members").await?,
        };
        let access = |u: &Value| match self.service() {
            Service::GitHub if u["permissions"]["push"] == json!(true) || u["permissions"].is_null() => Access::Write,
            Service::GitHub if u["permissions"]["pull"] == json!(true) => Access::Read,
            Service::GitHub | Service::Gitea => Access::None,
            Service::GitLab => match u["access_level"].as_u64().unwrap_or(0) {
                l if l >= GITLAB_WRITE => Access::Write,
                l if l >= GITLAB_READ => Access::Read,
                _ => Access::None,
            },
        };
        Ok(all
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|u| {
                let access = access(u);
                let user = user_of(self.service(), u)?;
                (access > Access::None).then_some(User { access: Some(access), ..user })
            })
            .collect())
    }

    /// Gives `login` `access` (write or read): a GitLab Developer or Reporter, a GitHub
    /// collaborator with push or pull (invited). Someone who has access already gets the one
    /// given instead.
    pub async fn add(&self, login: &str, access: Access) -> Result<Added> {
        let login = login.trim().trim_start_matches('@');
        if access == Access::None {
            return Err(Error::Invalid("Give them read or write access.".to_owned()));
        }
        match self.service() {
            Service::GitHub => {
                let url = format!("{}/collaborators/{}", self.repo(), encode(login));
                let permission = if access == Access::Write { "push" } else { "pull" };
                let response = self.send("PUT", url, Some(json!({"permission": permission}))).await?;
                if response.status == 404 {
                    return Err(Error::NoUser { forge: Service::GitHub, login: login.to_owned() });
                }
                let status = check(self.service(), response, "the invitation")?.status;
                Ok(if status == 201 { Added::Invited } else { Added::Already })
            }
            Service::GitLab => {
                let id = self.user_id(login).await?;
                let url = format!("{}/members", self.repo());
                let level = if access == Access::Write { GITLAB_WRITE } else { GITLAB_READ };
                let response = self.send("POST", url, Some(json!({"user_id": id, "access_level": level}))).await?;
                if response.status == 409 {
                    // A member already: their access becomes the one given, when it is not that
                    // already (a maintainer asked to edit stays one).
                    let now = self.list().await?.into_iter().find(|u| u.login.eq_ignore_ascii_case(login)).and_then(|u| u.access);
                    if now == Some(access) {
                        return Ok(Added::Already);
                    }
                    let url = format!("{}/members/{id}", self.repo());
                    let response = self.send("PUT", url, Some(json!({"access_level": level}))).await?;
                    check(self.service(), response, "the member's access")?;
                    return Ok(Added::Already);
                }
                check(self.service(), response, "the new member")?;
                Ok(Added::Member)
            }
            Service::Gitea => {
                let url = format!("{}/collaborators/{}", self.repo(), encode(login));
                // A collaborator answers 204, anyone else 404.
                let already = self.send("GET", url.clone(), None).await?.status == 204;
                let permission = if access == Access::Write { "write" } else { "read" };
                let response = self.send("PUT", url, Some(json!({"permission": permission}))).await?;
                if response.status == 404 || response.status == 422 {
                    return Err(Error::NoUser { forge: Service::Gitea, login: login.to_owned() });
                }
                check(self.service(), response, "the new collaborator")?;
                Ok(if already { Added::Already } else { Added::Member })
            }
        }
    }

    /// Gitea's repository owner and collaborators, each with the permission the server gives them
    /// (its list does not say it).
    async fn gitea_list(&self) -> Result<Vec<User>> {
        // The owner is no collaborator, and writes.
        let repo = self.json("GET", self.repo(), None, "the repository").await?;
        let mut users: Vec<User> = user_of(Service::Gitea, &repo["owner"]).map(|u| User { access: Some(Access::Write), ..u }).into_iter().collect();
        let all = self.json("GET", format!("{}/collaborators?limit=50", self.repo()), None, "the collaborators").await?;
        for u in all.as_array().into_iter().flatten() {
            let Some(user) = user_of(Service::Gitea, u) else { continue };
            let url = format!("{}/collaborators/{}/permission", self.repo(), encode(&user.login));
            let p = self.json("GET", url, None, "the collaborator's permission").await?;
            let access = match p["permission"].as_str().unwrap_or_default() {
                "write" | "admin" | "owner" => Access::Write,
                "read" => Access::Read,
                _ => Access::None,
            };
            if access > Access::None {
                users.push(User { access: Some(access), ..user });
            }
        }
        Ok(users)
    }

    /// Takes `login`'s access away (their membership or collaboration).
    pub async fn remove(&self, login: &str) -> Result<()> {
        let login = login.trim().trim_start_matches('@');
        let url = match self.service() {
            Service::GitHub | Service::Gitea => format!("{}/collaborators/{}", self.repo(), encode(login)),
            Service::GitLab => format!("{}/members/{}", self.repo(), self.user_id(login).await?),
        };
        let response = self.send("DELETE", url, None).await?;
        if response.status == 404 {
            return Ok(());
        }
        check(self.service(), response, "removing the member")?;
        Ok(())
    }

    /// GitLab's id for `login`.
    async fn user_id(&self, login: &str) -> Result<u64> {
        let url = format!("{}/users?username={}", self.address.api(), encode(login));
        let v = self.json("GET", url, None, "the user").await?;
        v.as_array()
            .and_then(|a| a.first())
            .and_then(|u| u["id"].as_u64())
            .ok_or_else(|| Error::NoUser { forge: Service::GitLab, login: login.to_owned() })
    }
}

fn user_of(service: Service, u: &Value) -> Option<User> {
    let login = match service {
        Service::GitHub | Service::Gitea => u["login"].as_str(),
        Service::GitLab => u["username"].as_str(),
    }?;
    let name = if service == Service::Gitea { &u["full_name"] } else { &u["name"] };
    let name = name.as_str().filter(|n| !n.is_empty() && *n != login).map(str::to_owned);
    Some(User { login: login.to_owned(), name, access: None })
}
