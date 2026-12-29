//! Live collaboration as it happens (docs/collaboration.md §5.10): several people's copies of one
//! live project, each a whole [`Session`] with its kept document and its library, over a network
//! that loses, doubles, delays and reorders messages and drops connections, and a repository
//! whose answers fail or get lost. Everyone types, comments, adds files, goes away, reloads the
//! page or loses it, while someone commits with git alone. Then the network heals, and:
//! - every copy has the same files and the same comments;
//! - what anyone wrote is there exactly once (nothing lost, nothing doubled);
//! - everyone sees everyone, once, and one copy saves for all;
//! - the repository holds that text too, for whoever opens the project next.
//!
//! The clock is the simulation's, so minutes pass in milliseconds. A run is a seed; to run one
//! again, or many: `TEXCRAFT_STORM_SEEDS=17 cargo test -p texcraft-engine storm`, or `=0..500`.
//! Peer ids stay random, so a seed gives the same story, not always the same order of merging.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde_json::{Value, json};
use texcraft_collab::backend::{Access, Backend, Fut, Member, Memory, Publish, Published, Room, Sources, State, Update};
use texcraft_collab::{Event, Msg, Transport};
use texcraft_engine::Session;
use texcraft_engine::library::{Change, Library, Stored};
use texcraft_engine::review::Author;

const MAIN: &str = "\\documentclass{article}\n\\begin{document}\nOne.\n\nTwo.\n\nThree.\n\\end{document}\n";
/// The project's name in each library.
const PROJECT: &str = "paper";

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A small random source: a seed gives the same story each time.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        // SplitMix64.
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }

    /// True `percent` times in a hundred.
    fn chance(&mut self, percent: u64) -> bool {
        self.next() % 100 < percent
    }
}

/// The simulation's clock, in milliseconds.
#[derive(Clone)]
struct Clock(Arc<AtomicU64>);

impl Clock {
    fn now(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }
}

/// The relays between the copies.
#[derive(Clone)]
struct Net {
    clock: Clock,
    wire: Arc<Mutex<Wire>>,
}

struct Wire {
    rng: Rng,
    /// Percent of messages lost, and doubled; the longest delay, in milliseconds.
    loss: u64,
    twice: u64,
    delay: usize,
    next: usize,
    ends: BTreeMap<usize, Mailbox>,
    sent: usize,
    bytes: usize,
}

#[derive(Default)]
struct Mailbox {
    up: bool,
    /// What is on its way here: when it arrives, and a number that keeps the order.
    coming: BTreeMap<(u64, usize), Event>,
}

struct End {
    id: usize,
    net: Net,
}

impl Net {
    fn new(seed: u64, clock: Clock) -> Self {
        let wire = Wire { rng: Rng(seed ^ 0xdead), loss: 0, twice: 0, delay: 0, next: 0, ends: BTreeMap::new(), sent: 0, bytes: 0 };
        Self { clock, wire: Arc::new(Mutex::new(wire)) }
    }

    fn connect(&self) -> End {
        let mut w = lock(&self.wire);
        w.next += 1;
        let id = w.next;
        w.ends.insert(id, Mailbox { up: true, coming: BTreeMap::from([((0, 0), Event::Back)]) });
        End { id, net: self.clone() }
    }

    fn weather(&self, loss: u64, twice: u64, delay: usize) {
        let mut w = lock(&self.wire);
        (w.loss, w.twice, w.delay) = (loss, twice, delay);
    }

    fn drop_connection(&self, id: usize) {
        if let Some(end) = lock(&self.wire).ends.get_mut(&id)
            && end.up
        {
            *end = Mailbox { up: false, coming: BTreeMap::from([((0, 0), Event::Lost("no relay".into()))]) };
        }
    }

    fn reconnect(&self, id: usize) {
        if let Some(end) = lock(&self.wire).ends.get_mut(&id)
            && !end.up
        {
            end.up = true;
            end.coming.insert((0, 1), Event::Back);
        }
    }
}

impl Transport for End {
    fn send(&self, msg: &Msg) {
        let now = self.net.clock.now();
        let mut w = lock(&self.net.wire);
        if !w.ends.get(&self.id).is_some_and(|e| e.up) {
            return;
        }
        w.sent += 1;
        w.bytes += msg.to_line().len();
        let others: Vec<usize> = w.ends.keys().copied().filter(|id| *id != self.id).collect();
        for id in others {
            let copies = if w.rng.next() % 100 < w.twice { 2 } else { 1 };
            for _ in 0..copies {
                let (loss, delay) = (w.loss, w.delay);
                if w.rng.chance(loss) {
                    continue;
                }
                let at = now + w.rng.below(delay + 1) as u64;
                w.next += 1;
                let n = w.next;
                if let Some(end) = w.ends.get_mut(&id).filter(|e| e.up) {
                    end.coming.insert((at, n), Event::Message(msg.clone()));
                }
            }
        }
    }

    fn try_recv(&self) -> Option<Event> {
        let now = self.net.clock.now();
        let mut w = lock(&self.net.wire);
        let coming = &mut w.ends.get_mut(&self.id)?.coming;
        let first = coming.keys().next().copied().filter(|(at, _)| *at <= now)?;
        coming.remove(&first)
    }
}

impl Drop for End {
    fn drop(&mut self) {
        lock(&self.net.wire).ends.remove(&self.id);
    }
}

/// The repository, whose next calls may fail: before doing anything, or after, the answer lost.
#[derive(Clone)]
struct Flaky {
    memory: Memory,
    /// Percent of the calls that fail.
    failing: Arc<AtomicU64>,
    rng: Arc<Mutex<Rng>>,
}

impl Flaky {
    fn fails(&self) -> bool {
        let percent = self.failing.load(Ordering::Relaxed);
        lock(&self.rng).chance(percent)
    }

    fn call<'a, T: 'a>(&self, run: impl FnOnce() -> Fut<'a, T>) -> Fut<'a, T> {
        if self.fails() {
            return Box::pin(std::future::ready(Err("the repository did not answer".to_owned())));
        }
        let done = run();
        if self.fails() {
            return Box::pin(async move {
                done.await?;
                Err("the repository's answer was lost".to_owned())
            });
        }
        done
    }
}

impl Backend for Flaky {
    fn access(&mut self) -> Fut<'_, Access> {
        self.memory.access()
    }
    fn room_here(&mut self) -> Option<Room> {
        self.memory.room_here()
    }
    fn fetch(&mut self) -> Fut<'_, State> {
        let this = self.clone();
        this.call(|| self.memory.fetch())
    }
    fn create<'a>(&'a mut self, room: &'a Room, me: &'a Member, first: &'a Update) -> Fut<'a, ()> {
        self.memory.create(room, me, first)
    }
    fn join<'a>(&'a mut self, me: &'a Member) -> Fut<'a, ()> {
        let this = self.clone();
        this.call(|| self.memory.join(me))
    }
    fn rotate<'a>(&'a mut self, gone: &'a str) -> Fut<'a, Room> {
        self.memory.rotate(gone)
    }
    fn publish<'a>(&'a mut self, p: &'a Publish) -> Fut<'a, Published> {
        let this = self.clone();
        this.call(|| self.memory.publish(p))
    }
    fn describe(&self) -> String {
        "example.org/ada/paper".to_owned()
    }
}

/// What a person's browser keeps when the page goes.
#[derive(Default)]
struct Disk {
    project: Option<Stored>,
    live: BTreeMap<String, (Vec<u8>, Vec<u8>)>,
}

/// One person's copy.
struct Person {
    name: String,
    key: String,
    s: Session,
    disk: Disk,
    /// Their connection's number, while in the session.
    end: Option<usize>,
    /// Marks written since the document was last kept: a page that dies loses them, unless the
    /// others got them.
    fresh: BTreeSet<String>,
    /// Marks erased since then, as well: they may come back.
    fresh_erased: BTreeSet<String>,
    /// The marks of commits made outside that were in the text, for the story.
    git_marks: BTreeSet<String>,
    /// The files in conflict, for the story.
    torn: Vec<String>,
}

/// What everyone wrote.
#[derive(Default)]
struct Written {
    count: usize,
    /// Marks that must be in the text at the end, and the file each is in.
    kept: BTreeMap<String, String>,
    /// Marks deleted by someone: gone at the end.
    deleted: BTreeSet<String>,
    /// Comments and replies.
    comments: BTreeSet<String>,
    /// Marks nobody promises: written just before a page died, or in a file someone deleted.
    maybe: BTreeSet<String>,
}

struct World {
    rng: Rng,
    clock: Clock,
    net: Net,
    backend: Flaky,
    people: Vec<Person>,
    written: Written,
    files: usize,
    log: Vec<String>,
}

fn text_of(s: &Session, path: &str) -> Option<String> {
    let p = texcraft_engine::project::ProjectPath::new(path).ok()?;
    s.project().text(&p).ok().map(str::to_owned)
}

/// The text files of a copy.
fn files_of(s: &Session) -> BTreeMap<String, String> {
    s.project().files().filter_map(|(p, _)| Some((p.as_str().to_owned(), text_of(s, p.as_str())?))).collect()
}

/// The text files, and those deleted while someone typed in them, which anyone can have back.
fn texts_and_lost(s: &Session) -> BTreeMap<String, String> {
    let lost = s.live_lost().iter().map(|l| (format!("deleted {} {}", l.id, l.path), l.text.clone()));
    files_of(s).into_iter().chain(lost).collect()
}

/// The comments of a copy, as far as everyone must agree on them.
fn threads_of(s: &Session) -> BTreeMap<String, Value> {
    let threads = s.review().threads().iter().map(|t| {
        // Two written in the same millisecond have no order: the simulation's minutes are that short.
        let mut messages: Vec<[&str; 2]> = t.messages.iter().map(|m| [m.author.name.as_str(), m.text.as_str()]).collect();
        messages.sort();
        let a = &t.anchor;
        // In a deleted file, it is nowhere.
        let at = text_of(s, &a.path).map(|_| json!([a.path, a.start, a.end]));
        (t.id.to_string(), json!({"at": at, "open": t.is_open(), "messages": messages}))
    });
    threads.collect()
}

impl World {
    fn new(seed: u64, names: &[&str]) -> Result<Self, String> {
        let clock = Clock(Arc::new(AtomicU64::new(1_000_000)));
        let backend = Flaky { memory: Memory::new(), failing: Arc::default(), rng: Arc::new(Mutex::new(Rng(seed ^ 0xbeef))) };
        let net = Net::new(seed, clock.clone());
        let mut w = Self { rng: Rng(seed), clock, net, backend, people: Vec::new(), written: Written::default(), files: 0, log: Vec::new() };
        for (i, name) in names.iter().enumerate() {
            let mut p = Person {
                name: (*name).to_owned(),
                key: format!("{:02x}", 0xa1 + i).repeat(32),
                s: Session::with_backend(Box::new(texcraft_compile::Unavailable("tests".into()))),
                disk: Disk::default(),
                end: None,
                fresh: BTreeSet::new(),
                fresh_erased: BTreeSet::new(),
                git_marks: BTreeSet::new(),
                torn: Vec::new(),
            };
            w.start(&mut p);
            if i == 0 {
                p.s.execute("file.write", &json!({"path": "main.tex", "text": MAIN}))?;
                p.s.execute("project.save_as", &json!({"path": PROJECT}))?;
                p.s.live_share_with(Box::new(w.backend.clone()))?;
            } else {
                p.s.live_open_with(Box::new(w.backend.clone()))?;
            }
            w.people.push(p);
            w.settle_repository(i)?;
            w.people[i].s.execute("project.save_as", &json!({"path": PROJECT}))?;
            w.keep(i);
        }
        Ok(w)
    }

    /// A page of `p`'s: a new session over what their browser kept.
    fn start(&self, p: &mut Person) {
        let mut s = Session::with_backend(Box::new(texcraft_compile::Unavailable("tests".into())));
        s.set_author(Some(Author::new(p.name.clone(), p.key.clone())));
        let mut library = Library::default();
        if let Some(stored) = &p.disk.project {
            library.insert(PROJECT.to_owned(), stored.clone());
        }
        s.use_library(library);
        s.set_live_kept(p.disk.live.iter().map(|(id, (d, st))| (id.clone(), d.clone(), st.clone())).collect());
        let clock = self.clock.clone();
        s.set_live_clock(Arc::new(move || clock.now() as f64 / 1000.0));
        p.s = s;
    }

    /// The shell's part of a frame: what changed goes to the browser's storage.
    fn keep(&mut self, i: usize) {
        let p = &mut self.people[i];
        for change in p.s.take_library_changes() {
            match change {
                Change::Saved(_, stored) => p.disk.project = Some(*stored),
                Change::Thread { file, text, .. } => {
                    if let Some(stored) = &mut p.disk.project {
                        match text {
                            Some(t) => stored.review.insert(file, t),
                            None => stored.review.remove(&file),
                        };
                    }
                }
                _ => {}
            }
        }
        for (id, doc, state) in p.s.take_live_kept() {
            // The words that write holds are safe from now on; one made before they were is not.
            let mut held = texcraft_collab::Shared::new(1);
            if held.apply(&doc).is_ok() {
                let text: String = held.texts().into_values().collect::<Vec<_>>().join("\n");
                let has = |m: &String| words(&text).any(|w| w == m);
                p.fresh.retain(|m| !has(m));
                p.fresh_erased.retain(has);
            }
            p.disk.live.insert(id, (doc, state));
        }
    }

    /// One frame of copy `i`; its calls to the repository run to their end.
    fn frame(&mut self, i: usize) {
        self.people[i].s.live_step();
        while self.people[i].s.live_repo_busy() {
            std::thread::yield_now();
            self.people[i].s.live_step();
        }
        self.keep(i);
        // A commit made outside that touched what was typed live waits to be settled: said, not
        // merged.
        let torn = self.people[i].s.live_conflicts();
        if torn != self.people[i].torn {
            self.say(i, format!("has in conflict: {torn:?}"));
            self.people[i].torn.clone_from(&torn);
        }
        // `TEXCRAFT_STORM_MARK=ada12` says who has that mark, too.
        let traced = std::env::var("TEXCRAFT_STORM_MARK").ok();
        let marks: BTreeSet<String> = files_of(&self.people[i].s)
            .values()
            .flat_map(|t| words(t).filter(|w| w.starts_with("git") || traced.as_deref() == Some(*w)).map(str::to_owned).collect::<Vec<_>>())
            .collect();
        if marks != self.people[i].git_marks {
            let (gone, new): (Vec<_>, Vec<_>) =
                (self.people[i].git_marks.difference(&marks).collect(), marks.difference(&self.people[i].git_marks).collect());
            let told = format!("has now {new:?}, no more {gone:?}");
            self.say(i, told);
            self.people[i].git_marks = marks;
        }
        let git: Vec<String> = self.written.kept.iter().filter(|(m, _)| m.starts_with("git") && !torn.is_empty()).map(|(m, _)| m.clone()).collect();
        for mark in git {
            let there = texts_and_lost(&self.people[i].s).values().any(|t| words(t).any(|w| w == mark));
            if !there {
                self.say(i, format!("has a conflict with {mark}"));
                self.written.kept.remove(&mark);
                self.written.maybe.insert(mark);
            }
        }
    }

    fn settle_repository(&mut self, i: usize) -> Result<(), String> {
        for _ in 0..20 {
            self.frame(i);
        }
        match self.people[i].s.live_repo_status().and_then(|s| s.error.clone()) {
            Some(e) => Err(format!("{}: {e}", self.people[i].name)),
            None => Ok(()),
        }
    }

    /// Time passes: `ms` milliseconds, and a frame of everyone's.
    fn tick(&mut self, ms: u64) {
        self.clock.0.fetch_add(ms, Ordering::Relaxed);
        for i in 0..self.people.len() {
            self.frame(i);
        }
    }

    fn say(&mut self, i: usize, what: impl std::fmt::Display) {
        let at = self.clock.now() as f64 / 1000.0 - 1000.0;
        self.log.push(format!("{at:8.1} {:5} {what}", self.people[i].name));
    }

    fn online(&mut self, i: usize) {
        if self.people[i].end.is_some() || !self.people[i].s.live_project() {
            return;
        }
        let end = self.net.connect();
        let id = end.id;
        let name = self.people[i].name.clone();
        if let Err(e) = self.people[i].s.live_go_online(Box::new(end), vec!["wss://relay".into()], &name) {
            self.say(i, format!("could not go online: {e}"));
            return;
        }
        self.people[i].end = Some(id);
        self.say(i, format!("goes online as {}", self.people[i].s.live_me().map_or(0, |(id, _)| id)));
    }

    fn leave(&mut self, i: usize) {
        self.people[i].s.live_leave();
        self.people[i].end = None;
        self.say(i, "leaves the session");
    }

    fn mark(&mut self, i: usize) -> String {
        self.written.count += 1;
        format!("{}{}", self.people[i].name.to_lowercase(), self.written.count)
    }

    fn write(&mut self, i: usize) {
        let files: Vec<(String, String)> = files_of(&self.people[i].s).into_iter().collect();
        if files.is_empty() {
            return;
        }
        let (path, text) = files[self.rng.below(files.len())].clone();
        // Between words, so that marks stay whole.
        let mut places: Vec<usize> = text.chars().enumerate().filter(|(_, c)| c.is_whitespace()).map(|(n, _)| n).collect();
        places.push(0);
        let at = places[self.rng.below(places.len())];
        let mark = self.mark(i);
        let done = self.people[i].s.execute("file.edit", &json!({"path": path, "edits": [{"start": at, "end": at, "text": format!(" {mark} é")}]}));
        if done.is_ok() {
            self.say(i, format!("writes {mark} in {path}"));
            self.people[i].fresh.insert(mark.clone());
            self.written.kept.insert(mark, path);
        }
    }

    /// Deletes a mark that is in the copy's text.
    fn erase(&mut self, i: usize) {
        let files = files_of(&self.people[i].s);
        let here: Vec<(String, String)> = self
            .written
            .kept
            .iter()
            .filter(|(m, _)| !self.people[i].fresh.contains(*m))
            .filter_map(|(m, _)| Some((m.clone(), files.iter().find(|(_, t)| words(t).filter(|w| w == m).count() == 1)?.0.clone())))
            .collect();
        if here.is_empty() {
            return;
        }
        let (mark, path) = here[self.rng.below(here.len())].clone();
        let Some(byte) =
            files[&path].match_indices(&mark).map(|(b, _)| b).find(|b| !files[&path][b + mark.len()..].starts_with(|c: char| c.is_ascii_digit()))
        else {
            return;
        };
        let start = files[&path][..byte].chars().count();
        let edit = json!({"path": path, "edits": [{"start": start, "end": start + mark.chars().count(), "text": ""}]});
        if self.people[i].s.execute("file.edit", &edit).is_ok() {
            self.say(i, format!("erases {mark}"));
            self.written.kept.remove(&mark);
            self.people[i].fresh_erased.insert(mark.clone());
            self.written.deleted.insert(mark);
        }
    }

    fn comment(&mut self, i: usize) {
        let mark = self.mark(i);
        let threads: Vec<String> = threads_of(&self.people[i].s).into_keys().collect();
        let done = if !threads.is_empty() && self.rng.chance(50) {
            let id = &threads[self.rng.below(threads.len())];
            self.people[i].s.execute("review.reply", &json!({"id": id, "text": mark}))
        } else {
            let files: Vec<(String, String)> = files_of(&self.people[i].s).into_iter().filter(|(_, t)| t.chars().count() > 4).collect();
            if files.is_empty() {
                return;
            }
            let (path, text) = &files[self.rng.below(files.len())];
            let end = text.chars().count().min(14);
            self.people[i].s.execute("review.comment", &json!({"path": path, "start": 0, "end": end, "text": mark}))
        };
        if done.is_ok() {
            self.say(i, format!("comments {mark}"));
            self.written.comments.insert(mark);
        }
    }

    fn add_file(&mut self, i: usize) {
        self.files += 1;
        let (path, mark) = (format!("part{}.tex", self.files), self.mark(i));
        if self.people[i].s.execute("file.new", &json!({"path": path, "text": format!("{mark} \n")})).is_ok() {
            self.say(i, format!("adds {path} with {mark}"));
            self.people[i].fresh.insert(mark.clone());
            self.written.kept.insert(mark, path);
        }
    }

    /// A new file under one of a few names, so that others give theirs the same one.
    fn add_namesake(&mut self, i: usize) {
        let (path, mark) = (format!("same{}.tex", self.rng.below(3)), self.mark(i));
        if self.people[i].s.execute("file.new", &json!({"path": path, "text": format!("{mark} \n")})).is_ok() {
            self.say(i, format!("adds {path} with {mark}"));
            self.people[i].fresh.insert(mark.clone());
            self.written.kept.insert(mark, path);
        }
    }

    /// Any file, the main document too, renamed: to a new name or to one others may take.
    fn rename(&mut self, i: usize) {
        let files: Vec<String> = files_of(&self.people[i].s).into_keys().collect();
        if files.is_empty() {
            return;
        }
        let from = &files[self.rng.below(files.len())];
        self.files += 1;
        let to = if self.rng.chance(40) { format!("same{}.tex", self.rng.below(3)) } else { format!("sub/named{}.tex", self.files) };
        if self.people[i].s.execute("file.rename", &json!({"from": from, "to": to})).is_ok() {
            self.say(i, format!("renames {from} to {to}"));
        }
    }

    /// A file deleted, not the main document: what this copy saw in it goes; what others write
    /// there meanwhile must not.
    fn delete(&mut self, i: usize) {
        let main = self.people[i].s.project().main().map(|m| m.as_str().to_owned());
        let files: Vec<(String, String)> = files_of(&self.people[i].s).into_iter().filter(|(p, _)| Some(p) != main.as_ref()).collect();
        if files.is_empty() {
            return;
        }
        let (path, text) = &files[self.rng.below(files.len())];
        if self.people[i].s.execute("file.delete", &json!({"path": path})).is_ok() {
            self.say(i, format!("deletes {path}"));
            self.nobody_promises(text);
        }
    }

    /// The marks in `text` may be there at the end or not.
    fn nobody_promises(&mut self, text: &str) {
        for w in words(text) {
            if self.written.kept.remove(w).is_some() || self.written.deleted.remove(w) {
                self.written.maybe.insert(w.to_owned());
            }
        }
    }

    /// A file deleted while someone typed in it is brought back, or let go.
    fn settle_lost(&mut self, i: usize) {
        let Some(lost) = self.people[i].s.live_lost().first().cloned() else { return };
        let back = self.rng.chance(70);
        let command = if back { "live.restore_file" } else { "live.discard_file" };
        match self.people[i].s.execute(command, &json!({"id": lost.id})) {
            Ok(_) if back => self.say(i, format!("brings back {}", lost.path)),
            Ok(_) => {
                self.say(i, format!("lets {} go", lost.path));
                self.nobody_promises(&lost.text);
            }
            Err(e) => self.say(i, format!("could not settle {}: {e}", lost.path)),
        }
    }

    /// The window's autosave writes the files.
    fn save(&mut self, i: usize) {
        if let Err(e) = self.people[i].s.execute("project.write", &json!({})) {
            self.say(i, format!("could not save: {e}"));
        }
        self.keep(i);
    }

    /// The window's automatic version: a checkpoint, by whoever saves for all.
    fn checkpoint(&mut self, i: usize) {
        // By itself, or because someone presses Sync, whoever saves for all.
        let (command, params) =
            if self.rng.chance(50) { ("history.version", json!({"automatic": true})) } else { ("project.sync", json!({"background": true})) };
        if let Err(e) = self.people[i].s.execute(command, &params) {
            self.say(i, format!("could not make a version: {e}"));
        }
        let saver = self.status(i)["committer"].clone();
        self.say(i, format!("checkpoint (saves for all: {saver})"));
    }

    fn status(&mut self, i: usize) -> Value {
        self.people[i].s.execute("live.status", &json!({})).unwrap_or_default()
    }

    /// The page is loaded again: with a word to the others and a last save (a reload), or
    /// without (it died).
    fn reload(&mut self, i: usize, died: bool) {
        self.say(i, if died { "loses the page" } else { "reloads" });
        if died {
            let lost = std::mem::take(&mut self.people[i].fresh);
            for mark in lost {
                self.written.kept.remove(&mark);
                self.written.maybe.insert(mark);
            }
            for mark in std::mem::take(&mut self.people[i].fresh_erased) {
                self.written.deleted.remove(&mark);
                self.written.maybe.insert(mark);
            }
        } else {
            // As the shell does when the page is hidden.
            self.people[i].s.live_going_away();
            self.keep(i);
        }
        let mut p = self.people.remove(i);
        let was_online = p.end.take().is_some();
        self.start(&mut p);
        let opened = p.s.execute("project.open", &json!({"path": PROJECT}));
        let live = p.s.live_open_with(Box::new(self.backend.clone()));
        self.people.insert(i, p);
        if opened.is_err() || live.is_err() {
            self.say(i, format!("could not open again: {opened:?} {live:?}"));
        }
        self.frame(i);
        if was_online {
            self.online(i);
        }
    }

    /// Someone commits with git alone, on what the repository has.
    fn commit_outside(&mut self) {
        self.written.count += 1;
        let mark = format!("git{}", self.written.count);
        let last = {
            let store = lock(&self.backend.memory.store);
            store.outside.last().map(|(_, s)| s.clone()).or_else(|| store.checkpoints.last().map(|(_, s, _)| s.clone()))
        };
        let Some(Sources { mut files, main, owned_dirs }) = last else { return };
        // In the document, whatever it is called by now.
        let mut changed = None;
        for (path, bytes) in &mut files {
            let text = String::from_utf8_lossy(bytes);
            if text.contains("\\end{document}") {
                *bytes = text.replace("\\end{document}", &format!("\\end{{document}}\n% {mark} ")).into_bytes();
                changed = Some(path.clone());
                break;
            }
        }
        let Some(path) = changed else { return };
        self.backend.memory.edit_outside(Sources { files, main, owned_dirs });
        self.log.push(format!("         git   commits {mark} in {path}"));
        self.written.kept.insert(mark, path);
    }

    /// One thing happens.
    fn event(&mut self) {
        let i = self.rng.below(self.people.len());
        match self.rng.below(100) {
            0..35 => self.write(i),
            35..38 => self.add_namesake(i),
            38..41 => self.rename(i),
            41..43 => self.delete(i),
            43..45 => self.settle_lost(i),
            45..52 => self.erase(i),
            52..60 => self.comment(i),
            60..63 => self.add_file(i),
            63..70 => self.save(i),
            70..76 => self.checkpoint(i),
            76..81 => {
                if let Some(id) = self.people[i].end {
                    self.net.drop_connection(id);
                    self.say(i, "loses the connection");
                }
            }
            81..87 => {
                if let Some(id) = self.people[i].end {
                    self.net.reconnect(id);
                    self.say(i, "is connected again");
                }
            }
            87..90 => self.leave(i),
            90..94 => self.online(i),
            94..96 => self.reload(i, false),
            96..98 => self.reload(i, true),
            98..99 => self.commit_outside(),
            _ => {
                let p = if self.rng.chance(50) { 0 } else { 30 };
                self.backend.failing.store(p, Ordering::Relaxed);
            }
        }
    }

    /// The weather clears; everyone comes online, and time passes.
    fn heal(&mut self) {
        self.net.weather(0, 0, 50);
        self.backend.failing.store(0, Ordering::Relaxed);
        for i in 0..self.people.len() {
            if let Some(id) = self.people[i].end {
                self.net.reconnect(id);
            }
            self.online(i);
        }
        for _ in 0..400 {
            self.tick(500);
        }
        for i in 0..self.people.len() {
            self.checkpoint(i);
        }
        for _ in 0..300 {
            self.tick(500);
        }
    }

    /// What must hold once the weather has cleared.
    fn check(&mut self) -> Result<(), String> {
        let n = self.people.len();
        let texts = files_of(&self.people[0].s);
        let whole = texts_and_lost(&self.people[0].s);
        let threads = threads_of(&self.people[0].s);
        for i in 1..n {
            let there = files_of(&self.people[i].s);
            if there != texts {
                return Err(format!("{} and {} have different texts:\n{texts:#?}\n{there:#?}", self.people[0].name, self.people[i].name));
            }
            let there = texts_and_lost(&self.people[i].s);
            if there != whole {
                return Err(format!(
                    "{} and {} have different files to bring back:\n{whole:#?}\n{there:#?}",
                    self.people[0].name, self.people[i].name
                ));
            }
            let there = threads_of(&self.people[i].s);
            if there != threads {
                let odd = |a: &BTreeMap<String, Value>, b: &BTreeMap<String, Value>| {
                    a.iter().filter(|(id, t)| b.get(*id) != Some(t)).map(|(id, t)| format!("{id}: {t}")).collect::<Vec<_>>().join("\n")
                };
                let (here, there) = (odd(&threads, &there), odd(&there, &threads));
                return Err(format!(
                    "{} and {} have different comments:\n{here}\n--\n{there}\nmain.tex: {:?}",
                    self.people[0].name,
                    self.people[i].name,
                    texts.get("main.tex")
                ));
            }
        }
        self.check_written(&texts, &whole)?;
        let said: Vec<String> = threads
            .values()
            .flat_map(|t| t["messages"].as_array().cloned().unwrap_or_default())
            .filter_map(|m| m[1].as_str().map(str::to_owned))
            .collect();
        for c in &self.written.comments {
            let times = said.iter().filter(|s| *s == c).count();
            if times != 1 {
                return Err(format!("the comment {c} is there {times} times"));
            }
        }
        let mut savers = Vec::new();
        for i in 0..n {
            let status = self.status(i);
            if !status["error"].is_null() {
                return Err(format!("{} is left with a problem: {}", self.people[i].name, status["error"]));
            }
            if status["committer"] == json!(true) {
                savers.push(self.people[i].name.clone());
            }
            let mut seen: Vec<String> = self.people[i].s.live_peers().into_iter().map(|p| p.name).collect();
            seen.sort();
            let mut others: Vec<String> = self.people.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, p)| p.name.clone()).collect();
            others.sort();
            if seen != others {
                return Err(format!("{} sees {seen:?}, not {others:?}", self.people[i].name));
            }
        }
        if savers.len() != 1 {
            return Err(format!("{savers:?} save for all, not one of them"));
        }
        // What the repository holds: its files, and its document for someone new.
        let sources = lock(&self.backend.memory.store).checkpoints.last().map(|(_, s, _)| s.clone()).unwrap_or_default();
        let sources: BTreeMap<String, String> =
            sources.files.into_iter().filter(|(p, _)| p.ends_with(".tex")).map(|(p, b)| (p, String::from_utf8_lossy(&b).into_owned())).collect();
        if sources != texts {
            return Err(format!("the repository's files are not the text:\n{sources:#?}\n{texts:#?}"));
        }
        let mut new = Session::with_backend(Box::new(texcraft_compile::Unavailable("tests".into())));
        new.set_author(Some(Author::new("New", "ff".repeat(32))));
        new.live_open_with(Box::new(self.backend.memory.clone()))?;
        new.live_repo_wait(10.0);
        if files_of(&new) != texts {
            return Err(format!("someone who opens the project now has another text:\n{:#?}\n{texts:#?}", files_of(&new)));
        }
        if texts_and_lost(&new) != whole {
            return Err(format!("someone who opens the project now has other files to bring back:\n{:#?}\n{whole:#?}", texts_and_lost(&new)));
        }
        if threads_of(&new) != threads {
            return Err(format!("someone who opens the project now has other comments:\n{:#?}\n{threads:#?}", threads_of(&new)));
        }
        Ok(())
    }

    /// `texts` are the files, `whole` those and the deleted ones to have back.
    fn check_written(&self, texts: &BTreeMap<String, String>, whole: &BTreeMap<String, String>) -> Result<(), String> {
        let times = |texts: &BTreeMap<String, String>, m: &str| texts.values().flat_map(|t| words(t)).filter(|w| *w == m).count();
        for (m, path) in &self.written.kept {
            // In a file, or, when that was deleted by someone who had not seen it, to have back.
            let n = times(texts, m);
            if n > 1 || n == 0 && times(whole, m) == 0 {
                return Err(format!("{m} ({path}) is {n} times in everyone's text"));
            }
        }
        if let Some(m) = self.written.deleted.iter().find(|m| times(texts, m) > 0) {
            return Err(format!("{m} was erased and is in everyone's text"));
        }
        if let Some(m) = self.written.maybe.iter().find(|m| times(texts, m) > 1) {
            return Err(format!("{m} is doubled in everyone's text"));
        }
        Ok(())
    }
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty())
}

/// One story: `steps` things happen to `names`, then the weather clears.
fn storm(seed: u64, names: &[&str], steps: usize) -> Result<(), String> {
    let mut w = World::new(seed, names)?;
    for i in 0..names.len() {
        w.online(i);
    }
    for _ in 0..steps {
        if w.rng.chance(5) {
            let (loss, twice, delay) = (w.rng.below(40) as u64, w.rng.below(20) as u64, w.rng.below(3000));
            w.net.weather(loss, twice, delay);
        }
        w.event();
        // Mostly a moment; now and then, long enough for a silent copy to be taken for gone.
        let ms = if w.rng.chance(3) { 40_000 } else { 50 + w.rng.below(1500) as u64 };
        w.tick(ms);
    }
    w.heal();
    w.check().map_err(|e| {
        let told = w
            .log
            .iter()
            .rev()
            .take(if std::env::var_os("TEXCRAFT_STORM_MARK").is_some() { 2000 } else { 80 })
            .rev()
            .cloned()
            .collect::<Vec<_>>()
            .join("\n");
        format!("seed {seed}: {e}\n--- what happened\n{told}")
    })
}

/// The seeds to run: `TEXCRAFT_STORM_SEEDS` (one, or `from..to`), or `usual`.
fn seeds(usual: std::ops::Range<u64>) -> std::ops::Range<u64> {
    let Ok(asked) = std::env::var("TEXCRAFT_STORM_SEEDS") else { return usual };
    match asked.split_once("..") {
        Some((a, b)) => a.parse().unwrap_or(0)..b.parse().unwrap_or(0),
        None => asked.parse().map_or(usual, |n: u64| n..n + 1),
    }
}

/// Runs `story` for each of `seeds`, several at a time; says which failed, the first in full.
fn run(seeds: std::ops::Range<u64>, story: impl Fn(u64) -> Result<(), String> + Sync) -> Result<(), String> {
    let next = AtomicU64::new(seeds.start);
    let failed = Mutex::new(BTreeMap::new());
    let workers = std::thread::available_parallelism().map_or(2, usize::from).min(8);
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    let seed = next.fetch_add(1, Ordering::Relaxed);
                    if seed >= seeds.end {
                        return;
                    }
                    let ended = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| story(seed)));
                    if let Err(e) = ended.unwrap_or_else(|_| Err(format!("seed {seed}: it panicked"))) {
                        lock(&failed).insert(seed, e);
                    }
                }
            });
        }
    });
    let failed = lock(&failed);
    match failed.iter().next() {
        None => Ok(()),
        Some((_, first)) => {
            let each: Vec<String> =
                failed.iter().map(|(s, e)| format!("{s}: {}", e.lines().next().unwrap_or_default().chars().take(160).collect::<String>())).collect();
            Err(format!("{} of {} stories failed\n{}\n\n{first}", failed.len(), seeds.end - seeds.start, each.join("\n")))
        }
    }
}

#[test]
fn a_storm_of_two_loses_and_doubles_nothing() -> Result<(), String> {
    run(seeds(0..12), |seed| storm(seed, &["Ada", "Bob"], 120))
}

#[test]
fn a_storm_of_four_loses_and_doubles_nothing() -> Result<(), String> {
    run(seeds(100..108), |seed| storm(seed, &["Ada", "Bob", "Cleo", "Dan"], 160))
}
