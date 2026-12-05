//! Byline directory and profiles on the observation and alias layers (plan 06 sections 5.4, 5.7).
//!
//! An entry is one name at one outlet. Counts are of distinct stored articles and carry their
//! date range; the tier is computed from the evidence on every read and says why. A name with no
//! evidence beyond the byline is shown as it is, never as a profile.

use axum::extract::{Path, Query, State};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use chrono::NaiveDateTime;
use serde::Deserialize;
use thesis_db::{BylineFilter, BylineRow, Database};
use thesis_reporters::confidence::{assess, evidence_from_facts, AliasFacts, Confidence, Tier};
use utoipa::IntoParams;

use crate::error::ApiError;

mod models;
use models::{BylineArticle, BylineCoAuthor, BylineLinkedAlias, BylineTier, BylineWikidata};
pub(crate) use models::{BylineCard, BylineProfile};

pub(crate) fn router(database: Database) -> Router {
    Router::new()
        .route("/api/bylines", get(list))
        .route("/api/bylines/{alias_id}", get(profile))
        .with_state(database)
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub(crate) struct ListQuery {
    search: Option<String>,
    outlet: Option<String>,
    #[serde(default)]
    include_collective: bool,
    limit: Option<i64>,
    offset: Option<i64>,
}

fn utc(value: Option<NaiveDateTime>) -> Option<String> {
    value.map(|time| time.and_utc().to_rfc3339())
}

fn tier_label(tier: Tier) -> &'static str {
    match tier {
        Tier::Verified => "verified",
        Tier::Strong => "strong",
        Tier::Likely => "likely",
        Tier::Unmatched => "unmatched",
    }
}

fn confidence(row: &BylineRow) -> Confidence {
    let facts = AliasFacts {
        article_observations: usize::try_from(row.articles).unwrap_or(0),
        author_urls: &row.author_urls,
        same_as: &row.same_as,
        wikidata_matched: row.resolution_state.as_deref() == Some("matched"),
    };
    assess(&row.display_name, &evidence_from_facts(&facts))
}

/// Plain statements of the evidence behind a tier, each traceable to stored data.
fn evidence_notes(row: &BylineRow) -> Vec<String> {
    let mut notes = vec![format!(
        "Credited on {} stored article{}.",
        row.articles,
        if row.articles == 1 { "" } else { "s" }
    )];
    for url in &row.author_urls {
        notes.push(format!("Author page named by the outlet: {url}"));
    }
    for url in &row.same_as {
        notes.push(format!("Identity link published by the outlet: {url}"));
    }
    match (row.resolution_state.as_deref(), row.qid.as_deref()) {
        (Some("matched"), Some(qid)) => notes.push(format!("Matched to Wikidata item {qid}.")),
        (Some("ambiguous"), _) => {
            notes.push("Wikidata has several plausible journalists; none was chosen.".to_owned())
        }
        (Some("no_journalist"), _) => {
            notes.push("No journalist on Wikidata matches this name.".to_owned())
        }
        _ => {}
    }
    notes
}

fn card(row: &BylineRow) -> BylineCard {
    let tier = (!row.is_collective).then(|| confidence(row));
    BylineCard {
        alias_id: row.alias_id,
        name: row.display_name.clone(),
        outlet: row.outlet_scope.clone(),
        is_collective: row.is_collective,
        articles: row.articles,
        first_article: utc(row.first_article),
        last_article: utc(row.last_article),
        tier: tier.map(|c| BylineTier {
            label: tier_label(c.tier),
            score: c.score,
            rule: c.rule,
        }),
        resolution: row.resolution_state.clone(),
        wikidata_qid: row.qid.clone(),
        reporter_id: row.reporter_id,
    }
}

#[utoipa::path(
    get, path = "/api/bylines", operation_id = "list_bylines_api_bylines_get",
    params(ListQuery),
    responses((status = 200, body = [BylineCard]), (status = 400, description = "Invalid pagination")),
    tag = "bylines"
)]
pub(crate) async fn list(
    State(database): State<Database>,
    Query(query): Query<ListQuery>,
) -> Result<Response, ApiError> {
    let limit = query.limit.unwrap_or(50);
    let offset = query.offset.unwrap_or(0);
    if !(1..=200).contains(&limit) || offset < 0 {
        return Err(ApiError::invalid_input(
            "limit must be 1 to 200 and offset at least 0",
        ));
    }
    let rows = database
        .byline_aliases(&BylineFilter {
            alias_id: None,
            search: query.search.filter(|text| !text.trim().is_empty()),
            outlet: query.outlet,
            include_collective: query.include_collective,
            limit,
            offset,
        })
        .await
        .map_err(ApiError::internal)?;
    Ok(Json(rows.iter().map(card).collect::<Vec<_>>()).into_response())
}

#[utoipa::path(
    get, path = "/api/bylines/{alias_id}", operation_id = "get_byline_api_bylines__alias_id__get",
    params(("alias_id" = i64, Path)),
    responses((status = 200, body = BylineProfile), (status = 404, description = "Byline not found")),
    tag = "bylines"
)]
pub(crate) async fn profile(
    State(database): State<Database>,
    Path(alias_id): Path<i64>,
) -> Result<Response, ApiError> {
    let rows = database
        .byline_aliases(&BylineFilter {
            alias_id: Some(alias_id),
            include_collective: true,
            limit: 1,
            ..BylineFilter::default()
        })
        .await
        .map_err(ApiError::internal)?;
    let Some(row) = rows.first() else {
        return Err(ApiError::not_found(format!("byline {alias_id} not found")));
    };
    let internal = ApiError::internal;
    let co_authors = database
        .byline_co_authors(alias_id, 10)
        .await
        .map_err(internal)?;
    let linked = database
        .byline_linked_aliases(alias_id)
        .await
        .map_err(internal)?;
    let recent = database
        .byline_recent_articles(alias_id, 20)
        .await
        .map_err(internal)?;
    let resolution = database
        .byline_resolution(alias_id)
        .await
        .map_err(internal)?;

    let body = BylineProfile {
        card: card(row),
        evidence: evidence_notes(row),
        author_pages: row.author_urls.clone(),
        same_as: row.same_as.clone(),
        co_authors: co_authors
            .into_iter()
            .map(|c| BylineCoAuthor {
                alias_id: c.alias_id,
                name: c.display_name,
                outlet: c.outlet_scope,
                shared_articles: c.shared_articles,
            })
            .collect(),
        linked_aliases: linked
            .into_iter()
            .map(|l| BylineLinkedAlias {
                alias_id: l.alias_id,
                name: l.display_name,
                outlet: l.outlet_scope,
                reason: l.reason,
            })
            .collect(),
        recent_articles: recent
            .into_iter()
            .map(|a| BylineArticle {
                id: a.id,
                title: a.title,
                url: a.url,
                source: a.source,
                published_at: utc(Some(a.published_at)),
            })
            .collect(),
        wikidata: resolution.map(|r| BylineWikidata {
            state: r.state,
            qid: r.qid,
            score: r.score,
            explanation: r.explanation,
            candidates: r.candidates.0,
        }),
    };
    Ok(Json(body).into_response())
}

#[cfg(test)]
mod tests {
    use axum::body::{to_bytes, Body};
    use axum::http::{Request, StatusCode};
    use serde_json::Value;
    use sqlx::SqlitePool;
    use thesis_db::{ArticleUpsert, BylineObservationWrite, Database};
    use tower::ServiceExt;

    use super::router;

    async fn get(app: axum::Router, uri: &str) -> (StatusCode, Value) {
        let response = app
            .oneshot(Request::get(uri).body(Body::empty()).expect("request"))
            .await
            .expect("response");
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body");
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    #[sqlx::test(migrations = "../thesis-db/migrations")]
    async fn directory_and_profile_show_tier_evidence_and_unresolved_names(pool: SqlitePool) {
        let database = Database::from_pool(pool);
        let article = ArticleUpsert {
            url: "https://e.org/1".to_owned(),
            title: "Headline".to_owned(),
            source: "The Guardian - UK".to_owned(),
            country: None,
            summary: None,
            image_url: None,
            published_at: chrono::NaiveDate::from_ymd_opt(2026, 10, 2)
                .expect("date")
                .and_hms_opt(8, 0, 0)
                .expect("time"),
            category: None,
            author: None,
            authors: Vec::new(),
            author_urls: Vec::new(),
            tags: Vec::new(),
            mentioned_countries: Vec::new(),
        };
        let id = database.upsert_articles(&[article]).await.expect("article")["https://e.org/1"];
        let observation = |ordinal: i32, name: &str, url: Option<&str>| BylineObservationWrite {
            article_id: id,
            outlet_scope: "The Guardian".to_owned(),
            ordinal,
            raw_text: name.to_owned(),
            name: name.to_owned(),
            normalized_name: name.to_lowercase(),
            agency_context: None,
            is_collective: name == "Reuters",
            author_url: url.map(str::to_owned),
            same_as: Vec::new(),
        };
        database
            .replace_byline_observations(
                "structured",
                &[id],
                &[
                    observation(0, "Ana Ruiz", Some("https://g.com/profile/ana-ruiz")),
                    observation(1, "Ben Cole", None),
                    observation(2, "Reuters", None),
                ],
            )
            .await
            .expect("observations");
        let app = router(database);

        let (status, list) = get(app.clone(), "/api/bylines").await;
        assert_eq!(status, StatusCode::OK);
        let names: Vec<_> = list
            .as_array()
            .expect("array")
            .iter()
            .map(|c| c["name"].as_str().expect("name"))
            .collect();
        assert_eq!(names, ["Ana Ruiz", "Ben Cole"]);
        assert_eq!(list[0]["tier"]["label"], "strong");
        assert_eq!(list[0]["tier"]["rule"], 6);
        assert_eq!(list[1]["tier"]["label"], "likely");
        assert_eq!(list[1]["resolution"], Value::Null);
        assert_eq!(list[0]["first_article"], "2026-10-02T08:00:00+00:00");

        let alias_id = list[0]["alias_id"].as_i64().expect("id");
        let (status, profile) = get(app.clone(), &format!("/api/bylines/{alias_id}")).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(profile["co_authors"][0]["name"], "Ben Cole");
        assert_eq!(profile["recent_articles"][0]["title"], "Headline");
        assert!(profile["evidence"][0]
            .as_str()
            .expect("note")
            .contains("1 stored article."));
        assert_eq!(profile["wikidata"], Value::Null);

        let (_, with_wire) = get(app.clone(), "/api/bylines?include_collective=true").await;
        let wire = with_wire
            .as_array()
            .expect("array")
            .iter()
            .find(|c| c["name"] == "Reuters")
            .expect("wire");
        assert_eq!(wire["tier"], Value::Null);

        assert_eq!(
            get(app.clone(), "/api/bylines/999999").await.0,
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            get(app, "/api/bylines?limit=0").await.0,
            StatusCode::BAD_REQUEST
        );
    }
}
