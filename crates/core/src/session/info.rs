//! The information panel over the video, the same on every screen: what it
//! says of a viewing (the channel, its state and the time watched; the
//! formats and, when the stream offers more than one, the quality) and
//! when it shows: closed at first, shown while a viewing starts or
//! resumes, until SHOWN_AT_START after its first frame, and while it is
//! paused; up and down toggle it. It follows the viewings by their stats,
//! so that each app only draws it, its own way. It only reads the counters
//! the viewing keeps anyway.

use std::borrow::Cow;
use std::time::{Duration, Instant};

use super::{Quality, State, Stats};
use crate::language::{Language, Localized};
use crate::playback::{AudioCodec, Formats, VideoCodec};
use crate::text;

/// How long the information shows on its own once a viewing's first frame
/// shows.
pub const SHOWN_AT_START: Duration = Duration::from_secs(5);

/// When the panel shows.
pub struct Panel {
    /// Opened with up or down, until closed the same way.
    open: bool,
    /// Shown on its own until then, after a viewing started: held while it
    /// waits for its first frame.
    until: Option<Instant>,
    /// When the viewing followed started.
    since: Instant,
    /// The viewing followed (`Stats::viewing`).
    viewing: Option<u64>,
}

impl Default for Panel {
    fn default() -> Self {
        Self { open: false, until: None, since: Instant::now(), viewing: None }
    }
}

impl Panel {
    /// Follows the viewing of `stats`: one that starts or resumes shows
    /// the information until its first frame and SHOWN_AT_START after.
    pub fn follow(&mut self, stats: &Stats) {
        let now = Instant::now();
        if self.viewing != Some(stats.viewing) {
            (self.viewing, self.since) = (Some(stats.viewing), now);
            self.until = Some(now + SHOWN_AT_START);
        }
        // While it waits for its first frame, the information stays.
        if let Some(until) = &mut self.until
            && stats.waiting()
        {
            *until = (*until).max(now + SHOWN_AT_START);
        }
    }

    /// Up or down: closes the panel shown, else opens it.
    pub fn toggle(&mut self) {
        self.open = !self.on();
        self.until = None;
    }

    /// How long the viewing has been going.
    pub fn watched(&self) -> Duration {
        self.since.elapsed()
    }

    /// Whether it shows over the viewing of `stats`: opened, at its start,
    /// or paused.
    pub fn shown(&self, stats: &Stats) -> bool {
        self.on() || stats.state == State::Paused
    }

    /// Opened, or shown on its own after a viewing started.
    fn on(&self) -> bool {
        self.open || self.until.is_some_and(|until| Instant::now() < until)
    }
}

/// What the panel says of a viewing, in a language.
#[derive(Debug, PartialEq)]
pub struct Info {
    /// The channel.
    pub name: String,
    /// The viewing's state, or its error.
    pub state: String,
    /// Whether it ended in an error.
    pub failed: bool,
    /// The time watched.
    pub watched: String,
    /// The video and audio played, once known.
    pub formats: Vec<Field>,
    /// The quality asked for, when the stream offers more than one.
    pub quality: Option<Field>,
}

impl Info {
    /// What the panel says of the viewing of `stats`, `watched` after it
    /// started.
    pub fn of(stats: &Stats, watched: Duration, language: Language) -> Self {
        Self {
            name: stats.name.clone(),
            state: stats.state.text(language),
            failed: matches!(stats.state, State::Failed(_)),
            watched: clock(watched),
            formats: formats(stats.playback.formats.as_ref(), language),
            quality: quality(stats, language),
        }
    }
}

/// A label, then its value and, in grey, what goes with it.
#[derive(Debug, PartialEq)]
pub struct Field {
    pub label: Cow<'static, str>,
    pub value: String,
    pub aside: Option<String>,
}

impl Field {
    fn new(label: &'static str, value: String) -> Self {
        Self { label: Cow::Borrowed(label), value, aside: None }
    }
}

/// The video and audio the decoder plays, once known.
fn formats(formats: Option<&Formats>, language: Language) -> Vec<Field> {
    let Some(formats) = formats else { return Vec::new() };
    let video = match formats.video {
        VideoCodec::H264 => "H.264",
        VideoCodec::H265 => "HEVC",
    };
    let audio = match formats.audio {
        Some(AudioCodec::Aac) => "AAC".into(),
        Some(AudioCodec::Ac3) => "AC-3".into(),
        Some(AudioCodec::Eac3) => "E-AC-3".into(),
        None => text!(language, "info-no-audio"),
    };
    vec![
        Field::new("VIDEO", format!("{video} {}×{}", formats.width, formats.height)),
        Field::new("AUDIO", audio),
    ]
}

/// The quality asked for and, in grey, the heights offered, when the
/// stream offers more than one.
fn quality(stats: &Stats, language: Language) -> Option<Field> {
    let heights = &stats.live.heights;
    if heights.len() < 2 {
        return None;
    }
    let offered: Vec<String> = heights.iter().rev().map(|&h| Quality::Lines(h).label()).collect();
    let label = text!(language, "info-quality");
    Some(Field { label: Cow::Owned(label), value: stats.quality.label(), aside: Some(offered.join(" ")) })
}

/// `elapsed` as minutes and seconds, with the hours past the first.
fn clock(elapsed: Duration) -> String {
    let seconds = elapsed.as_secs();
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 { format!("{hours}:{minutes:02}:{seconds:02}") } else { format!("{minutes}:{seconds:02}") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::playback;
    use crate::session::Failure;

    #[test]
    fn the_fields_name_the_formats_and_the_quality_only_with_variants() {
        let mut stats = Stats::default();
        let it = Language::Italian;
        assert!(formats(None, it).is_empty());
        let played = Formats { video: VideoCodec::H264, width: 1920, height: 1080, audio: Some(AudioCodec::Aac) };
        assert_eq!(
            formats(Some(&played), it),
            [Field::new("VIDEO", "H.264 1920×1080".into()), Field::new("AUDIO", "AAC".into())]
        );
        let silent = Formats { audio: None, ..played };
        assert_eq!(formats(Some(&silent), it)[1].value, "nessuno");
        assert_eq!(formats(Some(&silent), Language::English)[1].value, "none");
        stats.live.heights = vec![1080];
        assert_eq!(quality(&stats, it), None);
        stats.live.heights = vec![360, 720, 1080];
        stats.quality = Quality::Auto;
        let field = quality(&stats, it).unwrap();
        assert_eq!((field.label.as_ref(), field.value.as_str(), field.aside.as_deref()), ("QUALITÀ", "Auto", Some("1080p 720p 360p")));
        assert_eq!(quality(&stats, Language::English).unwrap().label, "QUALITY");
        stats.quality = Quality::Lines(720);
        assert_eq!(quality(&stats, it).unwrap().value, "720p");
    }

    #[test]
    fn the_state_reads_as_a_word_and_an_error_as_itself() {
        let it = Language::Italian;
        let info = |state: State, language| Info::of(&Stats { state, ..Stats::default() }, Duration::from_secs(75), language);
        let playing = info(State::Playing, it);
        assert_eq!((playing.state.as_str(), playing.failed, playing.watched.as_str()), ("In riproduzione", false, "1:15"));
        assert_eq!(info(State::Stopped, Language::English).state, "Stopped");
        let failed = info(State::Failed(Failure::Thread("Resource temporarily unavailable".into())), it);
        assert_eq!((failed.state.as_str(), failed.failed), ("Errore: Resource temporarily unavailable", true));
        let codec = State::Failed(Failure::Playback(playback::Error::VideoCodec(Some("mpeg2video 720×576".into()))));
        assert_eq!(info(codec.clone(), it).state, "Errore: codec video non supportato: mpeg2video 720×576");
        assert_eq!(info(codec, Language::English).state, "Error: unsupported video codec: mpeg2video 720×576");
        let no_video = State::Failed(Failure::Playback(playback::Error::VideoCodec(None)));
        assert_eq!(info(no_video, it).state, "Errore: il flusso non ha video");
        assert_eq!(clock(Duration::from_secs(3725)), "1:02:05");
    }

    #[test]
    fn each_viewing_started_or_resumed_shows_it_and_up_or_down_toggle_it() {
        let mut panel = Panel::default();
        let playing = |viewing| Stats { viewing, state: State::Playing, ..Stats::default() };
        assert!(!panel.shown(&playing(1)), "closed before any viewing");
        panel.follow(&playing(1));
        assert!(panel.shown(&playing(1)));
        panel.toggle();
        panel.follow(&playing(1));
        assert!(!panel.shown(&playing(1)), "the same viewing keeps it closed");
        assert!(panel.shown(&Stats { state: State::Paused, ..playing(1) }), "a pause shows it");
        panel.follow(&playing(2));
        assert!(panel.shown(&playing(2)), "the viewing resumed shows it again");
        panel.toggle();
        assert!(!panel.shown(&playing(2)));
        panel.toggle();
        assert!(panel.shown(&playing(2)));
    }

    #[test]
    fn a_viewing_waits_for_its_first_frame_until_it_shows_one_or_ends() {
        let mut stats = Stats::default();
        assert!(stats.waiting());
        stats.state = State::Paused;
        assert!(!stats.waiting(), "a pause waits for the viewer");
        stats.state = State::Playing;
        stats.playback.presented_ms = Some(0);
        assert!(!stats.waiting());
        stats.playback.presented_ms = None;
        stats.state = State::Failed(Failure::Thread("no network".into()));
        assert!(!stats.waiting(), "nor after its end");
    }
}
