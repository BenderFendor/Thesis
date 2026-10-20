//! Alias linking job (plan 06 section 4): link aliases on hard evidence and queue weaker pairs
//! for review.

use std::collections::{BTreeSet, HashMap};
use std::time::Duration;

use serde_json::json;
use thesis_db::{AliasLinkWrite, AliasProfileRow, Database, ReviewItemWrite, ALIAS_LINK_REVIEW};
use thesis_reporters::identity::{plan_links, AliasProfile, LinkPlan, LinkReason};

use crate::jobs::{JobError, JobReport, JobSpec};

pub(crate) const ALIAS_LINKING_JOB: JobSpec = JobSpec {
    name: "alias_linking",
    start_delay: Duration::from_secs(90),
    every: Duration::from_secs(600),
    timeout: Duration::from_secs(600),
    backoff_initial: Duration::from_secs(60),
    backoff_max: Duration::from_secs(1800),
};

pub(crate) async fn alias_linking_run(database: Database) -> Result<JobReport, JobError> {
    let retryable = |error: thesis_db::sqlx::Error| JobError {
        message: error.to_string(),
        retryable: true,
    };
    let rows = database.alias_profiles().await.map_err(retryable)?;
    let plan = plan_links(&rows.iter().map(profile).collect::<Vec<_>>());
    let (links, items) = writes(&rows, &plan);
    let new_links = database
        .store_alias_links(&links)
        .await
        .map_err(retryable)?;
    let new_items = database
        .queue_review_items(ALIAS_LINK_REVIEW, &items)
        .await
        .map_err(retryable)?;
    Ok(JobReport::success(json!({
        "aliases": rows.len(),
        "auto_links": links.len(),
        "new_links": new_links,
        "review_candidates": items.len(),
        "new_review_items": new_items,
    })))
}

fn profile(row: &AliasProfileRow) -> AliasProfile {
    AliasProfile {
        id: row.id,
        outlet_scope: row.outlet_scope.clone(),
        normalized_name: row.normalized_name.clone(),
        is_collective: row.is_collective,
        observations: usize::try_from(row.observations).unwrap_or(0),
        author_urls: row.author_urls.clone(),
        same_as: row.same_as.clone(),
        co_authors: row.co_authors.iter().cloned().collect::<BTreeSet<_>>(),
    }
}

fn writes(
    rows: &[AliasProfileRow],
    plan: &LinkPlan,
) -> (Vec<AliasLinkWrite>, Vec<ReviewItemWrite>) {
    let by_id: HashMap<i64, &AliasProfileRow> = rows.iter().map(|row| (row.id, row)).collect();
    let describe = |id: i64| {
        by_id.get(&id).map_or_else(String::new, |row| {
            format!("{} ({})", row.normalized_name, row.outlet_scope)
        })
    };
    let links = plan
        .auto
        .iter()
        .map(|link| AliasLinkWrite {
            low: link.low,
            high: link.high,
            reason: match link.reason {
                LinkReason::AuthorUrl => "author_url",
                LinkReason::SameAs => "same_as",
            }
            .to_owned(),
            evidence: link.evidence.clone(),
        })
        .collect();
    let items = plan
        .review
        .iter()
        .map(|candidate| ReviewItemWrite {
            subject_key: format!("{}:{}", candidate.low, candidate.high),
            payload: json!({
                "low": candidate.low,
                "high": candidate.high,
                "score": candidate.score,
                "reasons": candidate.reasons,
                "low_alias": describe(candidate.low),
                "high_alias": describe(candidate.high),
            }),
            impact: candidate.score,
        })
        .collect();
    (links, items)
}

#[cfg(test)]
mod tests {
    use thesis_db::AliasProfileRow;
    use thesis_reporters::identity::{plan_links, AliasProfile};

    use super::{profile, writes};

    fn row(id: i64, scope: &str, url: &str) -> AliasProfileRow {
        AliasProfileRow {
            id,
            outlet_scope: scope.to_owned(),
            normalized_name: "ana ruiz".to_owned(),
            is_collective: false,
            observations: 2,
            author_urls: vec![url.to_owned()],
            same_as: Vec::new(),
            co_authors: Vec::new(),
        }
    }

    #[test]
    fn shared_person_pages_become_link_writes_with_their_evidence() {
        let rows = [
            row(7, "A", "https://a.org/author/ana"),
            row(3, "B", "https://www.a.org/author/ana/"),
        ];
        let profiles: Vec<AliasProfile> = rows.iter().map(profile).collect();
        let (links, items) = writes(&rows, &plan_links(&profiles));
        assert_eq!(links.len(), 1);
        assert_eq!((links[0].low, links[0].high), (3, 7));
        assert_eq!(links[0].reason, "author_url");
        assert_eq!(links[0].evidence, "a.org/author/ana");
        assert!(items.is_empty());
    }
}
