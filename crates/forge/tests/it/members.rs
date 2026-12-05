//! Who may work on a repository (docs/collaboration.md §5.3), on both forges' fakes.

use texcraft_forge::members::{Access, Added, Members};
use texcraft_forge::{Service, Token};

use crate::{TOKEN, block_on, papers};

#[cfg(test)]
fn members(fake: &texcraft_forge::fake::Fake) -> Members {
    Members::new(fake.transport(), fake.address(), Token::new(TOKEN).unwrap())
}

#[test]
fn a_person_added_can_write_once_the_forge_lets_them_and_removed_cannot() {
    for fake in papers() {
        let github = fake.address().service == Service::GitHub;
        fake.add_user("bob");
        let m = members(&fake);
        let found = block_on(m.search("bo")).unwrap();
        assert!(found.iter().any(|u| u.login == "bob"), "bob was not found: {found:?}");
        let added = block_on(m.add("@bob")).unwrap();
        if github {
            // GitHub's invitation must be accepted before the access counts.
            assert_eq!(added, Added::Invited);
            assert!(!block_on(m.list()).unwrap().iter().any(|u| u.login == "bob"));
            fake.accept("bob");
        } else {
            assert_eq!(added, Added::Member);
        }
        assert!(block_on(m.list()).unwrap().iter().any(|u| u.login == "bob"), "bob is not a writer");
        assert_eq!(block_on(m.add("bob")).unwrap(), Added::Already);
        block_on(m.remove("bob")).unwrap();
        assert!(!block_on(m.list()).unwrap().iter().any(|u| u.login == "bob"), "bob is still a writer");
        assert!(block_on(m.add("nobody")).is_err(), "a user the forge does not have was added");
    }
}

#[test]
fn ones_own_access_follows_the_forge() {
    for fake in papers() {
        let m = members(&fake);
        assert_eq!(block_on(m.access()).unwrap(), Access::Write);
        fake.set_can_push(false);
        assert_eq!(block_on(m.access()).unwrap(), Access::Read);
    }
}
