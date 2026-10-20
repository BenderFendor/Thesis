//! Byline backfill job (plan 06): give every stored article byline observations, and parse
//! again when the byline rules improve (`BYLINE_PARSER_VERSION`).

use std::time::Duration;

use serde_json::json;
use thesis_db::Database;
use thesis_reporters::byline::{is_placeholder_name, is_wire_name};
use thesis_reporters::BYLINE_PARSER_VERSION;

use crate::jobs::{JobError, JobReport, JobSpec};
use crate::persist::rows_for_article;

pub(crate) const BYLINE_BACKFILL_JOB: JobSpec = JobSpec {
    name: "byline_backfill",
    start_delay: Duration::from_secs(20),
    every: Duration::from_secs(120),
    timeout: Duration::from_secs(900),
    backoff_initial: Duration::from_secs(30),
    backoff_max: Duration::from_secs(900),
};

const BATCH_SIZE: i64 = 1_000;
/// A run handles at most this many batches, so one run stays short on a large archive.
const MAX_BATCHES: usize = 25;

/// Whether a normalized name is a wire credit or placeholder. The flag depends on the name alone,
/// so it is recomputed for every alias, whichever source (feed or page markup) created it.
fn is_collective_name(normalized_name: &str) -> bool {
    is_wire_name(normalized_name) || is_placeholder_name(normalized_name)
}

/// Bring every alias's collective flag in line with the current rules. Returns aliases changed.
async fn refresh_collective_flags(database: &Database) -> Result<u64, thesis_db::sqlx::Error> {
    let (mut to_set, mut to_clear) = (Vec::new(), Vec::new());
    for (id, name, flagged) in database.alias_collective_flags().await? {
        match (is_collective_name(&name), flagged) {
            (true, false) => to_set.push(id),
            (false, true) => to_clear.push(id),
            _ => {}
        }
    }
    let mut changed = 0;
    if !to_set.is_empty() {
        changed += database.set_alias_collective(&to_set, true).await?;
    }
    if !to_clear.is_empty() {
        changed += database.set_alias_collective(&to_clear, false).await?;
    }
    Ok(changed)
}

pub(crate) async fn byline_backfill_run(database: Database) -> Result<JobReport, JobError> {
    let retryable = |error: thesis_db::sqlx::Error| JobError {
        message: error.to_string(),
        retryable: true,
    };
    let (mut articles, mut observations) = (0_usize, 0_usize);
    for _ in 0..MAX_BATCHES {
        let batch = database
            .bylines_needing_parse(BYLINE_PARSER_VERSION, BATCH_SIZE)
            .await
            .map_err(retryable)?;
        if batch.is_empty() {
            break;
        }
        let ids: Vec<i32> = batch.iter().map(|row| row.id).collect();
        let rows: Vec<_> = batch
            .iter()
            .flat_map(|row| {
                let raw = match row.authors.as_deref() {
                    Some(authors) if !authors.is_empty() => authors.to_vec(),
                    _ => row.author.iter().cloned().collect(),
                };
                rows_for_article(row.id, &row.source, &raw)
            })
            .collect();
        observations += database
            .replace_byline_observations("rss_byline", &ids, &rows)
            .await
            .map_err(retryable)?;
        database
            .mark_bylines_parsed(&ids, BYLINE_PARSER_VERSION)
            .await
            .map_err(retryable)?;
        articles += ids.len();
    }
    let reflagged = refresh_collective_flags(&database)
        .await
        .map_err(retryable)?;
    if articles == 0 && reflagged == 0 {
        return Ok(JobReport::skipped(
            "every article has current byline observations",
        ));
    }
    let pruned = database.prune_orphan_aliases().await.map_err(retryable)?;
    Ok(JobReport::success(json!({
        "articles": articles,
        "observations": observations,
        "aliases_pruned": pruned,
        "collective_flags_changed": reflagged,
    })))
}

#[cfg(test)]
mod tests {
    use super::is_collective_name;

    #[test]
    fn wire_credits_and_placeholders_are_collective_people_are_not() {
        for name in ["reuters", "jane doe", "webmaster", "the associated press"] {
            assert!(is_collective_name(name), "{name}");
        }
        for name in ["ana ruiz", "jane doe-smith", "anton sokolin"] {
            assert!(!is_collective_name(name), "{name}");
        }
    }
}
