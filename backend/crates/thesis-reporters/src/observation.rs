//! Turns the raw author strings of one article into byline observations and names the outlet
//! scope an author alias lives in (plan 06 section 4).

use crate::byline::{is_placeholder_name, is_wire_name, normalize_name, parse_byline};

/// One author found in an article's byline. `raw_text` is the untouched source string, so a
/// better parser can re-run later without losing data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Observation {
    /// Raw byline string this author came from.
    pub raw_text: String,
    /// Cleaned display name.
    pub name: String,
    /// Lowercase, whitespace-collapsed key of `name`.
    pub normalized_name: String,
    /// Agency named in the same byline, if any.
    pub agency_context: Option<String>,
    /// A wire credit, desk or CMS placeholder, not a person.
    pub is_collective: bool,
}

/// Observations for the author strings a feed gave for one article, in order. Strings that hold
/// no author (blank, email only) produce nothing.
pub fn observe_rss_bylines(raw_authors: &[String]) -> Vec<Observation> {
    raw_authors
        .iter()
        .flat_map(|raw| {
            let parsed = parse_byline(raw);
            let context = parsed.agency_context.clone();
            parsed.authors.into_iter().map(move |name| Observation {
                raw_text: raw.clone(),
                normalized_name: normalize_name(&name),
                is_collective: is_wire_name(&name) || is_placeholder_name(&name),
                name,
                agency_context: context.clone(),
            })
        })
        .collect()
}

/// The outlet an author alias is scoped to: the catalog name before ` - ` and without a trailing
/// parenthetical, so `The Guardian - UK`, `The Guardian`, `ArXiv CS (AI)` and `ArXiv CS (CL)` each
/// share one scope per outlet.
pub fn outlet_scope(source: &str) -> String {
    let base = source.split(" - ").next().unwrap_or(source).trim();
    let without_group = match base.rsplit_once(" (") {
        Some((head, tail)) if tail.ends_with(')') && !head.trim().is_empty() => head,
        _ => base,
    };
    without_group
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::{observe_rss_bylines, outlet_scope};

    fn raw(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    #[test]
    fn composite_and_clean_strings_become_ordered_observations() {
        let observations = observe_rss_bylines(&raw(&[
            "Gene Johnson and Ana Ruiz, Associated Press",
            "Ben  Cole",
            "",
        ]));
        let names: Vec<_> = observations.iter().map(|o| o.name.as_str()).collect();
        assert_eq!(names, ["Gene Johnson", "Ana Ruiz", "Ben Cole"]);
        assert_eq!(
            observations[0].agency_context.as_deref(),
            Some("Associated Press")
        );
        assert_eq!(
            observations[1].raw_text,
            "Gene Johnson and Ana Ruiz, Associated Press"
        );
        assert_eq!(observations[2].normalized_name, "ben cole");
        assert!(observations.iter().all(|o| !o.is_collective));
    }

    #[test]
    fn collective_bylines_are_flagged() {
        let observations = observe_rss_bylines(&raw(&["Reuters"]));
        assert_eq!(observations.len(), 1);
        assert!(observations[0].is_collective);
    }

    #[test]
    fn placeholders_are_flagged_like_wire_credits() {
        let observations = observe_rss_bylines(&raw(&["Jane Doe", "Ana Ruiz"]));
        assert!(observations[0].is_collective && !observations[1].is_collective);
    }

    #[test]
    fn feed_variants_share_one_outlet_scope() {
        assert_eq!(outlet_scope("The Guardian - UK"), "The Guardian");
        assert_eq!(outlet_scope("The  Guardian"), "The Guardian");
        assert_eq!(outlet_scope("BBC News - Home"), "BBC News");
        assert_eq!(outlet_scope("Politico"), "Politico");
        assert_eq!(outlet_scope("ArXiv CS (AI)"), "ArXiv CS");
        assert_eq!(outlet_scope("ArXiv CS (CL)"), "ArXiv CS");
        assert_eq!(outlet_scope("(Unnamed)"), "(Unnamed)");
    }
}
