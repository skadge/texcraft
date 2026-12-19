//! The app-wide hostile-input sweep (standards/testing.md): every command, with junk parameters,
//! returns a result and leaves a usable session. A new command is covered here without changes.

use serde_json::{Value, json};
use texcraft_compile::Unavailable;
use texcraft_engine::file_access::AutomationRoots;
use texcraft_engine::{Session, cmd};

fn junk() -> Vec<Value> {
    vec![
        Value::Null,
        json!([]),
        json!({"path": 7}),
        json!({"path": "../../etc/passwd", "text": "x", "from": "/", "to": "", "on": "yes", "wait": "no"}),
        json!({"path": "a\u{0}b", "text": null}),
        json!({"path": "x".repeat(5000)}),
        json!({"from": "main.tex", "to": "main.tex"}),
        json!({"path": "main.tex", "edits": [{"start": u64::MAX, "end": 1, "text": 7}, null], "start": u64::MAX, "end": 2, "text": "x", "id": "zz", "message": 3}),
        json!({"path": "main.tex", "edits": {"start": 0}, "start": 5, "end": 1, "text": "", "state": "maybe", "origin": "nowhere"}),
        // Hostile imports: names that leave the project, a zip bomb, junk zips (`file.unzip`,
        // `file.import`, `project.import`).
        json!({"data": hostile_zip(&[("../../evil.tex", b"x"), ("/abs.tex", b"x"), ("C:/drive.tex", b"x")]), "into": "../up", "existing": "never"}),
        json!({"data": hostile_zip(&[("zeros.bin", &[0u8; 2 * 1024 * 1024])]), "check": "yes"}),
        json!({"data": "UEsFBgAAAAD//wAA", "files": [{"path": "../x", "data": "!!"}, {"path": 3}], "source": "/"}),
        json!({"files": [{"path": "a/../../b", "data": "eA=="}, {"path": "/c", "data": "eA=="}], "into": "/"}),
    ]
}

/// A zip of `entries`, in base64, their names as given: craft-zip's writer refuses a name that would leave
/// the folder, so each is written under a stand-in of the same length and put back in the bytes.
fn hostile_zip(entries: &[(&str, &[u8])]) -> String {
    use base64::Engine as _;
    let stand_in = |name: &str| name.chars().map(|c| if matches!(c, '.' | '/' | ':' | '\\') { '_' } else { c }).collect::<String>();
    let mut w = craft_zip::Writer::new();
    for (name, data) in entries {
        let _ = w.add(&stand_in(name), data, craft_zip::Compression::Level(9));
    }
    let mut bytes = w.finish().unwrap_or_default();
    for (name, _) in entries {
        let from = stand_in(name);
        let mut at = 0;
        while let Some(found) = bytes.get(at..).and_then(|b| b.windows(from.len()).position(|w| w == from.as_bytes())) {
            let start = at + found;
            bytes[start..start + name.len()].copy_from_slice(name.as_bytes());
            at = start + name.len();
        }
    }
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

#[test]
fn every_command_survives_junk_parameters() -> std::io::Result<()> {
    // Confined to a scratch folder, so junk paths given to commands that write cannot reach real files.
    let root = std::env::temp_dir().join(format!("texcraft-sweep-{}", std::process::id()));
    std::fs::create_dir_all(&root)?;
    let roots = AutomationRoots::new(std::slice::from_ref(&root), std::slice::from_ref(&root)).map_err(std::io::Error::other)?;
    for spec in cmd::all() {
        for params in junk() {
            let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
            s.confine(roots.clone());
            let _ = s.execute(spec.id, &params);
            // The session still answers queries.
            assert!(s.execute("project.inspect", &json!({})).is_ok(), "{} broke the session with {params}", spec.id);
        }
    }
    std::fs::remove_dir_all(&root)
}
