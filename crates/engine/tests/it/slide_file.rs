//! The files slides name (issue #246): found from the main document's folder, never out of the
//! project's.

use serde_json::json;
use texcraft_engine::file_access::AutomationRoots;
use texcraft_engine::{Session, SlideFile, SlideFileProblem};

type R = Result<(), Box<dyn std::error::Error>>;

#[test]
fn a_slides_file_is_found_in_the_project_and_nowhere_else() -> R {
    let base = std::env::temp_dir().join(format!("texcraft-it-{}-slide-file", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let project = base.join("project");
    std::fs::create_dir_all(project.join("talk"))?;
    std::fs::create_dir_all(project.join("clips"))?;
    std::fs::write(project.join("talk/main.tex"), "\\documentclass{beamer}\\begin{document}\\end{document}")?;
    std::fs::write(project.join("clips/a.mp4"), "a video")?;
    std::fs::write(base.join("secret.mp4"), "not the project's")?;
    let mut s = Session::new();
    s.execute("project.open", &json!({"path": project}))?;
    s.execute("file.set_main", &json!({"path": "talk/main.tex"}))?;

    let found = s.slide_file("../clips/./a.mp4").map_err(|e| format!("{e:?}"))?;
    assert!(matches!(&found, SlideFile::Disk(p) if p.ends_with("project/clips/a.mp4")), "{found:?}");
    assert_eq!(found.head(3), b"a v");
    assert_eq!(s.slide_file("a.mp4"), Err(SlideFileProblem::Missing), "looked for elsewhere than from the main document");
    let absolute = base.join("secret.mp4");
    for outside in ["../../secret.mp4", absolute.to_str().ok_or("path")?, "C:/secret.mp4", "\\\\host\\secret.mp4", "~/secret.mp4"] {
        assert_eq!(s.slide_file(outside), Err(SlideFileProblem::Outside), "{outside}");
    }
    assert_eq!(s.slide_file("../clips"), Err(SlideFileProblem::Missing), "a folder is no file");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(base.join("secret.mp4"), project.join("talk/link.mp4"))?;
        assert_eq!(s.slide_file("link.mp4"), Err(SlideFileProblem::Outside), "a link out of the project");
    }

    // An agent's roots hold too.
    let talk = project.join("talk");
    s.confine(AutomationRoots::new(std::slice::from_ref(&talk), std::slice::from_ref(&talk))?);
    assert!(matches!(s.slide_file("../clips/a.mp4"), Err(SlideFileProblem::Refused(_))));
    std::fs::remove_dir_all(&base)?;
    Ok(())
}
