//! The engine's warm-up: the LaTeX format made before the user's first build, so that it takes the
//! time of a later one. On the desktop, retex's `Retex::prepare` on a thread
//! ([`crate::prepare_in_background`]); in the browser, the engine's worker runs retex's module once
//! when it starts ([`crate::web_engine`]), on a short document as `Retex::prepare` does, unless
//! the engine's cache already keeps the format. (Not as `retex prepare`, which retex 2.6.3's module
//! cannot run: it builds through retex's embedding interface, which changes the current folder and
//! starts a thread, neither of which WASI has.) Either says what it is doing ([`Stage`], through [`Preparing`] on the desktop),
//! which the status bar shows while it runs; a failure is only logged.

use std::sync::{Arc, Mutex};

/// The formats the warm-up makes, by retex's name: lualatex's only, which an article built as
/// Auto uses. pdflatex's takes several times longer to make, and the worker runs one thing at a
/// time: a build started meanwhile would wait for it.
pub const FORMATS: [&str; 1] = ["lualatex"];

/// The TeX Live packages the warm-up's run of `format` installs (the format, then [`DOCUMENT`]),
/// which the browser's engine downloads before the run so that it does not stop and start again
/// for each: lualatex's as retex 2.6.3 asked for them over TeX Live 2026 (2026-11-29). A package a
/// later TeX Live no longer needs costs a download; one it needs and this list lacks, a stop.
pub fn packages(format: &str) -> &'static [&'static str] {
    match format {
        "lualatex" => &[
            "kpathsea",
            "hyphen-base",
            "tex-ini-files",
            "latex",
            "unicode-data",
            "l3kernel",
            "lua-uni-algos",
            "lm",
            "cm",
            "latex-fonts",
            "atveryend",
            "atbegshi",
            "knuth-lib",
            "babel",
            "pdftex",
            "firstaid",
            "luaotfload",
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
            // amsmath's fonts (cmex8).
            "amsfonts",
        ],
        _ => &[],
    }
}

/// The document the warm-up builds ([`DOCUMENT_NAME`]): `Retex::prepare`'s, which loads LaTeX's
/// default fonts too, with the packages of TeXCraft's article template, so that the browser's
/// engine, which downloads every package a document needs, has them before a first build.
pub const DOCUMENT: &str = "\\documentclass{article}\\usepackage{geometry,amsmath,graphicx,booktabs,hyperref}\\begin{document}x\\end{document}\n";
/// Its file name.
pub const DOCUMENT_NAME: &str = "warm-up.tex";

/// The warm-up's runs of retex's module: for each format of [`FORMATS`] that the engine's cache
/// (`cached`: the paths of its files) lacks, its name and the command line that builds
/// [`DOCUMENT`] once with it (making the format first). None when the cache keeps them all.
pub fn runs<'a>(cached: impl IntoIterator<Item = &'a str>) -> Vec<(&'static str, Vec<String>)> {
    let names: Vec<&str> = cached.into_iter().filter_map(|p| p.rsplit('/').next()).collect();
    FORMATS
        .into_iter()
        .filter(|f| !names.contains(&format!("{f}.fmt").as_str()))
        .map(|f| {
            let mut args: Vec<String> = ["retex", "--color=never", "--message-format=json", "--passes=1"].map(str::to_owned).into();
            // lualatex's is Auto's for an article.
            if f == "pdflatex" {
                args.push("--compat=pdflatex".to_owned());
            }
            args.push(DOCUMENT_NAME.to_owned());
            (f, args)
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
        let fresh = runs(empty);
        assert!(!fresh.is_empty() && fresh.iter().all(|(_, args)| args.iter().any(|a| a == DOCUMENT_NAME)));
        // The format's key alone, or the indexes, are not the format.
        let partial = ["/cache/lualatex.fmt.key", "/cache/kpse/ls-R"];
        assert_eq!(runs(partial), fresh);
        let kept = ["/cache/kpse/ls-R", "/cache/lualatex.fmt", "/cache/lualatex.fmt.key"];
        assert!(runs(kept).is_empty());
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
