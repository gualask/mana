//! The thumbnails kept on disk, in the data directory: one PNG for each
//! logo's URL, written whole and read at the next starts instead of asking
//! its server again; the folder is emptied at start once it grows past
//! MAX_CACHE_BYTES.

use std::io::Cursor;
use std::path::{Path, PathBuf};

use image::{ImageFormat, RgbaImage};

use super::Logo;
use crate::catalog::url_file_name;
use crate::log::{debug, log};

/// The folder of the thumbnails kept, in the data directory.
pub(super) const CACHE: &str = "logos";
/// Past this size at start the folder is emptied, and fills again with the
/// logos drawn: about a thousand thumbnails.
pub(super) const MAX_CACHE_BYTES: u64 = 16 * 1024 * 1024;

/// The folder of the thumbnails kept in `data_dir`: emptied once it passes
/// MAX_CACHE_BYTES, and made if needed.
pub(super) fn open(data_dir: &Path) -> PathBuf {
    let cache = data_dir.join(CACHE);
    let size: u64 = std::fs::read_dir(&cache)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.metadata().ok())
        .map(|metadata| metadata.len())
        .sum();
    if size > MAX_CACHE_BYTES {
        log!("logos: {} MB kept on disk, emptied", size / 1024 / 1024);
        let _ = std::fs::remove_dir_all(&cache);
    }
    if let Err(error) = std::fs::create_dir_all(&cache) {
        log!("logos: {} not created: {error}", cache.display());
    }
    cache
}

/// The PNG kept in `cache` for `url`, if any.
pub(super) fn read(cache: &Path, url: &str) -> Option<Vec<u8>> {
    std::fs::read(path(cache, url)).ok()
}

/// Keeps `logo` in `cache` for `url`, as a PNG written whole or not at all
/// (`files::write_whole`): a start reads only thumbnails written to the end.
pub(super) fn keep(cache: &Path, url: &str, logo: &Logo) {
    let Some(image) = RgbaImage::from_raw(logo.w, logo.h, logo.rgba.clone()) else { return };
    let (path, mut png) = (path(cache, url), Cursor::new(Vec::new()));
    let saved = image
        .write_to(&mut png, ImageFormat::Png)
        .map_err(|e| e.to_string())
        .and_then(|()| crate::files::write_whole(&path, png.get_ref()).map_err(|e| e.to_string()));
    if let Err(error) = saved {
        debug!("logos: {} not kept: {error}", path.display());
    }
}

/// Where the thumbnail of `url` is kept in `cache`.
fn path(cache: &Path, url: &str) -> PathBuf {
    cache.join(url_file_name(url, ".png"))
}
