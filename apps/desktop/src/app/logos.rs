//! The logos of the rows, as on the TV: the core's thumbnails
//! (`catalog::logos`), each shown through a Rune image once it came, the
//! one longest away from the focus given up first. A logo given up comes
//! back from its copy on disk.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use mana_core::catalog::logos::{Loader, Logo, THUMBNAIL};
use rune::Pixels;

use super::levels::Row;

/// Rows each way from the focus whose logos are asked for, the nearest
/// first: the rows shown and about as many around them.
const AROUND: usize = 20;
/// Thumbnails of the largest size kept, so that scrolling back a few
/// hundred rows finds them still there.
const KEPT: usize = 450;
/// The bytes they take: about 16 MiB.
const MAX_BYTES: usize = KEPT * THUMBNAIL.0 as usize * THUMBNAIL.1 as usize * 4;

pub struct Logos {
    loader: Loader,
    shown: HashMap<String, Shown>,
    failed: HashSet<String>,
    /// The bytes of the thumbnails in `shown`.
    bytes: usize,
    /// Counts the calls of `want`, which say what is near the focus.
    tick: u64,
}

struct Shown {
    pixels: Pixels,
    bytes: usize,
    /// The `tick` it was last near the focus.
    near: u64,
}

impl Logos {
    /// The logos whose thumbnails `data_dir` keeps.
    pub fn new(data_dir: &Path) -> Self {
        Self { loader: Loader::start(data_dir), shown: HashMap::new(), failed: HashSet::new(), bytes: 0, tick: 0 }
    }

    /// The logos of `rows` around `focus` are near it: those kept are the
    /// last given up, those not come yet are asked for.
    pub fn want(&mut self, rows: &[Row], focus: usize) {
        self.tick += 1;
        let mut near: Vec<usize> = (focus.saturating_sub(AROUND)..(focus + AROUND + 1).min(rows.len())).collect();
        near.sort_by_key(|&i| i.abs_diff(focus));
        let mut missing = Vec::new();
        for url in near.into_iter().filter_map(|i| rows[i].channel()?.logo.as_deref()) {
            match self.shown.get_mut(url) {
                Some(shown) => shown.near = self.tick,
                None if !self.failed.contains(url) => missing.push(url),
                None => {}
            }
        }
        self.loader.want(missing.into_iter());
    }

    /// Takes the thumbnails that came; whether any did.
    pub fn take(&mut self) -> bool {
        let mut came = false;
        while let Some((url, result)) = self.loader.take() {
            match result {
                Ok(logo) => {
                    self.keep(url, logo);
                    came = true;
                }
                Err(_) => {
                    self.failed.insert(url);
                }
            }
        }
        came
    }

    /// The logo of `url`, once it came.
    pub fn get(&self, url: &str) -> Option<&Pixels> {
        self.shown.get(url).map(|shown| &shown.pixels)
    }

    /// Keeps the logo of `url`, near the focus, then gives up those longest
    /// away from it while the thumbnails pass MAX_BYTES.
    fn keep(&mut self, url: String, logo: Logo) {
        let (bytes, pixels) = (logo.rgba.len(), Pixels::new());
        pixels.set(logo.w, logo.h, logo.rgba);
        self.bytes += bytes;
        if let Some(old) = self.shown.insert(url, Shown { pixels, bytes, near: self.tick }) {
            self.bytes -= old.bytes;
        }
        while self.bytes > MAX_BYTES {
            let Some(farthest) = self.shown.iter().min_by_key(|(_, shown)| shown.near).map(|(url, _)| url.clone()) else { break };
            let given_up = self.shown.remove(&farthest).expect("found above");
            self.bytes -= given_up.bytes;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn logo() -> Logo {
        let (w, h) = THUMBNAIL;
        Logo { w, h, rgba: vec![255; (w * h * 4) as usize] }
    }

    #[test]
    fn past_the_budget_the_logos_longest_away_from_the_focus_are_given_up() {
        let mut logos = Logos::new(&std::env::temp_dir().join(format!("mana-desktop-logos-{}", std::process::id())));
        let size = logo().rgba.len();
        // Each logo comes while a later row has the focus.
        for i in 0..KEPT {
            logos.tick += 1;
            logos.keep(format!("logo-{i}"), logo());
        }
        assert_eq!((logos.shown.len(), logos.bytes), (KEPT, KEPT * size));
        // The first logo is near the focus again, then one more comes.
        logos.tick += 1;
        logos.shown.get_mut("logo-0").unwrap().near = logos.tick;
        logos.keep("logo-new".into(), logo());
        assert_eq!((logos.shown.len(), logos.bytes), (KEPT, KEPT * size));
        assert!(logos.get("logo-1").is_none(), "the one longest away given up");
        assert!(logos.get("logo-0").is_some() && logos.get("logo-new").is_some());
        // The same logo coming again is counted once.
        logos.keep("logo-new".into(), logo());
        assert_eq!(logos.bytes, KEPT * size);
    }
}
