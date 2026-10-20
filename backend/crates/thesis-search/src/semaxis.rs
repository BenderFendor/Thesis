/// Words whose mean embedding marks the institutional pole of the axis.
pub const INSTITUTIONAL_WORDS: [&str; 10] = [
    "institution",
    "official",
    "ministry",
    "regulator",
    "authority",
    "policy",
    "diplomat",
    "government",
    "cabinet",
    "parliament",
];

/// Words whose mean embedding marks the populist pole of the axis.
pub const POPULIST_WORDS: [&str; 10] = [
    "grassroots",
    "outsider",
    "protest",
    "worker",
    "crowd",
    "local",
    "movement",
    "insurgent",
    "activist",
    "people",
];

/// Which side of the axis a source falls on. `PoleA` is institutional, `PoleB` populist.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pole {
    /// At or above the high threshold.
    PoleA,
    /// Between the thresholds.
    Shared,
    /// At or below the low threshold.
    PoleB,
}

fn mean(vectors: &[Vec<f32>]) -> Option<Vec<f32>> {
    let first = vectors.first()?;
    let mut sum = vec![0.0_f32; first.len()];
    for vector in vectors {
        if vector.len() != sum.len() {
            return None;
        }
        for (total, value) in sum.iter_mut().zip(vector) {
            *total += value;
        }
    }
    let count = vectors.len() as f32;
    sum.iter_mut().for_each(|value| *value /= count);
    Some(sum)
}

fn unit(vector: &[f32]) -> Option<Vec<f32>> {
    let norm = vector.iter().map(|value| value * value).sum::<f32>().sqrt();
    (norm.is_finite() && norm > 0.0).then(|| vector.iter().map(|value| value / norm).collect())
}

/// The unit axis from the mean institutional embedding to the mean populist one. `None` when a
/// side is empty, the lengths differ, or the two means coincide.
pub fn build_axis(institutional: &[Vec<f32>], populist: &[Vec<f32>]) -> Option<Vec<f32>> {
    let a = mean(institutional)?;
    let b = mean(populist)?;
    if a.len() != b.len() {
        return None;
    }
    let difference: Vec<f32> = a.iter().zip(&b).map(|(x, y)| x - y).collect();
    unit(&difference)
}

/// Dot product of the unit-length `embedding` with `axis`; high is institutional. `None` for a
/// zero or mismatched vector.
pub fn axis_score(embedding: &[f32], axis: &[f32]) -> Option<f32> {
    if embedding.len() != axis.len() {
        return None;
    }
    let embedding = unit(embedding)?;
    Some(embedding.iter().zip(axis).map(|(x, y)| x * y).sum())
}

/// The `percent` percentile (0 to 100) of `values` by linear interpolation between the closest
/// ranks, as numpy's default does. `None` for no values.
pub fn percentile(values: &[f32], percent: f32) -> Option<f32> {
    if values.is_empty() {
        return None;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(f32::total_cmp);
    let position = (percent.clamp(0.0, 100.0) / 100.0) * (sorted.len() - 1) as f32;
    let (lower, upper) = (position.floor() as usize, position.ceil() as usize);
    let fraction = position - lower as f32;
    Some(sorted[lower] + (sorted[upper] - sorted[lower]) * fraction)
}

/// The 30th and 70th percentile of all source scores, the cut points between poles.
pub fn thresholds(source_scores: &[f32]) -> Option<(f32, f32)> {
    Some((
        percentile(source_scores, 30.0)?,
        percentile(source_scores, 70.0)?,
    ))
}

/// Place one source score relative to the thresholds.
pub fn classify(score: f32, low: f32, high: f32) -> Pole {
    if score >= high {
        Pole::PoleA
    } else if score <= low {
        Pole::PoleB
    } else {
        Pole::Shared
    }
}

#[cfg(test)]
mod tests {
    use super::{axis_score, build_axis, classify, percentile, thresholds, Pole};

    #[test]
    fn the_axis_points_from_the_populist_mean_to_the_institutional_mean() {
        let institutional = vec![vec![1.0, 0.0], vec![1.0, 0.2]];
        let populist = vec![vec![-1.0, 0.0], vec![-1.0, -0.2]];
        let axis = build_axis(&institutional, &populist).expect("axis");
        assert!((axis.iter().map(|v| v * v).sum::<f32>() - 1.0).abs() < 1e-6);
        assert!(axis_score(&[3.0, 0.0], &axis).expect("score") > 0.99);
        assert!(axis_score(&[-3.0, 0.0], &axis).expect("score") < -0.99);
        assert!(axis_score(&[0.0, 5.0], &axis).expect("score").abs() < 0.2);
    }

    #[test]
    fn a_degenerate_axis_or_vector_is_refused() {
        assert!(build_axis(&[], &[vec![1.0]]).is_none());
        assert!(
            build_axis(&[vec![1.0, 2.0]], &[vec![1.0, 2.0]]).is_none(),
            "equal means"
        );
        assert!(
            build_axis(&[vec![1.0]], &[vec![1.0, 2.0]]).is_none(),
            "mismatched lengths"
        );
        let axis = vec![1.0, 0.0];
        assert!(axis_score(&[0.0, 0.0], &axis).is_none());
        assert!(axis_score(&[1.0], &axis).is_none());
    }

    #[test]
    fn percentiles_interpolate_like_numpy() {
        let values = [10.0, 20.0, 30.0, 40.0, 50.0];
        assert_eq!(percentile(&values, 0.0), Some(10.0));
        assert_eq!(percentile(&values, 50.0), Some(30.0));
        assert_eq!(percentile(&values, 30.0), Some(22.0));
        assert_eq!(percentile(&values, 70.0), Some(38.0));
        assert_eq!(percentile(&values, 100.0), Some(50.0));
        assert_eq!(percentile(&[7.0], 30.0), Some(7.0));
        assert_eq!(percentile(&[], 30.0), None);
    }

    #[test]
    fn scores_at_a_threshold_belong_to_the_pole() {
        let (low, high) = thresholds(&[1.0, 2.0, 3.0, 4.0, 5.0]).expect("thresholds");
        assert_eq!((low, high), (2.2, 3.8));
        assert_eq!(classify(4.0, low, high), Pole::PoleA);
        assert_eq!(classify(3.8, low, high), Pole::PoleA);
        assert_eq!(classify(3.0, low, high), Pole::Shared);
        assert_eq!(classify(2.2, low, high), Pole::PoleB);
        assert_eq!(classify(1.0, low, high), Pole::PoleB);
    }
}
