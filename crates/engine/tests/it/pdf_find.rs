//! `pdf.find`: the PDF's text searched without the window (issue #231).

use std::sync::Arc;

use serde_json::{Value, json};
use texcraft_compile::{Backend, Job, Outcome, Status};
use texcraft_engine::Session;

#[path = "../../../preview/tests/it/sample.rs"]
mod sample;

struct Pdf(Vec<u8>);

impl Backend for Pdf {
    fn name(&self) -> String {
        "test".to_owned()
    }
    fn compile(&mut self, job: &Job) -> Outcome {
        Outcome { status: Status::Built, pdf: Some(Arc::new(self.0.clone())), ..Outcome::unavailable(job.id, "") }
    }
}

fn built(pdf: Vec<u8>) -> Result<Session, String> {
    let mut s = Session::with_backend(Box::new(Pdf(pdf)));
    s.execute("file.write", &json!({"path": "main.tex", "text": "x"}))?;
    s.execute("build.compile", &json!({"wait": true}))?;
    Ok(s)
}

fn pages(found: &Value) -> Vec<u64> {
    found["matches"].as_array().into_iter().flatten().filter_map(|m| m["page"].as_u64()).collect()
}

#[test]
fn matches_come_with_their_page_their_text_and_what_is_around_them() {
    let mut s = built(sample::links_pdf()).unwrap();
    let mut find = |params: Value| s.execute("pdf.find", &params);
    // Smart case, as every search, over the line's end too.
    let found = find(json!({"pattern": "page next"})).unwrap();
    assert_eq!((found["count"].clone(), pages(&found)), (json!(1), vec![2]), "{found}");
    let m = &found["matches"][0];
    assert_eq!((&m["text"], &m["before"], &m["after"]), (&json!("page Next"), &json!("Second "), &json!(" line")), "{m}");
    assert_eq!(m["rects"].as_array().map(Vec::len), Some(2), "a box for each line: {m}");
    assert_eq!(find(json!({"pattern": "Page"})).unwrap()["count"], 0, "a capital does not match its case");
    // A regular expression, and one that is not: refused in words. Empty matches are not listed.
    assert_eq!(pages(&find(json!({"pattern": r"\b\w+ld\b|l\w+e", "regex": true})).unwrap()), [1, 2]);
    assert!(find(json!({"pattern": "(", "regex": true})).unwrap_err().contains("regular expression"));
    assert_eq!(find(json!({"pattern": "z*", "regex": true})).unwrap()["count"], 0);
    assert!(find(json!({"pattern": "x", "from_page": 3})).is_err(), "there is no page 3");
}

#[test]
fn typed_quotation_marks_find_those_tex_makes() {
    // WinAnsi's curly quotes: ‘ ’ “ ”.
    let mut s = built(sample::text_pdf(&[r"BT /F1 12 Tf 72 700 Td (\223quoted\224 don\222t) Tj ET"], 0)).unwrap();
    for pattern in ["\"quoted\"", "don't", "don\u{2019}t"] {
        assert_eq!(s.execute("pdf.find", &json!({"pattern": pattern})).unwrap()["count"], 1, "{pattern}");
    }
}

#[test]
fn an_answer_cut_short_says_where_to_go_on() {
    let line = "BT /F1 6 Tf 36 700 Td (aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa) Tj ET ";
    let page = line.repeat(9);
    let mut s = built(sample::text_pdf(&[&page, &page, "BT /F1 6 Tf 36 700 Td (a) Tj ET"], 0)).unwrap();
    let mut from = 1;
    let mut found = 0;
    for _ in 0..3 {
        let answer = s.execute("pdf.find", &json!({"pattern": "a", "from_page": from})).unwrap();
        found += answer["count"].as_u64().unwrap();
        let next = answer["next_page"].as_u64();
        assert_eq!(answer["truncated"], json!(next.is_some()), "{answer}");
        let Some(next) = next else { break };
        assert!(next > from, "it does not go on: {next} after {from}");
        from = next;
    }
    assert!(from > 1, "more matches than an answer lists came at once");
    assert_eq!(found, 2 * 9 * 80 + 1);
}
