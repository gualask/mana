use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::*;
use crate::catalog::Play;

/// What the test server answers for each path: status and body.
pub(in crate::catalog) type Answers = Arc<Mutex<HashMap<String, (u16, String)>>>;

/// Serves the answers on a local port, 404 for other paths.
pub(in crate::catalog) fn serve() -> (String, Answers) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let answers = Answers::default();
    let served = answers.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(stream);
            let mut request = String::new();
            if reader.read_line(&mut request).is_err() {
                continue;
            }
            let mut line = String::new();
            while reader.read_line(&mut line).is_ok_and(|n| n > 2) {
                line.clear();
            }
            let path = request.split_whitespace().nth(1).unwrap_or("/").to_string();
            let (status, body) = served.lock().unwrap().get(&path).cloned().unwrap_or((404, String::new()));
            let head = format!("HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            let mut stream = reader.into_inner();
            let _ = stream.write_all(head.as_bytes()).and_then(|()| stream.write_all(body.as_bytes()));
        }
    });
    (address, answers)
}

pub(in crate::catalog) fn answer(answers: &Answers, path: &str, status: u16, body: &str) {
    answers.lock().unwrap().insert(path.into(), (status, body.into()));
}

/// A data directory of its own for each test.
pub(in crate::catalog) fn data_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mana-update-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// The next download's outcome, once it ends.
fn outcome(updater: &mut Updater) -> Update {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(update) = updater.poll() {
            return update;
        }
        assert!(Instant::now() < deadline, "update not ended");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn names(channels: &[Channel]) -> Vec<&str> {
    channels.iter().map(|c| c.name.as_deref().unwrap_or("")).collect()
}

fn updated(update: Update) -> Vec<Channel> {
    kept(update).0
}

/// The channels of the update, and whether they are kept.
fn kept(update: Update) -> (Vec<Channel>, bool) {
    match update.outcome {
        Outcome::Channels { channels, kept } => (channels, kept),
        Outcome::Failed(reason) => panic!("update failed: {reason}"),
    }
}

fn failed(update: Update) -> String {
    match update.outcome {
        Outcome::Channels { channels, .. } => panic!("updated with {:?}", names(&channels)),
        Outcome::Failed(reason) => reason.to_string(),
    }
}

/// A list of one channel, `name`.
fn one(name: &str) -> String {
    format!("[[channels]]\nname = \"{name}\"\nurl = \"https://a.invalid/{name}.m3u8\"\n")
}

fn list_with(address: &str, names: &[&str]) -> String {
    let channels: String = names.iter().map(|n| format!("[[channels]]\nname = \"{n}\"\nurl = \"https://a.invalid/{n}.m3u8\"\n")).collect();
    format!("{channels}[[include]]\nm3u = \"{address}/it.m3u\"\n")
}

#[test]
fn the_saved_copy_shows_at_once_and_a_valid_list_replaces_it() {
    let (address, answers) = serve();
    let dir = data_dir("replaced");
    let url = Url::parse(&format!("{address}/list.toml")).unwrap();
    answer(&answers, "/list.toml", 200, &list_with(&address, &["One"]));
    answer(&answers, "/it.m3u", 200, "#EXTM3U\n#EXTINF:-1,Included\nhttps://a.invalid/i.m3u8\n");

    // The first start has no copy yet.
    let (saved, mut updater) = Updater::start(&dir, Some(url.clone()));
    assert_eq!(saved, None);
    assert_eq!(names(&updated(outcome(&mut updater))), ["One", "Included"]);

    answer(&answers, "/list.toml", 200, &list_with(&address, &["One", "Two"]));
    let (saved, mut updater) = Updater::start(&dir, Some(url));
    assert_eq!(names(&saved.unwrap()), ["One", "Included"]);
    assert_eq!(names(&updated(outcome(&mut updater))), ["One", "Two", "Included"]);
}

#[test]
fn the_copy_stays_when_the_download_fails_or_is_not_toml() {
    let (address, answers) = serve();
    let dir = data_dir("kept");
    let url = Url::parse(&format!("{address}/list.toml")).unwrap();
    answer(&answers, "/list.toml", 200, &list_with(&address, &["One"]));
    answer(&answers, "/it.m3u", 200, "#EXTINF:-1,Included\nhttps://a.invalid/i.m3u8\n");
    updated(outcome(&mut Updater::start(&dir, Some(url.clone())).1));

    answer(&answers, "/list.toml", 503, "");
    let (saved, mut updater) = Updater::start(&dir, Some(url.clone()));
    assert!(failed(outcome(&mut updater)).contains("503"));
    assert_eq!(names(&saved.unwrap()), ["One", "Included"]);

    answer(&answers, "/list.toml", 200, "<html>error</html>");
    let (_, mut updater) = Updater::start(&dir, Some(url.clone()));
    assert!(failed(outcome(&mut updater)).starts_with("not valid TOML"));
    // The copy is still the last valid one.
    assert_eq!(names(&Updater::start(&dir, Some(url)).0.unwrap()), ["One", "Included"]);
}

#[test]
fn an_included_list_that_fails_uses_its_copy_else_is_left_out() {
    let (address, answers) = serve();
    let dir = data_dir("included");
    let url = Url::parse(&format!("{address}/list.toml")).unwrap();
    answer(&answers, "/list.toml", 200, &list_with(&address, &["One"]));
    answer(&answers, "/it.m3u", 200, "#EXTINF:-1,Included\nhttps://a.invalid/i.m3u8\n");
    updated(outcome(&mut Updater::start(&dir, Some(url.clone())).1));

    answer(&answers, "/it.m3u", 500, "");
    assert_eq!(names(&updated(outcome(&mut Updater::start(&dir, Some(url.clone())).1))), ["One", "Included"]);

    // Another inclusion, never downloaded: left out.
    let list = format!("{}[[include]]\nm3u = \"{address}/other.m3u\"\n", list_with(&address, &["One"]));
    answer(&answers, "/list.toml", 200, &list);
    assert_eq!(names(&updated(outcome(&mut Updater::start(&dir, Some(url)).1))), ["One", "Included"]);
}

#[test]
fn a_copy_from_another_url_is_not_shown() {
    let (address, answers) = serve();
    let dir = data_dir("other");
    answer(&answers, "/list.toml", 200, "[[channels]]\nname = \"One\"\nurl = \"https://a.invalid/1.m3u8\"\n");
    let url = Url::parse(&format!("{address}/list.toml")).unwrap();
    updated(outcome(&mut Updater::start(&dir, Some(url)).1));
    let other = Url::parse(&format!("{address}/other.toml")).unwrap();
    assert_eq!(Updater::start(&dir, Some(other)).0, None);
    // Without a URL, the copy there is, and nothing to download.
    let (saved, updater) = Updater::start(&dir, None);
    assert_eq!(names(&saved.unwrap()), ["One"]);
    assert_eq!(updater.url(), None);
    assert!(!updater.downloading());
}

#[test]
fn without_a_data_directory_the_list_works_for_the_session() {
    let (address, answers) = serve();
    answer(&answers, "/list.toml", 200, "[[channels]]\nname = \"One\"\nurl = \"https://a.invalid/1.m3u8\"\n");
    let url = Url::parse(&format!("{address}/list.toml")).unwrap();
    let (saved, mut updater) = Updater::start(Path::new("/dev/null/mana"), Some(url));
    assert_eq!(saved, None);
    assert_eq!(names(&updated(outcome(&mut updater))), ["One"]);
}

#[test]
fn a_list_url_is_http_or_https_without_control_characters_within_a_length() {
    assert_eq!(list_url(" https://a.example/list.toml\n").unwrap().as_str(), "https://a.example/list.toml");
    assert!(list_url("http://a.example/l?x=1").is_ok());
    assert_eq!(list_url(""), Err(UrlError::Empty));
    assert_eq!(list_url("ftp://a.example/l"), Err(UrlError::Scheme("ftp".into())));
    assert_eq!(UrlError::Scheme("ftp".into()).text(Language::Italian), "schema ftp non accettato: serve http o https");
    assert!(list_url("file:///etc/passwd").is_err());
    assert_eq!(list_url("https://a.example/l\u{7}x"), Err(UrlError::Control));
    assert!(list_url("https://a.example/\tl").is_err());
    assert!(list_url("not an address").is_err());
    let long = format!("https://a.example/{}", "a".repeat(MAX_URL));
    assert_eq!(list_url(&long), Err(UrlError::TooLong(long.len())));
}

#[test]
fn a_url_chosen_whose_list_is_toml_is_used_at_the_next_start() {
    let (address, answers) = serve();
    let dir = data_dir("chosen");
    let first = Url::parse(&format!("{address}/first.toml")).unwrap();
    let chosen = Url::parse(&format!("{address}/chosen.toml")).unwrap();
    answer(&answers, "/first.toml", 200, &one("First"));
    answer(&answers, "/chosen.toml", 200, &one("Chosen"));
    let (_, mut updater) = Updater::start(&dir, Some(first));
    updated(outcome(&mut updater));

    let ticket = updater.change(chosen.clone());
    assert!(updater.downloading());
    let update = outcome(&mut updater);
    assert_eq!((update.ticket, &update.url), (ticket, &chosen));
    let (channels, kept) = kept(update);
    assert_eq!((names(&channels), kept), (vec!["Chosen"], true));
    assert!(!updater.downloading());
    assert_eq!(updater.url(), Some(&chosen));

    let (saved, updater) = Updater::start(&dir, None);
    assert_eq!(names(&saved.unwrap()), ["Chosen"]);
    assert_eq!(updater.url(), Some(&chosen));
}

#[test]
fn a_url_chosen_whose_list_is_not_toml_changes_nothing() {
    let (address, answers) = serve();
    let dir = data_dir("refused");
    let chosen = Url::parse(&format!("{address}/chosen.toml")).unwrap();
    let wrong = Url::parse(&format!("{address}/page.html")).unwrap();
    answer(&answers, "/chosen.toml", 200, &one("Chosen"));
    answer(&answers, "/page.html", 200, "<html>error</html>");
    let (_, mut updater) = Updater::start(&dir, None);
    updater.change(chosen.clone());
    updated(outcome(&mut updater));

    updater.change(wrong.clone());
    let update = outcome(&mut updater);
    assert_eq!(update.url, wrong);
    assert!(failed(update).starts_with("not valid TOML"));
    assert_eq!(updater.url(), Some(&chosen));

    let (saved, updater) = Updater::start(&dir, None);
    assert_eq!(names(&saved.unwrap()), ["Chosen"]);
    assert_eq!(updater.url(), Some(&chosen));
}

#[test]
fn the_settings_url_wins_over_the_one_chosen_without_replacing_it() {
    let (address, answers) = serve();
    let dir = data_dir("override");
    let chosen = Url::parse(&format!("{address}/chosen.toml")).unwrap();
    let configured = Url::parse(&format!("{address}/tests.toml")).unwrap();
    answer(&answers, "/chosen.toml", 200, &one("Chosen"));
    answer(&answers, "/tests.toml", 200, &one("Tests"));
    let (_, mut updater) = Updater::start(&dir, None);
    updater.change(chosen.clone());
    updated(outcome(&mut updater));

    let (_, mut updater) = Updater::start(&dir, Some(configured.clone()));
    assert_eq!(updater.url(), Some(&configured));
    assert_eq!(names(&updated(outcome(&mut updater))), ["Tests"]);

    assert_eq!(Updater::start(&dir, None).1.url(), Some(&chosen));
}

/// Downloading again the list of the settings' URL brings its new channels
/// and leaves the URL chosen from the phone for the next start.
#[test]
fn a_refresh_downloads_the_list_in_use_again_and_keeps_the_url_chosen() {
    let (address, answers) = serve();
    let dir = data_dir("refresh");
    let chosen = Url::parse(&format!("{address}/chosen.toml")).unwrap();
    let configured = Url::parse(&format!("{address}/tests.toml")).unwrap();
    answer(&answers, "/chosen.toml", 200, &one("Chosen"));
    answer(&answers, "/tests.toml", 200, &one("Tests"));
    let (_, mut updater) = Updater::start(&dir, None);
    assert_eq!(updater.refresh(), None);
    updater.change(chosen.clone());
    updated(outcome(&mut updater));

    let (_, mut updater) = Updater::start(&dir, Some(configured.clone()));
    updated(outcome(&mut updater));
    answer(&answers, "/tests.toml", 200, &list_with(&address, &["Tests", "New"]));
    let ticket = updater.refresh().unwrap();
    let update = outcome(&mut updater);
    assert_eq!((update.ticket, &update.url), (ticket, &configured));
    assert_eq!(names(&updated(update)), ["Tests", "New"]);

    assert_eq!(Updater::start(&dir, None).1.url(), Some(&chosen));
}

#[test]
fn downloads_run_in_the_order_asked_and_the_last_one_stays() {
    let (address, answers) = serve();
    let dir = data_dir("order");
    let urls: Vec<Url> = ["a", "b", "c"].iter().map(|n| Url::parse(&format!("{address}/{n}.toml")).unwrap()).collect();
    for name in ["a", "b", "c"] {
        answer(&answers, &format!("/{name}.toml"), 200, &one(name));
    }
    let (_, mut updater) = Updater::start(&dir, Some(urls[0].clone()));
    let tickets: Vec<Ticket> = urls.iter().map(|url| updater.change(url.clone())).collect();
    let got: Vec<(Ticket, Url)> = (0..4).map(|_| outcome(&mut updater)).map(|u| (u.ticket, u.url)).collect();
    // The download at start first, then those asked, each with its ticket.
    assert_eq!(got[0].1, urls[0]);
    let asked: Vec<(Ticket, Url)> = tickets.into_iter().zip(urls.iter().cloned()).collect();
    assert_eq!(got[1..], asked[..]);
    assert!(got[0].0 != got[1].0);

    let (saved, updater) = Updater::start(&dir, None);
    assert_eq!(names(&saved.unwrap()), ["c"]);
    assert_eq!(updater.url(), Some(&urls[2]));
}

#[test]
fn a_url_chosen_that_cannot_be_saved_is_not_kept() {
    let (address, answers) = serve();
    answer(&answers, "/list.toml", 200, &one("One"));
    let url = Url::parse(&format!("{address}/list.toml")).unwrap();
    let (_, mut updater) = Updater::start(Path::new("/dev/null/mana"), None);
    updater.change(url);
    let (channels, kept) = kept(outcome(&mut updater));
    assert_eq!((names(&channels), kept), (vec!["One"], false));
}

/// A list of `channels` with the catalogue of an event source served at
/// `address`: the events with signals, by their time in UTC+8.
pub(in crate::catalog) fn with_catalogue(address: &str, channels: &[&str]) -> String {
    let channels: String = channels.iter().map(|n| format!("[[channels]]\nname = \"{n}\"\nurl = \"https://a.invalid/{n}.m3u8\"\n")).collect();
    format!(
        r#"[sources.events]
name = "Events"
[[sources.events.catalogue.steps]]
id = "page"
op = "http"
url = "{address}/events.json"
[[sources.events.catalogue.steps]]
id = "events"
op = "list.map"
list = "{{page.json}}"
present = ["signals"]
item = {{ id = "{{item.id}}", title = "{{item.title}}", starts_at = {{ from = "{{item.time}}", format = "%Y-%m-%d %H:%M:%S", zone = "+08:00" }} }}
[[sources.events.resolve.steps]]
id = "stream"
op = "stream"
url = "https://a.invalid/{{input.item.id}}.m3u8"

{channels}[[include]]
source = "events"
"#
    )
}

#[test]
fn a_source_s_catalogue_is_a_folder_the_list_does_not_read() {
    let (address, answers) = serve();
    let dir = data_dir("catalogue");
    answer(&answers, "/list.toml", 200, &with_catalogue(&address, &["Rai 1"]));
    let (_, mut updater) = Updater::start(&dir, Some(Url::parse(&format!("{address}/list.toml")).unwrap()));
    let channels = updated(outcome(&mut updater));
    assert_eq!(names(&channels), ["Rai 1", "Events"]);
    let Ok(Play::Folder(folder)) = &channels[1].play else { panic!("{:?}", channels[1].play) };
    assert_eq!(folder.name, "events");
    let copy = dir.join("list/events.catalogue.json");
    assert!(!copy.exists(), "the catalogue was read");
    // Older releases stored catalogues here.
    std::fs::write(&copy, "[]").unwrap();
    answer(&answers, "/list.toml", 200, &one("Plain"));
    updater.refresh();
    updated(outcome(&mut updater));
    assert!(!copy.exists());
}

#[test]
fn the_state_says_the_channels_else_a_download_running_else_the_last_failure() {
    let (address, answers) = serve();
    let dir = data_dir("state");
    let (_, mut updater) = Updater::start(&dir, None);
    assert_eq!(updater.state(0), ListState::NotSet);
    let url = Url::parse(&format!("{address}/list.toml")).unwrap();
    updater.change(url.clone());
    assert_eq!(updater.state(0), ListState::Downloading);
    let missing = outcome(&mut updater);
    let ListState::Unavailable(failure) = updater.state(0) else { panic!("{:?}", updater.state(0)) };
    assert_eq!(Notice::of(&missing.outcome), Notice::Failed(failure.clone()));
    assert!(!Notice::of(&missing.outcome).taken());
    assert_eq!(updater.state(3), ListState::Channels(3), "the list shown stays");
    answer(&answers, "/list.toml", 200, &one("One"));
    updater.change(url);
    let arrived = outcome(&mut updater);
    assert_eq!(Notice::of(&arrived.outcome), Notice::Saved(1));
    assert!(Notice::of(&arrived.outcome).taken() && Notice::Downloading.taken());
    assert_eq!(updater.state(0), ListState::Empty, "a list arrived clears the failure");
}

#[test]
fn refresh_follows_the_last_successful_change_even_before_polling() {
    let (address, answers) = serve();
    let dir = data_dir("queued");
    let a = Url::parse(&format!("{address}/a")).unwrap();
    let b = Url::parse(&format!("{address}/b")).unwrap();
    answer(&answers, "/a", 200, &one("A"));
    answer(&answers, "/b", 200, &one("B"));
    let (_, mut updater) = Updater::start(&dir, Some(a));
    updater.change(b.clone());
    let ticket = updater.refresh().unwrap();
    updated(outcome(&mut updater));
    updated(outcome(&mut updater));
    let refresh = outcome(&mut updater);
    assert_eq!((refresh.ticket, &refresh.url), (ticket, &b));
    assert_eq!(names(&updated(refresh)), ["B"]);
    updater.change(Url::parse(&format!("{address}/missing")).unwrap());
    updater.refresh().unwrap();
    failed(outcome(&mut updater));
    assert_eq!(names(&updated(outcome(&mut updater))), ["B"]);
    assert_eq!(names(&Updater::start(&dir, None).0.unwrap()), ["B"]);
}

#[test]
fn snapshot_tracks_only_files_referenced_by_the_committed_list() {
    let (address, answers) = serve();
    let dir = data_dir("snapshot-files");
    let list = dir.join("list");
    let url = Url::parse(&format!("{address}/a")).unwrap();
    let text = list_with(&address, &["A"]);
    answer(&answers, "/a", 200, &text);
    answer(&answers, "/it.m3u", 200, "#EXTINF:-1,Included\nhttps://a.invalid/i.m3u8\n");
    let (_, mut updater) = Updater::start(&dir, Some(url.clone()));
    assert!(kept(outcome(&mut updater)).1);
    let data = std::fs::read(list.join("snapshot.json")).unwrap();
    let snapshot: serde_json::Value = serde_json::from_slice(&data).unwrap();
    assert_eq!(snapshot[0], serde_json::Value::Null);
    assert_eq!(snapshot[1], url.as_str());
    assert_eq!(snapshot[2], text);
    let hash = snapshot[3][format!("{address}/it.m3u")].as_u64().unwrap();
    let copy = list.join(format!("{hash:016x}.m3u"));
    assert!(copy.is_file());
    answer(&answers, "/a", 200, &one("B"));
    updater.refresh().unwrap();
    assert!(kept(outcome(&mut updater)).1);
    assert!(!copy.exists());
}

#[test]
fn failed_replacement_preserves_the_previous_choice_and_inclusions() {
    let (address, answers) = serve();
    let dir = data_dir("atomic");
    let a = Url::parse(&format!("{address}/a")).unwrap();
    answer(&answers, "/a", 200, &list_with(&address, &["A"]));
    answer(&answers, "/it.m3u", 200, "#EXTINF:-1,Included\nhttps://a.invalid/i.m3u8\n");
    answer(&answers, "/b", 200, &one("B"));
    let (_, mut updater) = Updater::start(&dir, None);
    updater.change(a.clone());
    assert!(kept(outcome(&mut updater)).1);
    std::fs::create_dir(dir.join("list/snapshot.json.new")).unwrap();
    answer(&answers, "/b", 200, &list_with(&address, &["B"]));
    answer(&answers, "/it.m3u", 200, "#EXTINF:-1,Changed\nhttps://a.invalid/new.m3u8\n");
    updater.change(Url::parse(&format!("{address}/b")).unwrap());
    assert!(!kept(outcome(&mut updater)).1);
    let (saved, restarted) = Updater::start(&dir, None);
    assert_eq!(restarted.url(), Some(&a));
    assert_eq!(names(&saved.unwrap()), ["A", "Included"]);
}

#[test]
fn legacy_files_work_offline_and_migrate_on_success() {
    let (address, answers) = serve();
    let dir = data_dir("migration");
    let list = dir.join("list");
    std::fs::create_dir_all(&list).unwrap();
    let url = format!("{address}/a");
    for file in ["chosen.url", "list.url"] {
        std::fs::write(list.join(file), &url).unwrap();
    }
    std::fs::write(list.join("list.toml"), list_with(&address, &["Old"])).unwrap();
    let m3u = crate::catalog::url_file_name(&format!("{address}/it.m3u"), ".m3u");
    std::fs::write(list.join(m3u), "#EXTINF:-1,Included\nhttps://a.invalid/i.m3u8\n").unwrap();
    let (saved, mut updater) = Updater::start(&dir, None);
    assert_eq!(names(&saved.unwrap()), ["Old", "Included"]);
    failed(outcome(&mut updater));
    answer(&answers, "/a", 200, &list_with(&address, &["New"]));
    updater.refresh().unwrap();
    assert!(kept(outcome(&mut updater)).1);
    assert!(!list.join("chosen.url").exists());
    let (saved, restarted) = Updater::start(&dir, None);
    assert_eq!(restarted.url().unwrap().as_str(), url);
    assert_eq!(names(&saved.unwrap()), ["New", "Included"]);
}
