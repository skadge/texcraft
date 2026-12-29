//! Someone's public profile on a forge: their name and their picture (issue #272).
//!
//! A picture is loaded only from the forge itself, over HTTPS and without the token: a forge also
//! gives addresses elsewhere (GitLab and Gitea name Gravatar for those who uploaded none), and
//! those are left out, so that no other company learns who works with whom.

use serde_json::Value;

use crate::http::check;
use crate::{Address, Error, Request, Result, Service, Token, Transport, encode};

const MAX_JSON: u64 = 256 * 1024;
/// A picture is asked for at [`SIDE`] pixels; a server that ignores that may send a larger one.
const MAX_PICTURE: u64 = 1024 * 1024;
const SIDE: u32 = 64;

/// What a forge says of a user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub login: String,
    /// Their display name, when they gave one.
    pub name: Option<String>,
    /// Their picture's address on the forge, when they have one there.
    pub picture: Option<String>,
}

/// The profile of `login` on `instance`; none when the forge has no such user. The public forges
/// answer without a token.
pub async fn find(transport: &dyn Transport, instance: &str, service: Service, token: Option<&Token>, login: &str) -> Result<Option<Profile>> {
    let api = Address { instance: instance.to_owned(), path: String::new(), service }.api();
    let url = match service {
        Service::GitHub | Service::Gitea => format!("{api}/users/{}", encode(login)),
        Service::GitLab => format!("{api}/users?username={}", encode(login)),
    };
    let mut headers = vec![("Accept".to_owned(), "application/json".to_owned())];
    headers.extend(token.map(|t| ("Authorization".to_owned(), t.header())));
    let request = Request { method: "GET", url, headers, body: None, max_body: MAX_JSON };
    let response = transport.send(request).await.map_err(|why| Error::Network { forge: service, why })?;
    if response.status == 404 {
        return Ok(None);
    }
    let response = check(service, response, "the user")?;
    if response.too_large {
        return Err(Error::Invalid("the answer about the user is too large".to_owned()));
    }
    let v: Value = serde_json::from_slice(&response.body).map_err(|e| Error::Invalid(e.to_string()))?;
    let (user, login_key, name_key) = match service {
        Service::GitLab => (&v[0], "username", "name"),
        Service::GitHub => (&v, "login", "name"),
        Service::Gitea => (&v, "login", "full_name"),
    };
    let Some(login) = user[login_key].as_str() else { return Ok(None) };
    Ok(Some(Profile {
        login: login.to_owned(),
        name: user[name_key].as_str().map(str::trim).filter(|n| !n.is_empty() && *n != login).map(str::to_owned),
        picture: user["avatar_url"].as_str().and_then(|u| picture_url(instance, service, u)),
    }))
}

/// The bytes of the picture at `url`, as [`Profile::picture`] gives it.
pub async fn picture(transport: &dyn Transport, service: Service, url: &str) -> Result<Vec<u8>> {
    let request = Request { method: "GET", url: url.to_owned(), headers: Vec::new(), body: None, max_body: MAX_PICTURE };
    let response = transport.send(request).await.map_err(|why| Error::Network { forge: service, why })?;
    let response = check(service, response, "the picture")?;
    if response.too_large {
        return Err(Error::Invalid("the picture is too large".to_owned()));
    }
    Ok(response.body)
}

/// `url` at the size wanted, when it is on `instance` (or where github.com keeps its pictures).
fn picture_url(instance: &str, service: Service, url: &str) -> Option<String> {
    let home = instance.strip_prefix("https://")?.to_ascii_lowercase();
    let url = if url.starts_with('/') && !url.starts_with("//") { format!("{instance}{url}") } else { url.to_owned() };
    let host = url.strip_prefix("https://")?.split(['/', '?', '#', '\\']).next()?.to_ascii_lowercase();
    let theirs = host == home || host.ends_with(&format!(".{home}")) || (home == "github.com" && host == "avatars.githubusercontent.com");
    if !theirs || host.contains('@') {
        return None;
    }
    let size = match service {
        Service::GitHub => "s",
        Service::GitLab => "width",
        Service::Gitea => "size",
    };
    let and = if url.contains('?') { '&' } else { '?' };
    Some(format!("{url}{and}{size}={SIDE}"))
}
