//! File › Word Count… (#141): `project.word_count`'s counts for the whole document, and for the
//! selection when there is one, in a small dialog. Each row is one label ("Words: 1,234"), so a
//! screen reader reads the name and the number together.

use egui::RichText;
use serde_json::{Value, json};

use crate::App;
use crate::dialogs::{Dialog, Outcome, actions, secondary, title};
use crate::theme::Tokens;

/// The open dialog's state: the command's answer.
pub(crate) struct Form {
    document: Value,
    selection: Option<Value>,
    files: usize,
    not_counted: Vec<String>,
    /// Close takes the keyboard when the dialog opens.
    focus: bool,
}

/// The rows, in order: the answer's field and its name.
const ROWS: &[(&str, &str)] = &[
    ("words", tn!("Words")),
    ("text_words", tn!("Words in the text")),
    ("heading_words", tn!("Words in headings")),
    ("caption_words", tn!("Words in captions and footnotes")),
    ("headings", tn!("Headings")),
    ("floats", tn!("Figures and tables")),
    ("inline_formulas", tn!("Inline formulas")),
    ("displayed_formulas", tn!("Displayed formulas")),
    ("characters", tn!("Characters, without spaces")),
    ("characters_with_spaces", tn!("Characters, with spaces")),
];

/// The editor's selection, in the file's characters, when there is one.
fn selection(app: &App) -> Option<Value> {
    app.editor.source.selected()?;
    let path = app.session.current()?.clone();
    let r = app.editor.source.doc.selection.primary();
    let (start, end) = (crate::suggest::to_source(app, &path, r.start()), crate::suggest::to_source(app, &path, r.end()));
    (start != end).then(|| json!({"path": path.as_str(), "start": start, "end": end}))
}

/// `view.word_count`: counts and opens the dialog; says why not in the status line.
pub(crate) fn open(app: &mut App) {
    crate::editor::send_edits(app);
    let params = selection(app).unwrap_or_else(|| json!({}));
    let Some(done) = app.run("project.word_count", params) else { return };
    let names = |v: &Value| v.as_array().map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect()).unwrap_or_default();
    let form = Form {
        document: done["document"].clone(),
        selection: done.get("selection").cloned(),
        files: done["files"].as_array().map_or(0, Vec::len),
        not_counted: names(&done["not_counted"]),
        focus: true,
    };
    app.view.dialog = Some(Dialog::WordCount(Box::new(form)));
}

/// The count `field` of `v`.
fn number(v: &Value, field: &str) -> String {
    v[field].as_u64().unwrap_or_default().to_string()
}

pub(crate) fn form(ui: &mut egui::Ui, t: &Tokens, f: &mut Form) -> Outcome {
    title(ui, t, tl!("Word Count"));
    let parts: Vec<(&str, &Value)> = match &f.selection {
        Some(s) => vec![(tl!("Selection"), s), (tl!("Whole document"), &f.document)],
        None => vec![(tl!("Whole document"), &f.document)],
    };
    for (i, (heading, counts)) in parts.into_iter().enumerate() {
        if i > 0 {
            ui.add_space(t.unit * 3.0);
        }
        ui.label(RichText::new(heading).font(t.strong()));
        ui.add_space(t.unit);
        for (field, name) in ROWS {
            let line = tf!("{name}: {count}", name = crate::i18n::t(name), count = number(counts, field));
            // The total first, then its parts and the structure, a little apart.
            let text = if *field == "words" { RichText::new(line).font(t.strong()) } else { RichText::new(line) };
            // A row as tall as its text: a layout of the body's height would centre the row in
            // it, and a narrow window's sheet, whose body scrolls, would spread the rows over
            // screens (#146).
            ui.horizontal(|ui| {
                ui.spacing_mut().interact_size.y = 0.0;
                ui.add_space(t.unit * 2.0);
                ui.label(text);
            });
        }
    }
    if f.selection.is_none() {
        ui.add_space(t.unit * 2.0);
        ui.label(RichText::new(tl!("Select text before opening Word Count to count the selection too.")).font(t.small()).color(t.text_muted));
    }
    ui.add_space(t.unit * 3.0);
    let files =
        crate::i18n::trn(f.files, "Counted in {n} file: the main document.", "Counted in {n} files: the main document and the files it includes.")
            .replace("{n}", &f.files.to_string());
    ui.label(RichText::new(files).font(t.small()).color(t.text_muted));
    ui.label(
        RichText::new(tl!("Citations, references, labels, commands, comments and the contents of formulas are not counted as words."))
            .font(t.small())
            .color(t.text_muted),
    );
    if !f.not_counted.is_empty() {
        let missing = tf!("Not counted, as no project file has the name or it includes itself: {names}.", names = f.not_counted.join(", "));
        ui.label(RichText::new(missing).font(t.small()));
    }
    let mut outcome = Outcome::Open;
    ui.add_space(t.unit * 4.0);
    actions(ui, |ui| {
        let close = secondary(ui, tl!("Close"), true);
        if f.focus {
            close.request_focus();
            f.focus = false;
        }
        if close.clicked() {
            outcome = Outcome::Cancel;
        }
    });
    outcome
}
