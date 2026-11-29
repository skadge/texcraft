//! What the browser's engine tells the editor while a build stops and starts again for files
//! (#16; `web_engine.rs`): WASI's reads are synchronous, so a TeX Live package the engine has not
//! downloaded yet stops the run, and the run starts again from the start once it is there, reading
//! every file again. While it reads the files the last run read, the editor keeps saying what it
//! said ([`Reported`]) instead of showing the same file names again.

use std::collections::HashSet;

/// Which of retex's progress lines a build's runs pass on to the editor. A run that started again
/// after a stop for files reads the files the runs before it read, and starts its first pass
/// again: those lines are not passed on, so the editor goes on saying files are being fetched
/// until the run gets further than the last.
#[derive(Debug, Default)]
pub struct Reported {
    files: HashSet<String>,
    pass: u32,
}

impl Reported {
    /// Whether to pass `line` (a `progress` or `pass` record of retex's) on: a file not read
    /// before in this build, a pass after the last passed on, and anything else.
    pub fn fresh(&mut self, line: &str) -> bool {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else { return true };
        match v.get("type").and_then(serde_json::Value::as_str) {
            Some("progress") => match v.get("file").and_then(serde_json::Value::as_str) {
                Some(file) => self.files.insert(file.to_owned()),
                None => true,
            },
            Some("pass") => {
                let n = v.get("pass").and_then(serde_json::Value::as_u64).unwrap_or(0) as u32;
                let fresh = n > self.pass;
                self.pass = self.pass.max(n);
                fresh
            }
            _ => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_restarted_run_passes_on_only_what_the_last_did_not_read() {
        let mut r = Reported::default();
        let pass = "{\"type\":\"pass\",\"pass\":1}";
        let natbib = "{\"type\":\"progress\",\"pass\":1,\"pages\":0,\"file\":\"/texlive/texmf-dist/tex/latex/natbib/natbib.sty\"}";
        let tikz = "{\"type\":\"progress\",\"pass\":1,\"pages\":0,\"file\":\"/texlive/texmf-dist/tex/latex/pgf/frontendlayer/tikz.sty\"}";
        assert!(r.fresh(pass) && r.fresh(natbib));
        // The run stopped for a file and started again.
        assert!(!r.fresh(pass) && !r.fresh(natbib), "the second run's first pass and files are said again");
        assert!(r.fresh(tikz));
        assert!(r.fresh("{\"type\":\"pass\",\"pass\":2}"), "a later pass is not said");
        assert!(r.fresh("{\"type\":\"progress\",\"pass\":1,\"pages\":1}"), "pages are not said");
    }
}
