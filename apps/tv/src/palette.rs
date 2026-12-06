//! The app's colours as RGB, shared by the screens on the TV and the page
//! the phone opens.

/// The screens' background, and the panels over the video.
pub const BACKGROUND: u32 = 0x10131a;
pub const ROW: u32 = 0x1b2030;
pub const FOCUS: u32 = 0x2d6cdf;
pub const TEXT: u32 = 0xf2f4f8;
pub const MUTED: u32 = 0x9aa3b5;
pub const ERROR: u32 = mana_core::look::RED;
/// What went well, as a list saved, and the time of an event under way.
pub const OK: u32 = mana_core::look::GREEN;
