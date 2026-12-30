//! Build messages come with retex's category, whatever their wording: this builds real documents.

use serde_json::{Value, json};
use texcraft_engine::Session;

/// A session that builds in a folder of its own: those of one process share one otherwise.
fn session(name: &str) -> (Session, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("texcraft-categories-{name}-{}", std::process::id()));
    (Session::with_backend(texcraft_compile::default_backend(Some(dir.clone()))), dir)
}

/// Each paragraph has a layout problem, and the document no other.
const DOCUMENT: &str = r"\documentclass{article}
\begin{document}
\noindent\mbox{Fonts, labels and references}\nobreak\hskip0pt\nobreak\mbox{in a line that cannot break}\nobreak\mbox{anywhere, and so goes on into the margin}

\noindent\rule{20cm}{1cm}

\begin{tabular}{|p{10cm}|p{10cm}|}
a & b
\end{tabular}

\noindent\parbox{2.2cm}{Some extraordinarily incomprehensible considerations notwithstanding everything.}

A line.\\

\noindent\vbox to 1cm{\hbox{a}\hbox{b}\hbox{c}\hbox{d}\hbox{e}}

\noindent\hbox to 8cm{two words}

\noindent\rule{1cm}{30cm}
\end{document}
";

#[test]
fn layout_problems_are_one_category_in_the_engine_s_words() -> Result<(), Box<dyn std::error::Error>> {
    let (mut s, dir) = session("layout");
    s.execute("file.write", &json!({"path": "main.tex", "text": DOCUMENT}))?;
    let result = s.execute("build.compile", &json!({"wait": true}))?;
    let _ = std::fs::remove_dir_all(dir);
    let listed = result["diagnostics"].as_array().cloned().unwrap_or_default();
    // Those with a line are the document's; one without may be about the TeX Live installed.
    let placed: Vec<&Value> = listed.iter().filter(|d| !d["line"].is_null()).collect();
    assert!(placed.len() >= 7, "the document's problems were not all found: {result}");
    let elsewhere: Vec<&&Value> = placed.iter().filter(|d| d["category"] != "layout").collect();
    assert!(elsewhere.is_empty(), "{elsewhere:?}");
    Ok(())
}

#[test]
fn an_undefined_reference_and_an_undefined_command_have_their_categories() -> Result<(), Box<dyn std::error::Error>> {
    let (mut s, dir) = session("others");
    let text = "\\documentclass{article}\n\\begin{document}\nSee \\ref{fonts}.\n\n\\nosuchlabel\n\\end{document}\n";
    s.execute("file.write", &json!({"path": "main.tex", "text": text}))?;
    let result = s.execute("build.compile", &json!({"wait": true}))?;
    let _ = std::fs::remove_dir_all(dir);
    let at = |line: u32| result["diagnostics"].as_array().into_iter().flatten().find(|d| d["line"] == line).map(|d| d["category"].clone());
    assert_eq!((at(3), at(5)), (Some(json!("references")), Some(json!("commands"))), "{result}");
    Ok(())
}
