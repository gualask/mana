//! The copies of the list in the data directory: the list and the URL it
//! came from, each M3U list it includes, and the URL chosen; and the
//! download that writes them.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use url::Url;

use super::{Failure, Job, Outcome, Update, list_url};
use crate::catalog::device::Device;
use crate::catalog::list::{self, Entry, List};
use crate::catalog::{COPIES, Channel, ChannelError, Folder, Play, cache_hash, m3u, save, url_file_name};
use crate::language::Language;
use crate::log::log;
use crate::net::{self, Client, loggable};

type Inclusions = BTreeMap<String, u64>;

/// Chosen URL, downloaded URL, TOML and the content hash of each M3U by
/// URL. The snapshot is replaced only after all referenced files exist.
type Snapshot = (Option<String>, String, String, Inclusions);
const SNAPSHOT: &str = "snapshot.json";

/// Files from versions before the snapshot, read until the first commit.
const LIST_COPY: &str = "list.toml";
const LIST_URL: &str = "list.url";
/// The URL chosen, kept across power-offs.
const CHOSEN_URL: &str = "chosen.url";
/// The extension of the copies of the included M3U lists.
const M3U_COPY: &str = ".m3u";
/// Unavailable channels named in the log, before only counting them.
const LOGGED_UNAVAILABLE: usize = 10;

/// The copies in their folder, and the device identifier for the sources.
pub(super) struct Copies {
    dir: PathBuf,
    device: Arc<Device>,
    chosen: Option<Url>,
    initial: Option<(String, String)>,
    inclusions: Option<Inclusions>,
}

impl Copies {
    /// The copies kept in `dir`, the data directory, which also keeps the
    /// device identifier.
    pub(super) fn new(dir: &Path) -> Self {
        let device = Arc::new(Device::new(dir.to_path_buf()));
        let dir = dir.join(COPIES);
        let read = |file: &str| std::fs::read_to_string(dir.join(file)).ok();
        let (choice, initial, inclusions) = match read(SNAPSHOT) {
            Some(data) => restore(&data).map(|(choice, from, text, files)| {
                (choice, Some((from, text)), Some(files))
            }).unwrap_or_default(),
            None => (read(CHOSEN_URL), read(LIST_URL).zip(read(LIST_COPY)), None),
        };
        let chosen = choice.and_then(|text| list_url(&text).inspect_err(|e| log!("list chosen not valid: {e}")).ok());
        Self { dir, device, chosen, initial, inclusions }
    }

    pub(super) fn run(&mut self, job: &Job) -> Update {
        let outcome = self.download(&job.url, job.chosen);
        Update { ticket: job.ticket, url: job.url.clone(), outcome }
    }

    pub(super) fn chosen(&self) -> Option<Url> {
        self.chosen.clone()
    }

    /// Consume the startup copy once, discarding it when the configured URL differs.
    pub(super) fn take_initial(&mut self, url: Option<&Url>) -> Option<Vec<Channel>> {
        let (from, text) = self.initial.take()?;
        if url.is_some_and(|url| url.as_str() != from.trim()) {
            return None;
        }
        let list = self.parse(&text).inspect_err(|e| log!("saved list not valid: {e}")).ok()?;
        let channels = self.assemble(list, |url| self.copy_of(url));
        log!("saved list: {} channels", channels.len());
        Some(channels)
    }

    /// The list at `url`, with its inclusions, saved when it is TOML.
    fn download(&mut self, url: &Url, chosen: bool) -> Outcome {
        let (client, text, list) = match self.fetch_list(url) {
            Ok(fetched) => fetched,
            Err(reason) => {
                log!("list from {} not updated: {reason}", loggable(url));
                return Outcome::Failed(reason);
            }
        };
        if chosen {
            self.chosen = Some(url.clone());
            log!("list chosen: {}", loggable(url));
        }
        let (channels, files) = self.download_channels(&client, list);
        let kept = files.is_some_and(|files| self.commit(url, text, files));
        log!("list from {} updated: {} channels", loggable(url), channels.len());
        Outcome::Channels { channels, kept }
    }

    /// The channels are usable even if an inclusion could not be saved.
    /// Only a complete set of files can back the next snapshot.
    fn download_channels(&self, client: &Client, list: List) -> (Vec<Channel>, Option<Inclusions>) {
        let mut files = Inclusions::new();
        let mut complete = true;
        let channels = self.assemble(list, |url| {
            let text = self.download_included(client, url)?;
            let hash = cache_hash(&text);
            complete &= save(&self.dir, &inclusion_name(hash), &text);
            files.insert(url.to_string(), hash);
            Some(text)
        });
        (channels, complete.then_some(files))
    }

    /// Publish only once all content-addressed copies exist. The previous
    /// snapshot and its files remain usable if publication fails.
    fn commit(&mut self, url: &Url, text: String, files: Inclusions) -> bool {
        let snapshot: Snapshot = (self.chosen.as_ref().map(Url::to_string), url.to_string(), text, files);
        if !serde_json::to_string(&snapshot).is_ok_and(|data| save(&self.dir, SNAPSHOT, &data)) {
            return false;
        }
        let (_, _, _, files) = snapshot;
        if self.inclusions.is_none() {
            for file in [CHOSEN_URL, LIST_URL, LIST_COPY] {
                drop(std::fs::remove_file(self.dir.join(file)));
            }
        }
        self.forget_others(&files);
        self.inclusions = Some(files);
        true
    }

    /// The client, the text at `url` and its list, when the text is TOML.
    fn fetch_list(&self, url: &Url) -> Result<(Client, String, List), Failure> {
        let client = Client::new().map_err(Failure::Client)?;
        let text = fetch(&client, url)?;
        let list = self.parse(&text).map_err(Failure::List)?;
        Ok((client, text, list))
    }

    /// The M3U list at `url`, when it has channels; else its saved
    /// copy, if any.
    fn download_included(&self, client: &Client, url: &Url) -> Option<String> {
        match fetch(client, url) {
            Ok(text) if !m3u::parse(&text).is_empty() => Some(text),
            outcome => {
                let reason = outcome.err().map_or_else(|| "no channels".into(), |e| e.to_string());
                log!("included list {} not downloaded: {reason}", loggable(url));
                self.copy_of(url).inspect(|_| log!("included list {} from the saved copy", loggable(url)))
            }
        }
    }

    fn parse(&self, text: &str) -> Result<List, list::Error> {
        let device = self.device.clone();
        list::parse(text, move || device.id().map(str::to_string))
    }

    /// The list's channels, each M3U inclusion replaced by the channels of
    /// the text `included` gives for it, left out when it gives none, and
    /// each source's catalogue by its folder. Logs what was left out and
    /// the channels that cannot be played.
    fn assemble(&self, list: List, mut included: impl FnMut(&Url) -> Option<String>) -> Vec<Channel> {
        let mut skipped = list.skipped;
        let channels: Vec<Channel> = list
            .entries
            .into_iter()
            .flat_map(|entry| match entry {
                Entry::Channel(channel) => vec![channel],
                Entry::Include(url) => included(&url).map(|text| m3u::parse(&text)).unwrap_or_else(|| {
                    skipped.push(format!("included list {} skipped", loggable(&url)));
                    Vec::new()
                }),
                Entry::Folder(folder) => vec![folder_channel(folder)],
            })
            .collect();
        log_left_out(&skipped, &channels);
        channels
    }

    /// The saved copy of the M3U list at `url`.
    fn copy_of(&self, url: &Url) -> Option<String> {
        let name = match &self.inclusions {
            Some(files) => inclusion_name(*files.get(url.as_str())?),
            None => url_file_name(url.as_str(), M3U_COPY),
        };
        std::fs::read_to_string(self.dir.join(name)).ok()
    }

    /// Remove unused M3U files and legacy catalogues after committing the list.
    fn forget_others(&self, files: &Inclusions) {
        let included: HashSet<_> = files.values().copied().map(inclusion_name).collect();
        let Ok(entries) = std::fs::read_dir(&self.dir) else { return };
        for path in entries.filter_map(|e| e.ok().map(|e| e.path())) {
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            if (name.ends_with(M3U_COPY) || name.ends_with(".catalogue.json")) && !included.contains(&name) {
                drop(std::fs::remove_file(&path));
            }
        }
    }
}

fn inclusion_name(hash: u64) -> String {
    format!("{hash:016x}{M3U_COPY}")
}

fn restore(data: &str) -> Option<Snapshot> {
    serde_json::from_str(data).inspect_err(|e| log!("saved list snapshot not valid: {e}")).ok()
}

/// Logs what the list left out, and the channels that cannot be played.
fn log_left_out(skipped: &[String], channels: &[Channel]) {
    skipped.iter().for_each(|reason| log!("list: {reason}"));
    let unavailable: Vec<(&Channel, &ChannelError)> =
        channels.iter().filter_map(|c| c.play.as_ref().err().map(|error| (c, error))).collect();
    for (channel, error) in unavailable.iter().take(LOGGED_UNAVAILABLE) {
        log!("list: {} unavailable: {error}", channel.title(Language::English));
    }
    if unavailable.len() > LOGGED_UNAVAILABLE {
        log!("list: {} more channels unavailable", unavailable.len() - LOGGED_UNAVAILABLE);
    }
}

/// The row of `folder`: the source's name, opened to show its catalogue.
fn folder_channel(folder: Folder) -> Channel {
    let name = Some(folder.source.name.clone());
    Channel { name, logo: None, group: None, starts_at: None, play: Ok(Play::Folder(folder)) }
}

/// The text at `url`, of at most MAX_TEXT_BYTES.
fn fetch(client: &Client, url: &Url) -> Result<String, Failure> {
    let body = client.get(url, net::MAX_TEXT_BYTES).map_err(Failure::Network)?;
    String::from_utf8(body).map_err(|_| Failure::NotUtf8)
}
