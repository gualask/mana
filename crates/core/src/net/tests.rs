use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::Arc;

use super::*;

#[test]
fn a_small_resource_that_trickles_is_given_up() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = Url::parse(&format!("http://{}/logo.png", listener.local_addr().unwrap())).unwrap();
    std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        while reader.read_line(&mut line).is_ok_and(|n| n > 2) {
            line.clear();
        }
        let mut stream = reader.into_inner();
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\n");
        // One byte every 100 ms: each read is quick, the whole is not.
        for _ in 0..100 {
            if stream.write_all(b"x").is_err() {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    });
    let started = Instant::now();
    assert!(Client::new().unwrap().get_small(&url, 1000, Duration::from_millis(500)).is_err());
    assert!(started.elapsed() < Duration::from_secs(3));
}

#[test]
fn answers_are_asked_compressed_and_unpacked() {
    const PLAYLIST: &[u8] = b"#EXTM3U\n#EXT-X-TARGETDURATION:6\n";
    const GZIPPED: [u8; 50] = [
        31, 139, 8, 0, 0, 0, 0, 0, 0, 255, 83, 118, 141, 8, 241, 53, 14, 229, 82, 6, 210, 186, 17, 186, 33, 142,
        65, 238, 174, 33, 46, 161, 65, 142, 33, 158, 254, 126, 86, 102, 92, 0, 41, 214, 206, 174, 32, 0, 0, 0,
    ];
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = Url::parse(&format!("http://{}/chunklist.m3u8", listener.local_addr().unwrap())).unwrap();
    let server = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(stream);
        let mut accepts_gzip = false;
        let mut line = String::new();
        while reader.read_line(&mut line).is_ok_and(|n| n > 2) {
            let (name, value) = line.split_once(':').unwrap_or_default();
            accepts_gzip |= name.eq_ignore_ascii_case("accept-encoding") && value.contains("gzip");
            line.clear();
        }
        let mut stream = reader.into_inner();
        let head = format!("HTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\nContent-Length: {}\r\n\r\n", GZIPPED.len());
        stream.write_all(head.as_bytes()).unwrap();
        stream.write_all(&GZIPPED).unwrap();
        accepts_gzip
    });
    assert_eq!(Client::new().unwrap().get(&url, 1024).unwrap(), PLAYLIST);
    assert!(server.join().unwrap(), "the request does not accept gzip");
}

/// Answers every request on a local port with `body`, recording the
/// headers of each.
fn serve(body: &'static [u8]) -> (Url, Arc<std::sync::Mutex<Vec<Vec<String>>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = Url::parse(&format!("http://{}/a", listener.local_addr().unwrap())).unwrap();
    let requests = Arc::new(std::sync::Mutex::new(Vec::new()));
    let recorded = requests.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(stream);
            let (mut line, mut headers) = (String::new(), Vec::new());
            while reader.read_line(&mut line).is_ok_and(|n| n > 2) {
                headers.push(line.trim().to_ascii_lowercase());
                line.clear();
            }
            recorded.lock().unwrap().push(headers);
            let mut stream = reader.into_inner();
            let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            let _ = stream.write_all(head.as_bytes()).and_then(|()| stream.write_all(body));
        }
    });
    (url, requests)
}

#[test]
fn an_answer_longer_than_its_bound_is_refused_not_cut() {
    let (url, _) = serve(b"0123456789");
    let client = Client::new().unwrap();
    assert_eq!(client.get(&url, 10).unwrap(), b"0123456789");
    let error = client.get(&url, 9).unwrap_err();
    assert!(error.is_oversized() && !error.is_refused(), "{error}");
    assert!(client.get_small(&url, 9, Duration::from_secs(5)).unwrap_err().is_oversized());
}

#[test]
fn credentials_go_only_to_the_origins_the_source_names() {
    let (named, at_named) = serve(b"");
    let (other, at_other) = serve(b"");
    let headers = vec![
        ("User-Agent".to_string(), "VLC/3.0".to_string()),
        ("Referer".to_string(), "https://lab.invalid/".to_string()),
        ("Cookie".to_string(), "session=fake".to_string()),
        ("authorization".to_string(), "Bearer fake".to_string()),
    ];
    let client = Client::for_source(headers, std::slice::from_ref(&named), None).unwrap();
    client.get(&named.join("/playlist.m3u8").unwrap(), 10).unwrap();
    client.get(&other, 10).unwrap();
    let has = |requests: &Arc<std::sync::Mutex<Vec<Vec<String>>>>, prefix: &str| {
        requests.lock().unwrap()[0].iter().any(|h| h.starts_with(prefix))
    };
    for prefix in ["user-agent: vlc/3.0", "referer:", "cookie: session=fake", "authorization: bearer fake"] {
        assert!(has(&at_named, prefix), "{prefix}");
    }
    assert!(has(&at_other, "user-agent: vlc/3.0") && has(&at_other, "referer:"));
    assert!(!has(&at_other, "cookie:") && !has(&at_other, "authorization:"));
}

/// The connections a server had and the requests it read.
type Seen = Arc<std::sync::Mutex<(usize, Vec<String>)>>;

/// Answers each request on a local port, all on the connection it came
/// with, with the status and the `Location` that `answer` gives for its
/// path; records the request lines and, after them, the headers of
/// `CREDENTIALS`, and counts the connections.
fn redirecting(answer: fn(&str) -> (u16, &'static str)) -> (Url, Seen) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = Url::parse(&format!("http://{}/", listener.local_addr().unwrap())).unwrap();
    let seen = Arc::new(std::sync::Mutex::new((0, Vec::new())));
    let recorded = seen.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            recorded.lock().unwrap().0 += 1;
            let mut reader = BufReader::new(stream);
            let (mut line, mut request, mut length) = (String::new(), String::new(), 0);
            while reader.read_line(&mut line).is_ok_and(|n| n > 0) {
                let (name, value) = line.split_once(':').unwrap_or_default();
                if request.is_empty() {
                    request = line.trim_end_matches(" HTTP/1.1\r\n").to_string();
                } else if CREDENTIALS.iter().any(|c| c.eq_ignore_ascii_case(name)) {
                    request += &format!(" +{name}");
                } else if name.eq_ignore_ascii_case("content-length") {
                    length = value.trim().parse().unwrap();
                }
                if line == "\r\n" {
                    let mut body = vec![0; length];
                    reader.read_exact(&mut body).unwrap();
                    let (status, location) = answer(request.split(' ').nth(1).unwrap());
                    let head = format!("HTTP/1.1 {status} X\r\nLocation: {location}\r\nContent-Length: 4\r\n\r\nbody");
                    reader.get_mut().write_all(head.as_bytes()).unwrap();
                    recorded.lock().unwrap().1.push(format!("{} {}", std::mem::take(&mut request), String::from_utf8(body).unwrap()));
                    length = 0;
                }
                line.clear();
            }
        }
    });
    (url, seen)
}

#[test]
fn redirects_are_followed_as_browsers_do_and_without_credentials() {
    let (url, seen) = redirecting(|path| match path {
        "/live" => (302, "cdn/../token=a b/caffè.m3u8?q={x}|y"),
        "/api" => (303, "/answer"),
        "/moved" => (307, "/api2"),
        "/gone" => (301, "/missing"),
        "/missing" => (404, ""),
        "/loop" => (302, "/loop"),
        _ => (200, ""),
    });
    let at = |path: &str| url.join(path).unwrap();
    let secret = |name: &str| vec![(name.to_string(), "fake".to_string())];
    let client = Client::for_source(secret("Cookie"), std::slice::from_ref(&url), None).unwrap();
    let (served, body) = client.get_with_final_url(&at("/live"), 10).unwrap();
    assert_eq!((served, body.as_slice()), (at("/token=a%20b/caff%C3%A8.m3u8?q={x}|y"), b"body".as_slice()));
    let own = secret("Authorization");
    assert_eq!(client.send("POST", &at("/api"), &own, Some(b"{}"), 10).unwrap().url, at("/answer"));
    assert_eq!(client.send("POST", &at("/moved"), &own, Some(b"{}"), 10).unwrap().url, at("/api2"));
    assert_eq!(client.get(&at("/gone"), 10).unwrap_err().status(), Some(404));
    assert_eq!(client.get(&at("/loop"), 10).unwrap_err().status(), None);
    let (connections, requests) = &*seen.lock().unwrap();
    let expected = [
        "GET /live +Cookie ",
        "GET /token=a%20b/caff%C3%A8.m3u8?q={x}|y ",
        "POST /api +Cookie +Authorization {}",
        "GET /answer ",
        "POST /moved +Cookie +Authorization {}",
        "POST /api2 {}",
        "GET /gone +Cookie ",
        "GET /missing ",
        "GET /loop +Cookie ",
        "GET /loop ",
        "GET /loop ",
        "GET /loop ",
        "GET /loop ",
    ];
    let mut requests = requests.clone();
    // Headers of different names travel in no order.
    requests.iter_mut().for_each(|r| *r = r.replace("+Authorization +Cookie", "+Cookie +Authorization"));
    assert_eq!(requests, expected);
    assert_eq!(*connections, 1, "redirects and refusals leave the connection to the next request");
}

#[test]
fn logged_paths_leave_out_tokens() {
    let url = Url::parse("https://cdn.invalid/hls/live/rai1_2400/exp=1~acl=%2f*~data=hdntl~hmac=ab/chunklist.m3u8?s=1").unwrap();
    assert_eq!(loggable_path(&url), "/hls/live/rai1_2400/…/chunklist.m3u8");
    assert_eq!(loggable(&url), "cdn.invalid/hls/live/rai1_2400/…/chunklist.m3u8");
}

#[test]
fn a_4xx_refuses_the_url_but_those_that_ask_to_try_again() {
    let url = Url::parse("https://cdn.invalid/token-x/segment.ts").unwrap();
    let refused = |code| Error::with_status(&url, code).is_refused();
    for code in [400, 401, 403, 410, 451, 484] {
        assert!(refused(code), "{code}");
    }
    for code in [404, 408, 429, 500, 503, 302] {
        assert!(!refused(code), "{code}");
    }
}
