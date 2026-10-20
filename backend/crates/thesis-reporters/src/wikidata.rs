//! Scoring Wikidata candidates for a byline name (plan 06 section 5.5). Pure: the caller fetches
//! the candidates and applies the decision.

use std::collections::BTreeSet;

const JOURNALISM: [&str; 11] = [
    "journalist",
    "reporter",
    "correspondent",
    "editor",
    "columnist",
    "writer",
    "news",
    "anchor",
    "commentator",
    "broadcaster",
    "presenter",
];

const NON_JOURNALIST: [&str; 14] = [
    "researcher",
    "scientist",
    "physician",
    "doctor",
    "engineer",
    "attorney",
    "lawyer",
    "musician",
    "actor",
    "actress",
    "athlete",
    "professor",
    "teacher",
    "artist",
];

/// A Wikidata person candidate, reduced to what scoring reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    /// Item id, for example `Q42`.
    pub qid: String,
    /// English label.
    pub label: String,
    /// Short description, used as context.
    pub description: String,
    /// Instance of human (P31 = Q5).
    pub is_human: bool,
    /// Occupation labels (P106).
    pub occupations: Vec<String>,
    /// Employer labels (P108).
    pub employers: Vec<String>,
}

/// What the byline offers to compare against.
#[derive(Clone, Debug)]
pub struct Subject<'a> {
    /// Byline name, already cleaned.
    pub name: &'a str,
    /// Outlet the byline appears at.
    pub outlet: &'a str,
    /// Words from the author's recent headlines, for the context signal.
    pub context: &'a str,
}

/// A scored candidate with the parts of its score, for display.
#[derive(Clone, Debug, PartialEq)]
pub struct Scored {
    /// The candidate.
    pub candidate: Candidate,
    /// Total score, never below zero.
    pub score: f64,
    /// Whether any occupation is journalism.
    pub journalist: bool,
}

/// The decision for one name.
#[derive(Clone, Debug, PartialEq)]
pub enum Resolution {
    /// One journalist clearly leads.
    Matched(Scored),
    /// Journalist candidates exist but none leads clearly.
    Ambiguous {
        /// Journalist candidates, best first.
        candidates: Vec<Scored>,
        /// Why no match was made.
        explanation: String,
    },
    /// No journalist candidate: the byline is not a known public figure.
    NoJournalist,
}

fn tokens(text: &str) -> BTreeSet<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| word.len() > 2)
        .map(str::to_lowercase)
        .collect()
}

fn jaccard(a: &BTreeSet<String>, b: &BTreeSet<String>) -> f64 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    a.intersection(b).count() as f64 / a.union(b).count() as f64
}

/// Ratcliff/Obershelp similarity, like Python's `SequenceMatcher.ratio`: twice the matching
/// characters over the combined length.
pub fn sequence_ratio(a: &str, b: &str) -> f64 {
    let a: Vec<char> = a.to_lowercase().chars().collect();
    let b: Vec<char> = b.to_lowercase().chars().collect();
    if a.is_empty() && b.is_empty() {
        return 1.0;
    }
    2.0 * matching(&a, &b) as f64 / (a.len() + b.len()) as f64
}

fn matching(a: &[char], b: &[char]) -> usize {
    let (mut best, mut at, mut bt) = (0, 0, 0);
    for i in 0..a.len() {
        for j in 0..b.len() {
            let mut k = 0;
            while i + k < a.len() && j + k < b.len() && a[i + k] == b[j + k] {
                k += 1;
            }
            if k > best {
                (best, at, bt) = (k, i, j);
            }
        }
    }
    if best == 0 {
        return 0;
    }
    best + matching(&a[..at], &b[..bt]) + matching(&a[at + best..], &b[bt + best..])
}

fn has_term(occupations: &[String], terms: &[&str]) -> bool {
    occupations.iter().any(|occupation| {
        let lowered = occupation.to_lowercase();
        terms.iter().any(|term| lowered.contains(term))
    })
}

/// Score one candidate (section 5.5 step 2).
pub fn score(candidate: &Candidate, subject: &Subject<'_>) -> Scored {
    let journalist = has_term(&candidate.occupations, &JOURNALISM);
    let only_non_journalistic = !candidate.occupations.is_empty()
        && !journalist
        && has_term(&candidate.occupations, &NON_JOURNALIST);
    let employer_overlap = candidate
        .employers
        .iter()
        .map(|employer| jaccard(&tokens(employer), &tokens(subject.outlet)))
        .fold(0.0, f64::max);
    let description_context = format!(
        "{} {}",
        candidate.description,
        candidate.employers.join(" ")
    );
    let total = 0.30 * sequence_ratio(&candidate.label, subject.name)
        + if candidate.is_human { 0.18 } else { 0.0 }
        + if journalist { 0.26 } else { 0.0 }
        + 0.14 * employer_overlap
        + 0.12 * jaccard(&tokens(&description_context), &tokens(subject.context))
        - if only_non_journalistic { 0.4 } else { 0.0 };
    Scored {
        candidate: candidate.clone(),
        score: total.max(0.0),
        journalist,
    }
}

/// A candidate whose label is less similar to the byline than this is never a match, whatever
/// else it scores: Wikidata search is fuzzy, and a human journalist with a different name would
/// otherwise clear the threshold on occupation alone.
pub const MIN_NAME_SIMILARITY: f64 = 0.80;

/// Decide among candidates (section 5.5 step 4).
pub fn resolve(candidates: &[Candidate], subject: &Subject<'_>) -> Resolution {
    let mut journalists: Vec<Scored> = candidates
        .iter()
        .map(|candidate| score(candidate, subject))
        .filter(|scored| {
            scored.journalist
                && sequence_ratio(&scored.candidate.label, subject.name) >= MIN_NAME_SIMILARITY
        })
        .collect();
    if journalists.is_empty() {
        return Resolution::NoJournalist;
    }
    journalists.sort_by(|a, b| b.score.total_cmp(&a.score));
    let threshold = if journalists.len() == 1 { 0.65 } else { 0.55 };
    let lead = journalists[0].score - journalists.get(1).map_or(0.0, |next| next.score);
    if journalists[0].score >= threshold && lead >= 0.08 {
        return Resolution::Matched(journalists.swap_remove(0));
    }
    let explanation = if journalists[0].score < threshold {
        format!(
            "best score {:.2} is below the {:.2} needed for {} candidate(s)",
            journalists[0].score,
            threshold,
            journalists.len()
        )
    } else {
        format!("the two best candidates are only {lead:.2} apart (0.08 needed)")
    };
    Resolution::Ambiguous {
        candidates: journalists,
        explanation,
    }
}

#[cfg(test)]
mod tests {
    use super::{resolve, score, sequence_ratio, Candidate, Resolution, Subject};

    fn candidate(qid: &str, label: &str, occupations: &[&str], employers: &[&str]) -> Candidate {
        Candidate {
            qid: qid.to_owned(),
            label: label.to_owned(),
            description: "British journalist".to_owned(),
            is_human: true,
            occupations: occupations.iter().map(|o| (*o).to_owned()).collect(),
            employers: employers.iter().map(|e| (*e).to_owned()).collect(),
        }
    }

    fn subject() -> Subject<'static> {
        Subject {
            name: "Ana Ruiz",
            outlet: "The Guardian",
            context: "Guardian politics election journalist",
        }
    }

    #[test]
    fn sequence_ratio_matches_the_difflib_definition() {
        assert!((sequence_ratio("abcd", "bcde") - 0.75).abs() < 1e-9);
        assert_eq!(sequence_ratio("Ana Ruiz", "ana ruiz"), 1.0);
        assert_eq!(sequence_ratio("", ""), 1.0);
        assert_eq!(sequence_ratio("abc", "xyz"), 0.0);
    }

    #[test]
    fn a_lone_journalist_with_the_same_name_and_outlet_matches() {
        let candidates = [candidate(
            "Q1",
            "Ana Ruiz",
            &["journalist"],
            &["The Guardian"],
        )];
        let Resolution::Matched(best) = resolve(&candidates, &subject()) else {
            panic!("expected a match");
        };
        assert_eq!(best.candidate.qid, "Q1");
        assert!(best.score >= 0.65);
    }

    #[test]
    fn non_journalists_are_ignored_and_penalised() {
        let doctor = candidate("Q2", "Ana Ruiz", &["physician"], &[]);
        assert!(!score(&doctor, &subject()).journalist);
        assert!(score(&doctor, &subject()).score < 0.2);
        assert_eq!(resolve(&[doctor], &subject()), Resolution::NoJournalist);
        assert_eq!(resolve(&[], &subject()), Resolution::NoJournalist);
    }

    #[test]
    fn two_equally_good_journalists_are_ambiguous() {
        let candidates = [
            candidate("Q1", "Ana Ruiz", &["journalist"], &["The Guardian"]),
            candidate("Q3", "Ana Ruiz", &["reporter"], &["The Guardian"]),
        ];
        let Resolution::Ambiguous {
            candidates,
            explanation,
        } = resolve(&candidates, &subject())
        else {
            panic!("expected ambiguity");
        };
        assert_eq!(candidates.len(), 2);
        assert!(explanation.contains("apart"), "{explanation}");
    }

    #[test]
    fn a_journalist_with_a_different_name_is_never_a_match() {
        let candidates = [candidate(
            "Q4",
            "Anna Rossi",
            &["editor"],
            &["The Guardian"],
        )];
        assert_eq!(resolve(&candidates, &subject()), Resolution::NoJournalist);
    }

    #[test]
    fn a_weak_single_candidate_is_ambiguous_with_a_reason() {
        let mut weak = candidate("Q6", "Ana Ruiz", &["editor"], &[]);
        weak.is_human = false;
        let Resolution::Ambiguous { explanation, .. } = resolve(&[weak], &subject()) else {
            panic!("expected ambiguity");
        };
        assert!(explanation.contains("below"), "{explanation}");
    }

    #[test]
    fn a_clear_lead_over_a_namesake_still_matches() {
        let candidates = [
            candidate("Q1", "Ana Ruiz", &["journalist"], &["The Guardian"]),
            candidate("Q5", "Ana Ruiz Lopez", &["writer"], &["Other Paper"]),
        ];
        let Resolution::Matched(best) = resolve(&candidates, &subject()) else {
            panic!("expected a match");
        };
        assert_eq!(best.candidate.qid, "Q1");
    }
}
