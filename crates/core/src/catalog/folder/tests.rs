use std::time::{Duration, Instant};

use super::*;
use crate::catalog::list::{self, Entry};
use crate::catalog::update::tests::{answer, serve, with_catalogue};
use crate::language::Language::English;
use crate::source::run::Outcome;

const EVENTS: &str = r#"[
  {"id": "late", "title": "Late", "time": "2026-11-23 22:00:00", "signals": [1]},
  {"id": "none", "title": "No signals", "time": "2026-11-23 18:00:00", "signals": []},
  {"id": "early", "title": "Early", "time": "2026-11-23 20:30:00", "signals": [1, 2]}
]"#;

/// The folder of the events source served at `address`.
fn folder(address: &str) -> Folder {
    let list = list::parse(&with_catalogue(address, &[]), || Some("d-1".into())).unwrap();
    let Some(Entry::Folder(folder)) = list.entries.into_iter().next() else { panic!("no folder") };
    folder
}

/// The next answer of a source, once it came.
fn answered(folders: &mut Folders) -> Update {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(update) = folders.poll() {
            return update;
        }
        assert!(Instant::now() < deadline, "no answer");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn names(channels: &[Channel]) -> Vec<&str> {
    channels.iter().map(|c| c.name.as_deref().unwrap_or("")).collect()
}

#[test]
fn opening_a_folder_reads_its_catalogue_events_with_signals_by_time() {
    let (address, answers) = serve();
    answer(&answers, "/events.json", 200, EVENTS);
    let folder = folder(&address);
    let mut folders = Folders::default();
    assert_eq!(folders.open(&folder), None, "no copy yet");
    assert!(folders.running(&folder.cache_key));
    let channels = answered(&mut folders).outcome.unwrap();
    assert!(!folders.running(&folder.cache_key));
    assert_eq!(names(&channels), ["Early", "Late"]);
    assert_eq!(channels[0].starts_at, crate::source::date::instant("2026-11-23T12:30:00Z"));
    let Ok(Play::Source(selection)) = &channels[0].play else { panic!("{:?}", channels[0].play) };
    assert_eq!((selection.item.fields["id"].as_str(), selection.device.as_str()), ("early", "d-1"));
    // Opened again within AGE: the copy, without asking.
    assert_eq!(names(&folders.open(&folder).unwrap()), ["Early", "Late"]);
    assert!(!folders.running(&folder.cache_key));
}

#[test]
fn only_fresh_catalogues_in_this_session_are_reused() {
    let (address, answers) = serve();
    answer(&answers, "/events.json", 200, EVENTS);
    let folder = folder(&address);
    let mut folders = Folders::default();
    folders.open(&folder);
    answered(&mut folders).outcome.unwrap();
    // A new session starts with no events.
    let mut folders = Folders::default();
    assert!(folders.open(&folder).is_none());
    assert!(folders.running(&folder.cache_key));
    assert!(!folders.refresh(&folder), "asked once at a time");
    answered(&mut folders).outcome.unwrap();
    assert!(!folders.refresh(&folder), "fresh");
    folders.cache.get_mut(&folder.cache_key).unwrap().0 -= AGE;
    assert!(folders.refresh(&folder), "old");
}

#[test]
fn a_source_that_fails_never_returns_stale_events() {
    let (address, answers) = serve();
    answer(&answers, "/events.json", 200, EVENTS);
    let folder = folder(&address);
    let mut folders = Folders::default();
    folders.open(&folder);
    answered(&mut folders).outcome.unwrap();
    answer(&answers, "/events.json", 503, "");
    folders.cache.get_mut(&folder.cache_key).unwrap().0 -= AGE;
    assert!(folders.refresh(&folder));
    let failure = answered(&mut folders).outcome.unwrap_err();
    assert_eq!((failure.outcome, failure.at.as_str()), (Outcome::NetworkError, "catalogue.page"));
    assert!(folders.open(&folder).is_none());
    assert!(!folders.refresh(&folder));
}

#[test]
fn a_folder_says_why_its_source_failed_until_it_answers_again() {
    let (address, answers) = serve();
    answer(&answers, "/events.json", 503, "");
    let folder = folder(&address);
    let mut folders = Folders::default();
    let status = |folders: &Folders, empty| folders.status(&folder, empty, English);
    folders.open(&folder);
    assert_eq!(status(&folders, true).as_deref(), Some("Looking for the events…"));
    answered(&mut folders);
    let unavailable = status(&folders, true).unwrap();
    assert!(unavailable.starts_with("Events unavailable: "), "{unavailable}");
    // Opened again within AGE: the failure, without asking.
    folders.open(&folder);
    assert!(!folders.running(&folder.cache_key));
    assert_eq!(status(&folders, true), Some(unavailable));
    answer(&answers, "/events.json", 200, EVENTS);
    folders.cache.get_mut(&folder.cache_key).unwrap().0 -= AGE;
    folders.refresh(&folder);
    answered(&mut folders).outcome.unwrap();
    assert_eq!(status(&folders, false), None);
    answer(&answers, "/events.json", 503, "");
    folders.cache.get_mut(&folder.cache_key).unwrap().0 -= AGE;
    assert!(folders.refresh(&folder));
    answered(&mut folders);
    let saved = status(&folders, false).unwrap();
    assert!(saved.starts_with("Events of the saved copy: "), "{saved}");
    answer(&answers, "/events.json", 200, "[]");
    folders.cache.get_mut(&folder.cache_key).unwrap().0 -= AGE;
    assert!(folders.refresh(&folder));
    answered(&mut folders).outcome.unwrap();
    assert_eq!(status(&folders, true).as_deref(), Some("No events now"));
}

#[test]
fn same_name_different_catalogues_never_share_events_or_freshness() {
    let (a, first) = serve();
    let (b, second) = serve();
    answer(&first, "/events.json", 200, EVENTS);
    answer(&second, "/events.json", 200, &EVENTS.replace("Early", "New"));
    let mut folders = Folders::default();
    folders.open(&folder(&a));
    answered(&mut folders).outcome.unwrap();
    assert!(folders.open(&folder(&b)).is_none());
    assert!(folders.running(&folder(&b).cache_key));
    assert_eq!(names(&answered(&mut folders).outcome.unwrap()), ["New", "Late"]);
    assert_eq!(names(&folders.events(&folder(&a)).unwrap()), ["Early", "Late"]);
    assert_eq!(names(&folders.events(&folder(&b)).unwrap()), ["New", "Late"]);
}

#[test]
fn a_late_reply_cannot_replace_the_new_catalogue() {
    let (a, first) = serve();
    let (b, second) = serve();
    answer(&first, "/events.json", 503, "");
    answer(&second, "/events.json", 200, EVENTS);
    let mut folders = Folders::default();
    folders.open(&folder(&a));
    folders.open(&folder(&b));
    assert_eq!(names(&answered(&mut folders).outcome.unwrap()), ["Early", "Late"]);
    assert_eq!(folders.status(&folder(&b), false, English), None);
}

fn row(folder: Folder) -> Channel {
    Channel { name: None, group: None, logo: None, starts_at: None, play: Ok(Play::Folder(folder)) }
}

#[test]
fn search_visits_unopened_sources_once_in_sequence_and_reuses_failures() {
    use crate::catalog::search::Index;
    let (a, first) = serve();
    let (b, second) = serve();
    answer(&first, "/events.json", 200, EVENTS);
    answer(&second, "/events.json", 503, "");
    let list = [row(folder(&a)), row(folder(&a)), row(folder(&b))];
    let mut folders = Folders::default();
    assert!(!folders.edit_query("  ", list.iter()));
    assert!(folders.pending.is_empty());
    assert!(folders.edit_query("e", list.iter()));
    assert!(!folders.edit_query("early", list.iter()));
    assert_eq!(folders.pending.len(), 2);
    assert!(folders.running.is_none());
    assert_eq!(folders.search_status(English).as_deref(), Some("Looking for events…"));
    folders.earliest = None;
    folders.start_next();
    assert_eq!(folders.search_status(English).as_deref(), Some("Searching Events…"));
    assert_eq!(folders.search_status(Language::Italian).as_deref(), Some("Ricerca su Events…"));
    assert!(answered(&mut folders).outcome.is_ok());
    assert_eq!(folders.search_status(English).as_deref(), Some("Looking for events…"));
    assert!(folders.earliest.unwrap() > Instant::now());
    assert_eq!(folders.pending.len(), 1);
    assert!(folders.running.is_none());
    assert_eq!(Index::of_list(&list, &folders).search("early").len(), 1);
    folders.earliest = None;
    assert!(answered(&mut folders).outcome.is_err());
    assert_eq!(folders.search_status(English).as_deref(), Some("Some sources are unavailable"));
    assert!(!folders.edit_query("", list.iter()));
    assert!(!folders.searching());
    assert!(folders.edit_query("late", list.iter()));
    assert!(folders.pending.is_empty());
    assert!(folders.poll().is_none());
    for (at, _) in folders.cache.values_mut() {
        *at -= AGE;
    }
    assert!(Index::of_list(&list, &folders).search("early").is_empty());
    assert!(folders.poll().is_none() && folders.running.is_none(), "expiry never schedules a refresh");
}

#[test]
fn leaving_search_cancels_the_queue_and_stops_the_current_recipe() {
    let (a, _) = serve();
    let (b, _) = serve();
    let list = [row(folder(&a)), row(folder(&b))];
    let mut folders = Folders::default();
    folders.begin_search(list.iter());
    folders.end_search();
    assert!(folders.pending.is_empty() && folders.running.is_none());
    folders.begin_search(list.iter());
    folders.earliest = None;
    folders.start_next();
    assert_eq!(folders.pending.len(), 1);
    folders.list_changed(&list);
    assert_eq!(folders.pending.len(), 1);
    assert!(!folders.running.as_ref().unwrap().cancel.load(Ordering::Relaxed));
    folders.stop_loading();
    assert!(folders.running.as_ref().unwrap().cancel.load(Ordering::Relaxed));
    assert!(folders.pending.is_empty() && !folders.searching());
    assert_eq!(folders.search_status(English), None);
}
