//! Integration tests for texcraft-gitwire: repositories in scratch folders, and a git server in
//! memory over a bare repository (built from this crate's own pieces), so no network is used.

mod repo;
mod system;
mod wire;
