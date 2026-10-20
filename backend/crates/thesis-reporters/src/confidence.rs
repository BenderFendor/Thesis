//! Confidence tiers for a reporter or alias (plan 06 section 5.4).
//!
//! The tier is computed from the evidence on every read and never stored as a guess. Rules run
//! in order and the first match wins; boosts then add a little for corroboration.

use crate::byline::looks_like_person;

/// Display tier of an identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier {
    /// A verified author page names this person.
    Verified,
    /// Several independent kinds of evidence agree.
    Strong,
    /// Some evidence, not enough to call it settled.
    Likely,
    /// Only a name, or not a person-like name at all.
    Unmatched,
}

/// What is known about one identity. Counts are of distinct things, not of mentions.
#[derive(Clone, Debug, Default)]
pub struct Evidence {
    /// The canonical author URL is a person-level profile page.
    pub author_url_is_person_profile: bool,
    /// A verified citation of that author page exists.
    pub verified_author_page_citation: bool,
    /// A Wikidata item is matched.
    pub wikidata_match: bool,
    /// The matched item shows a journalism occupation or employer.
    pub journalism_evidence: bool,
    /// Distinct kinds of identity link (Wikidata, `sameAs`, author page, social profile).
    pub identity_edge_kinds: usize,
    /// The identity carries a Wikidata link.
    pub has_wikidata_edge: bool,
    /// The identity carries a `sameAs` link.
    pub has_same_as_edge: bool,
    /// Accepted claims attached to the identity.
    pub claims: usize,
    /// Distinct source types behind those claims.
    pub claim_source_types: usize,
    /// A byline observation confirmed by an author page.
    pub verified_byline_evidence: bool,
    /// Articles in which the name was observed.
    pub article_observations: usize,
    /// Boost inputs.
    pub has_author_page_url: bool,
    /// A Wikipedia extract is attached.
    pub has_wikipedia_extract: bool,
    /// Social profile links are attached.
    pub has_social_links: bool,
}

/// A tier, its score and the rule that decided it, so the UI can show why.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Confidence {
    /// Display tier.
    pub tier: Tier,
    /// Score between 0 and 1.
    pub score: f64,
    /// Number of the matching rule in the plan's table, `0` for the default.
    pub rule: u8,
}

/// Tier for `name` given its evidence.
pub fn assess(name: &str, evidence: &Evidence) -> Confidence {
    if !looks_like_person(name) {
        return Confidence {
            tier: Tier::Unmatched,
            score: 0.10,
            rule: 0,
        };
    }
    let (tier, base, rule) = base_rule(evidence);
    if tier == Tier::Unmatched {
        return Confidence {
            tier,
            score: base,
            rule,
        };
    }
    let extra_sources = evidence.claim_source_types.saturating_sub(1).min(2) as f64 * 0.05;
    let boosts = extra_sources
        + if evidence.has_author_page_url {
            0.05
        } else {
            0.0
        }
        + if evidence.has_wikipedia_extract {
            0.05
        } else {
            0.0
        }
        + if evidence.has_social_links { 0.03 } else { 0.0 };
    Confidence {
        tier,
        score: (base + boosts).min(1.0),
        rule,
    }
}

fn base_rule(e: &Evidence) -> (Tier, f64, u8) {
    let wikidata_journalism = e.wikidata_match && e.journalism_evidence;
    if e.author_url_is_person_profile && e.verified_author_page_citation {
        (Tier::Verified, 0.95, 1)
    } else if wikidata_journalism && e.identity_edge_kinds >= 3 && e.claims >= 1 {
        (Tier::Strong, 0.88, 2)
    } else if e.identity_edge_kinds >= 3 && e.claims >= 3 {
        (Tier::Strong, 0.85, 3)
    } else if e.wikidata_match && e.claims >= 1 {
        (Tier::Strong, 0.80, 4)
    } else if wikidata_journalism {
        (Tier::Strong, 0.78, 5)
    } else if e.author_url_is_person_profile {
        (Tier::Strong, 0.80, 6)
    } else if e.verified_byline_evidence && e.article_observations >= 5 {
        (Tier::Strong, 0.70, 7)
    } else if e.article_observations >= 5 && e.claims >= 1 {
        (Tier::Strong, 0.70, 8)
    } else if e.claims >= 3 && e.claim_source_types >= 2 {
        (Tier::Strong, 0.75, 9)
    } else if e.has_wikidata_edge {
        (Tier::Strong, 0.75, 10)
    } else if e.has_same_as_edge {
        (Tier::Likely, 0.60, 10)
    } else if e.claims >= 1 {
        (Tier::Likely, 0.50, 11)
    } else if e.article_observations >= 1 {
        let score = match e.article_observations {
            1 => 0.45,
            2 => 0.55,
            _ => 0.60,
        };
        (Tier::Likely, score, 12)
    } else {
        (Tier::Unmatched, 0.10, 0)
    }
}

/// Stored facts about an alias that feed its tier.
#[derive(Clone, Debug, Default)]
pub struct AliasFacts<'a> {
    /// Articles in which the name was observed.
    pub article_observations: usize,
    /// Author page URLs seen on its articles.
    pub author_urls: &'a [String],
    /// `sameAs` URLs seen on its articles.
    pub same_as: &'a [String],
    /// A Wikidata journalist was matched to this alias.
    pub wikidata_matched: bool,
}

/// Evidence for [`assess`] from stored facts. Claims and author-page citations are not collected
/// yet, so those inputs stay empty and the strongest tiers need a Wikidata match or a profile page.
pub fn evidence_from_facts(facts: &AliasFacts<'_>) -> Evidence {
    let wikidata_in_same_as = facts
        .same_as
        .iter()
        .any(|url| url.contains("wikidata.org/"));
    let social = facts.same_as.iter().any(|url| {
        [
            "twitter.com/",
            "x.com/",
            "linkedin.com/",
            "instagram.com/",
            "facebook.com/",
        ]
        .iter()
        .any(|host| url.contains(host))
    });
    let other_same_as = facts
        .same_as
        .iter()
        .any(|url| !url.contains("wikidata.org/"));
    let has_wikidata_edge = facts.wikidata_matched || wikidata_in_same_as;
    let has_author_page = !facts.author_urls.is_empty();
    let kinds = [has_wikidata_edge, other_same_as, has_author_page, social]
        .iter()
        .filter(|present| **present)
        .count();
    Evidence {
        author_url_is_person_profile: facts
            .author_urls
            .iter()
            .any(|url| is_person_profile_url(url)),
        wikidata_match: facts.wikidata_matched,
        journalism_evidence: facts.wikidata_matched,
        identity_edge_kinds: kinds,
        has_wikidata_edge,
        has_same_as_edge: !facts.same_as.is_empty(),
        article_observations: facts.article_observations,
        has_author_page_url: has_author_page,
        has_social_links: social,
        ..Evidence::default()
    }
}

const PROFILE_SEGMENTS: [&str; 12] = [
    "author",
    "authors",
    "bio",
    "by",
    "byline",
    "columnist",
    "contributor",
    "people",
    "person",
    "profile",
    "reporter",
    "staff",
];

const TEST_HOSTS: [&str; 2] = ["example.com", "localhost"];
const TEST_SUFFIXES: [&str; 3] = [".invalid", ".local", ".test"];
const IDENTITY_HOSTS: [&str; 2] = ["wikidata.org", "wikipedia.org"];

/// Whether `url` plausibly addresses one person's profile page: a path segment such as `author`
/// or `staff` followed by a slug, on a real host that is not Wikidata or Wikipedia, and not a
/// feed.
pub fn is_person_profile_url(url: &str) -> bool {
    let Some(rest) = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
    else {
        return false;
    };
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    let host = authority.rsplit('@').next().unwrap_or(authority);
    let host = host.split(':').next().unwrap_or(host).to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    if host.is_empty()
        || TEST_HOSTS.contains(&host)
        || TEST_SUFFIXES.iter().any(|suffix| host.ends_with(suffix))
        || IDENTITY_HOSTS
            .iter()
            .any(|identity| host == *identity || host.ends_with(&format!(".{identity}")))
    {
        return false;
    }
    let path = path.split(['?', '#']).next().unwrap_or("");
    let segments: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    if segments.iter().any(|segment| {
        matches!(segment.to_ascii_lowercase().as_str(), "feed" | "rss") || segment.ends_with(".xml")
    }) {
        return false;
    }
    segments
        .iter()
        .take(segments.len().saturating_sub(1))
        .any(|segment| PROFILE_SEGMENTS.contains(&segment.to_ascii_lowercase().as_str()))
}

#[cfg(test)]
mod tests {
    use super::{assess, evidence_from_facts, is_person_profile_url, AliasFacts, Evidence, Tier};

    fn rule_of(evidence: &Evidence) -> (Tier, f64, u8) {
        let result = assess("Ana Ruiz", evidence);
        (
            result.tier,
            (result.score * 100.0).round() / 100.0,
            result.rule,
        )
    }

    #[test]
    fn a_name_that_is_not_a_person_is_unmatched_whatever_the_evidence() {
        let rich = Evidence {
            wikidata_match: true,
            claims: 9,
            ..Evidence::default()
        };
        assert_eq!(assess("Associated Press", &rich).tier, Tier::Unmatched);
        assert_eq!(assess("Senior Correspondent", &rich).score, 0.10);
    }

    #[test]
    fn rules_are_ordered_and_first_match_wins() {
        let verified = Evidence {
            author_url_is_person_profile: true,
            verified_author_page_citation: true,
            wikidata_match: true,
            journalism_evidence: true,
            identity_edge_kinds: 4,
            claims: 5,
            ..Evidence::default()
        };
        assert_eq!(rule_of(&verified), (Tier::Verified, 0.95, 1));
        let wikidata_rich = Evidence {
            wikidata_match: true,
            journalism_evidence: true,
            identity_edge_kinds: 3,
            claims: 1,
            ..Evidence::default()
        };
        assert_eq!(rule_of(&wikidata_rich), (Tier::Strong, 0.88, 2));
        let profile_only = Evidence {
            author_url_is_person_profile: true,
            ..Evidence::default()
        };
        assert_eq!(rule_of(&profile_only), (Tier::Strong, 0.80, 6));
    }

    #[test]
    fn observation_counts_alone_never_exceed_likely() {
        for (count, score) in [(1, 0.45), (2, 0.55), (3, 0.60), (40, 0.60)] {
            let evidence = Evidence {
                article_observations: count,
                ..Evidence::default()
            };
            assert_eq!(rule_of(&evidence), (Tier::Likely, score, 12));
        }
        assert_eq!(rule_of(&Evidence::default()), (Tier::Unmatched, 0.10, 0));
    }

    #[test]
    fn identity_edges_and_claims_map_to_their_tiers() {
        let same_as = Evidence {
            has_same_as_edge: true,
            article_observations: 9,
            ..Evidence::default()
        };
        assert_eq!(rule_of(&same_as), (Tier::Likely, 0.60, 10));
        let wikidata_edge = Evidence {
            has_wikidata_edge: true,
            ..Evidence::default()
        };
        assert_eq!(rule_of(&wikidata_edge), (Tier::Strong, 0.75, 10));
        let one_claim = Evidence {
            claims: 1,
            ..Evidence::default()
        };
        assert_eq!(rule_of(&one_claim), (Tier::Likely, 0.50, 11));
        let observed_with_claim = Evidence {
            article_observations: 5,
            claims: 1,
            ..Evidence::default()
        };
        assert_eq!(rule_of(&observed_with_claim), (Tier::Strong, 0.70, 8));
    }

    #[test]
    fn boosts_add_up_and_are_capped() {
        let boosted = Evidence {
            article_observations: 3,
            claim_source_types: 5,
            has_author_page_url: true,
            has_wikipedia_extract: true,
            has_social_links: true,
            ..Evidence::default()
        };
        // 0.60 + 0.10 (capped extra sources) + 0.05 + 0.05 + 0.03
        assert_eq!(rule_of(&boosted).1, 0.83);
        let verified = Evidence {
            author_url_is_person_profile: true,
            verified_author_page_citation: true,
            claim_source_types: 3,
            has_author_page_url: true,
            has_wikipedia_extract: true,
            ..Evidence::default()
        };
        assert_eq!(assess("Ana Ruiz", &verified).score, 1.0);
    }

    #[test]
    fn stored_facts_become_evidence_and_a_tier() {
        let none: [String; 0] = [];
        let observed = AliasFacts {
            article_observations: 4,
            author_urls: &none,
            same_as: &none,
            wikidata_matched: false,
        };
        let result = assess("Ana Ruiz", &evidence_from_facts(&observed));
        assert_eq!((result.tier, result.rule), (Tier::Likely, 12));

        let urls = ["https://paper.org/profile/ana".to_owned()];
        let linked = ["https://x.com/ana".to_owned()];
        let with_page = AliasFacts {
            article_observations: 4,
            author_urls: &urls,
            same_as: &linked,
            wikidata_matched: false,
        };
        let evidence = evidence_from_facts(&with_page);
        assert_eq!(evidence.identity_edge_kinds, 3);
        assert!(evidence.has_social_links && evidence.author_url_is_person_profile);
        assert_eq!(assess("Ana Ruiz", &evidence).rule, 6);

        let matched = AliasFacts {
            wikidata_matched: true,
            ..observed
        };
        let result = assess("Ana Ruiz", &evidence_from_facts(&matched));
        assert_eq!((result.tier, result.rule), (Tier::Strong, 5));
    }

    #[test]
    fn person_profile_urls_follow_the_path_rules() {
        for good in [
            "https://www.theguardian.com/profile/ana-ruiz",
            "https://example.org/author/ana-ruiz/",
            "https://news.site/staff/people/ana",
        ] {
            assert!(is_person_profile_url(good), "{good}");
        }
        for bad in [
            "https://example.com/author/ana",
            "https://localhost/author/ana",
            "https://news.invalid/author/ana",
            "https://www.wikidata.org/wiki/Q1",
            "https://en.wikipedia.org/wiki/Ana_Ruiz",
            "https://news.site/author/ana/feed",
            "https://news.site/rss.xml",
            "https://news.site/author",
            "https://news.site/world/story",
            "ftp://news.site/author/ana",
        ] {
            assert!(!is_person_profile_url(bad), "{bad}");
        }
    }
}
