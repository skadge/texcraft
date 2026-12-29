//! The people this person works with, by their user names on the forges, kept on this computer so
//! that inviting them again is a search away (issues #109, #272): those invited to, or met in,
//! live projects are remembered by themselves, and `collaborators.save` adds others, names them,
//! and says which user names are one person's. The shell keeps them (the preferences); nothing
//! about them goes anywhere else.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{Result, Session};

/// How many are remembered: the oldest go first, but never one saved by hand.
const KEPT: usize = 200;

/// A user name on a forge: its host (`gitlab.com`), the user name there, and whose it is.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Collaborator {
    pub forge: String,
    pub login: String,
    /// Their name, as the forge gave it or as it was typed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The entries with the same number are one person's, on several forges.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub person: Option<u64>,
    /// Saved by hand: the name typed stays whatever the forge says, and it is never dropped to
    /// make room.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub by_hand: bool,
}

impl Collaborator {
    pub fn new(forge: impl Into<String>, login: impl Into<String>, name: Option<String>) -> Self {
        Self { forge: forge.into(), login: login.into(), name, ..Self::default() }
    }

    fn is(&self, forge: &str, login: &str) -> bool {
        self.forge.eq_ignore_ascii_case(forge) && self.login.eq_ignore_ascii_case(login)
    }

    /// Whether their user name or their name has `search` (in lower case).
    fn matches(&self, search: &str) -> bool {
        self.login.to_lowercase().contains(search) || self.name.as_deref().is_some_and(|n| n.to_lowercase().contains(search))
    }
}

/// The remembered people, the latest first, and a number that goes up when they change.
#[derive(Debug, Default)]
pub(crate) struct Remembered {
    list: Vec<Collaborator>,
    revision: u64,
}

impl Remembered {
    /// `who` first; what was known of them is kept: their name when this one has none or when it
    /// was typed, and whose user name it is.
    pub(crate) fn remember(&mut self, who: Collaborator) {
        if who.login.trim().is_empty() || who.forge.is_empty() {
            return;
        }
        let at = self.position(&who.forge, &who.login);
        let mut new = who;
        if let Some(known) = at.and_then(|i| self.list.get(i)) {
            if new.name.is_none() || (known.by_hand && known.name.is_some()) {
                new.name.clone_from(&known.name);
            }
            new.person = new.person.or(known.person);
            new.by_hand |= known.by_hand;
        }
        if at == Some(0) && self.list.first() == Some(&new) {
            return;
        }
        if let Some(i) = at {
            self.list.remove(i);
        }
        self.list.insert(0, new);
        while self.list.len() > KEPT {
            let Some(oldest) = self.list.iter().rposition(|c| !c.by_hand) else { break };
            self.list.remove(oldest);
        }
        self.revision += 1;
    }

    fn position(&self, forge: &str, login: &str) -> Option<usize> {
        self.list.iter().position(|c| c.is(forge, login))
    }

    /// Everyone, each with all their user names, those met or saved last first.
    fn people(&self) -> Vec<Vec<&Collaborator>> {
        let mut out: Vec<Vec<&Collaborator>> = Vec::new();
        for c in &self.list {
            match out.iter_mut().find(|p| c.person.is_some() && p.first().is_some_and(|f| f.person == c.person)) {
                Some(p) => p.push(c),
                None => out.push(vec![c]),
            }
        }
        out
    }

    /// Saves `login` on `forge`: as another user name of the person `same_as` names (a forge and
    /// a user name there), if given; `name` is the person's, on all their user names.
    fn save(&mut self, forge: &str, login: &str, name: Option<&str>, same_as: Option<(&str, &str)>) -> Result<()> {
        let mut person = self.position(forge, login).and_then(|i| self.list.get(i)?.person);
        let mut name = name.map(str::to_owned);
        if let Some((f, l)) = same_as.filter(|(f, l)| !(f.eq_ignore_ascii_case(forge) && l.eq_ignore_ascii_case(login))) {
            let next = self.list.iter().filter_map(|c| c.person).max().unwrap_or(0) + 1;
            let known = self
                .position(f, l)
                .and_then(|i| self.list.get_mut(i))
                .ok_or_else(|| format!("No collaborator is @{l} on {f} (collaborators.list lists them)."))?;
            person = Some(*known.person.get_or_insert(next));
            name = name.or_else(|| known.name.clone());
        }
        // Theirs, whoever's it was thought to be: `remember` keeps what it is not told.
        if let Some(c) = self.position(forge, login).and_then(|i| self.list.get_mut(i)) {
            c.person = person;
            if name.is_some() {
                c.name.clone_from(&name);
            }
        }
        self.remember(Collaborator { person, by_hand: true, ..Collaborator::new(forge, login, name.clone()) });
        for c in self.list.iter_mut().filter(|c| person.is_some() && c.person == person) {
            c.by_hand = true;
            if name.is_some() {
                c.name.clone_from(&name);
            }
        }
        self.revision += 1;
        Ok(())
    }

    /// The name the forge gives `login`, for someone who has none yet.
    pub(crate) fn name(&mut self, forge: &str, login: &str, name: &str) {
        let Some(at) = self.position(forge, login) else { return };
        let person = self.list.get(at).and_then(|c| c.person);
        let theirs = |i: usize, c: &Collaborator| i == at || (person.is_some() && c.person == person);
        if self.list.iter().enumerate().any(|(i, c)| theirs(i, c) && c.name.is_some()) {
            return;
        }
        for (_, c) in self.list.iter_mut().enumerate().filter(|(i, c)| theirs(*i, c)) {
            c.name = Some(name.to_owned());
        }
        self.revision += 1;
    }

    /// Forgets `login` on `forge`; whether it was there.
    fn forget(&mut self, forge: &str, login: &str) -> bool {
        let Some(at) = self.position(forge, login) else { return false };
        self.list.remove(at);
        self.revision += 1;
        true
    }
}

/// The host a live project's place names: `gitlab.com` of `gitlab.com/ada/paper`.
pub(crate) fn host(describe: &str) -> String {
    describe.split('/').next().unwrap_or_default().to_ascii_lowercase()
}

/// The host of a forge as typed: its address (`https://gitlab.com/`), its host, or the name of
/// one everybody knows.
pub(crate) fn typed_host(forge: &str) -> Result<String> {
    let forge = forge.trim();
    let named = match forge.to_ascii_lowercase().as_str() {
        "github" => "github.com",
        "gitlab" => "gitlab.com",
        "codeberg" => "codeberg.org",
        _ => forge,
    };
    let host = host(named.split_once("://").map_or(named, |(_, rest)| rest));
    if host.is_empty() || !host.contains(['.', ':']) || host.contains(|c: char| c.is_whitespace() || c == '@') {
        return Err(format!("“{forge}” is not a forge's address: it reads as gitlab.com or git.example.org."));
    }
    Ok(host)
}

/// A user name as typed, with or without its @.
pub(crate) fn typed_login(login: &str) -> Result<&str> {
    let login = login.trim().trim_start_matches('@');
    if login.is_empty() {
        return Err("Their user name on the forge is missing.".to_owned());
    }
    if login.contains(|c: char| c.is_whitespace() || c == '/' || c == '@') {
        return Err(format!("“{login}” is not a user name: it is the one after the @ on their page there."));
    }
    Ok(login)
}

/// Whether `forge` and `login` read as a forge's address and a user name there; why not, else.
pub fn check_handle(forge: &str, login: &str) -> Result<()> {
    typed_host(forge)?;
    typed_login(login).map(|_| ())
}

fn handles(person: &[&Collaborator]) -> Vec<Value> {
    person.iter().map(|c| json!({"forge": c.forge, "login": c.login})).collect()
}

fn name_of(person: &[&Collaborator]) -> Option<String> {
    person.iter().find_map(|c| c.name.clone())
}

impl Session {
    /// Restores the people remembered, as the shell kept them (the preferences).
    pub fn restore_collaborators(&mut self, list: Vec<Collaborator>) {
        let mut r = Remembered::default();
        for c in list.into_iter().rev() {
            r.remember(c);
        }
        r.revision = 0;
        self.collaborators = r;
    }

    /// The people remembered, to keep, and a number that goes up when they change.
    pub fn collaborators_saved(&self) -> (&[Collaborator], u64) {
        (&self.collaborators.list, self.collaborators.revision)
    }

    pub(crate) fn remember_collaborator(&mut self, who: Collaborator) {
        self.collaborators.remember(who);
    }

    /// Everyone remembered whose name or one of whose user names has `search` (any case), by
    /// name, each with all their user names (`collaborators.list`).
    pub fn collaborators_info(&self, search: Option<&str>) -> Value {
        let search = lowered(search);
        let mut people: Vec<(String, Value)> = self
            .collaborators
            .people()
            .iter()
            .filter(|p| search.as_deref().is_none_or(|s| p.iter().any(|c| c.matches(s))))
            .map(|p| {
                let name = name_of(p);
                let by = name.clone().or_else(|| p.first().map(|c| c.login.clone())).unwrap_or_default().to_lowercase();
                (by, json!({"name": name, "handles": handles(p)}))
            })
            .collect();
        people.sort_by(|a, b| a.0.cmp(&b.0));
        json!({"people": people.into_iter().map(|(_, p)| p).collect::<Vec<_>>()})
    }

    /// Saves a collaborator (`collaborators.save`): their user name on a forge, their name, and,
    /// with `same_as`, whose other user name it is.
    pub fn save_collaborator(&mut self, forge: &str, login: &str, name: Option<&str>, same_as: Option<(&str, &str)>) -> Result<()> {
        let (forge, login) = (typed_host(forge)?, typed_login(login)?);
        let same_as = same_as.map(|(f, l)| Ok::<_, String>((typed_host(f)?, typed_login(l)?))).transpose()?;
        let name = name.map(str::trim).filter(|n| !n.is_empty());
        self.collaborators.save(&forge, login, name, same_as.as_ref().map(|(f, l)| (f.as_str(), *l)))
    }

    /// Forgets a user name on a forge (`collaborators.remove`); whether it was remembered.
    pub fn forget_collaborator(&mut self, forge: &str, login: &str) -> Result<bool> {
        Ok(self.collaborators.forget(&typed_host(forge)?, typed_login(login)?))
    }

    /// The people remembered on `forge` but not in `here`, whose user or display name has
    /// `search` (any case), the latest first: what `live.people` offers as `previous`.
    pub(crate) fn previous_collaborators(&self, forge: &str, here: &[&str], search: Option<&str>) -> Value {
        let search = lowered(search);
        let list: Vec<Value> = self
            .collaborators
            .list
            .iter()
            .filter(|c| c.forge.eq_ignore_ascii_case(forge) && !here.iter().any(|h| h.eq_ignore_ascii_case(&c.login)))
            .filter(|c| search.as_deref().is_none_or(|s| c.matches(s)))
            .map(|c| json!({"login": c.login, "name": c.name}))
            .collect();
        Value::Array(list)
    }

    /// The people remembered on other forges only, whose user name on `forge` is not known, that
    /// `search` finds: `live.people`'s `elsewhere`.
    pub(crate) fn collaborators_elsewhere(&self, forge: &str, search: Option<&str>) -> Value {
        let search = lowered(search);
        let list: Vec<Value> = self
            .collaborators
            .people()
            .iter()
            .filter(|p| !p.iter().any(|c| c.forge.eq_ignore_ascii_case(forge)))
            .filter(|p| search.as_deref().is_none_or(|s| p.iter().any(|c| c.matches(s))))
            .map(|p| json!({"name": name_of(p), "handles": handles(p)}))
            .collect();
        Value::Array(list)
    }
}

fn lowered(search: Option<&str>) -> Option<String> {
    search.map(|s| s.trim().trim_start_matches('@').to_lowercase()).filter(|s| !s.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn who(login: &str, name: Option<&str>) -> Collaborator {
        Collaborator::new("gitlab.com", login, name.map(str::to_owned))
    }

    #[test]
    fn remembering_again_moves_to_the_front_and_keeps_the_display_name() {
        let mut r = Remembered::default();
        r.remember(who("bob", Some("Bob B")));
        r.remember(who("carol", None));
        r.remember(who("BOB", None));
        assert_eq!(r.list.len(), 2);
        assert_eq!(r.list[0].name.as_deref(), Some("Bob B"));
    }

    #[test]
    fn a_name_typed_stays_and_one_saved_by_hand_is_never_dropped() {
        let mut r = Remembered::default();
        r.save("gitlab.com", "bob", Some("Bob from the lab"), None).unwrap();
        r.remember(who("bob", Some("bob1987")));
        for i in 0..KEPT + 5 {
            r.remember(who(&format!("someone{i}"), None));
        }
        assert_eq!(r.list.len(), KEPT);
        let bob = r.list.iter().find(|c| c.login == "bob").expect("Bob was dropped");
        assert_eq!(bob.name.as_deref(), Some("Bob from the lab"));
    }

    #[test]
    fn a_user_name_moves_to_the_person_it_is_said_to_be() {
        let mut r = Remembered::default();
        r.remember(who("bob", Some("Bob B")));
        r.remember(who("carol", Some("Carol")));
        r.save("github.com", "bee", None, Some(("gitlab.com", "bob"))).unwrap();
        r.save("github.com", "bee", None, Some(("gitlab.com", "carol"))).unwrap();
        let people = r.people();
        assert_eq!(people.len(), 2, "{people:?}");
        assert!(people.iter().any(|p| p.len() == 2 && name_of(p).as_deref() == Some("Carol")), "{people:?}");
        assert!(r.save("github.com", "x", None, Some(("gitlab.com", "nobody"))).is_err());
    }
}
