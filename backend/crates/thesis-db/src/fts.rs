//! Free-text search over the `articles_fts` FTS5 table.
//!
//! FTS5 `MATCH` takes a query language of its own: a stray quote, `-`, `:` or
//! `NEAR(` in user text is a syntax error or an operator. The PostgreSQL search
//! this replaces parsed free text with `plainto_tsquery` and
//! `websearch_to_tsquery`; [`match_expression`] reads text the same two ways and
//! writes an FTS5 expression in which every term is a quoted string.

/// The PostgreSQL parser whose reading of user text a query follows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum QuerySyntax {
    /// `plainto_tsquery`: every word is required.
    Plain,
    /// `websearch_to_tsquery`: also `"quoted phrases"`, `or` between terms and `-excluded`.
    Web,
}

/// Rank weights for `bm25(articles_fts, ...)`, in the table's column order (title, summary,
/// source, category, content): PostgreSQL's default `ts_rank` weights for the A, B, B, C and
/// D labels the old search vector gave those columns.
pub(crate) const RANK: &str = "bm25(articles_fts, 1.0, 0.4, 0.4, 0.2, 0.1)";

/// The stop words of PostgreSQL's `english` configuration (Snowball `english.stop`). FTS5
/// indexes them, so a lone stop word is dropped from the query rather than required.
const STOP_WORDS: [&str; 127] = [
    "a",
    "about",
    "above",
    "after",
    "again",
    "against",
    "all",
    "am",
    "an",
    "and",
    "any",
    "are",
    "as",
    "at",
    "be",
    "because",
    "been",
    "before",
    "being",
    "below",
    "between",
    "both",
    "but",
    "by",
    "can",
    "did",
    "do",
    "does",
    "doing",
    "don",
    "down",
    "during",
    "each",
    "few",
    "for",
    "from",
    "further",
    "had",
    "has",
    "have",
    "having",
    "he",
    "her",
    "here",
    "hers",
    "herself",
    "him",
    "himself",
    "his",
    "how",
    "i",
    "if",
    "in",
    "into",
    "is",
    "it",
    "its",
    "itself",
    "just",
    "me",
    "more",
    "most",
    "my",
    "myself",
    "no",
    "nor",
    "not",
    "now",
    "of",
    "off",
    "on",
    "once",
    "only",
    "or",
    "other",
    "our",
    "ours",
    "ourselves",
    "out",
    "over",
    "own",
    "s",
    "same",
    "she",
    "should",
    "so",
    "some",
    "such",
    "t",
    "than",
    "that",
    "the",
    "their",
    "theirs",
    "them",
    "themselves",
    "then",
    "there",
    "these",
    "they",
    "this",
    "those",
    "through",
    "to",
    "too",
    "under",
    "until",
    "up",
    "very",
    "was",
    "we",
    "were",
    "what",
    "when",
    "where",
    "which",
    "while",
    "who",
    "whom",
    "why",
    "will",
    "with",
    "you",
    "your",
    "yours",
    "yourself",
    "yourselves",
];

#[derive(Debug, PartialEq, Eq)]
enum Item {
    Term(String),
    Excluded(String),
    Or,
}

/// The FTS5 expression for `text`, or `None` when nothing searchable is left. For only stop
/// words or punctuation PostgreSQL also matches nothing. For only excluded terms it matched
/// every other article; FTS5 cannot negate without a positive term, so a search matches
/// nothing there.
pub(crate) fn match_expression(text: &str, syntax: QuerySyntax) -> Option<String> {
    let mut groups: Vec<Vec<String>> = Vec::new();
    let mut excluded = Vec::new();
    let mut joins_previous = false;
    for item in items(text, syntax) {
        match item {
            Item::Or => joins_previous = !groups.is_empty(),
            Item::Excluded(term) => excluded.push(term),
            Item::Term(term) => {
                match groups.last_mut() {
                    Some(group) if joins_previous => group.push(term),
                    _ => groups.push(vec![term]),
                }
                joins_previous = false;
            }
        }
    }
    if groups.is_empty() {
        return None;
    }
    let mut expression = groups
        .iter()
        .map(|group| match group.as_slice() {
            [single] => single.clone(),
            many => format!("({})", many.join(" OR ")),
        })
        .collect::<Vec<_>>()
        .join(" AND ");
    for term in excluded {
        expression.push_str(" NOT ");
        expression.push_str(&term);
    }
    Some(expression)
}

fn items(text: &str, syntax: QuerySyntax) -> Vec<Item> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find(|c: char| !c.is_whitespace()) {
        rest = &rest[start..];
        if syntax == QuerySyntax::Web && rest.starts_with('"') {
            let body = &rest[1..];
            let end = body.find('"').unwrap_or(body.len());
            found.extend(phrase(&body[..end], true).map(Item::Term));
            rest = body.get(end + 1..).unwrap_or("");
            continue;
        }
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let word = &rest[..end];
        rest = &rest[end..];
        if syntax == QuerySyntax::Web {
            if word.eq_ignore_ascii_case("or") {
                found.push(Item::Or);
                continue;
            }
            if let Some(negated) = word.strip_prefix('-') {
                found.extend(phrase(negated, false).map(Item::Excluded));
                continue;
            }
        }
        found.extend(phrase(word, false).map(Item::Term));
    }
    found
}

/// One quoted FTS5 string for the letters and digits of `text`, lowercased. A single stop
/// word gives `None` unless it was quoted by the user; inside a phrase stop words stay, since
/// FTS5 indexed them and the phrase needs them to stay adjacent.
fn phrase(text: &str, quoted: bool) -> Option<String> {
    let tokens = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|token| !token.is_empty())
        .map(str::to_lowercase)
        .collect::<Vec<_>>();
    match tokens.as_slice() {
        [] => None,
        [single] if !quoted && STOP_WORDS.binary_search(&single.as_str()).is_ok() => None,
        _ => Some(format!("\"{}\"", tokens.join(" "))),
    }
}

#[cfg(test)]
mod tests {
    use super::{match_expression, QuerySyntax, STOP_WORDS};

    fn plain(text: &str) -> Option<String> {
        match_expression(text, QuerySyntax::Plain)
    }

    fn web(text: &str) -> Option<String> {
        match_expression(text, QuerySyntax::Web)
    }

    #[test]
    fn stop_words_are_sorted_for_binary_search() {
        assert!(STOP_WORDS.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn plain_text_requires_every_word_and_drops_stop_words() {
        assert_eq!(
            plain("The Climate  policy").as_deref(),
            Some("\"climate\" AND \"policy\"")
        );
        assert_eq!(
            plain("U.S. election").as_deref(),
            Some("\"u s\" AND \"election\"")
        );
        assert_eq!(plain("the of and"), None);
        assert_eq!(plain("  ?! "), None);
    }

    #[test]
    fn plain_text_treats_operators_as_words() {
        assert_eq!(
            plain("\"climate\" or -oil").as_deref(),
            Some("\"climate\" AND \"oil\"")
        );
    }

    #[test]
    fn user_text_cannot_reach_fts5_syntax() {
        assert_eq!(
            plain("title:foo NEAR(bar) \"* ^").as_deref(),
            Some("\"title foo\" AND \"near bar\"")
        );
        assert_eq!(
            web("\"unterminated phrase").as_deref(),
            Some("\"unterminated phrase\"")
        );
    }

    #[test]
    fn web_syntax_reads_phrases_or_and_exclusions() {
        assert_eq!(
            web("\"bank of america\" or energy -oil").as_deref(),
            Some("(\"bank of america\" OR \"energy\") NOT \"oil\"")
        );
        assert_eq!(
            web("or climate or").as_deref(),
            Some("\"climate\""),
            "a leading or trailing or joins nothing"
        );
        assert_eq!(web("-oil"), None, "an exclusion alone matches nothing");
    }
}
