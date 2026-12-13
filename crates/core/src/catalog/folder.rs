//! On-demand catalogues shared by folders and search. Only one source
//! runs at a time. Search schedules a single pass, never a periodic refresh.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use super::{Channel, Folder, Play, by_start};
use crate::language::{Language, Localized};
use crate::log::log;
use crate::net::Client;
use crate::source::run::{Cause, Engine, Failure, MAX_ANSWER_BYTES, Outcome, Request};
use crate::source::{Item, Selection};
use crate::text;

/// Successful and failed lookups both have a cooldown.
pub const AGE: Duration = Duration::from_secs(2 * 60);
const SEARCH_DELAY: Duration = Duration::from_millis(500);
const BETWEEN_SOURCES: Duration = Duration::from_secs(1);

type Catalogue = Result<Vec<Channel>, Failure>;

#[derive(Debug)]
pub struct Update {
    pub folder: Folder,
    pub outcome: Catalogue,
}

struct Running {
    folder: Folder,
    reply: Receiver<Catalogue>,
    cancel: Arc<AtomicBool>,
    search: bool,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

#[derive(Default)]
pub struct Folders {
    cache: HashMap<String, (Instant, Catalogue)>,
    running: Option<Running>,
    /// An explicitly opened folder takes precedence over search.
    requested: Option<Folder>,
    pending: VecDeque<Folder>,
    search: Option<HashSet<String>>,
    earliest: Option<Instant>,
}

impl Folders {
    /// Open a folder explicitly. Only this session's fresh events can appear.
    pub fn open(&mut self, folder: &Folder) -> Option<Vec<Channel>> {
        self.refresh(folder);
        self.events(folder)
    }

    pub(super) fn events(&self, folder: &Folder) -> Option<Vec<Channel>> {
        let (at, result) = self.cache.get(&folder.cache_key)?;
        if at.elapsed() >= AGE {
            return None;
        }
        result.as_ref().ok().cloned()
    }

    fn prune(&mut self) {
        self.cache.retain(|_, (at, _)| at.elapsed() < AGE);
    }

    fn running(&self, key: &str) -> bool {
        self.running.as_ref().is_some_and(|r| r.folder.cache_key == key && !r.cancel.load(Ordering::Relaxed))
    }

    pub fn refresh(&mut self, folder: &Folder) -> bool {
        self.prune();
        if self.cache.contains_key(&folder.cache_key) || self.running(&folder.cache_key)
            || self.requested.as_ref().is_some_and(|f| f.cache_key == folder.cache_key)
        {
            return false;
        }
        self.requested = Some(folder.clone());
        self.start_next();
        true
    }

    /// Returns true when the caller needs a fresh index for a new search.
    pub fn edit_query<'a>(&mut self, query: &str, list: impl Iterator<Item = &'a Channel>) -> bool {
        if !super::search::has_words(query) {
            self.end_search();
            return false;
        }
        self.begin_search(list)
    }

    /// The first non-empty query schedules the folders of the active list.
    /// Further edits filter locally, even after the last source answers.
    fn begin_search<'a>(&mut self, list: impl Iterator<Item = &'a Channel>) -> bool {
        if self.searching() {
            return false;
        }
        self.prune();
        let mut keys = HashSet::new();
        for channel in list {
            let Ok(Play::Folder(folder)) = &channel.play else { continue };
            if keys.insert(folder.cache_key.clone()) && !self.cache.contains_key(&folder.cache_key)
                && !self.running(&folder.cache_key)
            {
                self.pending.push_back(folder.clone());
            }
        }
        self.search = Some(keys);
        self.earliest = self.earliest.max(Some(Instant::now() + SEARCH_DELAY));
        true
    }

    /// A startup refresh can finish while the viewer is already searching.
    /// Keep a running request for a source still in the new list.
    pub fn list_changed(&mut self, list: &[Channel]) {
        if self.search.take().is_none() {
            return;
        }
        self.pending.clear();
        self.begin_search(list.iter());
        if let Some(running) = &self.running && running.search
            && !self.search.as_ref().is_some_and(|keys| keys.contains(&running.folder.cache_key))
        {
            running.cancel.store(true, Ordering::Relaxed);
        }
    }

    /// No pending work from the home screen should follow a viewing.
    pub fn stop_loading(&mut self) {
        self.end_search();
        self.requested = None;
        if let Some(running) = &self.running {
            running.cancel.store(true, Ordering::Relaxed);
        }
    }

    /// Drop queued work immediately. A request on the wire can finish,
    /// but the source engine checks cancellation before each further step.
    pub fn end_search(&mut self) {
        self.search = None;
        self.pending.clear();
        if let Some(running) = &self.running && running.search {
            running.cancel.store(true, Ordering::Relaxed);
        }
    }

    pub fn searching(&self) -> bool {
        self.search.is_some()
    }

    /// The display name of the source currently being searched. Queued
    /// sources have not been contacted yet.
    pub fn search_source(&self) -> Option<&str> {
        let keys = self.search.as_ref()?;
        let running = self.running.as_ref()?;
        if running.cancel.load(Ordering::Relaxed) || !keys.contains(&running.folder.cache_key) {
            return None;
        }
        Some(&running.folder.source.name)
    }

    pub fn search_status(&self, language: Language) -> Option<String> {
        let keys = self.search.as_ref()?;
        if let Some(source) = self.search_source() {
            return Some(text!(language, "search-source", source = source));
        }
        if !self.pending.is_empty() {
            return Some(text!(language, "search-loading"));
        }
        keys.iter().any(|key| self.cache.get(key).is_some_and(|(_, result)| result.is_err()))
            .then(|| text!(language, "search-unavailable"))
    }

    fn start_next(&mut self) {
        if self.running.is_some() {
            return;
        }
        let (folder, search) = if let Some(folder) = self.requested.take() {
            (folder, false)
        } else {
            if self.earliest.is_some_and(|at| Instant::now() < at) {
                return;
            }
            let Some(folder) = self.pending.pop_front() else { return };
            (folder, true)
        };
        self.running = Some(ask(folder, search));
    }

    pub fn poll(&mut self) -> Option<Update> {
        self.start_next();
        let result = match self.running.as_ref()?.reply.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err(failure("catalogue worker stopped".into())),
        };
        let running = self.running.take()?;
        let folder = &running.folder;
        self.earliest = Some(Instant::now() + BETWEEN_SOURCES);
        if matches!(&result, Err(error) if error.outcome == Outcome::Cancelled) {
            return None;
        }
        self.pending.retain(|f| f.cache_key != folder.cache_key);
        self.requested.take_if(|f| f.cache_key == folder.cache_key);
        self.cache.insert(folder.cache_key.clone(), (Instant::now(), result.clone()));
        if self.requested.as_ref().is_some_and(|next| next.name == folder.name && next.cache_key != folder.cache_key) {
            return None;
        }
        Some(Update { folder: folder.clone(), outcome: result })
    }

    pub fn status(&self, folder: &Folder, empty: bool, language: Language) -> Option<String> {
        if empty && (self.running(&folder.cache_key) || self.requested.as_ref().is_some_and(|f| f.cache_key == folder.cache_key)) {
            return Some(text!(language, "folder-loading"));
        }
        match self.cache.get(&folder.cache_key) {
            Some((_, Err(error))) if empty => Some(text!(language, "folder-unavailable", reason = error.text(language))),
            Some((_, Err(error))) => Some(text!(language, "folder-saved", reason = error.text(language))),
            _ if empty => Some(text!(language, "folder-empty")),
            _ => None,
        }
    }
}

fn ask(folder: Folder, search: bool) -> Running {
    let (send, reply) = channel();
    let running = Running { folder: folder.clone(), reply, cancel: Arc::default(), search };
    let cancel = running.cancel.clone();
    if let Err(error) = std::thread::Builder::new().name("catalogue".into()).spawn(move || {
        let _ = send.send(read(&folder, &cancel));
    }) {
        log!("catalogue thread not started: {error}");
    }
    running
}

fn read(folder: &Folder, cancel: &AtomicBool) -> Catalogue {
    let client = Client::new().map_err(failure)?;
    let fetch = |r: &Request| client.send(r.method, &r.url, &r.headers, r.body.as_deref(), MAX_ANSWER_BYTES);
    let items = Engine::new(&folder.source, &folder.device, fetch, || cancel.load(Ordering::Relaxed)).catalogue()?;
    Ok(channels_of(folder, items))
}

/// Why no request could be made, as the system says.
fn failure(detail: String) -> Failure {
    Failure { outcome: Outcome::NetworkError, at: "catalogue".into(), cause: Cause::Problem(detail) }
}

/// The items of a source's catalogue as channels of `folder`'s source:
/// those with a start time first, by time, then the others in the
/// catalogue's order.
fn channels_of(folder: &Folder, items: Vec<Item>) -> Vec<Channel> {
    let mut channels: Vec<Channel> = items
        .into_iter()
        .map(|item| Channel {
            name: item.fields.get("title").cloned(),
            logo: item.fields.get("logo").cloned(),
            group: item.fields.get("group").cloned(),
            starts_at: item.starts_at(),
            play: Ok(Play::item(Selection { source: folder.source.clone(), item, device: folder.device.clone(), candidate: None })),
        })
        .collect();
    by_start(&mut channels);
    channels
}

#[cfg(test)]
mod tests;
