//! Integration tests for texcraft-engine.

mod ai;
mod browser_sign_ins;
mod build_options;
mod clone;
mod command_sweep;
mod conflicts;
mod connections;
mod deleted;
mod document_outline;
mod draft;
mod edits;
mod export;
mod file_access;
mod files;
mod find;
mod floats;
mod folders;
mod forge;
mod forge_pick;
mod forge_servers;
mod forge_sign_in;
mod git;
// Offline grammar needs Harper (the `grammar` feature, on by default).
#[cfg(feature = "grammar")]
mod grammar;
mod history;
mod image;
mod import;
mod language;
mod library;
mod link;
mod missing_packages;
mod new_project;
mod numbers;
mod outside;
mod preflight;
mod rename;
mod review;
mod search;
mod slides;
mod snippets;
mod spelling;
mod sync;
mod templates;
mod updates;
mod versions;
