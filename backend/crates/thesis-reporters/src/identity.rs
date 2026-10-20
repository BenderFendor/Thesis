//! Linking author aliases that are the same person (plan 06 section 4).
//!
//! An alias is "this name at this outlet". Two aliases link automatically only on hard evidence:
//! the same person-level author page or the same `sameAs` profile, with compatible names. Weaker
//! matches (same full name at another outlet plus corroboration) become review candidates and are
//! never linked without a human judgement.

use std::collections::{BTreeMap, BTreeSet};

use crate::confidence::is_person_profile_url;

/// What is known about one alias, gathered from its observations.
#[derive(Clone, Debug)]
pub struct AliasProfile {
    /// Alias id.
    pub id: i64,
    /// Outlet the alias belongs to.
    pub outlet_scope: String,
    /// Normalized name.
    pub normalized_name: String,
    /// Wire credits and desks are never linked.
    pub is_collective: bool,
    /// Observations of the alias.
    pub observations: usize,
    /// Author page URLs seen on its articles.
    pub author_urls: Vec<String>,
    /// `sameAs` URLs seen on its articles.
    pub same_as: Vec<String>,
    /// Normalized names credited alongside it on the same articles.
    pub co_authors: BTreeSet<String>,
}

/// Why two aliases were linked without review.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum LinkReason {
    /// Same person-level author page.
    AuthorUrl,
    /// Same `sameAs` profile.
    SameAs,
}

/// A link to store, with the URL that justifies it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AutoLink {
    /// Lower alias id.
    pub low: i64,
    /// Higher alias id.
    pub high: i64,
    /// Rule that fired.
    pub reason: LinkReason,
    /// The shared canonical URL.
    pub evidence: String,
}

/// A pair worth a human look, with the signals behind its score.
#[derive(Clone, Debug, PartialEq)]
pub struct ReviewCandidate {
    /// Lower alias id.
    pub low: i64,
    /// Higher alias id.
    pub high: i64,
    /// Score between 0 and 1.
    pub score: f64,
    /// Short reasons, shown to the reviewer.
    pub reasons: Vec<String>,
}

/// Everything the planner decided.
#[derive(Clone, Debug, Default)]
pub struct LinkPlan {
    /// Links that need no judgement.
    pub auto: Vec<AutoLink>,
    /// Pairs for the review queue, best first.
    pub review: Vec<ReviewCandidate>,
}

/// Pairs at or above this score are queued; the name alone (0.40) is never enough.
pub const REVIEW_THRESHOLD: f64 = 0.55;

/// Canonical form of a profile URL: lowercase host without `www.`, no query, fragment or
/// trailing slash. `None` for anything that is not an http(s) URL with a path.
pub fn canonical_profile_url(url: &str) -> Option<String> {
    let (scheme, rest) = url.trim().split_once("://")?;
    if !scheme.eq_ignore_ascii_case("https") && !scheme.eq_ignore_ascii_case("http") {
        return None;
    }
    let (host, path) = rest.split_once('/')?;
    let host = host.to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    let path = path
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .trim_end_matches('/');
    (!host.is_empty() && !path.is_empty()).then(|| format!("{host}/{path}"))
}

fn last_token(normalized_name: &str) -> &str {
    normalized_name
        .rsplit(' ')
        .next()
        .unwrap_or(normalized_name)
}

fn ordered(a: i64, b: i64) -> (i64, i64) {
    (a.min(b), a.max(b))
}

/// Plan links for a set of aliases.
pub fn plan_links(aliases: &[AliasProfile]) -> LinkPlan {
    let people: Vec<&AliasProfile> = aliases.iter().filter(|a| !a.is_collective).collect();
    let mut plan = LinkPlan::default();
    let mut linked: BTreeSet<(i64, i64)> = BTreeSet::new();

    let mut by_url: BTreeMap<(String, LinkReason), Vec<&AliasProfile>> = BTreeMap::new();
    for alias in &people {
        for url in &alias.author_urls {
            if is_person_profile_url(url) {
                if let Some(key) = canonical_profile_url(url) {
                    by_url
                        .entry((key, LinkReason::AuthorUrl))
                        .or_default()
                        .push(alias);
                }
            }
        }
        for url in &alias.same_as {
            if let Some(key) = canonical_profile_url(url) {
                by_url
                    .entry((key, LinkReason::SameAs))
                    .or_default()
                    .push(alias);
            }
        }
    }
    let mut mismatched: BTreeMap<(i64, i64), String> = BTreeMap::new();
    for ((url, reason), group) in &by_url {
        for (i, a) in group.iter().enumerate() {
            for b in &group[i + 1..] {
                if a.id == b.id {
                    continue;
                }
                let pair = ordered(a.id, b.id);
                if last_token(&a.normalized_name) == last_token(&b.normalized_name) {
                    if linked.insert(pair) {
                        plan.auto.push(AutoLink {
                            low: pair.0,
                            high: pair.1,
                            reason: *reason,
                            evidence: url.clone(),
                        });
                    }
                } else {
                    mismatched.insert(pair, url.clone());
                }
            }
        }
    }

    let mut by_name: BTreeMap<&str, Vec<&AliasProfile>> = BTreeMap::new();
    for alias in &people {
        if alias.normalized_name.split(' ').count() >= 2 {
            by_name
                .entry(alias.normalized_name.as_str())
                .or_default()
                .push(alias);
        }
    }
    for group in by_name.values() {
        for (i, a) in group.iter().enumerate() {
            for b in &group[i + 1..] {
                let pair = ordered(a.id, b.id);
                if a.outlet_scope == b.outlet_scope || linked.contains(&pair) {
                    continue;
                }
                if let Some(candidate) = score_pair(a, b, pair) {
                    plan.review.push(candidate);
                }
            }
        }
    }
    for (pair, url) in mismatched {
        plan.review.push(ReviewCandidate {
            low: pair.0,
            high: pair.1,
            score: 0.60,
            reasons: vec![format!("share {url} but the names differ")],
        });
    }
    plan.review.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then((a.low, a.high).cmp(&(b.low, b.high)))
    });
    plan
}

fn score_pair(a: &AliasProfile, b: &AliasProfile, pair: (i64, i64)) -> Option<ReviewCandidate> {
    let mut reasons = vec![format!(
        "same full name at {} and {}",
        a.outlet_scope, b.outlet_scope
    )];
    let mut score = 0.40;
    let shared = a.co_authors.intersection(&b.co_authors).count();
    if shared > 0 {
        score += 0.15 * shared.min(2) as f64;
        reasons.push(format!("{shared} shared co-author(s)"));
    }
    if a.observations >= 3 && b.observations >= 3 {
        score += 0.10;
        reasons.push("3 or more articles each".to_owned());
    }
    (score >= REVIEW_THRESHOLD).then_some(ReviewCandidate {
        low: pair.0,
        high: pair.1,
        score,
        reasons,
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::{canonical_profile_url, plan_links, AliasProfile, LinkReason};

    fn alias(id: i64, scope: &str, name: &str) -> AliasProfile {
        AliasProfile {
            id,
            outlet_scope: scope.to_owned(),
            normalized_name: name.to_owned(),
            is_collective: false,
            observations: 1,
            author_urls: Vec::new(),
            same_as: Vec::new(),
            co_authors: BTreeSet::new(),
        }
    }

    #[test]
    fn urls_are_canonicalised() {
        assert_eq!(
            canonical_profile_url("HTTPS://www.Example.org/author/ana/?utm=1#x").as_deref(),
            Some("example.org/author/ana")
        );
        assert_eq!(canonical_profile_url("https://example.org/"), None);
        assert_eq!(canonical_profile_url("not a url"), None);
    }

    #[test]
    fn a_shared_person_page_links_aliases_across_outlets_and_feed_variants() {
        let mut a = alias(1, "The Guardian", "ana ruiz");
        let mut b = alias(2, "Guardian Australia", "ana m ruiz");
        a.author_urls = vec!["https://www.theguardian.com/profile/ana-ruiz".to_owned()];
        b.author_urls = vec!["https://theguardian.com/profile/ana-ruiz/".to_owned()];
        let plan = plan_links(&[a, b]);
        assert_eq!(plan.auto.len(), 1);
        assert_eq!((plan.auto[0].low, plan.auto[0].high), (1, 2));
        assert_eq!(plan.auto[0].reason, LinkReason::AuthorUrl);
        assert!(plan.review.is_empty());
    }

    #[test]
    fn same_as_profiles_link_but_outlet_wide_pages_do_not() {
        let mut a = alias(1, "Outlet A", "ben cole");
        let mut b = alias(2, "Outlet B", "benjamin cole");
        a.same_as = vec!["https://x.com/bencole".to_owned()];
        b.same_as = vec!["https://x.com/bencole".to_owned()];
        let plan = plan_links(&[a, b]);
        assert_eq!(plan.auto[0].reason, LinkReason::SameAs);

        let mut c = alias(3, "Outlet A", "cy dunn");
        let mut d = alias(4, "Outlet A", "di evans");
        c.author_urls = vec!["https://outlet.org/staff".to_owned()];
        d.author_urls = vec!["https://outlet.org/staff".to_owned()];
        assert!(
            plan_links(&[c, d]).auto.is_empty(),
            "a staff index is not a person page"
        );
    }

    #[test]
    fn a_shared_url_with_different_surnames_goes_to_review_not_to_a_link() {
        let mut a = alias(1, "Outlet A", "ana ruiz");
        let mut b = alias(2, "Outlet B", "ana smith");
        a.same_as = vec!["https://x.com/ana".to_owned()];
        b.same_as = vec!["https://x.com/ana".to_owned()];
        let plan = plan_links(&[a, b]);
        assert!(plan.auto.is_empty());
        assert_eq!(plan.review.len(), 1);
        assert!(plan.review[0].reasons[0].contains("names differ"));
    }

    #[test]
    fn the_same_name_alone_is_not_enough_but_corroboration_queues_it() {
        let a = alias(1, "Outlet A", "ana ruiz");
        let b = alias(2, "Outlet B", "ana ruiz");
        assert!(plan_links(&[a.clone(), b.clone()]).review.is_empty());

        let mut a = a;
        let mut b = b;
        a.co_authors = BTreeSet::from(["ben cole".to_owned()]);
        b.co_authors = BTreeSet::from(["ben cole".to_owned()]);
        let plan = plan_links(&[a, b]);
        assert_eq!(plan.review.len(), 1);
        assert!((plan.review[0].score - 0.55).abs() < 1e-9);
    }

    #[test]
    fn single_names_collectives_and_same_outlet_pairs_are_never_candidates() {
        let mut a = alias(1, "Outlet A", "ana");
        let mut b = alias(2, "Outlet B", "ana");
        a.co_authors = BTreeSet::from(["x y".to_owned(), "z w".to_owned()]);
        b.co_authors = a.co_authors.clone();
        assert!(plan_links(&[a, b]).review.is_empty());

        let mut c = alias(3, "Outlet A", "reuters staff");
        c.is_collective = true;
        let mut d = alias(4, "Outlet B", "reuters staff");
        d.is_collective = true;
        assert!(plan_links(&[c, d]).review.is_empty());

        let mut e = alias(5, "Outlet A", "ana ruiz");
        let mut f = alias(6, "Outlet A", "ana ruiz");
        e.observations = 5;
        f.observations = 5;
        assert!(plan_links(&[e, f]).review.is_empty());
    }
}
