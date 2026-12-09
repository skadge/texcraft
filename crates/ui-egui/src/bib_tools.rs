//! The tools of a `.bib` file's toolbar, in Source and Tabular (docs/design/bibliography-view.md,
//! #98, #113): Regenerate Keys, which shows the keys a pattern gives before renaming them with
//! their citations, and Add from DOI or arXiv, which looks references up and shows them before
//! adding them. Each change is one `bib.*` command.

use std::collections::HashSet;

use egui::RichText;
use serde_json::{Value, json};
use texcraft_engine::project::ProjectPath;

use crate::App;
use crate::dialogs::Dialog;

/// Regenerate Keys: the pattern, which references, and the rows left as they are.
pub(crate) struct RegenerateForm {
    path: ProjectPath,
    pattern: String,
    /// The selected reference, offered as the only one to change.
    selected: Option<String>,
    only_selected: bool,
    /// Keys whose row is unticked: they keep their key.
    kept: HashSet<String>,
    /// The preview for (pattern, only_selected, kept): every row, and the keys the ticked ones get.
    preview: Option<Asked>,
    focus: bool,
}

/// The preview, with what it was asked for: the pattern, the selected reference alone, the rows
/// unticked.
struct Asked {
    pattern: String,
    only_selected: bool,
    kept: Vec<String>,
    result: Result<Preview, String>,
}

#[derive(Clone)]
struct Preview {
    /// Every reference whose key the pattern changes: old, new (with the unticked kept), citations.
    rows: Vec<(String, String, u64)>,
}

/// Add from DOI or arXiv: what was typed, and the lookup.
pub(crate) struct AddForm {
    path: ProjectPath,
    after: Option<(String, u64)>,
    text: String,
    fetching: bool,
    results: Option<Vec<Value>>,
    /// Why the lookup could not start.
    error: Option<String>,
    focus: bool,
}

/// Opens Regenerate Keys for `path`, offering the selected reference alone.
pub(crate) fn open_regenerate(app: &mut App, path: &ProjectPath, selected: Option<String>) {
    let pattern = app.session.settings.key_patterns.first().cloned().unwrap_or_else(|| texcraft_latex::bib_keys::DEFAULT.to_owned());
    app.view.dialog = Some(Dialog::BibRegenerate(Box::new(RegenerateForm {
        path: path.clone(),
        pattern,
        selected,
        only_selected: false,
        kept: HashSet::new(),
        preview: None,
        focus: true,
    })));
}

/// Opens Add from DOI or arXiv for `path`, adding after the selected reference.
pub(crate) fn open_add(app: &mut App, path: &ProjectPath, after: Option<(String, u64)>) {
    app.view.dialog = Some(Dialog::BibAdd(Box::new(AddForm {
        path: path.clone(),
        after,
        text: String::new(),
        fetching: false,
        results: None,
        error: None,
        focus: true,
    })));
}

fn keys_param(f: &RegenerateForm) -> Option<Vec<String>> {
    f.only_selected.then(|| f.selected.iter().cloned().collect())
}

/// The rows for the form's pattern and choice, asked again when they changed.
fn refresh(app: &mut App, f: &mut RegenerateForm) {
    let mut kept: Vec<String> = f.kept.iter().cloned().collect();
    kept.sort();
    if f.preview.as_ref().is_some_and(|a| a.pattern == f.pattern && a.only_selected == f.only_selected && a.kept == kept) {
        return;
    }
    let ask = |app: &mut App, keys: Option<Vec<String>>| {
        app.session.execute("bib.regenerate_keys", &json!({"path": f.path.as_str(), "pattern": f.pattern, "keys": keys}))
    };
    let all = ask(app, keys_param(f));
    let result = all.and_then(|all| {
        let rows: Vec<(String, u64)> =
            all["keys"].as_array().into_iter().flatten().filter_map(|k| Some((k["old"].as_str()?.to_owned(), k["citations"].as_u64()?))).collect();
        // The keys the ticked rows get, the unticked ones keeping theirs.
        let ticked: Vec<String> = rows.iter().map(|(k, _)| k.clone()).filter(|k| !f.kept.contains(k)).collect();
        let given = if f.kept.is_empty() { all } else { ask(app, Some(ticked))? };
        let new_of =
            |old: &str| given["keys"].as_array().into_iter().flatten().find(|k| k["old"] == old).and_then(|k| k["new"].as_str()).map(str::to_owned);
        Ok(Preview {
            rows: rows.into_iter().map(|(old, n)| (new_of(&old).unwrap_or_else(|| old.clone()), old, n)).map(|(new, old, n)| (old, new, n)).collect(),
        })
    });
    f.preview = Some(Asked { pattern: f.pattern.clone(), only_selected: f.only_selected, kept, result });
}

/// The Regenerate Keys dialog.
pub(crate) fn regenerate_dialog(app: &mut App, ctx: &egui::Context) {
    let t = app.tokens;
    let Some(Dialog::BibRegenerate(mut f)) = app.view.dialog.take() else { return };
    refresh(app, &mut f);
    let recent = app.session.settings.key_patterns.clone();
    let (mut run, mut close) = (false, false);
    let shown = crate::sheet::show(ctx, &t, "texcraft-bib-regenerate", 520.0, crate::sheet::Leave::Close, |ui| {
        crate::dialogs::title(ui, &t, tl!("Regenerate Keys"));
        let label = ui.label(RichText::new(tl!("Key pattern")).color(t.text_muted));
        let edit = ui.add(egui::TextEdit::singleline(&mut f.pattern).desired_width(f32::INFINITY).margin(egui::vec2(8.0, 6.0))).labelled_by(label.id);
        if std::mem::take(&mut f.focus) {
            edit.request_focus();
        }
        ui.label(
            RichText::new(tl!("Parts: {author}, {authors}, {initials}, {year}, {yy}, {word}, {words2}, {words3}, {type}; each can end with :lower, :upper or :title. Other text is kept."))
                .font(t.small())
                .color(t.text_muted),
        );
        let others: Vec<&String> = recent.iter().filter(|p| **p != f.pattern).take(4).collect();
        if !others.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(tl!("Used before:")).font(t.small()).color(t.text_muted));
                for p in others {
                    if ui.button(p.as_str()).on_hover_text(tl!("Use this pattern")).clicked() {
                        f.pattern.clone_from(p);
                    }
                }
            });
        }
        if let Some(key) = f.selected.clone() {
            ui.add_space(t.unit);
            ui.horizontal(|ui| {
                ui.radio_value(&mut f.only_selected, false, tl!("All references"));
                ui.radio_value(&mut f.only_selected, true, tl!("Only {key}").replace("{key}", &key));
            });
        }
        ui.add_space(2.0 * t.unit);
        let mut ticked = 0;
        match f.preview.as_ref().map(|a| &a.result) {
            Some(Err(e)) => {
                ui.horizontal_wrapped(|ui| {
                    crate::icons::decorative(ui, "circle-exclamation-point", t.icon_size, t.error);
                    let said = ui.label(RichText::new(e.as_str()).color(t.error));
                    crate::status::announce(ui, &said, e);
                });
            }
            Some(Ok(p)) if p.rows.is_empty() => {
                ui.label(RichText::new(tl!("Every key already follows the pattern.")).color(t.text_muted));
            }
            Some(Ok(p)) => {
                let rows = p.rows.clone();
                egui::ScrollArea::vertical().max_height(280.0).auto_shrink([false, true]).show(ui, |ui| {
                    egui::Grid::new("texcraft-bib-regenerate-rows").num_columns(3).spacing([3.0 * t.unit, t.unit]).show(ui, |ui| {
                        ui.label(RichText::new(tl!("Old key → New key")).font(t.strong()));
                        ui.label("");
                        ui.label(RichText::new(tl!("Citations changed")).font(t.strong()));
                        ui.end_row();
                        for (old, new, n) in &rows {
                            let mut on = !f.kept.contains(old);
                            let shown = if on { format!("{old} → {new}") } else { tl!("{old} (kept)").replace("{old}", old) };
                            if ui.checkbox(&mut on, shown).changed() {
                                if on {
                                    f.kept.remove(old);
                                } else {
                                    f.kept.insert(old.clone());
                                }
                            }
                            ui.label("");
                            ui.label(if on { n.to_string() } else { "0".to_owned() });
                            ui.end_row();
                            ticked += usize::from(on);
                        }
                    });
                });
                ui.label(RichText::new(tl!("Citations in documents outside this project keep the old keys.")).font(t.small()).color(t.text_muted));
            }
            None => {}
        }
        ui.add_space(3.0 * t.unit);
        crate::dialogs::actions(ui, |ui| {
            if crate::dialogs::primary(ui, &t, tl!("Regenerate"), ticked > 0, false).clicked() {
                run = true;
            }
            if crate::dialogs::secondary(ui, tl!("Cancel"), true).clicked() {
                close = true;
            }
        });
    });
    if run {
        let rows = match f.preview.as_ref().map(|a| &a.result) {
            Some(Ok(p)) => p.rows.clone(),
            _ => Vec::new(),
        };
        let keys: Vec<String> = rows.iter().map(|(o, _, _)| o.clone()).filter(|o| !f.kept.contains(o)).collect();
        let changed: u64 = rows.iter().filter(|(o, _, _)| !f.kept.contains(o)).map(|(_, _, n)| n).sum();
        let params = json!({"path": f.path.as_str(), "pattern": f.pattern, "keys": keys, "apply": true});
        if let Some(v) = app.run("bib.regenerate_keys", params) {
            let n = v["keys"].as_array().map_or(0, Vec::len);
            let words = crate::i18n::trn(n, "Gave {n} reference a new key", "Gave {n} references new keys");
            let cites = crate::i18n::trn(changed as usize, ", with {n} citation.", ", with {n} citations.");
            app.view.status = Some((words + &cites, false));
        }
        return;
    }
    if !(shown.close || close) {
        app.view.dialog = Some(Dialog::BibRegenerate(f));
    }
}

/// A looked-up reference in a line: its key, title, authors and year.
fn summary(r: &Value) -> String {
    let field = |n: &str| {
        r["fields"].as_array().into_iter().flatten().find(|f| f["name"] == n).and_then(|f| f["value"].as_str()).map(texcraft_latex::bib::readable)
    };
    let mut s = field("title").unwrap_or_default();
    if let Some(a) = field("author").or_else(|| field("editor")) {
        s.push_str(" · ");
        s.push_str(&texcraft_latex::bib::authors_short(&a));
    }
    if let Some(y) = field("year") {
        s.push_str(" · ");
        s.push_str(&y);
    }
    s
}

/// The Add from DOI or arXiv dialog.
pub(crate) fn add_dialog(app: &mut App, ctx: &egui::Context) {
    let t = app.tokens;
    let Some(Dialog::BibAdd(mut f)) = app.view.dialog.take() else { return };
    if f.fetching {
        let v = app.session.execute("bib.fetched", &json!({"path": f.path.as_str()})).unwrap_or_default();
        if v["fetching"] == false {
            f.fetching = false;
            f.results = v["results"].as_array().cloned();
            let n = f.results.as_ref().map_or(0, Vec::len);
            app.view.status = Some((crate::i18n::trn(n, "Looked up {n} reference.", "Looked up {n} references."), false));
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
    }
    let (mut look, mut add, mut close, mut show) = (false, false, false, None);
    let shown = crate::sheet::show(ctx, &t, "texcraft-bib-add", 520.0, crate::sheet::Leave::Close, |ui| {
        crate::dialogs::title(ui, &t, tl!("Add from DOI or arXiv"));
        let label = ui.label(RichText::new(tl!("DOIs, arXiv identifiers or links to them, one a line")).color(t.text_muted));
        let edit = egui::TextEdit::multiline(&mut f.text)
            .hint_text("10.1145/359545.359563\n2101.00001")
            .desired_rows(3)
            .desired_width(f32::INFINITY)
            .margin(egui::vec2(8.0, 6.0));
        let edit = ui.add(edit).labelled_by(label.id);
        if std::mem::take(&mut f.focus) {
            edit.request_focus();
        }
        ui.label(
            RichText::new(tl!("Only the identifiers are sent: a DOI to doi.org (and Crossref when needed), an arXiv identifier to arXiv. Nothing about the project is."))
                .font(t.small())
                .color(t.text_muted),
        );
        ui.add_space(t.unit);
        let ready = !f.text.trim().is_empty() && !f.fetching;
        if crate::widgets::framed_button(ui, &t, Some("search"), tl!("Look Up"), tl!("Look Up"), ready).clicked() {
            look = true;
        }
        if f.fetching {
            crate::dialogs::progress(ui, &t, tl!("Looking up…"));
        }
        if let Some(e) = &f.error {
            ui.label(RichText::new(e.as_str()).color(t.error));
        }
        for r in f.results.iter().flatten() {
            ui.add_space(t.unit);
            let id = r["id"].as_str().unwrap_or_default();
            if let Some(e) = r["error"].as_str() {
                ui.horizontal_wrapped(|ui| {
                    crate::icons::decorative(ui, "circle-exclamation-point", t.icon_size, t.error);
                    ui.label(RichText::new(e).color(t.error));
                });
            } else if let Some(k) = r["existing"]["key"].as_str() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(tl!("{id} is in the file already, as {key}.").replace("{id}", id).replace("{key}", k));
                    if ui.link(tl!("Show It")).clicked() {
                        show = Some((k.to_owned(), r["existing"]["line"].as_u64().unwrap_or(0)));
                    }
                });
            } else {
                let key = r["key"].as_str().unwrap_or_default();
                let kind = r["type"].as_str().unwrap_or_default();
                ui.label(RichText::new(format!("{key} · {kind}")).font(t.strong()));
                ui.label(RichText::new(summary(r)).color(t.text_muted));
            }
        }
        let addable = f.results.iter().flatten().filter(|r| r.get("key").is_some()).count();
        ui.add_space(3.0 * t.unit);
        crate::dialogs::actions(ui, |ui| {
            let label = if addable > 1 { tl!("Add All") } else { tl!("Add") };
            if crate::dialogs::primary(ui, &t, label, addable > 0, false).clicked() {
                add = true;
            }
            if crate::dialogs::secondary(ui, tl!("Cancel"), true).clicked() {
                close = true;
            }
        });
    });
    if look {
        f.results = None;
        f.error = None;
        match app.session.execute("bib.fetch", &json!({"ids": f.text, "path": f.path.as_str(), "wait": false})) {
            Ok(_) => f.fetching = true,
            Err(e) => f.error = Some(e),
        }
    }
    if let Some((key, line)) = show {
        crate::bib_view::select(app, &f.path, key, line);
        return;
    }
    if add {
        let after = f.after.as_ref().map(|(k, l)| json!({"key": k, "line": l}));
        let params = json!({"path": f.path.as_str(), "results": f.results, "after": after});
        if let Some(v) = app.run("bib.add_from", params) {
            let added = v["added"].as_array().cloned().unwrap_or_default();
            if let Some(first) = added.first()
                && let (Some(k), Some(l)) = (first["key"].as_str(), first["line"].as_u64())
            {
                crate::bib_view::select(app, &f.path, k.to_owned(), l);
            }
            app.view.status = Some((crate::i18n::trn(added.len(), "Added {n} reference.", "Added {n} references."), false));
        }
        return;
    }
    if !(shown.close || close) {
        app.view.dialog = Some(Dialog::BibAdd(f));
    }
}
