//! GitHub's invitations to the signed-in account, on the fake.

use texcraft_forge::invitations::{answer, list};
use texcraft_forge::members::Access;
use texcraft_forge::{Token, fake::Fake};

use crate::{TOKEN, block_on};

#[test]
fn the_open_invitations_are_listed_and_answered() {
    let fake = Fake::github("ada/paper", TOKEN, &[]);
    fake.invite_account(1, "ada/thesis", "ada", "write", false);
    fake.invite_account(2, "bob/notes", "bob", "read", false);
    fake.invite_account(3, "carol/old", "carol", "write", true);
    fake.invite_account(4, "../evil#x", "mallory", "write", false);
    let (transport, token) = (fake.transport(), Token::new(TOKEN).unwrap());
    let all = block_on(list(&*transport, &token)).unwrap();
    let seen: Vec<_> = all.iter().map(|i| (i.id, i.repo.as_str(), i.access)).collect();
    assert_eq!(seen, [(1, "ada/thesis", Access::Write), (2, "bob/notes", Access::Read)], "expired or unreadable ones are listed");
    block_on(answer(&*transport, &token, 1, true)).unwrap();
    block_on(answer(&*transport, &token, 2, false)).unwrap();
    assert_eq!(fake.answered(), [("ada/thesis".to_owned(), true), ("bob/notes".to_owned(), false)]);
    assert!(block_on(answer(&*transport, &token, 1, true)).is_err(), "an invitation no longer there was accepted");
}
