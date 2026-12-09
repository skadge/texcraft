//! The people this person invited to, or worked with on, live projects, remembered on this
//! computer so that inviting them again is a search away (issue #109). The shell keeps them (the
//! preferences); nothing about them goes anywhere else.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::Session;

/// How many are remembered: the oldest go first.
const KEPT: usize = 200;

/// Someone on a forge: its host (`gitlab.com`), their user name there, and their display name
/// when the forge gave one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Collaborator {
    pub forge: String,
    pub login: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// The remembered people, the latest first, and a number that goes up when they change.
#[derive(Debug, Default)]
pub(crate) struct Remembered {
    list: Vec<Collaborator>,
    revision: u64,
}

impl Remembered {
    /// `who` first; their display name kept when this one has none.
    pub(crate) fn remember(&mut self, who: Collaborator) {
        if who.login.trim().is_empty() || who.forge.is_empty() {
            return;
        }
        let same = |c: &Collaborator| c.forge.eq_ignore_ascii_case(&who.forge) && c.login.eq_ignore_ascii_case(&who.login);
        let at = self.list.iter().position(same);
        if at == Some(0) && self.list.first().is_some_and(|c| who.name.is_none() || c.name == who.name) {
            return;
        }
        let known = at.map(|i| self.list.remove(i));
        let name = who.name.clone().or_else(|| known.and_then(|k| k.name));
        self.list.insert(0, Collaborator { name, ..who });
        self.list.truncate(KEPT);
        self.revision += 1;
    }
}

/// The host a live project's place names: `gitlab.com` of `gitlab.com/ada/paper`.
pub(crate) fn host(describe: &str) -> String {
    describe.split('/').next().unwrap_or_default().to_ascii_lowercase()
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

    /// The people remembered on `forge` but not in `here`, whose user or display name has
    /// `search` (any case), the latest first: what `live.people` offers as `previous`.
    pub(crate) fn previous_collaborators(&self, forge: &str, here: &[&str], search: Option<&str>) -> Value {
        let search = search.map(|s| s.trim().trim_start_matches('@').to_lowercase()).filter(|s| !s.is_empty());
        let list: Vec<Value> = self
            .collaborators
            .list
            .iter()
            .filter(|c| c.forge.eq_ignore_ascii_case(forge) && !here.iter().any(|h| h.eq_ignore_ascii_case(&c.login)))
            .filter(|c| {
                search
                    .as_deref()
                    .is_none_or(|s| c.login.to_lowercase().contains(s) || c.name.as_deref().is_some_and(|n| n.to_lowercase().contains(s)))
            })
            .map(|c| json!({"login": c.login, "name": c.name}))
            .collect();
        Value::Array(list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn who(login: &str, name: Option<&str>) -> Collaborator {
        Collaborator { forge: "gitlab.com".into(), login: login.into(), name: name.map(str::to_owned) }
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
}
