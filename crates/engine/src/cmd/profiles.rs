//! The names and pictures of collaborators, as their forges show them (#272,
//! `texcraft_forge::profile`): asked for the people shown, kept for the session. Off until the
//! shell turns it on, so that no test reaches a forge.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;

use serde_json::{Value, json};
use texcraft_forge::task::{Pending, spawn};
use texcraft_forge::{Service, Token, oauth, profile, servers};

use super::forge::Connect;
use crate::live::collaborators::{typed_host, typed_login};
use crate::{Result, Session};

/// How many are asked for at once.
const AT_ONCE: usize = 4;

/// A forge's host and a user name there, in lower case.
type Handle = (String, String);
pub type Picture = Arc<[u8]>;

struct Found {
    name: Option<String>,
    picture: Option<Picture>,
}

#[derive(Default)]
pub(crate) struct Profiles {
    on: bool,
    /// Those asked for, with their picture once it is known; none for who has none.
    known: BTreeMap<Handle, Option<Picture>>,
    wanted: VecDeque<Handle>,
    running: Vec<(Handle, Pending<Found>)>,
}

/// Where to ask, and with what.
struct Ask {
    connect: Connect,
    /// For the picture: `profile` names only addresses on the forge, which was offered.
    pictures: Connect,
    instance: String,
    service: Service,
    token: Option<Token>,
    login: String,
}

impl Ask {
    async fn run(self) -> texcraft_forge::Result<Found> {
        let transport = (self.connect)();
        let find = |token| profile::find(&*transport, &self.instance, self.service, token, &self.login);
        let found = match find(self.token.as_ref()).await {
            // A token that no longer works: what the forge tells everyone.
            Err(texcraft_forge::Error::Unauthorized { .. }) if self.token.is_some() => find(None).await,
            other => other,
        }?;
        let Some(found) = found else { return Ok(Found { name: None, picture: None }) };
        // GitLab's and Gitea's servers do not let web pages read their pictures.
        let readable = !cfg!(target_arch = "wasm32") || self.service == Service::GitHub;
        let mut picture = None;
        if let Some(url) = found.picture.filter(|_| readable) {
            match profile::picture(&*(self.pictures)(), self.service, &url).await {
                Ok(bytes) => picture = Some(bytes.into()),
                Err(e) => log::info!("a collaborator's picture could not be read: {e}"),
            }
        }
        Ok(Found { name: found.name, picture })
    }
}

/// `collaborators.look_up`: the name and picture of someone in the list, as their forge has them.
pub(super) fn look_up(s: &mut Session, p: &Value) -> Result<Value> {
    let (forge, user) = super::collaborators::named(p)?;
    let (forge, user) = (typed_host(forge)?, typed_login(user)?.to_lowercase());
    let ask = s.ask_profile(&(forge.clone(), user.clone())).ok_or_else(|| format!("TeXCraft does not know which kind of forge {forge} is."))?;
    #[cfg(target_arch = "wasm32")]
    {
        drop(ask);
        s.profiles.known.remove(&(forge.clone(), user.clone()));
        s.profiles.wanted.push_back((forge, user));
        s.start_profiles();
        Ok(json!({"started": true}))
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let found = texcraft_forge::task::block_on(ask.run()).map_err(|e| e.to_string())?;
        let answer = json!({"forge": forge, "user": user, "name": found.name, "picture": found.picture.is_some()});
        s.keep_profile((forge, user), Ok(found));
        Ok(answer)
    }
}

impl Session {
    /// Whether the people shown are looked up on their forges, for their names and pictures.
    pub fn look_up_collaborators(&mut self, on: bool) {
        self.profiles.on = on;
    }

    /// The picture (a PNG, JPEG, GIF or WebP file) `login` has on `forge`, once it is known: the
    /// first call asks for it, in the background ([`Session::poll_profiles`]).
    pub fn collaborator_picture(&mut self, forge: &str, login: &str) -> Option<Picture> {
        let who = (forge.to_lowercase(), login.to_lowercase());
        if let Some(known) = self.profiles.known.get(&who) {
            return known.clone();
        }
        let waiting = self.profiles.wanted.contains(&who) || self.profiles.running.iter().any(|(w, _)| *w == who);
        if self.profiles.on && !waiting {
            self.profiles.wanted.push_back(who);
            self.start_profiles();
        }
        None
    }

    /// Takes in the profiles that came; whether more are on their way.
    pub fn poll_profiles(&mut self) -> bool {
        let mut i = 0;
        while let Some((_, pending)) = self.profiles.running.get_mut(i) {
            match pending.poll() {
                Some(found) => {
                    let (who, _) = self.profiles.running.remove(i);
                    self.keep_profile(who, found);
                }
                None => i += 1,
            }
        }
        self.start_profiles();
        !self.profiles.running.is_empty()
    }

    fn keep_profile(&mut self, who: Handle, found: texcraft_forge::Result<Found>) {
        let picture = match found {
            Ok(found) => {
                if let Some(name) = &found.name {
                    self.collaborators.name(&who.0, &who.1, name);
                }
                found.picture
            }
            Err(e) => {
                log::info!("a collaborator could not be looked up: {e}");
                None
            }
        };
        // One that failed is not asked for again in this session.
        self.profiles.known.insert(who, picture);
    }

    fn start_profiles(&mut self) {
        while self.profiles.running.len() < AT_ONCE
            && let Some(who) = self.profiles.wanted.pop_front()
        {
            let started = self.ask_profile(&who).and_then(|ask| spawn(move || ask.run()).ok());
            match started {
                Some(pending) => self.profiles.running.push((who, pending)),
                None => {
                    self.profiles.known.insert(who, None);
                }
            }
        }
    }

    /// How to ask for `who`; none for a server whose kind is not known, or that is not offered.
    fn ask_profile(&self, (host, login): &Handle) -> Option<Ask> {
        let instance = format!("https://{host}");
        let grant = self.forge_grants().get(&instance);
        let server = || self.forge_servers().into_iter().find(|s| servers::host_of(&s.instance).eq_ignore_ascii_case(host)).map(|s| s.service);
        let here = || self.forge.as_ref().filter(|l| l.address.instance == instance).map(|l| l.address.service);
        let service = match host.as_str() {
            "github.com" => Service::GitHub,
            "gitlab.com" => Service::GitLab,
            "codeberg.org" => Service::Gitea,
            _ => grant.map(|g| g.service).or_else(server).or_else(here)?,
        };
        self.forge_offered(&instance).ok()?;
        // A sign-in that has expired is not renewed for this: the public answer will do.
        let token = grant.filter(|g| !g.expired(oauth::now())).map(|g| g.access().clone()).or_else(|| self.forge_tokens.get(&instance).cloned());
        let (connect, pictures) = (self.forge_transport.clone(), self.forge_transport_unguarded.clone());
        Some(Ask { connect, pictures, instance, service, token, login: login.clone() })
    }
}
