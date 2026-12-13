//! The site's choice of forges (`texcraft.toml`'s `[forges]`): what it offers, and a transport
//! that reaches no other.

use std::sync::Arc;

use texcraft_forge::fake::Fake;
use texcraft_forge::site::{self, Site};
use texcraft_forge::task::block_on;
use texcraft_forge::{Client, Forge, Service, Token};

use crate::{INSTANCE, PROJECT, TOKEN};

/// A university's site: its own GitLab only, and no server added by users.
fn university() -> Result<Site, String> {
    let (site, problems) = site::parse(&format!(
        "[forges]\npublic = []\nuser_servers = false\n\n[[forges.server]]\nname = \"University GitLab\"\naddress = \"{INSTANCE}\"\ntype = \"gitlab\"\nclient_id = \"uni-app\"\n"
    ))?;
    assert!(problems.is_empty(), "{problems:?}");
    Ok(site)
}

#[test]
fn a_site_offers_the_public_forges_it_lists_its_servers_and_users_servers_when_it_lets_them() -> Result<(), String> {
    let none = Site::default();
    assert!(
        none.offers("https://gitlab.com") && none.offers("https://github.com") && none.offers("https://git.elsewhere.org"),
        "no file: every forge"
    );

    let uni = university()?;
    assert!(uni.offers(INSTANCE), "its own server");
    assert!(!uni.offers("https://github.com") && !uni.offers("https://api.github.com/repos/a/b") && !uni.offers("https://gitlab.com"));
    assert!(!uni.offers("https://git.elsewhere.org") && !uni.user_servers(), "no server of the user's");
    assert_eq!(uni.servers()[0].label(), "University GitLab");
    assert!(uni.servers()[0].provided);

    let (gitlab_only, problems) = site::parse("[forges]\npublic = [\"gitlab.com\", \"git.elsewhere.org\"]\n")?;
    assert!(gitlab_only.offers_public(Service::GitLab) && !gitlab_only.offers_public(Service::GitHub));
    assert!(gitlab_only.offers("https://git.elsewhere.org"), "users may add servers unless the site says not");
    assert!(problems.iter().any(|p| p.contains("git.elsewhere.org")), "a server is not a public forge: {problems:?}");

    let (no_section, _) = site::parse("[other]\nkey = 1\n")?;
    assert_eq!(no_section, Site::default(), "a file without [forges] chooses nothing");
    Ok(())
}

#[test]
fn a_site_whose_file_cannot_be_read_offers_no_forge_and_says_why() -> Result<(), String> {
    assert!(site::parse("[forges]\npublic = gitlab.com\n").is_err(), "not TOML");
    assert!(site::parse("[forges]\npublik = []\n").is_err(), "a misspelt key is not ignored");
    let broken = Site::unreadable("texcraft.toml: line 2");
    assert!(!broken.offers("https://gitlab.com") && !broken.offers("https://git.elsewhere.org") && !broken.user_servers());
    assert!(!broken.offers_git("https://github.com/a/b.git"));
    assert!(broken.refusal("https://gitlab.com").contains("line 2"), "the refusal says why");
    Ok(())
}

#[test]
fn git_reaches_any_server_but_the_public_forges_a_site_leaves_out() -> Result<(), String> {
    let uni = university()?;
    assert!(!uni.offers_git("https://github.com/owner/paper.git") && !uni.offers_git("https://www.gitlab.com/g/p"));
    assert!(uni.offers_git("https://git.overleaf.com/abc123"), "a git server is not a forge");

    let (no_overleaf, _) = site::parse("[forges]\noverleaf = false\n")?;
    assert!(!no_overleaf.offers_overleaf() && !no_overleaf.offers_git("https://git.overleaf.com/abc123"));
    assert!(no_overleaf.refusal("https://git.overleaf.com/abc123").contains("Overleaf"), "the refusal names it");
    assert!(no_overleaf.offers_git("https://git.department.org/paper.git") && no_overleaf.offers("https://gitlab.com"), "only Overleaf");
    assert!(!Site::unreadable("line 2").offers_overleaf(), "a file that cannot be read offers no Overleaf either");
    Ok(())
}

#[test]
fn a_sites_transport_sends_nothing_to_a_forge_it_does_not_offer() -> Result<(), String> {
    let uni = Arc::new(university()?);
    let github = Fake::github(PROJECT, TOKEN, &[("main.tex", b"x")]);
    let refused = Client::new(uni.guard(github.transport()), github.address(), Token::new(TOKEN).map_err(|e| e.to_string())?);
    let why = block_on(refused.project()).err().ok_or("github.com was reached")?.to_string();
    assert!(why.contains("does not offer github.com") && why.contains(INSTANCE.trim_start_matches("https://")), "{why}");

    let gitlab = Fake::new(INSTANCE, PROJECT, TOKEN, &[("main.tex", b"x")]);
    let offered = Client::new(uni.guard(gitlab.transport()), gitlab.address(), Token::new(TOKEN).map_err(|e| e.to_string())?);
    block_on(offered.project()).map_err(|e| e.to_string())?;
    Ok(())
}
