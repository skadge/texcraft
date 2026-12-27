# Control protocol

> **Last updated:** 2026-11-22 · **Change:** `ui.screenshot`

Agents, scripts and tests drive a running TeXCraft window through a loopback connection. It reaches the same commands the menus run (AGENTS.md rule 14). For agents without a window, `texcraft-cli mcp` offers the same commands over MCP, confined to its automation roots. One thing no command does: letting a project's documents run programs (#195). `view.allow_programs` opens the question, `project.programs` reads the answer and takes it back, and only the person at the window gives it.

## Starting it

The channel is off unless the launch asks for it:

```sh
texcraft --control            # the first free port from 7841
texcraft --control 9000       # exactly this port
TEXCRAFT_CONTROL_PORT=9000 texcraft
```

It listens on 127.0.0.1 only. The transport is craft-control's: one JSON object per line in each direction, lines up to 4 MiB.

## The token

Each launch makes a random token (64 hex digits), or takes `TEXCRAFT_CONTROL_TOKEN`. It is written to `<data folder>/TeXCraft/control/<port>.token`, readable by the user only; `current.port` names the port of the last window started. On Linux the data folder is `~/.local/share`. The files are removed when the window closes normally.

The first line of a connection carries the token:

```json
{"token": "3f9c…"}
```

It is answered with `{"ok": true, "result": {"app": "TeXCraft", "version": "…", "protocol": "docs/control-protocol.md"}}`. A connection without the right token is refused and closed.

## Requests

```json
{"id": 1, "method": "engine.execute", "params": {"command": "build.compile", "params": {"wait": true}}}
```

Each reply carries the request's `id` and either `"ok": true` with a `result`, or `"ok": false` with an `error` in words.

| Method | Parameters | Result |
|---|---|---|
| `engine.commands` | none | Every command: `id`, `label`, `menu`, `shortcut`, `params` (a JSON schema, for engine commands), `enabled` and `disabledReason`. Interface commands (view, edit, help) are marked `"interface": true`. |
| `engine.execute` | `command`, optional `params` | Runs an engine command, or an interface command as its menu entry runs it. The result is the command's own. A disabled command answers with its reason as the error. |
| `document.inspect` | none | The project: folder, main document, files, open files, the shown file, unsaved changes, revision, and `build` with the last build's result and diagnostics. |
| `document.revision` | none | `document` (the project's folder, or `untitled`) and its `revision`, which grows with every change. |
| `ui.screenshot` | optional `path`, `window` | The window's next frame as a PNG (with `window` `slides`, that of a presentation's slides on their own screen): written to `path` (the result gives the path and the size), or returned inline as base64 in `data` with its `mime`, `width` and `height`. |
| `ui.inspect` | none | What the window shows: `layout`, `side`, `log`, `focus_mode`, `hide_commands` (the formatted view shows the commands it does not know as the text of their arguments; `view.hide_commands` switches it), `text_width` (how wide the formatted view's text is: `narrow`, `automatic`, `wide` or `full`, chosen by `view.text_width.<name>`), `pdf_window`, the open `dialog`, `theme`, the source's `syntax_colors`, with their `scheme`, in the `light` and the `dark` theme (by kind, `command`, `environment`, `math`, `group`, `special`, `comment` or `bracket_span`: the `color`, its `contrast`, `low_contrast` when that is under 4.5, and whether the user `changed` it; `view.syntax_color {kind, color: "#rrggbb", theme?}` and `view.syntax_color.reset {kind?, theme?}` change them), the caret's `cursor`, the `status` line, the `preview` page, page count, zoom, scroll, `columns` (pages across), the `page_layout` (`single`, `facing`, `facing_even_right` or `overview`, chosen by `view.pages.<name>`) and whether `thumbnails` are on, the `presentation` running, or null (its `page` of `pages`, those of the speaker's notes not counted, and the `pdf_page` that is; its `place`, whether the `presenter_view` shows, `elapsed_seconds`, `paused`, the `screens` with which has the `slides` and which the `presenter`, `misplaced` when the slides are seen to be on another screen, and the `notice` shown; `view.present.swap_screens {slides?}`, `view.present.pause_timer {on?}` and `view.present.reset_timer` act on it, `view.presenter_view {on?}` turns the view on or off; the slide's `videos`, each with its number `video`, `name`, `state` (`not_played`, `opening`, `playing`, `paused`, `ended` or `failed`), `problem`, `position` and `length` in seconds, `sound` (`none`, `on`, `muted`, or why there is none), how many pictures were `dropped` to stay in time, and whether it `repeats`; `view.present.video_play {on?, video?}`, `view.present.video_seek {seconds or by, video?}` and `view.present.video_mute {on?}` act on them, on all of the slide's without `video`; the speaker's `notes` in the presenter view, with their `state` (`none`, `preparing`, `ready` or `failed`), `problem`, the slide's as `text`, and `scale`, for `view.present.notes_larger`, `view.present.notes_smaller` and `view.present.notes_scroll {by}` in lines; the `overview`, null or the `slide` chosen in it, for `view.present.overview {on?}`, and `view.present.go_to {slide or page}`; the `tools`: the `tool` in hand (`pointer`, `marker` or null), where the `pointer` is, the marker's `color` and `width`, and the slide's `drawings`. `view.present.pointer {on?, x?, y?}`, `view.present.marker {on?, color?, width?}`, `view.present.draw {points, color?, width?}`, `view.present.undo_drawing` and `view.present.clear_drawing` act on them; places are pairs from 0 to 1, across and down the slide, colours `red`, `blue`, `green` or `yellow`, widths `thin` or `thick`), whether it is `building`, and the editor toolbars' buttons in order, `toolbar.source` and `toolbar.formatted` (command ids, `separator`, and the menus `toolbar.heading`, `toolbar.paragraph_style`, `toolbar.formula` and `toolbar.references`; `view.toolbar.set {view, items}` and `view.toolbar.reset {view?}` change them). |

craft-control's own methods (`control.capabilities`, `control.running`, `control.cancel`) work as craft-control documents them.

## Not yet

Synthetic input (`ui.key`, `ui.click`) and the web page's `window.texcraft` API are planned (docs/ROADMAP.md). Until then, `ui.inspect` and `ui.screenshot` are the ways to check the window's state.
