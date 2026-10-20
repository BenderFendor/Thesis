use std::collections::{BTreeMap, HashSet};

/// Reciprocal-rank-fusion offset used by hybrid lexical and vector search.
pub const RRF_CONSTANT: usize = 60;

/// An article ranked by reciprocal-rank fusion.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FusedHit {
    /// Stable article identifier.
    pub id: i64,
    /// Sum of reciprocal rank contributions across input rankings.
    pub score: f64,
}

/// Merge ranked ids using one-based reciprocal-rank fusion.
///
/// Duplicate ids within one ranking contribute only at their first position. Results are ordered
/// by descending fused score and then ascending id, so equal scores are deterministic.
pub fn reciprocal_rank_fusion(rankings: &[&[i64]], limit: usize) -> Vec<FusedHit> {
    if limit == 0 {
        return Vec::new();
    }
    let mut scores = BTreeMap::<i64, f64>::new();
    for ranking in rankings {
        let mut seen = HashSet::with_capacity(ranking.len());
        for (rank, id) in ranking.iter().copied().enumerate() {
            if seen.insert(id) {
                *scores.entry(id).or_default() += reciprocal_rank_contribution(rank);
            }
        }
    }
    let mut hits = scores
        .into_iter()
        .map(|(id, score)| FusedHit { id, score })
        .collect::<Vec<_>>();
    hits.sort_by(|left, right| {
        right
            .score
            .total_cmp(&left.score)
            .then_with(|| left.id.cmp(&right.id))
    });
    hits.truncate(limit);
    hits
}

/// One-based RRF denominator for a zero-based rank.
fn reciprocal_rank_denominator(zero_based_rank: usize) -> usize {
    RRF_CONSTANT
        .saturating_add(zero_based_rank)
        .saturating_add(1)
}

/// Contribution for a zero-based position in one ranking.
fn reciprocal_rank_contribution(zero_based_rank: usize) -> f64 {
    1.0 / reciprocal_rank_denominator(zero_based_rank) as f64
}

#[cfg(kani)]
mod kani_proofs {
    use super::{reciprocal_rank_contribution, reciprocal_rank_denominator};

    #[kani::proof]
    fn denominator_is_positive_and_non_decreasing_for_any_usize() {
        let rank = kani::any::<usize>();
        let later_rank = rank.saturating_add(1);
        let denominator = reciprocal_rank_denominator(rank);
        let later_denominator = reciprocal_rank_denominator(later_rank);
        assert!(denominator >= 61, "one-based rank denominator is positive");
        assert!(
            later_denominator >= denominator,
            "later rank never reduces the denominator"
        );
    }

    #[kani::proof]
    fn contribution_is_positive_finite_and_nonincreasing_through_u16() {
        let rank = usize::from(kani::any::<u16>());
        let later_rank = rank + 1;
        let contribution = reciprocal_rank_contribution(rank);
        let later_contribution = reciprocal_rank_contribution(later_rank);
        assert!(contribution > 0.0, "rank contribution is positive");
        assert!(contribution.is_finite(), "rank contribution is finite");
        assert!(later_contribution > 0.0, "later contribution is positive");
        assert!(
            later_contribution.is_finite(),
            "later contribution is finite"
        );
        assert!(
            later_contribution <= contribution,
            "later rank never increases contribution"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::{
        reciprocal_rank_contribution, reciprocal_rank_denominator, reciprocal_rank_fusion,
        RRF_CONSTANT,
    };

    #[test]
    fn fusion_adds_one_based_ranks_with_constant_sixty() {
        let lexical = [4, 2, 1];
        let vector = [2, 3];
        let hits = reciprocal_rank_fusion(&[&lexical, &vector], 10);
        assert_eq!(hits[0].id, 2);
        assert_eq!(hits[0].score, 1.0 / 62.0 + 1.0 / 61.0);
        assert_eq!(hits[1].id, 4);
        assert_eq!(hits[1].score, 1.0 / (RRF_CONSTANT + 1) as f64);
        assert_eq!(hits[2].id, 3);
        assert_eq!(hits[2].score, 1.0 / (RRF_CONSTANT + 2) as f64);
        assert_eq!(hits[3].id, 1);
    }

    #[test]
    fn fusion_keeps_lexical_only_candidates_when_vector_search_omits_them() {
        let lexical = [9, 4, 7];
        let vector = [4];
        let hits = reciprocal_rank_fusion(&[&lexical, &vector], 3);

        assert_eq!(hits.iter().map(|hit| hit.id).collect::<Vec<_>>(), [4, 9, 7]);
        assert_eq!(hits[1].score, 1.0 / 61.0);
        assert_eq!(hits[2].score, 1.0 / 63.0);
    }

    #[test]
    fn reciprocal_rank_boundary_stays_finite_after_saturating_overflow() {
        let denominator = reciprocal_rank_denominator(usize::MAX);
        let contribution = reciprocal_rank_contribution(usize::MAX);
        assert_eq!(denominator, usize::MAX);
        assert!(contribution.is_finite());
        assert!(contribution > 0.0);
        assert_eq!(reciprocal_rank_contribution(usize::MAX - 1), contribution);
    }
    #[test]
    fn fusion_is_deterministic_and_ignores_duplicates_in_each_ranking() {
        let left = [9, 3, 9];
        let right = [3, 9];
        let hits = reciprocal_rank_fusion(&[&left, &right], 2);
        assert_eq!(hits.iter().map(|hit| hit.id).collect::<Vec<_>>(), [3, 9]);
        assert_eq!(
            hits.iter().map(|hit| hit.score).collect::<Vec<_>>(),
            [1.0 / 62.0 + 1.0 / 61.0, 1.0 / 61.0 + 1.0 / 62.0,]
        );
        assert!(reciprocal_rank_fusion(&[], 10).is_empty());
        assert!(reciprocal_rank_fusion(&[&left], 0).is_empty());
    }
}
