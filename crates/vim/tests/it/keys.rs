//! Keystroke tables: text before (`|` marks the caret), the keys, and the text after. Written from
//! Vim's documentation of each command (`:help`), not from its code.

use texcraft_buffer::{Buffer, Selection};
use texcraft_vim::{Ctx, Effect, Key, Mode, Outcome, Vim};

/// `<Esc>`, `<CR>`, `<BS>`, `<Del>`, `<Tab>`, `<C-x>`; any other character is typed.
fn parse_keys(s: &str) -> Vec<Key> {
    let mut keys = Vec::new();
    let mut rest = s;
    while let Some(c) = rest.chars().next() {
        if c == '<'
            && let Some(end) = rest.find('>')
        {
            let name = &rest[1..end];
            let key = match name {
                "Esc" => Some(Key::Esc),
                "CR" => Some(Key::Enter),
                "BS" => Some(Key::Backspace),
                "Del" => Some(Key::Delete),
                "Tab" => Some(Key::Tab),
                "Left" => Some(Key::Left),
                "Up" => Some(Key::Up),
                "Down" => Some(Key::Down),
                "C-Left" => Some(Key::CtrlLeft),
                "C-Right" => Some(Key::CtrlRight),
                "S-Left" => Some(Key::ShiftLeft),
                "S-Right" => Some(Key::ShiftRight),
                "Undo" => Some(Key::Undo),
                "Redo" => Some(Key::Redo),
                _ => name.strip_prefix("C-").and_then(|c| c.chars().next()).map(Key::Ctrl),
            };
            if let Some(key) = key {
                keys.push(key);
                rest = &rest[end + 1..];
                continue;
            }
        }
        keys.push(Key::Char(c));
        rest = &rest[c.len_utf8()..];
    }
    keys
}

struct Run {
    text: String,
    mode: Mode,
    effects: Vec<Effect>,
    handled: Vec<bool>,
}

fn run(before: &str, keys: &str) -> Run {
    let caret = before.chars().position(|c| c == '|').unwrap_or(0);
    let mut buffer = Buffer::new(&before.replacen('|', "", 1));
    let mut selection = Selection::point(caret);
    let mut vim = Vim::new();
    let mut effects = Vec::new();
    let mut handled = Vec::new();
    for (i, key) in parse_keys(keys).into_iter().enumerate() {
        let mut ctx = Ctx {
            buffer: &mut buffer,
            selection: &mut selection,
            now: i as f64 * 0.1,
            view_top: 0,
            view_rows: 20,
            clipboard: None,
            indent: "  ",
            reflow: None,
        };
        let Outcome { handled: h, effects: e } = vim.key(key, &mut ctx);
        handled.push(h);
        effects.extend(e);
    }
    let mut text = buffer.text();
    let at = buffer.char_to_byte(vim.cursor());
    text.insert(at, '|');
    Run { text, mode: vim.mode(), effects, handled }
}

#[test]
fn the_keystroke_table() {
    let table: &[(&str, &str, &str)] = &[
        // Operators with motions.
        ("|hello world", "dw", "|world"),
        ("hello |world", "dw", "hello| "),
        ("|one two three", "2dw", "|three"),
        ("|one two three", "d2w", "|three"),
        ("|one two", "cwONE<Esc>", "ON|E two"),
        ("fo|o bar", "cwx<Esc>", "fo|x bar"),
        ("|abc", "dtc", "|c"),
        ("ab|cd", "D", "a|b"),
        ("|a\nb\nc", "dj", "|c"),
        ("a\n|b\nc\nd", "dG", "|a"),
        ("|a\nb\n\nc", "d}", "|\nc"),
        ("|foo bar", "gUiw", "|FOO bar"),
        ("|Foo", "g~~", "|fOO"),
        ("  |foo", "ccbar<Esc>", "  ba|r"),
        // Lines.
        ("|line1\nline2\nline3", "dd", "|line2\nline3"),
        ("line1\n|line2\nline3", "ddp", "line1\nline3\n|line2"),
        ("|a\nb\nc", "yyjp", "a\nb\n|a\nc"),
        ("|one\ntwo", "\"ayyj\"ap", "one\ntwo\n|one"),
        ("|a\nb\nc", "2>>", "  |a\n  b\nc"),
        // Simple commands.
        ("|hello", "x", "|ello"),
        ("|hello", "3x", "|lo"),
        ("hel|lo", "X", "he|lo"),
        ("|ab", "xp", "b|a"),
        ("|abc", "~~~", "AB|C"),
        ("|abc", "rx", "|xbc"),
        ("|a\n  b", "J", "a| b"),
        ("x |9 y", "<C-a>", "x 1|0 y"),
        ("x |5 y", "3<C-x>", "x |2 y"),
        // Motions.
        ("|a.b c", "<C-Right>", "a.b |c"),
        ("a.b |c", "<C-Left>", "|a.b c"),
        ("|a.b c", "<S-Right>", "a|.b c"),
        ("a.b c|d", "d<C-Left>", "a.b |d"),
        ("|\\section{Intro} text", "i<C-Right><C-Right>x<Esc>", "\\section|x{Intro} text"),
        ("one two|", "A<C-Left>x<Esc>", "one |xtwo"),
        ("|(a [b] c)", "%", "(a [b] c|)"),
        ("|a\nb\n\nc", "}", "a\nb\n|\nc"),
        ("|a\n\nb", "w", "a\n|\nb"),
        ("|foo.bar baz", "e", "fo|o.bar baz"),
        ("foo.bar |baz", "B", "|foo.bar baz"),
        ("foo bar|", "ge", "fo|o bar"),
        ("|a,b,c", "f,;", "a,b|,c"),
        ("|a,b,c", "t,;", "a,|b,c"),
        ("|abc\nde", "$j", "abc\nd|e"),
        ("|a\nb\nc", "2G", "a\n|b\nc"),
        ("|a\nb\nc", "majj'a", "|a\nb\nc"),
        // Text objects.
        ("a|bc def", "ciwX<Esc>", "|X def"),
        ("one t|wo three", "daw", "one |three"),
        ("|foo(bar, baz)", "f(di(", "foo(|)"),
        ("x = {a, {|b}, c}", "di{", "x = {a, {|}, c}"),
        ("x = {a, {|b}, c}", "2di{", "x = {|}"),
        ("say \"hel|lo there\" now", "ci\"bye<Esc>", "say \"by|e\" now"),
        ("|a\nb\n\nc", "dip", "|\nc"),
        // LaTeX's text objects.
        ("\\begin{itemize}\n  \\item |a\n\\end{itemize}", "die", "\\begin{itemize}\n|\\end{itemize}"),
        ("x\n\\begin{a}\n|y\n\\end{a}", "dae", "x\n|"),
        ("where $|x+1$ ok", "ci$y<Esc>", "where $|y$ ok"),
        ("\\textbf{b|old} x", "dac", "| x"),
        ("\\frac{|a}{b}", "cicz<Esc>", "\\frac{|z}{b}"),
        // Insert mode.
        ("|abc", "ix<Esc>", "|xabc"),
        ("|abc", "3ix<Esc>", "xx|xabc"),
        ("|abc", "Ax<Esc>", "abc|x"),
        ("|abc", "ox<Esc>", "abc\n|x"),
        ("  |abc", "ox<Esc>", "  abc\n  |x"),
        ("|abc", "Ox<Esc>", "|x\nabc"),
        ("|foo bar", "A<C-w><Esc>", "foo| "),
        ("|abc", "Rxy<Esc>", "x|yc"),
        ("|abc", "Rxy<BS><Esc>", "|xbc"),
        // Undo, redo and repeat.
        ("|abc", "xu", "|abc"),
        ("|abc", "xxu", "|bc"),
        ("|abc", "xu<C-r>", "|bc"),
        ("|abc", "ixyz<Esc>u", "|abc"),
        ("|a b c d", "dw..", "|d"),
        ("|x\nx\nx", "Ay<Esc>j.", "xy\nx|y\nx"),
        ("|abcdef", "x3.", "|ef"),
        // Visual modes.
        ("|hello world", "vlld", "|lo world"),
        ("|a\nb\nc", "Vjd", "|c"),
        ("|one\ntwo", "Vj>", "  |one\n  two"),
        ("|foo bar", "yiwwviwp", "foo |foo"),
        ("|abc", "vlU", "|ABc"),
        // Search.
        ("|foo bar foo", "/foo<CR>", "foo bar |foo"),
        ("|foo bar foo", "/foo<CR>n", "|foo bar foo"),
        ("|foo bar foo", "*", "foo bar |foo"),
        ("|a(b) a(c)", "/a\\(.\\)<CR>", "a(b) |a(c)"),
        // The command line.
        ("|a a\na", ":s/a/b/<CR>", "|b a\na"),
        ("|a a\na", ":%s/a/b/g<CR>", "b b\n|b"),
        ("|x1 x2", ":s/x\\(\\d\\)/<\\1>/g<CR>", "|<1> <2>"),
        ("|a\nb\nc", ":2<CR>", "a\n|b\nc"),
        ("|a\nb\nc", ":2,3d<CR>", "|a"),
        ("|a\nb", ":%norm Ax<CR>", "ax\nb|x"),
        // Macros.
        ("|1\n2\n3", "qaA.<Esc>jq2@a", "1.\n2.\n3|."),
    ];
    let mut failures = Vec::new();
    for (before, keys, after) in table {
        let got = run(before, keys).text;
        if got != *after {
            failures.push(format!("{before:?} + {keys:?}: expected {after:?}, got {got:?}"));
        }
    }
    assert!(failures.is_empty(), "{} of {} failed:\n{}", failures.len(), table.len(), failures.join("\n"));
}

#[test]
fn u_undoes_one_change_at_a_time() {
    let table: &[(&str, &str, &str)] = &[
        // Each insert, from entering Insert mode to leaving it, is one change.
        ("|", "iabc<Esc>idef<Esc>u", "abc"),
        ("|", "oabc<Esc>odef<Esc>u", "\nabc"),
        // A caret moved in Insert mode starts a new change (`:help i_<Left>`).
        ("|", "iabc<Left>def<Esc>u", "abc"),
        // Typing after an undo inside an insert does not join the change before it.
        ("|", "iab<Esc>icd<C-o>uef<Esc>u", "ab"),
        // An Ex command is one change, however many lines it edits.
        ("|a\nb", "x:%norm Ax<CR>u", "\nb"),
    ];
    let mut failures = Vec::new();
    for (before, keys, after) in table {
        let got = run(before, keys).text.replacen('|', "", 1);
        if got != *after {
            failures.push(format!("{before:?} + {keys:?}: expected {after:?}, got {got:?}"));
        }
    }
    assert!(failures.is_empty(), "{} of {} failed:\n{}", failures.len(), table.len(), failures.join("\n"));
}

#[test]
fn a_search_moves_the_caret_as_it_is_typed() {
    let table: &[(&str, &str, &str)] = &[
        // The caret goes to the first match after it with each key, before Enter.
        ("|foo bar baz", "/ba", "foo |bar baz"),
        ("|foo bar baz", "/baz", "foo bar |baz"),
        // Backspace goes back to the shorter pattern's match.
        ("|foo bar baz", "/baz<BS><BS>", "foo |bar baz"),
        // Escape goes back to where the search started; Enter keeps the match.
        ("|foo bar baz", "/baz<Esc>", "|foo bar baz"),
        ("|foo bar baz", "/ba<CR>", "foo |bar baz"),
        // Not found yet: the caret stays.
        ("|foo bar", "/x", "|foo bar"),
        // `?` searches backwards from the caret.
        ("foo bar fo|o", "?fo", "foo bar |foo"),
        ("foo bar fo|o", "?ba", "foo |bar foo"),
        ("foo bar fo|o", "?ba<Esc>", "foo bar fo|o"),
    ];
    let mut failures = Vec::new();
    for (before, keys, after) in table {
        let got = run(before, keys).text;
        if got != *after {
            failures.push(format!("{before:?} + {keys:?}: expected {after:?}, got {got:?}"));
        }
    }
    assert!(failures.is_empty(), "{} of {} failed:\n{}", failures.len(), table.len(), failures.join("\n"));
}

#[test]
fn a_search_being_typed_shows_its_matches() {
    let mut buffer = Buffer::new("foo bar baz");
    let mut selection = Selection::point(0);
    let mut vim = Vim::new();
    type_keys(&mut vim, &mut buffer, &mut selection, "/ba");
    assert!(vim.highlighted().is_some_and(|re| re.is_match("bar")), "the matches are not shown while the search is typed");
    type_keys(&mut vim, &mut buffer, &mut selection, "<Esc>");
    assert!(vim.highlighted().is_none(), "the matches stayed after Escape");
}

/// #216: smart case by default. A pattern in lower case matches any case; a capital letter in its
/// text keeps the case; an escape's letter (`\S`) is not a capital. `*` uses ignorecase but not
/// smartcase, as Vim's does.
#[test]
fn a_search_in_lower_case_matches_any_case_and_a_capital_keeps_it() {
    let table: &[(&str, &str, &str)] = &[
        ("|x Foo foo", "/foo<CR>", "x |Foo foo"),
        ("|x foo Foo", "/Foo<CR>", "x foo |Foo"),
        ("|x foo Foo", "?Foo<CR>", "x foo |Foo"),
        ("|x AB ab", "/a\\S<CR>", "x |AB ab"),
        ("|x b B", "/[B]<CR>", "x b |B"),
        ("|x Foo foo", "/\\Cfoo<CR>", "x Foo |foo"),
        ("|x Foo foo", ":set noic<CR>/foo<CR>", "x Foo |foo"),
        ("|Foo foo", ":s/foo/x/g<CR>", "|x x"),
        ("|Foo foo", ":s/Foo/x/g<CR>", "|x foo"),
        ("|Foo x foo", "*", "Foo x |foo"),
    ];
    let mut failures = Vec::new();
    for (before, keys, after) in table {
        let got = run(before, keys).text;
        if got != *after {
            failures.push(format!("{before:?} + {keys:?}: expected {after:?}, got {got:?}"));
        }
    }
    assert!(failures.is_empty(), "{} of {} failed:\n{}", failures.len(), table.len(), failures.join("\n"));
}

/// #214: Up and Down on the command line go through the commands entered before, keeping those that
/// start with what was typed before the first Up; Down past the newest gives back what was typed.
#[test]
fn up_and_down_go_through_the_command_lines_history_filtered_by_what_was_typed() {
    let mut buffer = Buffer::new("one two");
    let mut selection = Selection::point(0);
    let mut vim = Vim::new();
    let mut keys = |keys: &str| {
        type_keys(&mut vim, &mut buffer, &mut selection, keys);
        vim.command_line()
    };
    keys(":set ic<CR>:s/one/1/<CR>:set noic<CR>");
    let line = |s: &str| Some(s.to_owned());
    assert_eq!(keys(":<Up>"), line(":set noic"), "Up did not recall the last command");
    assert_eq!(keys("<Up>"), line(":s/one/1/"));
    assert_eq!(keys("<Up>"), line(":set ic"));
    assert_eq!(keys("<Up>"), line(":set ic"), "Up went past the oldest command");
    assert_eq!(keys("<Down><Down>"), line(":set noic"));
    assert_eq!(keys("<Down>"), line(":"), "Down past the newest did not give back what was typed");
    // Only the commands that start with what was typed.
    assert_eq!(keys("<Esc>:se<Up>"), line(":set noic"));
    assert_eq!(keys("<Up>"), line(":set ic"), "a command not starting with the typed text was recalled");
    assert_eq!(keys("<Down><Down>"), line(":se"));
    // A command recalled and entered again is the newest.
    assert_eq!(keys("<Esc>:<Up><Up><Up><CR>:<Up>"), line(":set ic"));
    // Searches have their own history.
    assert_eq!(keys("<Esc>/<Up>"), line("/"), "a search recalled an Ex command");
}

/// #214: the searches' history, shared by `/` and `?` and kept when another file is shown; a search
/// recalled moves the caret to its match, as typing it would.
#[test]
fn a_search_recalled_with_up_moves_the_caret_to_its_match() {
    let mut buffer = Buffer::new("foo bar baz");
    let mut selection = Selection::point(0);
    let mut vim = Vim::new();
    type_keys(&mut vim, &mut buffer, &mut selection, "/bar<CR>/baz<CR>0");
    let mut keys = |keys: &str| {
        type_keys(&mut vim, &mut buffer, &mut selection, keys);
        (vim.command_line(), vim.cursor())
    };
    let at = |line: &str, cursor: usize| (Some(line.to_owned()), cursor);
    assert_eq!(keys("/<Up>"), at("/baz", 8));
    assert_eq!(keys("<Up>"), at("/bar", 4), "the caret did not follow the search recalled");
    assert_eq!(keys("<Down><Down>"), at("/", 0), "the caret did not go back with what was typed");
    assert_eq!(keys("<Esc>?b<Up>"), at("?baz", 8), "? does not share /'s history");
    assert_eq!(keys("<Esc>:<Up>"), at(":", 0), "an Ex command recalled a search");
    keys("<Esc>");
    vim.switch_buffer();
    type_keys(&mut vim, &mut buffer, &mut selection, "/<Up>");
    assert_eq!((vim.command_line(), vim.cursor()), at("/baz", 8), "the history was lost with another file shown");
}

/// The window's Undo and Redo (Ctrl+Z, Ctrl+Shift+Z) take back or redo one change in every mode,
/// and leave Insert mode as it is.
#[test]
fn the_windows_undo_and_redo_work_in_every_mode() {
    let table: &[(&str, &str, &str, Mode)] = &[
        // Normal mode: `u` and Ctrl-R.
        ("|", "iabc<Esc>idef<Esc><Undo>", "abc", Mode::Normal),
        ("|", "iabc<Esc>u<Redo>", "abc", Mode::Normal),
        // Visual mode ends, then the change is undone (its own `u` lowercases).
        ("|abc", "xvl<Undo>", "abc", Mode::Normal),
        // Insert mode: what this insert typed so far, then the change before it.
        ("|", "iabc<Esc>Adef<Undo>", "abc", Mode::Insert),
        ("|", "iabc<Esc>Adef<Undo><Undo>", "", Mode::Insert),
        ("|", "iabc<Esc>Adef<Undo><Redo>", "abcdef", Mode::Insert),
        // What is typed after it is a change of its own, which `u` takes back alone.
        ("|", "iabc<Esc>Adef<Undo>gh<Esc>u", "abc", Mode::Normal),
        // On the command line, nothing.
        ("|", "iabc<Esc>:<Undo><Esc>", "abc", Mode::Normal),
    ];
    let mut failures = Vec::new();
    for (before, keys, after, mode) in table {
        let r = run(before, keys);
        let got = r.text.replacen('|', "", 1);
        if got != *after || r.mode != *mode {
            failures.push(format!("{before:?} + {keys:?}: expected {after:?} in {mode:?}, got {got:?} in {:?}", r.mode));
        }
    }
    assert!(failures.is_empty(), "{} of {} failed:\n{}", failures.len(), table.len(), failures.join("\n"));
}

#[test]
fn modes_change_with_their_keys() {
    assert_eq!(run("|abc", "i").mode, Mode::Insert);
    assert_eq!(run("|abc", "i<Esc>").mode, Mode::Normal);
    assert_eq!(run("|abc", "v").mode, Mode::Visual);
    assert_eq!(run("|abc", "V").mode, Mode::VisualLine);
    assert_eq!(run("|abc", "vv").mode, Mode::Normal);
    assert_eq!(run("|abc", "R").mode, Mode::Replace);
    assert_eq!(run("|abc", "i<C-o>").mode, Mode::Normal);
    assert_eq!(run("|abc", "i<C-o>l").mode, Mode::Insert, "Ctrl-O runs one command and goes back to Insert");
}

#[test]
fn window_shortcuts_are_left_to_the_window_and_unsupported_commands_say_so() {
    let r = run("|abc", "<C-s>");
    assert_eq!(r.handled, [false], "Ctrl+S was kept from the window's Save");
    let r = run("|abc", "<C-v>");
    assert!(r.effects.iter().any(|e| matches!(e, Effect::Error(_))), "Visual block mode was not reported as unsupported");
    // Ctrl-W starts a window command: it says it is not supported, and the key after it is its
    // own, not a motion.
    let r = run("|abc def", "<C-w>w");
    assert!(r.effects.iter().any(|e| matches!(e, Effect::Error(_))), "window commands were not reported as unsupported");
    assert_eq!(r.text, "|abc def");
    let r = run("|abc", "==");
    assert!(r.effects.iter().any(|e| matches!(e, Effect::Error(_))));
    assert_eq!(r.text, "|abc");
}

#[test]
fn file_commands_become_effects() {
    assert_eq!(run("|a", ":w<CR>").effects, [Effect::Save]);
    assert_eq!(run("|a", ":wq<CR>").effects, [Effect::Save, Effect::Close { force: false }]);
    assert_eq!(run("|a", ":q!<CR>").effects, [Effect::Close { force: true }]);
    assert_eq!(run("|a", ":e intro.tex<CR>").effects, [Effect::Open("intro.tex".to_owned())]);
    assert_eq!(run("|abc", "\"+yiw").effects, [Effect::Copy("abc".to_owned())]);
}

/// Keys typed into `vim` over `buffer` and `selection`.
fn type_keys(vim: &mut Vim, buffer: &mut Buffer, selection: &mut Selection, keys: &str) {
    for key in parse_keys(keys) {
        let mut ctx = Ctx {
            buffer: &mut *buffer,
            selection: &mut *selection,
            now: 0.0,
            view_top: 0,
            view_rows: 20,
            clipboard: None,
            indent: "  ",
            reflow: None,
        };
        vim.key(key, &mut ctx);
    }
}

#[test]
fn a_command_on_visual_modes_selection_leaves_visual_mode_and_gv_selects_it_again() {
    let mut buffer = Buffer::new("one two three");
    let mut selection = Selection::point(0);
    let mut vim = Vim::new();
    type_keys(&mut vim, &mut buffer, &mut selection, "wve");
    let selected = selection.primary();
    assert!(!selected.is_empty());
    let mut ctx =
        Ctx { buffer: &mut buffer, selection: &mut selection, now: 0.0, view_top: 0, view_rows: 20, clipboard: None, indent: "  ", reflow: None };
    vim.end_visual(&mut ctx);
    assert_eq!(vim.mode(), Mode::Normal);
    assert!(selection.primary().is_empty(), "the selection stayed after Visual mode ended");
    assert_eq!(vim.cursor(), selected.start(), "the caret is not at the selection's start");
    type_keys(&mut vim, &mut buffer, &mut selection, "gv");
    assert_eq!(selection.primary(), selected, "gv did not select the passage again");
}

#[test]
fn a_selection_made_in_insert_mode_is_visual_modes() {
    let mut buffer = Buffer::new("one two three");
    let mut selection = Selection::point(0);
    let mut vim = Vim::new();
    type_keys(&mut vim, &mut buffer, &mut selection, "iX");
    // A drag over "two".
    selection = Selection::single(5, 8);
    let mut ctx =
        Ctx { buffer: &mut buffer, selection: &mut selection, now: 0.0, view_top: 0, view_rows: 20, clipboard: None, indent: "  ", reflow: None };
    vim.sync(&mut ctx);
    assert_eq!(vim.mode(), Mode::Visual);
    assert_eq!((selection.primary().start(), selection.primary().end()), (5, 8), "the drag's selection was lost");
    type_keys(&mut vim, &mut buffer, &mut selection, "d");
    assert_eq!(buffer.text(), "Xone  three", "d did not delete the selection");
}

/// A reflow for the tests: the lines' words joined, then broken before a line would pass 8
/// characters.
fn wrap8(text: &str, first: usize, last: usize) -> Option<String> {
    let lines: Vec<&str> = text.split('\n').collect();
    let old = lines.get(first..=last)?.join("\n");
    let mut out: Vec<String> = Vec::new();
    for w in lines[first..=last].iter().flat_map(|l| l.split_whitespace()) {
        match out.last_mut() {
            Some(l) if l.len() + 1 + w.len() <= 8 => {
                l.push(' ');
                l.push_str(w);
            }
            _ => out.push(w.to_owned()),
        }
    }
    let new = out.join("\n");
    (new != old).then_some(new)
}

/// [`run`], with `gq` and `gw` reflowing as [`wrap8`] does.
fn run_reflowing(before: &str, keys: &str) -> String {
    let caret = before.chars().position(|c| c == '|').unwrap_or(0);
    let mut buffer = Buffer::new(&before.replacen('|', "", 1));
    let mut selection = Selection::point(caret);
    let mut vim = Vim::new();
    for (i, key) in parse_keys(keys).into_iter().enumerate() {
        let mut ctx = Ctx {
            buffer: &mut buffer,
            selection: &mut selection,
            now: i as f64 * 0.1,
            view_top: 0,
            view_rows: 20,
            clipboard: None,
            indent: "  ",
            reflow: Some(&wrap8),
        };
        vim.key(key, &mut ctx);
    }
    let mut text = buffer.text();
    text.insert(buffer.char_to_byte(vim.cursor()), '|');
    text
}

/// #123: `gq{motion}` reflows the lines the motion covers and leaves the caret on the last one;
/// `gw` leaves it where it was; doubled, a count, Visual mode and `.` too.
#[test]
fn gq_and_gw_reflow_lines() {
    let table: &[(&str, &str, &str)] = &[
        ("|aa bb\ncc dd\n\nee", "gqip", "aa bb cc\n|dd\n\nee"),
        ("|aa bb\ncc dd\n\nee", "gqj", "aa bb cc\n|dd\n\nee"),
        ("|aa bb cc dd", "gqq", "aa bb cc\n|dd"),
        ("|aa bb cc dd", "gqgq", "aa bb cc\n|dd"),
        ("|aa\nbb\ncc", "2gqq", "|aa bb\ncc"),
        ("aa |bb\ncc", "gwj", "aa |bb cc"),
        ("aa |bb\ncc", "gww", "aa |bb\ncc"),
        ("|aa\nbb\ncc", "Vjgq", "|aa bb\ncc"),
        ("|a b\nc\n\nd e\nf", "gqipjj.", "a b c\n\n|d e f"),
    ];
    for (before, keys, after) in table {
        assert_eq!(run_reflowing(before, keys), *after, "{before:?} + {keys}");
    }
}

#[test]
fn gq_without_a_reflow_says_so() {
    let r = run("|aa\nbb", "gqj");
    assert_eq!(r.text, "|aa\nbb");
    assert!(r.effects.iter().any(|e| matches!(e, Effect::Error(_))), "{:?}", r.effects);
}
