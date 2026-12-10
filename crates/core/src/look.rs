//! What the apps' screens share of their look: the background of the
//! screens without a video, made by `tools/art/background.py` as large as
//! the TV draws its screens and drawn stretched over the screen, the green
//! of what is under way, the red of what went wrong and the loader
//! (loader.rs).

use image::ImageFormat;

pub mod loader;

const BACKGROUND: &[u8] = include_bytes!("look/background.jpg");

/// The time of an event under way, and what went well, as RGB.
pub const GREEN: u32 = 0x8fe3a0;
/// What went wrong, as a list not saved, as RGB.
pub const RED: u32 = 0xff7a7a;

/// A picture as RGBA bytes, row after row.
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// The background of the screens without a video.
pub fn background() -> Picture {
    let image = image::load_from_memory_with_format(BACKGROUND, ImageFormat::Jpeg).expect("the background is a JPEG").to_rgba8();
    let (width, height) = image.dimensions();
    Picture { width, height, rgba: image.into_raw() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_background_reads_as_an_opaque_picture_of_the_size_of_the_tv_screens() {
        let picture = background();
        assert_eq!((picture.width, picture.height), (1920, 1080));
        assert_eq!(picture.rgba.len(), 1920 * 1080 * 4);
        assert!(picture.rgba.chunks(4).all(|pixel| pixel[3] == 255));
    }
}
