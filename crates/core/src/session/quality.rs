//! The quality menu over a live stream, the same on every screen: «Auto»
//! and the heights the stream offers, highest first, opened only when it
//! offers more than one. It stands over the viewing it was opened over
//! while its stream offers a choice; once it does not, as after a pause,
//! the apps close it. Its options come from the viewing's stats at each
//! step; each app only draws it.

use super::{Quality, Stats};

/// The menu's place among the options, over one viewing.
pub struct Menu {
    focus: usize,
    /// The viewing it was opened over (`Stats::viewing`).
    viewing: u64,
}

impl Menu {
    /// A menu on the quality in use over the viewing of `stats`, when its
    /// stream offers a choice.
    pub fn open(stats: &Stats) -> Option<Self> {
        if !offered(stats) {
            return None;
        }
        let focus = options(stats).iter().position(|&q| q == stats.quality).unwrap_or(0);
        Some(Self { focus, viewing: stats.viewing })
    }

    /// Whether the menu still stands over the viewing of `stats`: the one
    /// it was opened over, while its stream offers a choice.
    pub fn stands(&self, stats: Option<&Stats>) -> bool {
        stats.is_some_and(|stats| stats.viewing == self.viewing && offered(stats))
    }

    /// Moves the focus by `delta` options, stopping at either end.
    pub fn step(&mut self, stats: &Stats, delta: isize) {
        let last = options(stats).len() as isize - 1;
        self.focus = (self.focus.min(last as usize) as isize + delta).clamp(0, last) as usize;
    }

    /// Moves the focus to the option `index`, under the pointer.
    pub fn set_focus(&mut self, index: usize) {
        self.focus = index;
    }

    /// The options over the viewing of `stats`, and the place of the focus
    /// among them.
    pub fn options(&self, stats: &Stats) -> (Vec<Quality>, usize) {
        let options = options(stats);
        let focus = self.focus.min(options.len() - 1);
        (options, focus)
    }

    /// The option under the focus, to play.
    pub fn focused(&self, stats: &Stats) -> Quality {
        let (options, focus) = self.options(stats);
        options[focus]
    }
}

/// Whether the stream of `stats` offers more than one height to choose from.
pub fn offered(stats: &Stats) -> bool {
    stats.live.heights.len() > 1
}

/// «Auto», then the heights the stream of `stats` offers.
fn options(stats: &Stats) -> Vec<Quality> {
    std::iter::once(Quality::Auto).chain(stats.live.heights.iter().map(|&h| Quality::Lines(h))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stats(heights: &[u32], quality: Quality) -> Stats {
        let mut stats = Stats::default();
        stats.live.heights = heights.to_vec();
        stats.quality = quality;
        stats
    }

    #[test]
    fn offers_auto_then_the_heights_from_the_highest_and_opens_on_the_one_in_use() {
        let three = stats(&[1080, 720, 360], Quality::Lines(720));
        let mut menu = Menu::open(&three).unwrap();
        let (options, focus) = menu.options(&three);
        assert_eq!(options, [Quality::Auto, Quality::Lines(1080), Quality::Lines(720), Quality::Lines(360)]);
        assert_eq!(focus, 2);
        menu.step(&three, 5);
        assert_eq!(menu.focused(&three), Quality::Lines(360));
        menu.step(&three, -9);
        assert_eq!(menu.focused(&three), Quality::Auto);
        // A choice no longer offered, as after a channel change, opens on Auto.
        let other = stats(&[1080, 576], Quality::Lines(720));
        assert_eq!(Menu::open(&other).unwrap().focused(&other), Quality::Auto);
    }

    #[test]
    fn opens_only_on_a_choice_and_keeps_the_focus_within_fewer_heights() {
        assert!(Menu::open(&stats(&[], Quality::Auto)).is_none());
        assert!(Menu::open(&stats(&[1080], Quality::Auto)).is_none());
        let mut menu = Menu::open(&stats(&[1080, 720, 360], Quality::Lines(360))).unwrap();
        let fewer = stats(&[1080, 720], Quality::Lines(360));
        assert_eq!(menu.focused(&fewer), Quality::Lines(720));
        menu.step(&fewer, -1);
        assert_eq!(menu.focused(&fewer), Quality::Lines(1080));
    }

    #[test]
    fn stands_over_its_viewing_while_it_offers_a_choice() {
        let watched = stats(&[1080, 720], Quality::Auto);
        let menu = Menu::open(&watched).unwrap();
        assert!(menu.stands(Some(&watched)));
        // Paused, the stream offers nothing; stopped, there is no viewing;
        // resumed, it is another viewing.
        assert!(!menu.stands(Some(&stats(&[], Quality::Auto))));
        assert!(!menu.stands(None));
        assert!(!menu.stands(Some(&Stats { viewing: watched.viewing + 1, ..watched.clone() })));
    }
}
