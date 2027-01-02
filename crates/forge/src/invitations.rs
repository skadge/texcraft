//! GitHub's invitations to work on a repository: someone added as a collaborator has access once
//! they accept. Listed for the signed-in account, then accepted or declined, with the sign-in's
//! `repo` scope. GitLab and Gitea add people at once, so they have none.

use serde_json::Value;

use crate::http::check;
use crate::members::Access;
use crate::{Address, Error, GITHUB_COM, Request, Response, Result, Service, Token, Transport};

const MAX_JSON: u64 = 4 * 1024 * 1024;
const API: &str = "https://api.github.com/user/repository_invitations";

/// An invitation the account has not answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invitation {
    pub id: u64,
    /// The repository, `owner/name`.
    pub repo: String,
    /// The user name of who sent it.
    pub by: Option<String>,
    /// What accepting gives.
    pub access: Access,
}

impl Invitation {
    /// The repository's page.
    pub fn url(&self) -> String {
        format!("{GITHUB_COM}/{}", self.repo)
    }
}

async fn send(transport: &dyn Transport, token: &Token, method: &'static str, url: String) -> Result<Response> {
    let headers = vec![
        ("Authorization".to_owned(), token.header()),
        ("Accept".to_owned(), "application/vnd.github+json".to_owned()),
        ("X-GitHub-Api-Version".to_owned(), "2022-11-28".to_owned()),
    ];
    let request = Request { method, url, headers, body: None, max_body: MAX_JSON };
    let response = transport.send(request).await.map_err(|why| Error::Network { forge: Service::GitHub, why })?;
    check(Service::GitHub, response, "the invitation")
}

/// The account's open invitations (the first hundred); those that expired are left out.
pub async fn list(transport: &dyn Transport, token: &Token) -> Result<Vec<Invitation>> {
    let response = send(transport, token, "GET", format!("{API}?per_page=100")).await?;
    if response.too_large {
        return Err(Error::Invalid("the answer about the invitations is too large".to_owned()));
    }
    let all: Value = serde_json::from_slice(&response.body).map_err(|e| Error::Invalid(e.to_string()))?;
    Ok(all.as_array().into_iter().flatten().filter(|i| i["expired"] != true).filter_map(read).collect())
}

fn read(i: &Value) -> Option<Invitation> {
    let repo = i["repository"]["full_name"].as_str()?;
    // Its address is opened later: it must be a repository's on github.com.
    let address = Address::parse_as(&format!("{GITHUB_COM}/{repo}"), Some(Service::GitHub)).ok()?;
    if address.instance != GITHUB_COM || address.path != repo {
        return None;
    }
    let access = match i["permissions"].as_str() {
        Some("write" | "maintain" | "admin") => Access::Write,
        _ => Access::Read,
    };
    Some(Invitation { id: i["id"].as_u64()?, repo: repo.to_owned(), by: i["inviter"]["login"].as_str().map(str::to_owned), access })
}

/// Accepts invitation `id`, or declines it.
pub async fn answer(transport: &dyn Transport, token: &Token, id: u64, accept: bool) -> Result<()> {
    send(transport, token, if accept { "PATCH" } else { "DELETE" }, format!("{API}/{id}")).await.map(|_| ())
}
