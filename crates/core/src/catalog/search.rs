//! Finding channels and events by name: the text typed against each one's
//! title and group, regardless of case and accents, so that `serie a`
//! finds the matches of Serie A and `fior` Monza - Fiorentina.

use super::Channel;

/// At most this many channels found, the first in order.
pub const MAX_FOUND: usize = 200;

/// Channels to search, with the text each is found by folded once: the
/// keys typed search the same channels again and again.
pub struct Index {
    channels: Vec<Channel>,
    /// Each channel's title and group, folded.
    texts: Vec<String>,
}

impl Index {
    pub fn new(channels: Vec<Channel>) -> Self {
        let texts = channels.iter().map(|c| fold(&format!("{} {}", c.name.as_deref().unwrap_or(""), c.group.as_deref().unwrap_or("")))).collect();
        Self { channels, texts }
    }

    /// The channels whose title or group contains every word of `query`,
    /// in their order; none for a query without words.
    pub fn search(&self, query: &str) -> Vec<Channel> {
        let words: Vec<String> = fold(query).split_whitespace().map(str::to_string).collect();
        if words.is_empty() {
            return Vec::new();
        }
        let found = self.channels.iter().zip(&self.texts).filter(|(_, text)| words.iter().all(|word| text.contains(word.as_str())));
        found.map(|(channel, _)| channel.clone()).take(MAX_FOUND).collect()
    }
}

/// `text` in lowercase, the accents of Latin letters taken off.
fn fold(text: &str) -> String {
    text.chars().flat_map(char::to_lowercase).map(unaccented).collect()
}

fn unaccented(c: char) -> char {
    match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => 'a',
        'ç' | 'ć' | 'č' => 'c',
        'ď' | 'đ' => 'd',
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ė' | 'ę' | 'ě' => 'e',
        'ğ' => 'g',
        'ì' | 'í' | 'î' | 'ï' | 'ī' | 'ı' => 'i',
        'ł' | 'ľ' => 'l',
        'ñ' | 'ń' | 'ň' => 'n',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ő' => 'o',
        'ř' => 'r',
        'ś' | 'š' | 'ş' | 'ș' => 's',
        'ť' | 'ţ' | 'ț' => 't',
        'ù' | 'ú' | 'û' | 'ü' | 'ū' | 'ů' | 'ű' => 'u',
        'ý' | 'ÿ' => 'y',
        'ź' | 'ż' | 'ž' => 'z',
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::ChannelError;

    fn channel(name: &str, group: &str) -> Channel {
        let group = (!group.is_empty()).then(|| group.to_string());
        Channel { name: Some(name.into()), logo: None, group, starts_at: None, play: Err(ChannelError::NoStream) }
    }

    fn names(found: &[Channel]) -> Vec<&str> {
        found.iter().map(|c| c.name.as_deref().unwrap()).collect()
    }

    #[test]
    fn every_word_is_found_in_the_title_or_the_group_regardless_of_case_and_accents() {
        let channels = [
            channel("Monza - Fiorentina", "Italian Serie A"),
            channel("Botafogo FR - São Paulo", "Brasile Serie A"),
            channel("Rai 1", "Rai"),
            channel("Malmö - Hammarby", ""),
        ];
        let index = Index::new(channels.to_vec());
        assert_eq!(names(&index.search("fior")), ["Monza - Fiorentina"]);
        assert_eq!(names(&index.search("SERIE a")), ["Monza - Fiorentina", "Botafogo FR - São Paulo"]);
        assert_eq!(names(&index.search("sao serie")), ["Botafogo FR - São Paulo"]);
        assert_eq!(names(&index.search("MALMO")), ["Malmö - Hammarby"]);
        assert_eq!(names(&index.search("rai 1")), ["Rai 1"]);
        assert!(index.search("  ").is_empty());
        assert!(index.search("juventus").is_empty());
    }

    #[test]
    fn at_most_max_found_are_given() {
        let channels: Vec<Channel> = (0..MAX_FOUND + 5).map(|i| channel(&format!("Event {i}"), "")).collect();
        let found = Index::new(channels).search("event");
        assert_eq!(names(&found), (0..MAX_FOUND).map(|i| format!("Event {i}")).collect::<Vec<_>>(), "the first, in order");
    }
}
