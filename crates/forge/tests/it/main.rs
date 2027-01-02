//! Integration tests for texcraft-forge, against the fake GitLab (and the fake GitHub and Gitea):
//! no test reaches the network.

mod address;
mod commit;
mod create;
mod errors;
mod gitea;
mod github;
mod invitations;
mod listing;
mod members;
mod merge;
mod oauth;
mod open;
mod profile;
mod pull;
mod servers;
mod site;
mod word_merge;

use texcraft_forge::fake::{Fake, FakeGitLab};
use texcraft_forge::{Address, Client, GitLab, Service, Token};

pub const INSTANCE: &str = "https://gitlab.example";
pub const PROJECT: &str = "group/paper";
pub const TOKEN: &str = "glpat-test-token";
/// A Gitea (or Forgejo) server.
pub const GITEA: &str = "https://git.example.org";

/// A client of the fake's project, GitLab, GitHub or Gitea as the fake is.
pub fn client(fake: &Fake) -> texcraft_forge::Result<Client> {
    Ok(Client::new(fake.transport(), fake.address(), Token::new(TOKEN)?))
}

/// A client of the fake GitLab's project through `transport`, sending `token`.
pub fn client_with(transport: Box<dyn texcraft_forge::Transport>, token: &str) -> texcraft_forge::Result<GitLab> {
    let address = Address { instance: INSTANCE.to_owned(), path: PROJECT.to_owned(), service: Service::GitLab };
    Ok(GitLab::new(transport, address, Token::new(token)?))
}

/// The same project on a fake GitLab, a fake GitHub and a fake Gitea, for the behaviour they
/// share.
pub fn each(files: &[(&str, &[u8])]) -> [Fake; 3] {
    [FakeGitLab::new(INSTANCE, PROJECT, TOKEN, files), Fake::github(PROJECT, TOKEN, files), Fake::gitea(GITEA, PROJECT, TOKEN, files)]
}

const PAPER: &[(&str, &[u8])] = &[
    ("main.tex", b"\\documentclass{article}\n\\begin{document}\nHi\n\\end{document}\n"),
    ("chapters/intro.tex", b"Intro\n"),
    ("fig/plot.png", b"\x89PNG\0\x01"),
];

/// A paper on a fake GitLab.
pub fn paper() -> FakeGitLab {
    FakeGitLab::new(INSTANCE, PROJECT, TOKEN, PAPER)
}

/// The paper on a fake GitLab, a fake GitHub and a fake Gitea.
pub fn papers() -> [Fake; 3] {
    each(PAPER)
}

pub use texcraft_forge::task::block_on;
