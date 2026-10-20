//! Provenance and sparse-sample caveats persisted with funding-analysis version 3.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::FundingBiasStatisticResponse;

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema)]
pub(crate) struct FundingCategoryMerge {
    axis: String,
    from: Vec<String>,
    into: String,
}

/// A missing adequacy flag means the historical trace did not calculate it, not that it passed.
#[derive(Clone, Debug, Default, Deserialize, Serialize, ToSchema)]
pub(crate) struct FundingQuality {
    #[serde(default)]
    pub adequate: Option<bool>,
    #[serde(default)]
    pub merges: Vec<FundingCategoryMerge>,
    #[serde(default)]
    pub input_tiers: BTreeMap<String, u64>,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema)]
pub(crate) struct FundingSecondaryAnalysis {
    pub axis: String,
    #[serde(flatten)]
    pub statistic: FundingBiasStatisticResponse,
    #[serde(flatten)]
    pub quality: FundingQuality,
}

#[cfg(test)]
mod tests {
    use super::FundingQuality;
    use serde::Deserialize;
    use serde_json::json;

    #[test]
    fn historical_traces_do_not_acquire_a_fabricated_adequacy_pass() {
        let historic = FundingQuality::deserialize(&json!({"n": 30})).expect("old trace");
        assert_eq!(historic.adequate, None);
        let inadequate = FundingQuality::deserialize(&json!({
            "adequate": false,
            "merges": [{"axis": "ownership_category", "from": ["a", "b"], "into": "a + b"}],
            "input_tiers": {"verified": 2, "cited": 1}
        }))
        .expect("version three trace");
        assert_eq!(inadequate.adequate, Some(false));
        assert_eq!(inadequate.input_tiers["cited"], 1);
        assert_eq!(inadequate.merges[0].from, ["a", "b"]);
    }
}
