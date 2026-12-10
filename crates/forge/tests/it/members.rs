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
        let added = block_on(m.add("@bob", Access::Write)).unwrap();
        if github {
            // GitHub's invitation must be accepted before the access counts.
            assert_eq!(added, Added::Invited);
            assert!(!block_on(m.list()).unwrap().iter().any(|u| u.login == "bob"));
            fake.accept("bob");
        } else {
            assert_eq!(added, Added::Member);
        }
        assert!(block_on(m.list()).unwrap().iter().any(|u| u.login == "bob"), "bob is not a writer");
        assert_eq!(block_on(m.add("bob", Access::Write)).unwrap(), Added::Already);
        block_on(m.remove("bob")).unwrap();
        assert!(!block_on(m.list()).unwrap().iter().any(|u| u.login == "bob"), "bob is still a writer");
        assert!(block_on(m.add("nobody", Access::Write)).is_err(), "a user the forge does not have was added");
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

#[test]
fn a_person_added_to_view_reads_and_is_listed_so() {
    for fake in papers() {
        fake.add_user("carol");
        let m = members(&fake);
        let added = block_on(m.add("carol", Access::Read)).unwrap();
        if added == Added::Invited {
            fake.accept("carol");
        }
        let listed = block_on(m.list()).unwrap();
        let carol = listed.iter().find(|u| u.login == "carol").and_then(|u| u.access);
        let owner = listed.iter().map(|u| u.access).max().flatten();
        assert_eq!(carol, Some(Access::Read), "{listed:?}");
        assert!(owner > carol, "the owner writes, carol only reads: {listed:?}");
    }
}

/// Adding someone who takes part already gives them the access asked for: the way to change
/// what a person may do (the Live panel's Change Access).
#[test]
fn adding_someone_again_changes_their_access() {
    for fake in papers() {
        fake.add_user("dan");
        let m = members(&fake);
        if block_on(m.add("dan", Access::Write)).unwrap() == Added::Invited {
            fake.accept("dan");
        }
        let access = |m: &Members| block_on(m.list()).unwrap().into_iter().find(|u| u.login == "dan").and_then(|u| u.access);
        assert_eq!(access(&m), Some(Access::Write));
        assert_eq!(block_on(m.add("dan", Access::Read)).unwrap(), Added::Already);
        assert_eq!(access(&m), Some(Access::Read), "dan may still edit");
        assert_eq!(block_on(m.add("dan", Access::Write)).unwrap(), Added::Already);
        assert_eq!(access(&m), Some(Access::Write), "dan may still only view");
    }
}
