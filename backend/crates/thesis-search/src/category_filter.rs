//! Normalize category query filters without changing real category spelling.

/// Drop blank and case-insensitive `all` filters after Python-compatible trimming.
///
/// Real categories keep their case and are borrowed from the original input.
pub fn normalize_category(category: Option<&str>) -> Option<&str> {
    category
        .map(|value| value.trim_matches(python_whitespace))
        .filter(|value| !value.is_empty() && !value.eq_ignore_ascii_case("all"))
}

fn python_whitespace(character: char) -> bool {
    character.is_whitespace() || matches!(character, '\u{001c}'..='\u{001f}')
}

#[cfg(test)]
mod tests {
    use super::normalize_category;

    #[test]
    fn no_filter_sentinels_include_python_control_whitespace() {
        assert_eq!(normalize_category(None), None);
        for value in ["", " ", "all", "All", " ALL ", "\u{001c}ALL\u{001f}"] {
            assert_eq!(normalize_category(Some(value)), None, "{value:?}");
        }
    }

    #[test]
    fn real_categories_are_trimmed_without_case_folding_or_vocabulary_restrictions() {
        assert_eq!(normalize_category(Some(" general ")), Some("general"));
        assert_eq!(normalize_category(Some("Politics")), Some("Politics"));
        assert_eq!(
            normalize_category(Some("\u{001c}Science\u{001f}")),
            Some("Science")
        );
        assert_eq!(normalize_category(Some("Local News")), Some("Local News"));
    }
}
