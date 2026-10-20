//! Sparse-category merging for the contingency table (plan 05 section 4.4). Chi-square and
//! Cramer's V are unreliable when an expected cell count falls below 5, so the smallest categories
//! are merged until every expected cell reaches 5, and each merge is reported so the reader can see
//! what was combined.

use serde::Serialize;
use thesis_search::funding_bias::build_contingency_table;

/// The smallest expected cell count the statistic tolerates.
pub const MIN_EXPECTED: f64 = 5.0;

/// Categories that were combined, with the axis they were on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Merge {
    pub axis: &'static str,
    pub from: Vec<String>,
    pub into: String,
}

#[derive(Clone, Debug)]
pub struct Merged {
    pub pairs: Vec<(String, String)>,
    pub merges: Vec<Merge>,
    /// Every expected cell reached [`MIN_EXPECTED`]. False when the table ran out of categories
    /// to merge first; the statistic is then shown with that caveat, never as reliable.
    pub adequate: bool,
}

/// A category and how many observations fall in it, smallest first, ties by name.
fn smallest_two(categories: &[String], totals: &[u64]) -> Option<(usize, usize)> {
    if categories.len() < 3 {
        return None;
    }
    let mut order: Vec<usize> = (0..categories.len()).collect();
    order.sort_by(|a, b| (totals[*a], &categories[*a]).cmp(&(totals[*b], &categories[*b])));
    Some((order[0], order[1]))
}

fn min_expected(row_totals: &[u64], col_totals: &[u64], n: u64) -> f64 {
    let smallest_row = row_totals.iter().min().copied().unwrap_or(0) as f64;
    let smallest_col = col_totals.iter().min().copied().unwrap_or(0) as f64;
    smallest_row * smallest_col / n.max(1) as f64
}

fn merged_label(a: &str, b: &str) -> String {
    let mut parts: Vec<&str> = a.split(" + ").chain(b.split(" + ")).collect();
    parts.sort_unstable();
    parts.join(" + ")
}

/// Merge the two smallest categories on the axis whose smaller category is smaller, repeatedly,
/// until the minimum expected count is at least [`MIN_EXPECTED`] or no axis has three categories
/// left to merge. Row labels merge on the `rows` axis, column labels on the `cols` axis.
pub fn merge_sparse(
    pairs: &[(String, String)],
    row_axis: &'static str,
    col_axis: &'static str,
) -> Merged {
    let mut pairs = pairs.to_vec();
    let mut merges = Vec::new();
    loop {
        let (rows, cols, table) = build_contingency_table(&pairs);
        let row_totals: Vec<u64> = table.iter().map(|row| row.iter().sum()).collect();
        let col_totals: Vec<u64> = (0..cols.len())
            .map(|col| table.iter().map(|row| row[col]).sum())
            .collect();
        let n: u64 = row_totals.iter().sum();
        if n > 0 && min_expected(&row_totals, &col_totals, n) >= MIN_EXPECTED {
            return Merged {
                pairs,
                merges,
                adequate: true,
            };
        }
        let on_rows = smallest_two(&rows, &row_totals);
        let on_cols = smallest_two(&cols, &col_totals);
        let (axis, labels, (first, second)) = match (on_rows, on_cols) {
            (Some(r), Some(c)) if col_totals[c.0] < row_totals[r.0] => (col_axis, &cols, c),
            (Some(r), _) => (row_axis, &rows, r),
            (None, Some(c)) => (col_axis, &cols, c),
            (None, None) => {
                return Merged {
                    pairs,
                    merges,
                    adequate: false,
                }
            }
        };
        let into = merged_label(&labels[first], &labels[second]);
        merges.push(Merge {
            axis,
            from: vec![labels[first].clone(), labels[second].clone()],
            into: into.clone(),
        });
        let on_row_axis = axis == row_axis;
        for (row, col) in &mut pairs {
            let label = if on_row_axis { row } else { col };
            if *label == labels[first] || *label == labels[second] {
                label.clone_from(&into);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{merge_sparse, MIN_EXPECTED};

    fn pairs(cells: &[(&str, &str, usize)]) -> Vec<(String, String)> {
        cells
            .iter()
            .flat_map(|(row, col, count)| {
                std::iter::repeat_n(((*row).to_owned(), (*col).to_owned()), *count)
            })
            .collect()
    }

    #[test]
    fn a_table_with_every_expected_cell_at_least_five_is_left_alone() {
        let data = pairs(&[
            ("a", "x", 10),
            ("a", "y", 10),
            ("b", "x", 10),
            ("b", "y", 10),
        ]);
        let merged = merge_sparse(&data, "category", "bias");
        assert!(merged.adequate && merged.merges.is_empty());
        assert_eq!(merged.pairs.len(), 40);
    }

    #[test]
    fn the_smallest_categories_merge_until_expected_counts_reach_five_and_the_merge_is_reported() {
        let data = pairs(&[
            ("big", "x", 20),
            ("big", "y", 20),
            ("tiny1", "x", 1),
            ("tiny2", "y", 1),
            ("tiny3", "x", 1),
        ]);
        let merged = merge_sparse(&data, "category", "bias");
        assert!(!merged.merges.is_empty());
        assert!(merged
            .merges
            .iter()
            .all(|merge| merge.axis == "category" && merge.from.len() == 2));
        let tiny: Vec<_> = merged
            .pairs
            .iter()
            .map(|(row, _)| row.as_str())
            .filter(|row| row.contains("tiny"))
            .collect();
        assert!(
            tiny.iter().all(|row| row.contains(" + ")),
            "tiny categories were combined: {tiny:?}"
        );
        assert_eq!(
            merged.pairs.len(),
            data.len(),
            "merging never drops observations"
        );
        if merged.adequate {
            let (_, _, table) = thesis_search::funding_bias::build_contingency_table(&merged.pairs);
            let n = merged.pairs.len() as f64;
            let smallest_row = table
                .iter()
                .map(|row| row.iter().sum::<u64>())
                .min()
                .unwrap_or(0) as f64;
            let smallest_col = (0..table[0].len())
                .map(|col| table.iter().map(|row| row[col]).sum::<u64>())
                .min()
                .unwrap_or(0) as f64;
            assert!(
                smallest_row * smallest_col / n >= MIN_EXPECTED,
                "adequate means the threshold is met"
            );
        }
    }

    #[test]
    fn a_table_that_cannot_reach_the_threshold_is_marked_inadequate() {
        let data = pairs(&[("a", "x", 1), ("b", "y", 1)]);
        let merged = merge_sparse(&data, "category", "bias");
        assert!(!merged.adequate);
        assert!(
            merged.merges.is_empty(),
            "two categories per axis cannot merge further"
        );
        assert!(!merge_sparse(&[], "category", "bias").adequate);
    }
}
