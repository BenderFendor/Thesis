//! Finding known entities in article text (plan 05 section 4.5). Matching is deliberately strict:
//! whole words only, names of at least four characters, and a name that belongs to two candidate
//! entities is dropped instead of guessed. Matching is case-insensitive for ASCII letters, which
//! keeps byte offsets identical to the original text.

/// An entity that may be mentioned, by one display name.
#[derive(Clone, Debug)]
pub struct Candidate<'a> {
    pub entity_id: &'a str,
    pub name: &'a str,
}

/// The first place an entity is named, and how often it is named.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mention {
    pub entity_id: String,
    pub name: String,
    /// Byte offsets of the first match in the original text.
    pub start: usize,
    pub end: usize,
    pub occurrences: usize,
}

const MIN_NAME_CHARS: usize = 4;

fn is_word_char(character: char) -> bool {
    character.is_alphanumeric()
}

/// Byte offsets of every whole-word occurrence of `needle` in `haystack` (both ASCII-lowercased).
fn whole_word_matches(haystack: &str, needle: &str) -> Vec<usize> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(offset) = haystack[from..].find(needle) {
        let start = from + offset;
        let end = start + needle.len();
        let before = haystack[..start].chars().next_back();
        let after = haystack[end..].chars().next();
        if !before.is_some_and(is_word_char) && !after.is_some_and(is_word_char) {
            found.push(start);
        }
        from = start + needle.len().max(1);
    }
    found
}

/// Mentions of the candidates in `text`, one per entity, in order of first appearance.
#[must_use]
pub fn find_mentions(text: &str, candidates: &[Candidate<'_>]) -> Vec<Mention> {
    let lowered_text = text.to_ascii_lowercase();
    let usable: Vec<(&Candidate<'_>, String)> = candidates
        .iter()
        .map(|candidate| (candidate, candidate.name.trim().to_ascii_lowercase()))
        .filter(|(_, name)| name.chars().count() >= MIN_NAME_CHARS)
        .collect();
    let mut mentions: Vec<Mention> = usable
        .iter()
        .filter(|(candidate, name)| {
            // A name that two different entities share cannot be attributed to either.
            !usable.iter().any(|(other, other_name)| {
                other_name == name && other.entity_id != candidate.entity_id
            })
        })
        .filter_map(|(candidate, name)| {
            let starts = whole_word_matches(&lowered_text, name);
            let first = *starts.first()?;
            Some(Mention {
                entity_id: candidate.entity_id.to_owned(),
                name: candidate.name.to_owned(),
                start: first,
                end: first + name.len(),
                occurrences: starts.len(),
            })
        })
        .collect();
    mentions.sort_by(|a, b| (a.start, &a.entity_id).cmp(&(b.start, &b.entity_id)));
    mentions.dedup_by(|a, b| a.entity_id == b.entity_id);
    mentions
}

#[cfg(test)]
mod tests {
    use super::{find_mentions, Candidate};

    fn candidates<'a>(items: &'a [(&'a str, &'a str)]) -> Vec<Candidate<'a>> {
        items
            .iter()
            .map(|(entity_id, name)| Candidate { entity_id, name })
            .collect()
    }

    #[test]
    fn a_name_is_found_as_a_whole_word_with_its_first_span_and_count() {
        let text = "Shares of Cox Enterprises rose. cox enterprises declined to comment; Cox Enterprisesfoo is unrelated.";
        let found = find_mentions(text, &candidates(&[("e1", "Cox Enterprises")]));
        assert_eq!(found.len(), 1);
        assert_eq!(
            (found[0].start, found[0].end, found[0].occurrences),
            (10, 25, 2)
        );
        assert_eq!(&text[found[0].start..found[0].end], "Cox Enterprises");
    }

    #[test]
    fn short_names_and_substrings_of_longer_words_do_not_match() {
        let text = "The Fox network aired it. Disneyland is not Disney.";
        let found = find_mentions(text, &candidates(&[("short", "Fox"), ("e2", "Disney")]));
        assert_eq!(
            found.len(),
            1,
            "three-letter names are ignored; Disneyland is a different word"
        );
        assert_eq!(found[0].entity_id, "e2");
        assert_eq!(found[0].occurrences, 1);
    }

    #[test]
    fn a_name_two_entities_share_is_dropped_and_results_follow_the_text_order() {
        let text = "Meta said Acme Holdings agreed.";
        let found = find_mentions(
            text,
            &candidates(&[
                ("a", "Acme Holdings"),
                ("b", "Acme Holdings"),
                ("c", "Meta"),
                ("d", "Absent Corp"),
            ]),
        );
        let ids: Vec<_> = found
            .iter()
            .map(|mention| mention.entity_id.as_str())
            .collect();
        assert_eq!(
            ids,
            ["c"],
            "the shared name is ambiguous, and absent names give nothing"
        );
        assert!(find_mentions("", &candidates(&[("a", "Acme")])).is_empty());
    }

    #[test]
    fn offsets_stay_valid_with_non_ascii_text_before_the_match() {
        let text = "Café owners at Walt Disney spoke.";
        let found = find_mentions(text, &candidates(&[("w", "walt disney")]));
        assert_eq!(&text[found[0].start..found[0].end], "Walt Disney");
    }
}
