//! `slide.*`: a presentation's slides listed, added and moved, as agents do it.

use serde_json::json;
use texcraft_engine::Session;

const TALK: &str = "\\documentclass{beamer}\n\\begin{document}\n\\section{Début}\n\n\\begin{frame}{Été}\nA.\n\\end{frame}\n\n\\begin{frame}{Two}\nB.\n\\end{frame}\n\n\\end{document}\n";

fn session() -> Result<Session, String> {
    let mut s = Session::with_backend(Box::new(texcraft_compile::Unavailable("tests".into())));
    s.execute("file.new", &json!({"path": "talk.tex", "text": TALK}))?;
    Ok(s)
}

fn read(s: &mut Session) -> String {
    let v = s.execute("file.read", &json!({"path": "talk.tex"})).unwrap_or_default();
    v["text"].as_str().unwrap_or_default().to_owned()
}

/// Characters, not bytes: the titles have accents.
fn at(text: &str, needle: &str) -> usize {
    text.find(needle).map_or(0, |b| text[..b].chars().count())
}

fn titles(s: &mut Session) -> Vec<String> {
    let v = s.execute("slide.list", &json!({"path": "talk.tex"})).unwrap_or_default();
    v["slides"].as_array().into_iter().flatten().map(|f| f["title"].as_str().unwrap_or_default().to_owned()).collect()
}

#[test]
fn a_slide_moves_down_and_back_up_and_the_text_is_as_it_was() -> Result<(), String> {
    let mut s = session()?;
    let v = s.execute("slide.move", &json!({"path": "talk.tex", "at": at(TALK, "A."), "direction": "down"}))?;
    assert_eq!(titles(&mut s), ["Two", "Été"]);
    // The start it gives is the moved frame's, in characters.
    let now = read(&mut s);
    let start = v["start"].as_u64().unwrap_or(0) as usize;
    assert!(now.chars().skip(start).collect::<String>().starts_with("\\begin{frame}{Été}"), "{v} {now}");
    s.execute("slide.move", &json!({"path": "talk.tex", "at": start, "direction": "up"}))?;
    assert_eq!(read(&mut s), TALK);
    // Over the section's heading, out of it.
    s.execute("slide.move", &json!({"path": "talk.tex", "at": at(TALK, "A."), "before": at(TALK, "\\section")}))?;
    let now = read(&mut s);
    assert!(now.find("{Été}") < now.find("\\section"), "{now}");
    Ok(())
}

#[test]
fn a_new_slide_goes_after_the_one_given_and_says_where_its_title_is() -> Result<(), String> {
    let mut s = session()?;
    let v = s.execute("slide.insert", &json!({"path": "talk.tex", "at": at(TALK, "A."), "title": "New"}))?;
    assert_eq!(titles(&mut s), ["Été", "New", "Two"]);
    let now = read(&mut s);
    let title = v["title"].as_u64().unwrap_or(0) as usize;
    assert!(now.chars().skip(title).collect::<String>().starts_with("New}"), "{v}");
    Ok(())
}

#[test]
fn a_move_outside_a_slide_or_past_the_end_says_why() -> Result<(), String> {
    let mut s = session()?;
    assert!(s.execute("slide.move", &json!({"path": "talk.tex", "at": 0, "direction": "up"})).is_err());
    let e = s.execute("slide.move", &json!({"path": "talk.tex", "at": at(TALK, "B."), "direction": "down"}));
    assert!(e.as_ref().is_err_and(|e| e.contains("end")), "{e:?}");
    assert_eq!(read(&mut s), TALK);
    Ok(())
}

#[test]
fn a_slide_is_hidden_and_shown_again_and_the_list_says_which_is() -> Result<(), String> {
    let mut s = session()?;
    let v = s.execute("slide.hide", &json!({"path": "talk.tex", "at": at(TALK, "A."), "hidden": true}))?;
    assert_eq!(v["changed"], true);
    assert!(read(&mut s).contains("\\begin{frame}<0>{Été}"));
    let list = s.execute("slide.list", &json!({"path": "talk.tex"}))?;
    let hidden: Vec<bool> = list["slides"].as_array().into_iter().flatten().map(|f| f["hidden"].as_bool().unwrap_or(false)).collect();
    assert_eq!(hidden, [true, false]);
    // Hidden twice, nothing changes; shown, the text is as it was.
    let again = s.execute("slide.hide", &json!({"path": "talk.tex", "at": at(TALK, "A."), "hidden": true}))?;
    assert_eq!(again["changed"], false);
    s.execute("slide.hide", &json!({"path": "talk.tex", "at": at(TALK, "A."), "hidden": false}))?;
    assert_eq!(read(&mut s), TALK);
    // Outside a slide, or without saying which way: refused, with the reason.
    assert!(s.execute("slide.hide", &json!({"path": "talk.tex", "at": 0, "hidden": true})).is_err_and(|e| e.contains("no slide")));
    assert!(s.execute("slide.hide", &json!({"path": "talk.tex", "at": at(TALK, "A.")})).is_err_and(|e| e.contains("hidden")));
    Ok(())
}
