use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::channel;

use super::*;
use crate::live::Quality;
use crate::playback::Input;

/// Serves `answer(path)` on a local port, recording the paths asked.
fn serve(answer: fn(&str) -> Vec<u8>) -> (String, Arc<Mutex<Vec<String>>>) {
    serve_status(move |path| (200, answer(path)))
}

/// Serves the status and body `answer(path)` gives on a local port,
/// recording the paths asked.
fn serve_status(answer: impl Fn(&str) -> (u16, Vec<u8>) + Send + 'static) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let asked = Arc::new(Mutex::new(Vec::new()));
    let log = asked.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(stream);
            let mut line = String::new();
            let _ = reader.read_line(&mut line);
            let path = line.split_whitespace().nth(1).unwrap_or("/").to_string();
            while reader.read_line(&mut line).is_ok_and(|n| n > 2) {
                line.clear();
            }
            let (status, body) = answer(&path);
            log.lock().unwrap().push(path);
            let mut stream = reader.into_inner();
            let head = format!("HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            let _ = stream.write_all(head.as_bytes()).and_then(|()| stream.write_all(&body));
        }
    });
    (address, asked)
}

#[test]
fn a_slow_variant_gives_way_to_a_lighter_one_at_the_same_time_in_a_new_section() {
    // The best variant, light enough to start on, asks for far more than
    // its first segment's download rate: the next segment comes from the
    // lighter one, the one after the same time, however each numbers its
    // segments.
    // `/master-H-L[-d]`: high numbered from H, low from L, with a
    // discontinuity before their second segment when `-d`.
    let (address, asked) = serve(|path| {
        let Some(name) = path.strip_prefix('/').and_then(|p| p.strip_suffix(".m3u8")) else {
            return path.as_bytes()[1..].to_vec(); // a segment
        };
        let mut parts = name.split('-');
        match parts.next().unwrap() {
            "master" => {
                let (high, low, rest) = (parts.next().unwrap(), parts.next().unwrap(), parts.next().unwrap_or(""));
                format!(
                    "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=100\nlow-{low}-{rest}.m3u8\n\
                     #EXT-X-STREAM-INF:BANDWIDTH=2000000\nhigh-{high}-{rest}.m3u8\n"
                )
                .into_bytes()
            }
            variant @ ("low" | "high") => {
                let first = parts.next().unwrap();
                let discontinuity = if parts.next() == Some("d") { "#EXT-X-DISCONTINUITY\n" } else { "" };
                let segment = |i| format!("#EXTINF:2,\n{variant}-{i}.ts\n");
                let segments = format!("{}{discontinuity}{}{}", segment(0), segment(1), segment(2));
                format!("#EXTM3U\n#EXT-X-TARGETDURATION:2\n#EXT-X-MEDIA-SEQUENCE:{first}\n{segments}#EXT-X-ENDLIST\n").into_bytes()
            }
            other => panic!("playlist {other}"),
        }
    });
    for (numbering, discontinuity) in [("0-0", 0), ("0-500", 0), ("500-0", 0), ("0-500-d", 1)] {
        asked.lock().unwrap().clear();
        let viewing = Arc::new(AtomicBool::new(false));
        let stats = Arc::new(Mutex::new(Stats::default()));
        let playable = Playable::direct(format!("{address}/master-{numbering}.m3u8").parse().unwrap(), Vec::new());
        let live = Live::resolve(&playable, &Stop::new(&viewing), stats, &QualityChoice::default(), None).unwrap().unwrap();
        let mut stream = live.open(&Stop::new(&viewing)).unwrap().main;
        // What waits stays: only a quality the viewer asks for replaces it.
        wait_for(&asked, "/low-2.ts");
        let mut first = String::new();
        stream.read_to_string(&mut first).unwrap();
        assert_eq!(first, "high-0.ts");
        assert!(stream.next_section());
        assert_eq!(stream.discontinuity_sequence(), discontinuity, "{numbering}: the timestamps go on");
        let mut rest = String::new();
        stream.read_to_string(&mut rest).unwrap();
        assert_eq!(rest, "low-1.tslow-2.ts", "{numbering}");
        assert!(!stream.next_section());
        let asked: Vec<String> = asked.lock().unwrap().iter().filter(|p| p.ends_with(".ts")).cloned().collect();
        assert_eq!(asked, ["/high-0.ts", "/low-1.ts", "/low-2.ts"], "{numbering}");
    }
}

#[test]
fn each_media_segment_is_downloaded_where_the_rewrite_says_once_for_its_retries() {
    // The first attempt on the rewritten URL of segment 0 fails: the retry
    // goes to the same URL, without asking the rewrite again.
    let failed = AtomicBool::new(false);
    let (address, asked) = serve_status(move |path| match path {
        "/index.m3u8" => (
            200,
            b"#EXTM3U\n#EXT-X-TARGETDURATION:2\n#EXT-X-MAP:URI=\"init.mp4\"\n#EXTINF:2,\ndead-0.ts\n#EXTINF:2,\ndead-1.ts\n\
              #EXTINF:2,\nkept-2.ts\n#EXT-X-ENDLIST\n"
                .to_vec(),
        ),
        "/moved-0.ts" if !failed.swap(true, std::sync::atomic::Ordering::Relaxed) => (503, Vec::new()),
        path if path.starts_with("/dead-") => (484, Vec::new()),
        path => (200, path.as_bytes()[1..].to_vec()),
    });
    let rewrites = Arc::new(Mutex::new(Vec::new()));
    let asked_rewrite = rewrites.clone();
    let mut playable = Playable::direct(format!("{address}/index.m3u8").parse().unwrap(), Vec::new());
    playable.segment_url = Some(SegmentUrl::new(move |listed: &Url| {
        asked_rewrite.lock().unwrap().push(listed.path().to_string());
        let moved = listed.path().strip_prefix("/dead-")?;
        listed.join(&format!("moved-{moved}")).ok()
    }));
    let viewing = Arc::new(AtomicBool::new(false));
    let stats = Arc::new(Mutex::new(Stats::default()));
    let live = Live::resolve(&playable, &Stop::new(&viewing), stats, &QualityChoice::default(), None).unwrap().unwrap();
    let mut stream = live.open(&Stop::new(&viewing)).unwrap().main;
    let mut read = String::new();
    stream.read_to_string(&mut read).unwrap();
    assert_eq!(read, "init.mp4moved-0.tsmoved-1.tskept-2.ts");
    assert_eq!(*rewrites.lock().unwrap(), ["/dead-0.ts", "/dead-1.ts", "/kept-2.ts"]);
    let asked = asked.lock().unwrap().clone();
    assert_eq!(asked, ["/index.m3u8", "/init.mp4", "/moved-0.ts", "/moved-0.ts", "/moved-1.ts", "/kept-2.ts"]);
}

#[test]
fn a_playlist_is_never_a_continuous_stream() {
    // A `G` one packet apart, as GROUP-ID may put it.
    let mut text = b"\xef\xbb\xbf\n#EXTM3U\n".to_vec();
    text.resize(ts::HEAD, b' ');
    for start in (20..ts::HEAD).step_by(ts::PACKET) {
        text[start] = b'G';
    }
    assert!(ts::is_transport_stream(&text));
    assert!(!is_continuous(&text));
}

/// What `/master-B` serves: 720 lines in `/high.m3u8`, 360 in `/low.m3u8`
/// for B bit/s; None for any other path. A segment of the tests, some ten
/// bytes, measures about 1500 bit/s (`MIN_DOWNLOAD`).
fn two_qualities(path: &str) -> Option<Vec<u8>> {
    let bandwidth = path.strip_prefix("/master-")?;
    let variant = |bandwidth: &str, name: &str, resolution: &str| {
        format!("#EXT-X-STREAM-INF:BANDWIDTH={bandwidth},RESOLUTION={resolution}\n{name}.m3u8\n")
    };
    let low = variant(bandwidth, "low", "640x360");
    Some(format!("#EXTM3U\n{low}{}", variant("2000000", "high", "1280x720")).into_bytes())
}

/// Six segments of `variant`, all there from the start.
fn whole(variant: &str) -> Vec<u8> {
    let segments: String = (0..6).map(|i| format!("#EXTINF:2,\n{variant}-{i}.ts\n")).collect();
    format!("#EXTM3U\n#EXT-X-TARGETDURATION:2\n{segments}#EXT-X-ENDLIST\n").into_bytes()
}

/// Opens `url` on 720 lines and starts reading its first segment.
fn watch_high(url: &str, choice: &QualityChoice) -> (HlsStream, Stop) {
    choice.set(Quality::Lines(720));
    let stop = Stop::new(&Arc::default());
    let live = Live::resolve(&Playable::direct(url.parse().unwrap(), Vec::new()), &stop, Arc::default(), choice, None);
    let mut stream = live.unwrap().unwrap().open(&stop).unwrap().main;
    assert_eq!(read(&mut stream, 1), "h");
    (stream, stop)
}

fn read(stream: &mut HlsStream, count: usize) -> String {
    let mut bytes = vec![0; count];
    stream.read_exact(&mut bytes).unwrap();
    String::from_utf8(bytes).unwrap()
}

fn read_section(stream: &mut HlsStream) -> String {
    let mut text = String::new();
    stream.read_to_string(&mut text).unwrap();
    text
}

/// Waits until `path` is asked, far less than a reload of the live
/// playlist below takes.
fn wait_for(asked: &Mutex<Vec<String>>, path: &str) {
    let started = Instant::now();
    while !asked.lock().unwrap().iter().any(|p| p == path) {
        assert!(started.elapsed() < Duration::from_secs(5), "{path} not among {:?}", asked.lock().unwrap());
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn the_quality_asked_for_takes_the_place_of_what_waits_once_it_can() {
    let (now, after) = ("low-1.tslow-2.tslow-3.tslow-4.tslow-5.ts", "low-4.tslow-5.ts");
    for (asked_at, bandwidth, status, high, low) in [
        // While the fourth segment waits for room beside three, then between
        // two downloads.
        ("/high-4.ts", 100, 200, "igh-0.ts", now),
        ("/high-2.ts", 100, 200, "igh-0.ts", now),
        // A network not twice as fast as it needs, or a first one refused:
        // it goes on after what waits.
        ("/high-4.ts", 1000, 200, "igh-0.tshigh-1.tshigh-2.tshigh-3.ts", after),
        ("/high-4.ts", 100, 404, "igh-0.tshigh-1.tshigh-2.tshigh-3.ts", after),
    ] {
        let choice = QualityChoice::default();
        let viewer = choice.clone();
        let (started, watching) = channel();
        let (address, asked) = serve_status(move |path| {
            if path == asked_at {
                watching.recv().unwrap();
                viewer.set(Quality::Lines(360));
            }
            match path {
                "/high.m3u8" => (200, whole("high")),
                "/low.m3u8" => (200, whole("low")),
                "/low-1.ts" => (status, b"low-1.ts".to_vec()),
                path => (200, two_qualities(path).unwrap_or_else(|| path.as_bytes()[1..].to_vec())),
            }
        });
        let (mut stream, _stop) = watch_high(&format!("{address}/master-{bandwidth}"), &choice);
        started.send(()).unwrap();
        // The next one is asked for once the first is in its place.
        wait_for(&asked, if low == now { "/low-2.ts" } else { "/low-4.ts" });
        assert_eq!(read_section(&mut stream), high, "{asked_at} {bandwidth} {status}");
        assert!(stream.next_section());
        assert_eq!(read_section(&mut stream), low, "{asked_at} {bandwidth} {status}");
        assert!(!stream.next_section());
    }
}

#[test]
fn a_replacement_that_comes_late_goes_to_the_next_place() {
    let (late, comes_late) = channel();
    let (go_on, taken) = channel();
    let (address, asked) = serve_status(move |path| {
        let body = match path {
            "/high.m3u8" => whole("high"),
            "/low.m3u8" => whole("low"),
            "/low-1.ts" => {
                late.send(()).unwrap();
                taken.recv().unwrap();
                b"low-1.ts".to_vec()
            }
            path => two_qualities(path).unwrap_or_else(|| path.as_bytes()[1..].to_vec()),
        };
        (200, body)
    });
    let choice = QualityChoice::default();
    let (mut stream, _stop) = watch_high(&format!("{address}/master-100"), &choice);
    wait_for(&asked, "/high-4.ts");
    choice.set(Quality::Lines(360));
    // The demuxer reads on into the second segment while its replacement
    // is on its way.
    comes_late.recv_timeout(Duration::from_secs(5)).expect("the replacement asked for");
    assert_eq!(read(&mut stream, 9), "igh-0.tsh");
    go_on.send(()).unwrap();
    wait_for(&asked, "/low-3.ts");
    assert_eq!(read_section(&mut stream), "igh-1.ts");
    assert!(stream.next_section());
    assert_eq!(read_section(&mut stream), "low-2.tslow-3.tslow-4.tslow-5.ts");
}

#[test]
fn a_quality_asked_for_between_reloads_does_not_wait_for_the_next() {
    // A live playlist, reloaded after 10 s: three segments from its edge,
    // the second and the third wait. Each variant numbers its own way.
    let live = |variant: &str, first: u32| {
        let segments: String = (0..4).map(|i| format!("#EXTINF:10,\n{variant}-{i}.ts\n")).collect();
        format!("#EXTM3U\n#EXT-X-TARGETDURATION:10\n#EXT-X-MEDIA-SEQUENCE:{first}\n{segments}").into_bytes()
    };
    let (address, asked) = serve_status(move |path| match path {
        "/high.m3u8" => (200, live("high", 100)),
        "/low.m3u8" => (200, live("low", 500)),
        path => (200, two_qualities(path).unwrap_or_else(|| path.as_bytes()[1..].to_vec())),
    });
    let choice = QualityChoice::default();
    let (mut stream, stop) = watch_high(&format!("{address}/master-100"), &choice);
    wait_for(&asked, "/high-3.ts");
    choice.set(Quality::Lines(360));
    wait_for(&asked, "/low-3.ts");
    assert_eq!(read_section(&mut stream), "igh-1.ts");
    assert!(stream.next_section());
    assert_eq!(read(&mut stream, 16), "low-2.tslow-3.ts");
    stop.set();
}

#[test]
fn a_failing_playlist_can_be_left_before_the_first_segment() {
    for manual in [false, true] {
        let choice = QualityChoice::default();
        let viewer = choice.clone();
        let (address, asked) = serve_status(move |path| match path {
            "/master" => (200, b"#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=100,RESOLUTION=320x180\nlow\n#EXT-X-STREAM-INF:BANDWIDTH=200,RESOLUTION=640x360\nhigh\n".to_vec()),
            "/high" => {
                if manual {
                    viewer.set(Quality::Lines(180));
                }
                (503, Vec::new())
            }
            "/low" => (200, b"#EXTM3U\n#EXT-X-TARGETDURATION:1\n#EXTINF:1,\na.ts\n#EXTINF:1,\nb.ts\n#EXT-X-ENDLIST\n".to_vec()),
            _ => (200, path.as_bytes().to_vec()),
        });
        let stop = Stop::new(&Arc::new(AtomicBool::new(false)));
        let playable = Playable::direct(format!("{address}/master").parse().unwrap(), Vec::new());
        let live = Live::resolve(&playable, &stop, Arc::default(), &choice, None).unwrap().unwrap();
        let mut stream = live.open(&stop).unwrap().main;
        let mut bytes = String::new();
        stream.read_to_string(&mut bytes).unwrap();
        assert_eq!(bytes, "/a.ts/b.ts");
        assert_eq!(asked.lock().unwrap().iter().filter(|p| *p == "/high").count(), if manual { 1 } else { 2 });
    }
}
