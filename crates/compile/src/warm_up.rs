//! The engine's warm-up: the LaTeX format made before the user's first build, so that it takes the
//! time of a later one. On the desktop, retex's `Retex::prepare` on a thread
//! ([`crate::prepare_in_background`]); in the browser, the engine's worker runs retex's module as
//! `retex prepare` for each format its cache lacks (retex 2.7.0 runs it under WASI), then on a
//! short document that loads the article template's packages ([`runs`], [`crate::web_engine`]).
//! Either says what it is doing ([`Stage`], through [`Preparing`] on the desktop),
//! which the status bar shows while it runs; a failure is only logged.

use std::sync::{Arc, Mutex};

/// The formats the warm-up makes, by retex's name: lualatex's, which an article built as Auto
/// uses, then pdflatex's. In the browser, in two steps: the first when the page opens (a build
/// started meanwhile waits for it), the second only once the editor is idle ([`second_step_due`]),
/// stopped when a build is asked for; a project for pdfLaTeX has its format first ([`order`]).
pub const FORMATS: [&str; 2] = ["lualatex", "pdflatex"];

/// How long the browser's editor is idle (no build running or waiting, no edit) before the
/// warm-up's second step starts, in seconds.
pub const IDLE_SECS: f64 = 10.0;

/// The warm-up's formats in the order they are made: pdflatex's first for a project whose main
/// document is for pdfLaTeX (`pdflatex_first`), else lualatex's.
pub fn order(pdflatex_first: bool) -> [&'static str; 2] {
    if pdflatex_first { ["pdflatex", "lualatex"] } else { FORMATS }
}

/// Whether the browser's warm-up may take its second step now: nothing is building or waiting
/// (`busy`), the engine has had nothing to do for [`IDLE_SECS`] (`quiet_secs`: since the last
/// build or warm-up step ended), the project was not edited in that time (`edited_secs`: since the
/// last edit, `None` without one), and the browser was not asked to save data (`save_data`:
/// `navigator.connection.saveData`).
pub fn second_step_due(busy: bool, quiet_secs: f64, edited_secs: Option<f64>, save_data: bool) -> bool {
    !busy && !save_data && quiet_secs >= IDLE_SECS && edited_secs.is_none_or(|s| s >= IDLE_SECS)
}

/// The TeX Live packages the warm-up's run of `format` installs (the format, then [`DOCUMENT`]),
/// which the browser's engine downloads before the run so that it does not stop and start again
/// for each: as retex 2.6.3 asked for them over TeX Live 2026 (2026-11-29). A package a later
/// TeX Live no longer needs costs a download; one it needs and this list lacks, a stop.
pub fn packages(format: &str) -> Vec<&'static str> {
    let own: &[&str] = match format {
        "lualatex" => &["lua-uni-algos", "luaotfload"],
        "pdflatex" => &[],
        _ => return Vec::new(),
    };
    [COMMON_PACKAGES, own].concat()
}

/// The packages of [`packages`] that both formats' runs install.
const COMMON_PACKAGES: &[&str] = &[
    "kpathsea",
    "hyphen-base",
    "tex-ini-files",
    "latex",
    "unicode-data",
    "l3kernel",
    "lm",
    "cm",
    "latex-fonts",
    "atveryend",
    "atbegshi",
    "knuth-lib",
    "babel",
    "pdftex",
    "firstaid",
    // The article template's packages, and what they load.
    "geometry",
    "graphics",
    "iftex",
    "amsmath",
    "graphics-cfg",
    "graphics-def",
    "booktabs",
    "hyperref",
    "kvsetkeys",
    "kvdefinekeys",
    "pdfescape",
    "ltxcmds",
    "pdftexcmds",
    "infwarerr",
    "hycolor",
    "nameref",
    "refcount",
    "gettitlestring",
    "kvoptions",
    "etoolbox",
    "stringenc",
    "intcalc",
    "url",
    "bitset",
    "bigintcalc",
    "rerunfilecheck",
    "uniquecounter",
    "mptopdf",
    "epstopdf-pkg",
    "latexconfig",
    // amsmath's fonts (cmex8), and Computer Modern's Type 1 fonts for pdfLaTeX.
    "amsfonts",
];

/// The document the warm-up builds ([`DOCUMENT_NAME`]): `Retex::prepare`'s, which loads LaTeX's
/// default fonts too, with the packages of TeXCraft's article template and a formula (amsmath's
/// fonts, from amsfonts), so that the browser's engine, which downloads every package a document
/// needs, has them before a first build.
pub const DOCUMENT: &str = "\\documentclass{article}\\usepackage{geometry,amsmath,graphicx,booktabs,hyperref}\\begin{document}x $x$\\end{document}\n";
/// Its file name.
pub const DOCUMENT_NAME: &str = "warm-up.tex";

/// The warm-up's runs of retex's module: for each of `formats` (retex's names, of [`FORMATS`])
/// that the engine's cache (`cached`: the paths of its files) lacks, its name with two command
/// lines: `retex prepare` for it, then one that builds [`DOCUMENT`] once with it, so that the
/// packages of the article template are there too. None when the cache keeps them all.
pub fn runs<'a>(formats: &[&'static str], cached: impl IntoIterator<Item = &'a str>) -> Vec<(&'static str, Vec<String>)> {
    let names: Vec<&str> = cached.into_iter().filter_map(|p| p.rsplit('/').next()).collect();
    formats
        .iter()
        .copied()
        .filter(|f| FORMATS.contains(f) && !names.contains(&format!("{f}.fmt").as_str()))
        .flat_map(|f| {
            let prepare: Vec<String> = ["retex", "prepare", &format!("--{f}")].map(str::to_owned).into();
            let mut build: Vec<String> = ["retex", "--color=never", "--message-format=json", "--passes=1"].map(str::to_owned).into();
            // lualatex's is Auto's for an article.
            if f == "pdflatex" {
                build.push("--compat=pdflatex".to_owned());
            }
            build.push(DOCUMENT_NAME.to_owned());
            [(f, prepare), (f, build)]
        })
        .collect()
}

/// What the warm-up is doing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stage {
    /// Started, nothing more said yet.
    Starting,
    /// The browser fetches and compiles retex's module.
    DownloadingEngine,
    /// The TeX tree's index and the files a plain article reads, fetched.
    LoadingTexFiles,
    /// TeX Live's list of packages, downloaded (the browser).
    PackageList,
    /// A TeX Live package, downloaded.
    Package(String),
    /// A format made, by retex's name: `lualatex`, `pdflatex`.
    Format(String),
}

impl Stage {
    /// The stage in a worker's message (`{type: "preparing", stage}`).
    pub fn code(&self) -> String {
        match self {
            Stage::Starting => "starting".to_owned(),
            Stage::DownloadingEngine => "engine".to_owned(),
            Stage::LoadingTexFiles => "tex-files".to_owned(),
            Stage::PackageList => "package-list".to_owned(),
            Stage::Package(name) => format!("package:{name}"),
            Stage::Format(name) => format!("format:{name}"),
        }
    }

    /// The stage of a worker's message; an unknown one is [`Stage::Starting`] (a newer worker).
    pub fn parse(code: &str) -> Stage {
        match code {
            "engine" => Stage::DownloadingEngine,
            "tex-files" => Stage::LoadingTexFiles,
            "package-list" => Stage::PackageList,
            _ => match code.split_once(':') {
                Some(("package", name)) if !name.is_empty() => Stage::Package(name.to_owned()),
                Some(("format", name)) if !name.is_empty() => Stage::Format(name.to_owned()),
                _ => Stage::Starting,
            },
        }
    }

    /// The stage a step of retex's progress says (`building the lualatex format`), if any.
    pub fn of_step(what: &str) -> Option<Stage> {
        let name = what.strip_prefix("building the ")?.strip_suffix(" format")?;
        (!name.is_empty() && !name.contains(' ')).then(|| Stage::Format(name.to_owned()))
    }
}

/// The desktop's warm-up as it runs, shared by its thread (which says each stage, then that it
/// ended) and the session, whose status bar reads it.
#[derive(Debug, Clone, Default)]
pub struct Preparing(Arc<Mutex<Option<Stage>>>);

impl Preparing {
    /// A warm-up that has started.
    pub fn started() -> Preparing {
        Preparing(Arc::new(Mutex::new(Some(Stage::Starting))))
    }

    /// What it is doing now; `None` once it ended (or never started).
    pub fn stage(&self) -> Option<Stage> {
        self.0.lock().map_or(None, |s| s.clone())
    }

    /// It is now at `stage`.
    pub fn set(&self, stage: Stage) {
        if let Ok(mut s) = self.0.lock() {
            *s = Some(stage);
        }
    }

    /// It ended, however it did.
    pub fn end(&self) {
        if let Ok(mut s) = self.0.lock() {
            *s = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cache_without_the_format_is_warmed_up_and_one_with_it_is_not() {
        let empty: [&str; 0] = [];
        let fresh = runs(&["lualatex"], empty);
        assert!(fresh.first().is_some_and(|(_, args)| args[1] == "prepare"), "retex prepare first");
        assert!(fresh.last().is_some_and(|(_, args)| args.iter().any(|a| a == DOCUMENT_NAME)), "then the document");
        // The format's key alone, or the indexes, are not the format.
        let partial = ["/cache/lualatex.fmt.key", "/cache/kpse/ls-R"];
        assert_eq!(runs(&["lualatex"], partial), fresh);
        let kept = ["/cache/kpse/ls-R", "/cache/lualatex.fmt", "/cache/lualatex.fmt.key"];
        assert!(runs(&["lualatex"], kept).is_empty());
        // The second step asks for both: only the one not kept runs, as pdflatex.
        let second = runs(&order(false), kept);
        assert!(second.iter().all(|(f, _)| *f == "pdflatex"));
        assert!(second.iter().all(|(_, args)| args.iter().any(|a| a == "--pdflatex" || a == "--compat=pdflatex")));
    }

    #[test]
    fn the_second_step_waits_for_an_idle_editor() {
        let quiet = IDLE_SECS + 1.0;
        assert!(second_step_due(false, quiet, None, false));
        assert!(second_step_due(false, quiet, Some(quiet), false));
        assert!(!second_step_due(true, quiet, None, false), "a build runs or waits");
        assert!(!second_step_due(false, IDLE_SECS / 2.0, None, false), "a build just ended");
        assert!(!second_step_due(false, quiet, Some(IDLE_SECS / 2.0), false), "an edit just now");
        assert!(!second_step_due(false, quiet, None, true), "the browser saves data");
    }

    #[test]
    fn stages_cross_the_worker_s_messages_unchanged() {
        let all = [
            Stage::Starting,
            Stage::DownloadingEngine,
            Stage::LoadingTexFiles,
            Stage::PackageList,
            Stage::Package("booktabs".to_owned()),
            Stage::Format("pdflatex".to_owned()),
        ];
        for stage in all {
            assert_eq!(Stage::parse(&stage.code()), stage);
        }
    }

    #[test]
    fn retex_s_note_about_a_format_is_the_format_stage_and_other_steps_are_not() {
        assert_eq!(Stage::of_step("building the pdflatex format"), Some(Stage::Format("pdflatex".to_owned())));
        assert_eq!(Stage::of_step("running biber"), None);
        assert_eq!(Stage::of_step(""), None);
    }
}
