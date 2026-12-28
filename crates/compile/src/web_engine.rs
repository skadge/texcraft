//! The engine's side of the browser build, in a Web Worker: retex's WebAssembly module (built by
//! `cargo xtask retex-wasm`, served beside the app) over `texcraft-wasi`'s in-memory files.
//!
//! The site has no TeX tree: retex makes its own under `/cache/texlive/<year>/` from the TeX Live
//! packages a document needs, as retex's own browser page does. The module asks for a package by
//! opening a file of its repository, a directory the worker serves
//! (`RETEX_REPOSITORY=/tlnet/<snapshot>`): such an open stops the run, the worker fetches the file
//! from the package server ([`crate::packages`]) and starts the run again. The year is the one the
//! module makes its tree for (its `--version`, [`packages::module_year`]), and the snapshot that of
//! the database retex keeps (`tlpdb/repository`), else the server's newest (`<year>/current`). Once a
//! visit the kept one is brought to the server's newest ([`Engine::refresh_packages`]).
//!
//! What retex installed (its tree) and made (its format and indexes: the rest of `/cache`) is kept
//! in the browser's Cache Storage, with the files' modification times, so a later visit neither
//! downloads nor makes them again ([`Kept`]): the tree in a cache of its own per TeX Live year,
//! `retex-texlive-<year>` (as retex's page names it), which a new version of TeXCraft keeps; the
//! rest with the module that made it.
//!
//! The messages, both ways, are plain objects: see [`crate::web`].
//!
//! Updates (W10): the build names the worker's files and retex's module after their contents
//! (`cargo xtask version-worker`): the worker finds that name in its own loader's
//! (`engine-worker-H_loader.js`) and fetches `retex-H.wasm` ([`retex_url`]).

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use crate::packages::{self, Answer, Downloads, PackageServer, Plan, Reply};
use crate::prefetch::Reported;
use crate::warm_up::Stage;
use js_sys::{Array, Object, Reflect, Uint8Array, WebAssembly};
use texcraft_wasi::web::{Ended, Image, Instance};
use texcraft_wasi::{FileSystem, Missing, Platform, Wasi};
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;
use web_sys::{AbortSignal, Cache, DedicatedWorkerGlobalScope, MessageEvent, Request, RequestInit, Response, ResponseInit};

/// The environment retex runs in: no TeX Live installed, its own tree and its caches (the format)
/// under `/cache` (as retex's own page sets it). `RETEX_TL` is added: the year the worker
/// downloads packages for.
const ENV: [(&str, &str); 2] = [("HOME", "/home"), ("RETEX_CACHE", "/cache")];

/// Where the project's files are in the module's file system.
const PROJECT: &str = "/project";

/// The id of the warm-up's messages ([`Engine::warm_up`]): no build's (they count up from 1) nor
/// an export's (down from -1).
const WARM_UP: f64 = f64::MIN;
/// Where the warm-up's run starts: a folder of its own, removed after it.
const WARM_UP_DIR: &str = "/warm-up";
/// The warm-up's temporary folder (`TMPDIR`), removed after it.
const WARM_UP_TMP: &str = "/warm-up/tmp";

/// The exit status of a resumed run whose snapshot no longer fits the files (`snapshot_wasm.rs`).
const STALE: u32 = 75;
/// The exit status of a resumed pass that calls for another.
const RERUN: u32 = 76;
/// How many times a run may stop to fetch a file before the build gives up.
const MAX_FETCH_STOPS: u32 = 2000;
/// How long the package server may take to say its newest snapshot, in milliseconds.
const SNAPSHOT_TIMEOUT_MS: u32 = 15_000;
/// How long it may take to say so when retex has a package database already: the build waits.
const REFRESH_TIMEOUT_MS: u32 = 5_000;
/// How long it may take for a file of its repository (an archive is up to tens of MB).
const PACKAGE_TIMEOUT_MS: u32 = 120_000;
/// How many times `retex packages update` may stop for a file (its three come together).
const MAX_UPDATE_STOPS: u32 = 5;
/// The source of a repository file the run stopped for: this, then its path.
const REPOSITORY_SOURCE: &str = "tlnet:";
/// How many files are read from or written to the browser's cache at once.
const KEEP_BATCH: usize = 64;
/// The file of retex's tree that lists its packages: kept last, so that a save cut short (the
/// page closed) leaves packages retex downloads again, not packages it takes for installed
/// without their files.
const INSTALLED: &str = "/installed.tsv";

fn scope() -> DedicatedWorkerGlobalScope {
    js_sys::global().unchecked_into()
}

/// The URL of retex's module: `retex-H.wasm` when the worker was started by a loader named after
/// the engine's contents (`engine-worker-H_loader.js`, see `xtask/src/web_version.rs`), so that
/// a new worker never runs an old module from the browser's cache; `retex.wasm` otherwise (a
/// build without that step).
fn retex_url() -> String {
    let path = scope().location().pathname();
    let name = path.rsplit('/').next().unwrap_or_default();
    match name.strip_prefix("engine-worker-").and_then(|n| n.strip_suffix("_loader.js")) {
        Some(h) if !h.is_empty() && h.chars().all(|c| c.is_ascii_alphanumeric()) => format!("retex-{h}.wasm"),
        _ => "retex.wasm".to_owned(),
    }
}

fn now_ns() -> u64 {
    (js_sys::Date::now() * 1e6) as u64
}

fn get(obj: &JsValue, key: &str) -> JsValue {
    Reflect::get(obj, &JsValue::from_str(key)).unwrap_or(JsValue::UNDEFINED)
}

fn set(obj: &Object, key: &str, v: &JsValue) {
    let _ = Reflect::set(obj, &JsValue::from_str(key), v);
}

fn post(kind: &str, id: f64, fields: &[(&str, JsValue)], transfer: &[JsValue]) {
    let msg = Object::new();
    set(&msg, "type", &kind.into());
    set(&msg, "id", &id.into());
    for (k, v) in fields {
        set(&msg, k, v);
    }
    let list: Array = transfer.iter().collect();
    if let Err(e) = scope().post_message_with_transfer(&msg, &list) {
        log::error!("posting {kind}: {e:?}");
    }
}

/// Tells the editor what the warm-up is doing now (`{type: "preparing", stage}`): from a job that
/// is the warm-up's only.
fn say_stage(id: f64, stage: &Stage) {
    if id == WARM_UP {
        post("preparing", WARM_UP, &[("stage", stage.code().into())], &[]);
    }
}

/// What retex writes during a run, and the draft PDFs it is read for.
#[derive(Default)]
struct Out {
    text: String,
    partial: String,
    job: f64,
    /// The PDF's path in the module's files.
    pdf: String,
    drafts: u32,
    /// The progress lines passed on in this build, over its runs.
    reported: Reported,
}

#[derive(Clone)]
struct Web {
    out: Rc<RefCell<Out>>,
    fs: FileSystem,
    downloads: Rc<RefCell<Downloads>>,
}

impl Platform for Web {
    fn realtime_ns(&self) -> u64 {
        now_ns()
    }

    fn monotonic_ns(&self) -> u64 {
        let ms = scope().performance().map_or_else(js_sys::Date::now, |p| p.now());
        (ms * 1e6) as u64
    }

    fn random(&mut self, buf: &mut [u8]) {
        if let Ok(crypto) = scope().crypto() {
            for chunk in buf.chunks_mut(65536) {
                let _ = crypto.get_random_values_with_u8_array(chunk);
            }
        }
    }

    /// The module's files are all in memory: none is loaded later.
    fn load(&mut self, _source: &str, _size: u64) -> Option<Vec<u8>> {
        None
    }

    fn stdout(&mut self, bytes: &[u8]) {
        let mut out = self.out.borrow_mut();
        let text = String::from_utf8_lossy(bytes).into_owned();
        out.text.push_str(&text);
        let joined = std::mem::take(&mut out.partial) + &text;
        let mut lines: Vec<&str> = joined.split('\n').collect();
        out.partial = lines.pop().unwrap_or_default().to_owned();
        for line in lines {
            // The warm-up's: retex's note that it builds a format, as its stage.
            if out.job == WARM_UP {
                if let Some(crate::records::Record::Event(crate::Event::Step { what })) = crate::records::parse(line, None)
                    && let Some(stage) = Stage::of_step(&what)
                {
                    say_stage(WARM_UP, &stage);
                }
                continue;
            }
            if (line.starts_with("{\"type\":\"progress\"")
                || line.starts_with("{\"type\":\"pass\"")
                || line.starts_with("{\"type\":\"package-download\""))
                && out.reported.fresh(line)
            {
                post("line", out.job, &[("text", line.into())], &[]);
            }
            if line.starts_with("{\"type\":\"pass\"")
                && let Some(pdf) = self.fs.read(&out.pdf).filter(|p| !p.is_empty())
            {
                out.drafts += 1;
                let bytes = Uint8Array::from(pdf.as_slice());
                post("draft", out.job, &[("pdf", bytes.clone().into()), ("pass", out.drafts.into())], &[bytes.buffer().into()]);
            }
        }
    }

    fn stderr(&mut self, bytes: &[u8]) {
        self.out.borrow_mut().text.push_str(&String::from_utf8_lossy(bytes));
    }

    /// A file of the package repository: fetched between runs ([`Engine::fetch_repository`]),
    /// unless the server lacks it or holds requests back.
    fn missing(&mut self, path: &str) -> Missing {
        if !path.starts_with(&format!("{}/", packages::REPOSITORY_DIR)) {
            return Missing::Absent;
        }
        match self.downloads.borrow().plan(path, js_sys::Date::now()) {
            Plan::Fetch(_) => Missing::Fetch(format!("{REPOSITORY_SOURCE}{path}").into()),
            Plan::Answer(Answer::Unavailable) => Missing::Unavailable,
            Plan::Answer(_) => Missing::Absent,
        }
    }
}

/// The error for a run that crashed: `why`, then the last lines the engine wrote that are not
/// its records (its panic message, if it panicked), which say what happened.
fn crashed(why: &str, output: &str) -> String {
    let last: Vec<&str> = output.lines().filter(|l| !l.starts_with('{') && !l.trim().is_empty()).collect();
    let tail = last[last.len().saturating_sub(5)..].join("\n");
    if tail.is_empty() { format!("the typesetting engine stopped: {why}") } else { format!("the typesetting engine stopped: {why}\n{tail}") }
}

/// A 64-bit FNV-1a hash, to name the caches after what they depend on.
fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3))
}

/// Where the engine's own files are kept in the cache: a URL of this page's site that is never
/// fetched, with the file's path.
const ENGINE_FILES: &str = "retex-cache";

/// The browser's Cache Storage: retex's TeX tree, the TeX Live packages it downloaded and
/// installed (`/cache/texlive/`), in a cache per TeX Live year (`retex-texlive-<year>`, the name
/// retex's own page gives it): retex reads what an older module installed, so a new version of
/// TeXCraft does not download them again; and the other files the engine made in `/cache` (its
/// format and indexes, cache `texcraft-engine-<module>`), named after the module that made them.
/// Each file is kept with its modification time (header `x-mtime`): retex compares the times of
/// the tree's files with those its format and indexes were made from. Caches with other names are
/// from earlier versions (or years), and are deleted. Keeping is best effort: where the browser
/// has no Cache Storage (or refuses it), each visit downloads again.
///
/// A beta, served on the same site as the release (docs/releasing.md, Betas), names its engine's
/// cache `beta-texcraft-engine-<module>` and deletes only its own older ones: the release's page
/// deletes every `texcraft-` cache but its own, so the two would otherwise delete each other's on
/// every visit. They share the TeX Live tree of a year.
#[derive(Default)]
struct Kept {
    engine: Option<Cache>,
    tree: Option<Cache>,
    /// The engine's files in the cache, with their time.
    made: HashMap<String, u64>,
}

/// The name of the cache of retex's tree of TeX Live `year`.
fn tree_cache(year: u16) -> String {
    format!("retex-texlive-{year}")
}

async fn promise(p: Result<js_sys::Promise, JsValue>) -> Result<JsValue, String> {
    JsFuture::from(p.map_err(|e| format!("{e:?}"))?).await.map_err(|e| format!("{e:?}"))
}

impl Kept {
    /// Opens the caches for this module and TeX Live year, and deletes the others.
    async fn open(module: u64, year: u16) -> Kept {
        let Ok(storage) = scope().caches() else { return Kept::default() };
        let beta = env!("CARGO_PKG_VERSION").split_once('-').is_some_and(|(_, pre)| pre.starts_with("beta"));
        let engine = format!("{}texcraft-engine-{module:016x}", if beta { "beta-" } else { "" });
        let tree = tree_cache(year);
        if let Ok(names) = promise(Ok(storage.keys())).await {
            for name in Array::from(&names).iter().filter_map(|n| n.as_string()) {
                let ours =
                    if beta { name.starts_with("beta-texcraft-") } else { name.starts_with("texcraft-") || name.starts_with("retex-texlive-") };
                if ours && name != engine && name != tree {
                    log::info!("deleting the old cache {name}");
                    let _ = promise(Ok(storage.delete(&name))).await;
                }
            }
        }
        let open = |name: String| {
            let storage = storage.clone();
            async move { promise(Ok(storage.open(&name))).await.ok().and_then(|c| c.dyn_into::<Cache>().ok()) }
        };
        Kept { engine: open(engine).await, tree: open(tree).await, ..Kept::default() }
    }

    /// Starts keeping `bytes` at `url` with their time: the promise of the browser's put.
    fn put(cache: &Cache, url: &str, bytes: &[u8], mtime: u64) -> Result<js_sys::Promise, String> {
        let init = ResponseInit::new();
        let headers = web_sys::Headers::new().map_err(|e| format!("{e:?}"))?;
        let _ = headers.set("x-mtime", &mtime.to_string());
        init.set_headers(&headers);
        let mut body = bytes.to_vec();
        let resp = Response::new_with_opt_u8_array_and_init(Some(&mut body), &init).map_err(|e| format!("{e:?}"))?;
        Ok(cache.put_with_str(url, &resp))
    }

    /// Puts the engine's kept files in `fs`: its tree, and what it made.
    async fn restore(&mut self, fs: &FileSystem) {
        let prefix = format!("/{ENGINE_FILES}/");
        for cache in [self.tree.clone(), self.engine.clone()].into_iter().flatten() {
            let Ok(requests) = promise(Ok(cache.keys())).await else { continue };
            let entries: Vec<(String, Request)> = Array::from(&requests)
                .iter()
                .filter_map(|r| r.dyn_into::<Request>().ok())
                .filter_map(|r| {
                    let url = r.url();
                    url.find(&prefix).map(|at| (url[at + prefix.len() - 1..].to_owned(), r))
                })
                .collect();
            // A batch at a time, its reads all started before any is awaited (one after the
            // other, the tree's thousands of files take seconds).
            for batch in entries.chunks(KEEP_BATCH) {
                // News for the editor, which takes a long silence for a stall (#192).
                say_engine(&[("state", "preparing".into())]);
                let reads: Vec<js_sys::Promise> = batch.iter().map(|(_, r)| cache.match_with_request(r)).collect();
                let mut bodies = Vec::new();
                for ((path, _), read) in batch.iter().zip(reads) {
                    let Ok(resp) = promise(Ok(read)).await else { continue };
                    let Ok(resp) = resp.dyn_into::<Response>() else { continue };
                    let mtime = resp.headers().get("x-mtime").ok().flatten().and_then(|t| t.parse().ok()).unwrap_or(0);
                    if let Ok(body) = resp.array_buffer() {
                        bodies.push((path, mtime, body));
                    }
                }
                for (path, mtime, body) in bodies {
                    if let Ok(buf) = promise(Ok(body)).await {
                        fs.add(path, Uint8Array::new(&buf).to_vec(), mtime);
                        self.made.insert(path.clone(), mtime);
                    }
                }
            }
        }
        log::info!("{} of the engine's files restored from an earlier visit", self.made.len());
    }

    /// The cache an engine's file at `path` is kept in: the tree's for retex's TeX Live tree.
    fn cache_of(&self, path: &str) -> Option<Cache> {
        if path.starts_with("/cache/texlive/") { self.tree.clone() } else { self.engine.clone() }
    }

    /// Forgets the engine's files at `paths` (in the cache and in `fs`).
    async fn forget(&mut self, fs: &FileSystem, paths: &[String]) {
        for path in paths {
            fs.remove(path);
        }
        self.forget_copies(paths).await;
    }

    /// Deletes the browser's copies of the engine's files at `paths`: [`Self::keep_made`] keeps
    /// those still in the file system again.
    async fn forget_copies(&mut self, paths: &[String]) {
        for path in paths {
            self.made.remove(path);
            if let Some(cache) = self.cache_of(path) {
                let _ = promise(Ok(cache.delete_with_str(&format!("{ENGINE_FILES}{path}")))).await;
            }
        }
    }

    /// Keeps the engine's files in `/cache` that are new or changed, the tree's list of its
    /// packages last ([`INSTALLED`]).
    async fn keep_made(&mut self, fs: &FileSystem) {
        let changed: Vec<(String, u64)> = fs.files("/cache").into_iter().filter(|(p, t)| self.made.get(p) != Some(t)).collect();
        let (last, first): (Vec<_>, Vec<_>) = changed.into_iter().partition(|(p, _)| p.ends_with(INSTALLED));
        // A batch at a time, its writes all started before any is awaited; the list last, alone.
        for batch in first.chunks(KEEP_BATCH).chain(last.chunks(1)) {
            let mut writes = Vec::new();
            for (path, mtime) in batch {
                let (Some(cache), Some(bytes)) = (self.cache_of(path), fs.read(path)) else { continue };
                writes.push((path, mtime, Kept::put(&cache, &format!("{ENGINE_FILES}{path}"), &bytes, *mtime)));
            }
            let mut failed = None;
            for (path, mtime, write) in writes {
                let written = match write {
                    Ok(w) => promise(Ok(w)).await,
                    Err(e) => Err(e),
                };
                match written {
                    Ok(_) => {
                        self.made.insert(path.clone(), *mtime);
                    }
                    Err(e) => failed = Some(format!("the browser did not keep {path} ({e})")),
                }
            }
            if let Some(why) = failed {
                log::warn!("{why}");
                return;
            }
        }
    }
}

/// The worker's state from build to build.
struct Engine {
    module: Option<WebAssembly::Module>,
    fs: FileSystem,
    web: Web,
    /// The project files the last build wrote, to remove those a later job no longer has.
    written: HashSet<String>,
    /// The memory image of the last build's preamble, for the arguments it was taken with.
    snapshot: Option<(String, Image)>,
    /// A run resumed from a snapshot crashed in this visit (#56): builds start from the start,
    /// without snapshots, until the page is reloaded.
    no_resume: bool,
    kept: Kept,
    /// The TeX Live year retex makes its tree for, which packages are downloaded for.
    year: Option<u16>,
    /// A snapshot an archive was missing from in the last build: retex's database may be stale.
    stale: Option<String>,
    /// The server was asked for its newest snapshot in this visit ([`Self::refresh_packages`]).
    refreshed: bool,
}

/// The package server a message names (`packages`).
fn package_server(msg: &JsValue) -> PackageServer {
    get(msg, "packages").as_string().and_then(|s| PackageServer::parse(&s).ok()).unwrap_or_default()
}

/// Fetches `url` from the package server within `timeout_ms`: its body, its status (with
/// `Retry-After`, when the server lets the browser show it) or why there is no answer. A fetch
/// that fails without an answer is made once more: Chrome fails the first `fetch` a worker makes
/// after it ran for seconds without returning to its event loop, before sending anything
/// (Chrome 129, observed; a run of the module is such a stretch), and the package would then be
/// taken for unreachable for minutes.
async fn fetch_reply(url: &str, timeout_ms: u32) -> Reply {
    match fetch_reply_once(url, timeout_ms).await {
        Reply::Failed(why) if !why.starts_with(TIMED_OUT) => {
            log::info!("fetching {url} again: {why}");
            fetch_reply_once(url, timeout_ms).await
        }
        reply => reply,
    }
}

/// How [`fetch_reply_once`] says a fetch timed out (not made again).
const TIMED_OUT: &str = "no answer within";

/// One fetch of [`fetch_reply`].
async fn fetch_reply_once(url: &str, timeout_ms: u32) -> Reply {
    let init = RequestInit::new();
    init.set_signal(Some(&AbortSignal::timeout_with_u32(timeout_ms)));
    let why = |e: JsValue| match e.dyn_ref::<js_sys::Error>() {
        Some(e) if e.name() == "TimeoutError" || e.name() == "AbortError" => format!("{TIMED_OUT} {} s", timeout_ms / 1000),
        // A network error, or a server that does not let this site read it (CORS): the browser
        // does not say which.
        Some(e) => String::from(e.message()),
        None => format!("{e:?}"),
    };
    let resp: Response = match JsFuture::from(scope().fetch_with_str_and_init(url, &init)).await {
        Ok(r) => match r.dyn_into() {
            Ok(r) => r,
            Err(_) => return Reply::Failed("not a response".to_owned()),
        },
        Err(e) => return Reply::Failed(why(e)),
    };
    if resp.status() != 200 {
        return Reply::Status { code: resp.status(), retry_after: resp.headers().get("retry-after").ok().flatten() };
    }
    match resp.array_buffer() {
        Ok(p) => match JsFuture::from(p).await {
            Ok(buf) => Reply::Ok(Uint8Array::new(&buf).to_vec()),
            Err(e) => Reply::Failed(why(e)),
        },
        Err(e) => Reply::Failed(why(e)),
    }
}

/// How long the engine's download may go without an answer, then without a byte, before it is
/// taken for stalled and made again (once), in milliseconds (#192).
const ENGINE_STALL_MS: i32 = 20_000;
/// How often, at most, the download says how far it is, in milliseconds.
const ENGINE_NEWS_MS: f64 = 200.0;

/// Tells the editor how far loading the engine is (`{type: "engine", ...}`: `received` and
/// `total` bytes of the download, a `state` of `preparing` or `ready`, or an `error`), whatever
/// asked for it: the editor follows it apart from builds ([`crate::engine_load`]).
fn say_engine(fields: &[(&str, JsValue)]) {
    post("engine", -1.0, fields, &[]);
}

fn say_download(received: usize, total: Option<u64>) {
    let mut fields = vec![("received", JsValue::from(received as f64))];
    if let Some(total) = total {
        fields.push(("total", JsValue::from(total as f64)));
    }
    say_engine(&fields);
}

/// `promise`'s value, or `None` when `ms` passed before it settled.
async fn within(promise: js_sys::Promise, ms: i32) -> Result<Option<JsValue>, JsValue> {
    let timer = js_sys::Promise::new(&mut |resolve, _| {
        // Resolved with nothing: a fetch's answer and a read's result are objects.
        let _ = scope().set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms);
    });
    let first = JsFuture::from(js_sys::Promise::race(&Array::of2(&promise, &timer))).await?;
    Ok((!first.is_undefined()).then_some(first))
}

/// Downloads retex's module at `url`, saying how far it is ([`say_download`]); a download that
/// stalls ([`ENGINE_STALL_MS`] without an answer or a byte) is stopped and made once more, as a
/// network error is. Before #192 the module came from a plain `fetch`, with no time limit and
/// nothing said: a stalled download left the editor "downloading the engine" for good.
async fn fetch_engine(url: &str) -> Result<Vec<u8>, String> {
    match fetch_engine_once(url).await {
        Err(why) if !why.contains("HTTP ") => {
            log::info!("fetching {url} again: {why}");
            fetch_engine_once(url).await
        }
        done => done,
    }
}

/// One download of [`fetch_engine`].
async fn fetch_engine_once(url: &str) -> Result<Vec<u8>, String> {
    let controller = web_sys::AbortController::new().map_err(|e| format!("{url}: {e:?}"))?;
    let init = RequestInit::new();
    init.set_signal(Some(&controller.signal()));
    let stalled = || {
        controller.abort();
        format!("{url}: nothing arrived for {} s", ENGINE_STALL_MS / 1000)
    };
    let failed = |e: JsValue| match e.dyn_ref::<js_sys::Error>() {
        Some(e) => format!("{url}: {}", String::from(e.message())),
        None => format!("{url}: {e:?}"),
    };
    let Some(resp) = within(scope().fetch_with_str_and_init(url, &init), ENGINE_STALL_MS).await.map_err(failed)? else {
        return Err(stalled());
    };
    let resp: Response = resp.dyn_into().map_err(|_| format!("{url}: not a response"))?;
    if !resp.ok() {
        return Err(format!("{url}: HTTP {}", resp.status()));
    }
    // The size, for a body that comes as it is: a compressed one's length is the compressed
    // size, while the body read is the module's.
    let headers = resp.headers();
    let encoded = headers.get("content-encoding").ok().flatten().is_some_and(|e| !e.is_empty() && e != "identity");
    let total = if encoded { None } else { headers.get("content-length").ok().flatten().and_then(|l| l.trim().parse::<u64>().ok()) };
    let Some(body) = resp.body() else {
        let buf = JsFuture::from(resp.array_buffer().map_err(failed)?).await.map_err(failed)?;
        return Ok(Uint8Array::new(&buf).to_vec());
    };
    let reader: web_sys::ReadableStreamDefaultReader = body.get_reader().unchecked_into();
    let mut bytes = Vec::with_capacity(total.unwrap_or(0).min(1 << 30) as usize);
    let mut said = 0.0;
    say_download(0, total);
    loop {
        let Some(chunk) = within(reader.read(), ENGINE_STALL_MS).await.map_err(failed)? else {
            let _ = reader.cancel();
            return Err(stalled());
        };
        if get(&chunk, "done").as_bool() == Some(true) {
            break;
        }
        if let Ok(part) = get(&chunk, "value").dyn_into::<Uint8Array>() {
            let at = bytes.len();
            bytes.resize(at + part.length() as usize, 0);
            part.copy_to(&mut bytes[at..]);
        }
        let now = js_sys::Date::now();
        if now - said >= ENGINE_NEWS_MS {
            said = now;
            say_download(bytes.len(), total);
        }
    }
    say_download(bytes.len(), total);
    Ok(bytes)
}

impl Engine {
    fn new() -> Engine {
        let fs = FileSystem::new();
        let web = Web { out: Rc::default(), fs: fs.clone(), downloads: Rc::default() };
        Engine {
            module: None,
            fs,
            web,
            written: HashSet::new(),
            snapshot: None,
            no_resume: false,
            kept: Kept::default(),
            year: None,
            stale: None,
            refreshed: false,
        }
    }

    /// The module, the first time, its TeX Live year, and what earlier visits kept: retex's tree
    /// and what the engine made.
    async fn init(&mut self, id: f64) -> Result<(), String> {
        if self.module.is_some() {
            return Ok(());
        }
        let loaded = self.load(id).await;
        match &loaded {
            Ok(()) => say_engine(&[("state", "ready".into())]),
            Err(why) => say_engine(&[("error", why.into())]),
        }
        loaded
    }

    /// [`Engine::init`]'s work: the module downloaded and compiled, its year, the kept files.
    async fn load(&mut self, id: f64) -> Result<(), String> {
        post("line", id, &[("text", "{\"type\":\"progress\",\"note\":\"loading the typesetting engine\"}".into())], &[]);
        log::info!("loading retex.wasm");
        say_stage(id, &Stage::DownloadingEngine);
        let retex = retex_url();
        // Gone from the site: the site was updated since this page was loaded, and its engine with it.
        let wasm = fetch_engine(&retex).await.map_err(|e| {
            if e.ends_with("HTTP 404") {
                "TeXCraft has been updated since this page was opened: reload the page to use the new version.".to_owned()
            } else {
                e
            }
        })?;
        say_engine(&[("state", "preparing".into())]);
        let module: WebAssembly::Module = JsFuture::from(WebAssembly::compile(&Uint8Array::from(wasm.as_slice()).into()))
            .await
            .map_err(|e| format!("{retex}: {e:?}"))?
            .unchecked_into();
        self.fs.mkdirs("/cache", now_ns());
        self.fs.mkdirs("/home", now_ns());
        // The year retex makes its tree for, as the module says; packages of that year only (retex
        // refuses a database of another).
        let year = self.module_year(&module)?;
        log::info!("retex's tree: TeX Live {year}");
        self.year = Some(year);
        self.fs.mkdirs(packages::REPOSITORY_DIR, 0);
        *self.web.downloads.borrow_mut() = Downloads::new(PackageServer::Default, self.year);
        say_stage(id, &Stage::LoadingTexFiles);
        self.kept = Kept::open(fnv(&wasm), year).await;
        self.kept.restore(&self.fs).await;
        self.module = Some(module);
        Ok(())
    }

    /// The TeX Live year of retex's own tree, from the module's `--version` (run with a build's
    /// environment, without the year).
    fn module_year(&mut self, module: &WebAssembly::Module) -> Result<u16, String> {
        *self.web.out.borrow_mut() = Out::default();
        let env = ENV.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect();
        let wasi = Wasi::new(self.fs.clone(), self.web.clone(), vec!["retex".into(), "--version".into()], env);
        let instance = Instance::new(module, wasi, false).map_err(|e| format!("instantiating retex: {e:?}"))?;
        let ended = instance.start().0;
        let text = std::mem::take(&mut self.web.out.borrow_mut().text);
        match ended {
            Ended::Exit(0) => packages::module_year(&text).ok_or_else(|| format!("the typesetting engine named no TeX Live year: {}", text.trim())),
            Ended::Exit(code) => Err(crashed(&format!("exit {code}"), &text)),
            Ended::Fetch(source) => Err(format!("the typesetting engine asked for {source} to say its version")),
            Ended::Crashed(why) => Err(crashed(&why, &text)),
        }
    }

    async fn build(&mut self, msg: &JsValue) -> Result<(), String> {
        let id = get(msg, "id").as_f64().unwrap_or(0.0);
        self.init(id).await?;
        self.refresh_packages(id, msg).await;
        let Some(module) = self.module.clone() else { return Err("the engine did not load".into()) };
        let main = get(msg, "main").as_string().ok_or("no main document")?;
        // The project's files are under `/project`, at their paths in the project; retex starts in
        // the main document's folder (`PWD`, retex 2.5).
        let dir = get(msg, "dir").as_string().filter(|d| !d.is_empty());
        let cwd = match &dir {
            Some(d) => format!("{PROJECT}/{d}"),
            None => PROJECT.to_owned(),
        };
        let names: Array = get(msg, "names").unchecked_into();
        let contents: Array = get(msg, "contents").unchecked_into();
        let flags: Array = get(msg, "args").unchecked_into();
        // An export (`{type: "export", format, layout?}`): retex's `-output-format` (and `--layout`), run once from the start
        // and apart from the preview's snapshot.
        let export = get(msg, "format").as_string().filter(|f| f != "pdf");
        let mut now = HashSet::new();
        for (name, bytes) in names.iter().zip(contents.iter()) {
            let name = format!("{PROJECT}/{}", name.as_string().unwrap_or_default());
            self.fs.add(&name, Uint8Array::new(&bytes).to_vec(), now_ns());
            now.insert(name);
        }
        for old in self.written.difference(&now) {
            self.fs.remove(old);
        }
        self.written = now;
        let job = main.strip_suffix(".tex").unwrap_or(&main).to_owned();
        let pdf = format!("{cwd}/{job}.pdf");
        let synctex = format!("{cwd}/{job}.synctex");
        // A print build's PDF/X, beside the PDF (`-output-format=pdf,pdf-x4`).
        let pdfx: Vec<String> = ["pdf-x4", "pdf-x1a"].iter().map(|v| format!("{cwd}/{job}.{v}.pdf")).collect();
        self.fs.remove(&pdf);
        self.fs.remove(&synctex);
        for p in &pdfx {
            self.fs.remove(p);
        }
        // The shell escape runs only what retex answers itself (minted, makeindex), as on the
        // desktop (`ShellEscape::InProcess`): the module could start no program anyway.
        let mut args: Vec<String> = vec![
            "retex".into(),
            "--color=never".into(),
            "--message-format=json".into(),
            "--symbols".into(),
            "-synctex=-1".into(),
            "--shell-in-process".into(),
        ];
        args.extend(flags.iter().filter_map(|a| a.as_string()));
        let output = export.as_ref().map(|f| format!("{cwd}/{job}.{f}"));
        if let (Some(f), Some(o)) = (&export, &output) {
            args.push(format!("-output-format={f}"));
            if let Some(layout) = get(msg, "layout").as_string() {
                args.push(format!("--layout={layout}"));
            }
            self.fs.remove(o);
        }
        args.push(main.clone());
        let (env, key) = self.environment(msg, &args, &cwd).await;
        let started = js_sys::Date::now();
        let mut stops = 0;
        let mut reruns = 0;
        let mut reported = Reported::default();
        let code = loop {
            *self.web.out.borrow_mut() = Out { job: id, pdf: pdf.clone(), reported: std::mem::take(&mut reported), ..Out::default() };
            let wasi = Wasi::new(self.fs.clone(), self.web.clone(), args.clone(), env.clone());
            let instance = Instance::new(&module, wasi, !self.no_resume).map_err(|e| format!("instantiating retex: {e:?}"))?;
            let resumed = export.is_none() && !self.no_resume && matches!(&self.snapshot, Some((k, _)) if *k == key);
            let (ended, instance) = match (&self.snapshot, resumed) {
                (Some((_, image)), true) => instance.resume(image),
                _ => instance.start(),
            };
            let image = instance.image();
            reported = std::mem::take(&mut self.web.out.borrow_mut().reported);
            match ended {
                Ended::Exit(STALE) if resumed => {
                    // The preamble's files changed: from the start, with a new snapshot.
                    self.snapshot = None;
                }
                Ended::Exit(RERUN) if resumed && reruns < 10 => reruns += 1,
                Ended::Exit(code) => {
                    if let Some(image) = image.filter(|_| export.is_none()) {
                        self.snapshot = Some((key.clone(), image));
                    }
                    break code;
                }
                Ended::Fetch(source) => {
                    stops += 1;
                    if stops > MAX_FETCH_STOPS {
                        return Err("the build needed more TeX files than it could fetch".into());
                    }
                    log::info!("build {id}: run {stops} stopped to fetch {source}");
                    self.fetch_for(&source).await?;
                }
                Ended::Crashed(why) if resumed => {
                    // Resuming from the preamble's snapshot failed (#56): from the start, as a
                    // reload would, and without snapshots for the rest of the visit.
                    let why = crashed(&why, &std::mem::take(&mut self.web.out.borrow_mut().text));
                    log::warn!("build {id}: the run resumed from the preamble's snapshot failed, running from the start: {why}");
                    self.snapshot = None;
                    self.no_resume = true;
                }
                Ended::Crashed(why) => return Err(crashed(&why, &std::mem::take(&mut self.web.out.borrow_mut().text))),
            }
        };
        self.fs.remove("/.retex-resume");
        let mut out = std::mem::take(&mut *self.web.out.borrow_mut());
        self.show_logs(&mut out.text);
        self.after_downloads(&mut out.text);
        let seconds = (js_sys::Date::now() - started) / 1000.0;
        if let Some(output) = output {
            self.exported(id, &cwd, &job, &output, &self.written, &out.text);
            self.keep().await;
            return Ok(());
        }
        let mut fields = vec![("code", JsValue::from(code)), ("output", out.text.into()), ("seconds", seconds.into()), ("stops", stops.into())];
        // TeX's log, which says which files were open when a problem was noticed.
        if let Some(log) = self.fs.read(&format!("{cwd}/{job}.log")) {
            fields.push(("log", String::from_utf8_lossy(&log).into_owned().into()));
        }
        // The `.aux` files, for the numbers the formatted view shows: the job's own (the newest,
        // wherever retex keeps it), then those beside it (`\include`'s).
        let files = self.fs.files(&cwd);
        let own = files.iter().filter(|(p, _)| p.ends_with(&format!("/{job}.aux"))).max_by_key(|(_, t)| *t).map(|(p, _)| p.clone());
        if let Some(own) = own {
            let folder = own.rsplit_once('/').map_or(String::new(), |(f, _)| format!("{f}/"));
            let mut text = self.fs.read(&own).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
            for (p, _) in files.iter().filter(|(p, _)| p.ends_with(".aux") && p.starts_with(&folder) && *p != own) {
                if let Some(b) = self.fs.read(p) {
                    text.push('\n');
                    text.push_str(&String::from_utf8_lossy(&b));
                }
            }
            fields.push(("aux", text.into()));
            // A presentation's frames.
            if let Some(nav) = self.fs.read(&format!("{folder}{job}.nav")) {
                fields.push(("nav", String::from_utf8_lossy(&nav).into_owned().into()));
            }
        }
        let mut transfer = Vec::new();
        let pdfx = pdfx.iter().find(|p| self.fs.read(p).is_some()).cloned().unwrap_or_default();
        for (key, path) in [("pdf", &pdf), ("synctex", &synctex), ("pdfx", &pdfx)] {
            if let Some(bytes) = self.fs.read(path) {
                let arr = Uint8Array::from(bytes.as_slice());
                transfer.push(arr.buffer().into());
                fields.push((key, arr.into()));
            }
        }
        post("done", id, &fields, &transfer);
        self.keep().await;
        Ok(())
    }

    /// Deletes the build files (a `{type: "clean"}` message): everything under the project's
    /// folder, which the next build writes again from its job, so that it starts from scratch: no
    /// `.aux` or other file of an earlier build, and no preamble snapshot. What retex installed
    /// and made (`/cache`) stays.
    fn clean(&mut self) {
        self.fs.remove(PROJECT);
        self.written.clear();
        self.snapshot = None;
    }

    /// The warm-up (a `{type: "prepare", packages, formats}` message: its first step when the
    /// editor starts the worker, its second when the editor is idle): for each of `formats`
    /// (retex's names; lualatex's without them) the engine's cache lacks, retex's module run once on a short
    /// document ([`crate::warm_up`]), with a build's environment and caches, so that the format is
    /// made and kept before the first build. Its records go to an id no build has; it says only
    /// its stages ([`say_stage`]), and how it ended to the console. Neither a run resumed from a
    /// snapshot nor one taken: this is no project's preamble.
    async fn warm_up(&mut self, msg: &JsValue) -> Result<(), String> {
        self.init(WARM_UP).await?;
        self.refresh_packages(WARM_UP, msg).await;
        let cached: Vec<String> = self.fs.files("/cache").into_iter().map(|(p, _)| p).collect();
        let asked: Vec<String> = match get(msg, "formats").dyn_into::<Array>() {
            Ok(list) => list.iter().filter_map(|f| f.as_string()).collect(),
            Err(_) => vec![crate::warm_up::FORMATS[0].to_owned()],
        };
        let formats: Vec<&'static str> = asked.iter().filter_map(|a| crate::warm_up::FORMATS.into_iter().find(|f| f == a)).collect();
        let runs = crate::warm_up::runs(&formats, cached.iter().map(String::as_str));
        if runs.is_empty() {
            log::info!("warm-up: {} kept from an earlier visit", formats.join(" and "));
            return Ok(());
        }
        self.fs.mkdirs(WARM_UP_TMP, now_ns());
        self.fs.add(&format!("{WARM_UP_DIR}/{}", crate::warm_up::DOCUMENT_NAME), crate::warm_up::DOCUMENT.as_bytes().to_vec(), now_ns());
        let mut result = Ok(());
        for (format, args) in runs {
            result = self.warm_up_run(msg, format, &args).await;
            if result.is_err() {
                break;
            }
        }
        self.fs.remove(WARM_UP_DIR);
        // What it downloaded and made, kept for later visits, as after a build.
        self.keep().await;
        result
    }

    /// One run of the warm-up: `args` makes `format`.
    async fn warm_up_run(&mut self, msg: &JsValue, format: &str, args: &[String]) -> Result<(), String> {
        let Some(module) = self.module.clone() else { return Err("the engine did not load".into()) };
        let (mut env, _) = self.environment(msg, args, WARM_UP_DIR).await;
        env.push(("RETEX_NO_SNAPSHOT".to_owned(), "1".to_owned()));
        // `retex prepare`'s builds go to a folder of their own, not into the kept cache.
        env.push(("TMPDIR".to_owned(), WARM_UP_TMP.to_owned()));
        let started = js_sys::Date::now();
        if let Some((_, repository)) = env.iter().find(|(k, _)| k == "RETEX_REPOSITORY") {
            self.prefetch(&repository.clone(), &crate::warm_up::packages(format)).await;
        }
        let mut stops = 0;
        let code = loop {
            say_stage(WARM_UP, &Stage::Format(format.to_owned()));
            *self.web.out.borrow_mut() = Out { job: WARM_UP, ..Out::default() };
            let wasi = Wasi::new(self.fs.clone(), self.web.clone(), args.to_vec(), env.clone());
            let instance = Instance::new(&module, wasi, false).map_err(|e| format!("instantiating retex: {e:?}"))?;
            match instance.start().0 {
                Ended::Exit(code) => break code,
                Ended::Fetch(source) => {
                    stops += 1;
                    if stops > MAX_FETCH_STOPS {
                        return Err("it needed more TeX files than it could fetch".into());
                    }
                    let file = source.strip_prefix(REPOSITORY_SOURCE).and_then(packages::repository_file).map(|(_, f)| f);
                    let stage = match file {
                        Some(f) => packages::package_of(f).map_or(Stage::PackageList, |p| Stage::Package(p.to_owned())),
                        None => Stage::LoadingTexFiles,
                    };
                    say_stage(WARM_UP, &stage);
                    self.fetch_for(&source).await?;
                }
                Ended::Crashed(why) => return Err(crashed(&why, &std::mem::take(&mut self.web.out.borrow_mut().text))),
            }
        };
        let mut out = std::mem::take(&mut *self.web.out.borrow_mut());
        self.after_downloads(&mut out.text);
        let seconds = (js_sys::Date::now() - started) / 1000.0;
        // The PDF need not be written (a missing package of the document's): the format must.
        let made = self.fs.files("/cache").iter().any(|(p, _)| p.ends_with(&format!("/{format}.fmt")));
        if !made {
            let last: Vec<&str> = out.text.lines().filter(|l| !l.starts_with('{') && !l.trim().is_empty()).collect();
            return Err(format!("{format}'s format was not made ({code}, {seconds:.1} s, {stops} stops): {}", last.join(" / ")));
        }
        log::info!("warm-up: `{}` ({format}) in {seconds:.1} s ({stops} stops)", args[1..].join(" "));
        Ok(())
    }

    /// The module's environment for a build's runs in `cwd`, and the key of its preamble's
    /// snapshot, which holds the arguments and the environment it was taken with.
    async fn environment(&mut self, msg: &JsValue, args: &[String], cwd: &str) -> (Vec<(String, String)>, String) {
        let mut env: Vec<(String, String)> = ENV.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect();
        env.push(("PWD".to_owned(), cwd.to_owned()));
        // The project's search folders (#111): retex reads them from its latexmkrc; a snapshot
        // taken with other folders may have loaded other files.
        let texinputs = get(msg, "texinputs").as_string().unwrap_or_default();
        if let Some(year) = self.year {
            env.push(("RETEX_TL".to_owned(), year.to_string()));
        }
        let repository = self.package_repository(package_server(msg)).await;
        if let Some(r) = &repository {
            env.push(("RETEX_REPOSITORY".to_owned(), r.clone()));
        }
        let key = format!("{}\u{0}{cwd}\u{0}{}\u{0}{texinputs}", args.join("\u{0}"), repository.unwrap_or_default());
        (env, key)
    }

    /// Before a warm-up's first run: TeX Live's package list (when retex keeps none) and the
    /// archives of `packages` that retex's tree lacks, put in its `repository`, so that the run
    /// finds each there when it needs it instead of stopping for it, and starting again from the
    /// start (seconds each, once the format is under way). retex checks them as any download.
    async fn prefetch(&mut self, repository: &str, packages: &[&str]) {
        let Some(year) = self.year else { return };
        let installed =
            self.fs.read(&format!("/cache/texlive/{year}{INSTALLED}")).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
        let have: HashSet<&str> = installed.lines().filter_map(|l| l.split('\t').next()).collect();
        if !self.fs.exists(&packages::kept_repository_path(year)) {
            say_stage(WARM_UP, &Stage::PackageList);
            self.fetch_repository(&format!("{repository}/tlpkg/texlive.tlpdb.xz")).await;
        }
        for package in packages.iter().filter(|p| !have.contains(*p)) {
            say_stage(WARM_UP, &Stage::Package((*package).to_owned()));
            self.fetch_repository(&format!("{repository}/archive/{package}.tar.xz")).await;
        }
        // A package of the list that the snapshot lacks says nothing of the database's snapshot.
        let _ = self.web.downloads.borrow_mut().take_missing_from();
    }

    /// After a run stopped for `source`: a file of the package repository.
    async fn fetch_for(&mut self, source: &str) -> Result<(), String> {
        let path = source.strip_prefix(REPOSITORY_SOURCE).ok_or_else(|| format!("unknown source {source}"))?;
        self.fetch_repository(path).await;
        Ok(())
    }

    /// Before a build: `RETEX_REPOSITORY` for its runs, `None` when packages are not downloaded
    /// (downloads off, no TeX Live year, or the server's newest snapshot unknown: asked here when
    /// retex keeps no package database yet).
    async fn package_repository(&mut self, server: PackageServer) -> Option<String> {
        let year = self.year?;
        self.web.downloads.borrow_mut().set_server(server);
        let kept_path = packages::kept_repository_path(year);
        let kept = self.fs.read(&kept_path).map(|b| String::from_utf8_lossy(&b).into_owned());
        let url = self.web.downloads.borrow().snapshot_url(kept.as_deref(), js_sys::Date::now());
        if let Some(url) = url {
            let reply = fetch_reply(&url, SNAPSHOT_TIMEOUT_MS).await;
            self.web.downloads.borrow_mut().snapshot_reply(reply, js_sys::Date::now());
        }
        self.web.downloads.borrow().repository(kept.as_deref())
    }

    /// Once a visit, before anything is built, and again after an archive was missing from the
    /// snapshot of retex's package database: asks the server for its newest snapshot, and brings
    /// retex's tree to it ([`Self::update_tree`]). When that fails, the tree stays as it is, and
    /// the next visit tries again.
    async fn refresh_packages(&mut self, id: f64, msg: &JsValue) {
        let Some(year) = self.year else { return };
        if self.stale.take().is_none() && self.refreshed {
            return;
        }
        self.web.downloads.borrow_mut().set_server(package_server(msg));
        let kept = self.fs.read(&packages::kept_repository_path(year)).map(|b| String::from_utf8_lossy(&b).into_owned());
        let url = self.web.downloads.borrow().newest_url(kept.as_deref(), js_sys::Date::now());
        let Some(url) = url else { return };
        self.refreshed = true;
        let reply = fetch_reply(&url, REFRESH_TIMEOUT_MS).await;
        let newer = self.web.downloads.borrow_mut().newer(kept.as_deref(), reply, js_sys::Date::now());
        let Some(snapshot) = newer else { return };
        say_stage(id, &Stage::PackageList);
        if let Err(why) = self.update_tree(year, &snapshot).await {
            log::warn!("the TeX Live packages were not updated to snapshot {snapshot}: {why}");
            // Nothing the build needs was refused.
            let _ = self.web.downloads.borrow_mut().take_notes();
        }
        self.fs.remove(packages::REPOSITORY_DIR);
        self.fs.mkdirs(packages::REPOSITORY_DIR, 0);
    }

    /// Replaces retex's package database with that of `snapshot` (`retex packages update`, which
    /// checks its signature and changes nothing when it fails), and removes the installed packages
    /// that have another revision there, with the formats made from them.
    async fn update_tree(&mut self, year: u16, snapshot: &str) -> Result<(), String> {
        let module = self.module.clone().ok_or("the engine did not load")?;
        let tree = format!("/cache/texlive/{year}");
        let database = format!("{tree}/tlpdb/texlive.tlpdb");
        let text = |fs: &FileSystem, path: &str| fs.read(path).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
        let old = text(&self.fs, &database);
        let mut env: Vec<(String, String)> = ENV.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect();
        env.push(("RETEX_TL".to_owned(), year.to_string()));
        env.push(("RETEX_REPOSITORY".to_owned(), packages::repository_dir(snapshot)));
        let args: Vec<String> = ["retex", "packages", "update"].map(str::to_owned).to_vec();
        let mut stops = 0;
        let code = loop {
            *self.web.out.borrow_mut() = Out::default();
            let wasi = Wasi::new(self.fs.clone(), self.web.clone(), args.clone(), env.clone());
            let instance = Instance::new(&module, wasi, false).map_err(|e| format!("instantiating retex: {e:?}"))?;
            match instance.start().0 {
                Ended::Exit(code) => break code,
                Ended::Fetch(source) if stops < MAX_UPDATE_STOPS => {
                    stops += 1;
                    self.fetch_for(&source).await?;
                }
                Ended::Fetch(source) => return Err(format!("{source} could not be fetched")),
                Ended::Crashed(why) => return Err(why),
            }
        };
        let said = std::mem::take(&mut self.web.out.borrow_mut().text);
        if code != 0 {
            return Err(said.trim().to_owned());
        }
        let found = packages::outdated(&text(&self.fs, &format!("{tree}{INSTALLED}")), &old, &text(&self.fs, &database));
        drop(old);
        log::info!("TeX Live's packages are now of snapshot {snapshot}; to download again when needed: {}", found.packages.join(" "));
        // Safe to cut short (the page closed) at any point: the outdated files go first, so until
        // they are all gone the browser keeps the old database, and the next visit starts over;
        // then the old database, so that no part of it is ever kept with a part of the new one.
        if !found.packages.is_empty() {
            // First the tree's file index, which lists them: without it, retex makes the files it
            // generates (this index, the languages and the font map) again before its next run.
            let mut gone = vec![format!("{tree}/texmf-dist/ls-R")];
            gone.extend(found.files.iter().map(|f| format!("{tree}/{f}")));
            gone.extend(self.fs.files("/cache").into_iter().map(|(p, _)| p).filter(|p| !p.starts_with("/cache/texlive/")));
            self.kept.forget(&self.fs, &gone).await;
            self.fs.add(&format!("{tree}{INSTALLED}"), found.installed.into_bytes(), now_ns());
            self.snapshot = None;
        }
        let mut replaced: Vec<String> = self.fs.files(&format!("{tree}/tlpdb")).into_iter().map(|(p, _)| p).collect();
        replaced.push(format!("{tree}/index.bin"));
        self.kept.forget_copies(&replaced).await;
        self.keep().await;
        Ok(())
    }

    /// After a run stopped for the repository file at `path`: fetches it (with the database's
    /// other files, for one of them) and adds what the server gave to the module's files.
    async fn fetch_repository(&mut self, path: &str) {
        for file in Downloads::with(path) {
            let plan = self.web.downloads.borrow().plan(&file, js_sys::Date::now());
            let Plan::Fetch(url) = plan else { continue };
            log::info!("fetching {url}");
            let reply = fetch_reply(&url, PACKAGE_TIMEOUT_MS).await;
            let answer = self.web.downloads.borrow_mut().reply(&file, &url, reply, js_sys::Date::now());
            if let Answer::Bytes(bytes) = answer {
                self.fs.add(&file, bytes, now_ns());
            }
        }
    }

    /// The end of each log retex points to (a format that did not build) in place of its path,
    /// which is in this worker's file system only.
    fn show_logs(&self, text: &mut String) {
        if let Some(shown) = crate::records::with_logs(text, |p| self.fs.read(p)) {
            *text = shown;
        }
    }

    /// After a build: the downloads' notes at the end of its output (a line of the log for each
    /// package downloaded, a warning for each refusal), and the repository's files dropped (retex
    /// unpacked what it needed into `/cache`).
    fn after_downloads(&mut self, text: &mut String) {
        let notes = self.web.downloads.borrow_mut().take_notes();
        for note in notes {
            if !text.is_empty() && !text.ends_with('\n') {
                text.push('\n');
            }
            text.push_str(&note.record().unwrap_or_else(|| note.text()));
            text.push('\n');
        }
        self.stale = self.web.downloads.borrow_mut().take_missing_from();
        self.fs.remove(packages::REPOSITORY_DIR);
        self.fs.mkdirs(packages::REPOSITORY_DIR, 0);
    }

    /// Sends an export's files (`{type: "exported", id, names, contents}`: the document, then the
    /// pictures Markdown writes beside it), or why there is none (`{..., error}`: retex's first
    /// error).
    fn exported(&self, id: f64, cwd: &str, job: &str, output: &str, project: &HashSet<String>, text: &str) {
        let Some(data) = self.fs.read(output) else {
            let why = text
                .lines()
                .filter_map(|l| crate::records::parse(l, None))
                .find_map(|r| match r {
                    crate::records::Record::Diagnostic(d) if d.severity == crate::Severity::Error => Some(d.message),
                    _ => None,
                })
                .unwrap_or_else(|| "retex wrote no file".to_owned());
            post("exported", id, &[("error", why.into())], &[]);
            return;
        };
        let names = Array::new();
        let contents = Array::new();
        let mut transfer = Vec::new();
        let mut add = |name: &str, bytes: &[u8]| {
            let arr = Uint8Array::from(bytes);
            transfer.push(JsValue::from(arr.buffer()));
            names.push(&name.into());
            contents.push(&arr.into());
        };
        add(output.rsplit('/').next().unwrap_or(output), &data);
        let ext = output.rsplit('.').next().unwrap_or_default();
        let mut sent = vec![output.to_owned()];
        for (path, _) in self.fs.files(cwd) {
            let Some(rel) = path.strip_prefix(&format!("{cwd}/")) else { continue };
            if project.contains(&path) || !crate::goes_with_export(job, ext, rel) {
                continue;
            }
            if let Some(bytes) = self.fs.read(&path) {
                add(rel, &bytes);
                sent.push(path);
            }
        }
        // They are the user's download now, no file of the project a later run could find.
        for path in &sent {
            self.fs.remove(path);
        }
        post("exported", id, &[("names", names.into()), ("contents", contents.into())], &transfer);
    }

    /// Keeps what the engine downloaded and made, for later visits.
    async fn keep(&mut self) {
        self.kept.keep_made(&self.fs).await;
    }
}

/// The worker's log, sent to the editor (`{type: "log", level, text}`), whose console shows it.
struct Relay;

impl log::Log for Relay {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.level() <= log::Level::Info
    }

    fn log(&self, r: &log::Record) {
        if self.enabled(r.metadata()) {
            post("log", -1.0, &[("level", r.level().as_str().into()), ("text", r.args().to_string().into())], &[]);
        }
    }

    fn flush(&self) {}
}

static RELAY: Relay = Relay;

/// Runs the engine's side: call it from the worker's entry point.
pub fn worker_main() {
    if log::set_logger(&RELAY).is_ok() {
        log::set_max_level(log::LevelFilter::Info);
    }
    // A panic ends the worker: the editor is told, so the build it waits for fails with the
    // reason instead of never ending.
    std::panic::set_hook(Box::new(|info| post("crash", -1.0, &[("error", info.to_string().into())], &[])));
    // The engine, taken out while a build runs (only one runs at a time).
    let engine = Rc::new(RefCell::new(Some(Engine::new())));
    let queue: Rc<RefCell<Vec<JsValue>>> = Rc::default();
    let busy = Rc::new(RefCell::new(false));
    let onmessage = Closure::<dyn FnMut(MessageEvent)>::new(move |e: MessageEvent| {
        queue.borrow_mut().push(e.data());
        if *busy.borrow() {
            return;
        }
        *busy.borrow_mut() = true;
        let (engine, queue, busy) = (engine.clone(), queue.clone(), busy.clone());
        wasm_bindgen_futures::spawn_local(async move {
            loop {
                let next = {
                    let mut q = queue.borrow_mut();
                    if q.is_empty() { None } else { Some(q.remove(0)) }
                };
                let Some(msg) = next else { break };
                let id = get(&msg, "id").as_f64().unwrap_or(0.0);
                let Some(mut e) = engine.borrow_mut().take() else { break };
                if get(&msg, "type").as_string().as_deref() == Some("prepare") {
                    // Failures to the console only: the first build makes the format then, and
                    // says why when it cannot.
                    if let Err(why) = e.warm_up(&msg).await {
                        log::info!("warm-up: the engine was not prepared ahead: {why}");
                    }
                    *engine.borrow_mut() = Some(e);
                    post("prepared", WARM_UP, &[], &[]);
                    continue;
                }
                if get(&msg, "type").as_string().as_deref() == Some("clean") {
                    e.clean();
                    *engine.borrow_mut() = Some(e);
                    continue;
                }
                let result = e.build(&msg).await;
                *engine.borrow_mut() = Some(e);
                if let Err(e) = result {
                    let kind = if get(&msg, "type").as_string().as_deref() == Some("export") { "exported" } else { "done" };
                    post(kind, id, &[("error", e.into())], &[]);
                }
            }
            *busy.borrow_mut() = false;
        });
    });
    scope().set_onmessage(Some(onmessage.as_ref().unchecked_ref()));
    onmessage.forget();
    // Messages sent before the handler was set are lost: the editor waits for this.
    post("ready", -1.0, &[], &[]);
}
