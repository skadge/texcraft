//! The Shortcut Scheme dialog: the schemes, and what the one picked changes, before it is used.

use craft_keymap::Platform;
use egui::{RichText, Ui};

use super::{Review, Scheme, Why, choose, chosen, no_mac_keys, review};
use crate::App;
use crate::dialogs::{Dialog, actions, primary, secondary, title};
use crate::shortcut_import::{Back, SHOWN, back_to, go_back, heading, losses, more};
use crate::theme::Tokens;

/// The open dialog's state.
pub(crate) struct Form {
    /// The scheme picked, and what it changes.
    review: Review,
    /// The one in use.
    current: Scheme,
    platform: Platform,
    /// What choosing it did, once it did.
    done: Option<String>,
    pub back: Back,
    /// The stage's main button takes the keyboard next pass.
    focus: bool,
}

enum Act {
    Close,
    Pick(Scheme),
    Use,
    Undo,
}

/// Opens the dialog, at `scheme` or at the one in use.
pub(crate) fn open(app: &mut App, scheme: Option<Scheme>) {
    let back = back_to(app);
    // Its changes are kept already; its table would not know of the scheme.
    app.keys.dialog = None;
    let form = form(app, scheme.unwrap_or(app.keys.scheme()), back);
    app.view.dialog = Some(Dialog::ShortcutScheme(Box::new(form)));
}

fn form(app: &App, scheme: Scheme, back: Back) -> Form {
    let review = review(scheme, &app.keys.keymap, &app.with_scheme(scheme));
    Form { review, current: app.keys.scheme(), platform: app.keys.keymap.platform(), done: None, back, focus: false }
}

pub(crate) fn dialog(app: &mut App, ctx: &egui::Context) {
    let t = app.tokens;
    let mut act = None;
    let shown = crate::sheet::show(ctx, &t, "texcraft-shortcut-scheme", 640.0, crate::sheet::Leave::Close, |ui| {
        if let Some(Dialog::ShortcutScheme(form)) = app.view.dialog.as_mut() {
            act = body(ui, &t, form);
        }
    });
    if shown.close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        act = Some(Act::Close);
    }
    let Some(act) = act else { return };
    let Some(Dialog::ShortcutScheme(mut open)) = app.view.dialog.take() else { return };
    match act {
        Act::Close => return go_back(app, open.back),
        Act::Undo => {
            if let Err(e) = crate::shortcut_undo::undo(app) {
                app.view.status = Some((e, true));
            }
            return go_back(app, open.back);
        }
        Act::Pick(scheme) => *open = form(app, scheme, open.back),
        Act::Use => {
            choose(app, open.review.scheme);
            let said = chosen(open.review.scheme, &open.review);
            app.view.status = Some((said.clone(), false));
            open.done = Some(said);
            open.focus = true;
        }
    }
    app.view.dialog = Some(Dialog::ShortcutScheme(open));
}

fn body(ui: &mut Ui, t: &Tokens, form: &mut Form) -> Option<Act> {
    let mut act = None;
    title(ui, t, crate::i18n::tid("shortcuts.scheme", "Shortcut Scheme…").trim_end_matches('…'));
    if let Some(said) = &form.done {
        let r = ui.label(said);
        crate::status::announce(ui, &r, said);
        ui.label(RichText::new(tl!("Undo goes back to the scheme you had. The shortcuts you set yourself are as they were.")).color(t.text_muted));
        ui.add_space(4.0 * t.unit);
        actions(ui, |ui| {
            let done = primary(ui, t, tl!("Done"), true, false);
            if std::mem::take(&mut form.focus) {
                done.request_focus();
            }
            if done.clicked() {
                act = Some(Act::Close);
            }
            if secondary(ui, tl!("Undo"), true).clicked() {
                act = Some(Act::Undo);
            }
        });
        return act;
    }
    let about = tl!("The shortcuts TeXCraft starts from. Shortcuts you set yourself stay as they are, on top of any scheme.");
    ui.add(egui::Label::new(RichText::new(about).color(t.text_muted)).wrap());
    ui.add_space(2.0 * t.unit);
    let picked = form.review.scheme;
    for scheme in Scheme::ALL {
        let available = scheme.available(form.platform);
        let name = if scheme == form.current { tf!("{name} (in use)", name = scheme.label()) } else { scheme.label().to_owned() };
        let r = ui.add_enabled_ui(available, |ui| ui.radio(scheme == picked, name)).inner;
        let r = if available { r } else { r.on_disabled_hover_text(no_mac_keys()) };
        if r.clicked() && scheme != picked {
            act = Some(Act::Pick(scheme));
        }
    }
    if !Scheme::TexStudio.available(form.platform) {
        ui.add(egui::Label::new(RichText::new(no_mac_keys()).font(t.small()).color(t.text_muted)).wrap());
    }
    ui.add_space(2.0 * t.unit);
    let summary = summary(form);
    let r = ui.add(egui::Label::new(RichText::new(&summary).font(t.strong())).wrap());
    crate::status::announce(ui, &r, &summary);

    let review = &form.review;
    // A narrow window's sheet scrolls as a whole.
    if crate::sheet::narrow(ui.ctx(), t) {
        scheme_changes(ui, t, review);
    } else {
        let room = (ui.ctx().content_rect().height() - 440.0).clamp(120.0, 380.0);
        egui::ScrollArea::vertical()
            .id_salt("shortcut-scheme")
            .max_height(room)
            .auto_shrink([false, true])
            .show(ui, |ui| scheme_changes(ui, t, review));
    }
    ui.add_space(4.0 * t.unit);
    actions(ui, |ui| {
        if primary(ui, t, tl!("Use This Scheme"), picked != form.current, false).clicked() {
            act = Some(Act::Use);
        }
        if secondary(ui, tl!("Cancel"), true).clicked() {
            act = Some(Act::Close);
        }
    });
    act
}

fn summary(form: &Form) -> String {
    let r = &form.review;
    let covers = if r.scheme == Scheme::TexCraft {
        String::new()
    } else {
        tf!("Shortcuts for {n} of TeXCraft's {all} commands; the others keep TeXCraft's.", n = r.covered, all = r.commands)
    };
    if r.scheme == form.current {
        return if covers.is_empty() {
            tl!("This is the scheme in use.").to_owned()
        } else {
            format!("{} {covers}", tl!("This is the scheme in use."))
        };
    }
    let changes = tf!("{set} would change, {lost} would be lost.", set = r.changes.len(), lost = r.losses.len());
    if covers.is_empty() { changes } else { format!("{covers} {changes}") }
}

/// What the scheme changes and what it leaves, a list for each.
pub(crate) fn scheme_changes(ui: &mut Ui, t: &Tokens, review: &Review) {
    if !review.changes.is_empty() {
        heading(ui, t, tl!("Shortcuts to set"));
        for c in review.changes.iter().take(SHOWN) {
            ui.label(c.text());
        }
        more(ui, t, review.changes.len());
    }
    browser_note(ui, t, &review.browser);
    losses(ui, t, &review.losses);
    if !review.own.is_empty() {
        heading(ui, t, tl!("Your own shortcuts, which stay"));
        for o in review.own.iter().take(SHOWN) {
            let keys = if o.keys.is_empty() { tl!("no shortcut").to_owned() } else { o.keys.join(", ") };
            ui.label(format!("{}: {keys}", o.name));
        }
        more(ui, t, review.own.len());
    }
    if review.not_covered.is_empty() {
        return;
    }
    heading(ui, t, tl!("Not in this scheme"));
    for why in [Why::Yours, Why::Reach, Why::Sequence, Why::Keypad] {
        let rows: Vec<_> = review.not_covered.iter().filter(|n| n.why == why).collect();
        if rows.is_empty() {
            continue;
        }
        let name = tf!("{reason} ({n})", reason = why.text(), n = rows.len());
        egui::CollapsingHeader::new(name).id_salt(("scheme-not-covered", why.name())).show(ui, |ui| {
            for n in rows {
                ui.add(egui::Label::new(RichText::new(format!("{}: {}", n.name, n.keys)).font(t.small())).wrap());
            }
        });
    }
}

/// In the browser, which of the shortcuts set it may keep for its own windows and tabs.
pub(crate) fn browser_note(ui: &mut Ui, t: &Tokens, keys: &[String]) {
    if cfg!(target_arch = "wasm32") && !keys.is_empty() {
        let text = tf!("Your browser may keep {keys} for its own tabs and windows: they work in the desktop app.", keys = keys.join(", "));
        ui.add(egui::Label::new(RichText::new(text).color(t.text_muted)).wrap());
    }
}
