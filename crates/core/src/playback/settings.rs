//! What a client sets for one playback.

#[derive(Clone, Debug)]
pub struct Settings {
    /// A local file starts again at its end.
    pub loop_playback: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { loop_playback: true }
    }
}
