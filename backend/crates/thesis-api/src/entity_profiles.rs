//! Reader-facing profile context for entities and catalog outlets: the Wikidata description, a
//! Commons image with its credit line, key facts and the English Wikipedia intro. Profiles are
//! descriptive context, not evidence; the evidence spine stays the source of ownership claims.

use axum::extract::{Path, State};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde::Serialize;
use thesis_db::{Database, EntityProfileRow};
use utoipa::ToSchema;

use crate::error::ApiError;

pub(crate) fn router(database: Database) -> Router {
    Router::new()
        .route(
            "/api/wiki/profiles/entities/{entity_id}",
            get(entity_profile),
        )
        .route(
            "/api/wiki/profiles/sources/{source_name}",
            get(source_profile),
        )
        .with_state(database)
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub(crate) struct EntityProfileFact {
    label: String,
    values: Vec<String>,
}

/// A Commons image, hotlinked, with the credit Commons asks reusers to show.
#[derive(Clone, Debug, Serialize, ToSchema)]
pub(crate) struct EntityProfileImage {
    thumb_url: String,
    page_url: Option<String>,
    artist: Option<String>,
    license: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub(crate) struct EntityProfile {
    entity_id: String,
    qid: String,
    wikidata_url: String,
    description: Option<String>,
    image: Option<EntityProfileImage>,
    facts: Vec<EntityProfileFact>,
    official_website: Option<String>,
    wikipedia_url: Option<String>,
    wikipedia_extract: Option<String>,
    fetched_at: String,
}

fn wikipedia_url(title: &str) -> String {
    let mut url = String::from("https://en.wikipedia.org/wiki/");
    for character in title.chars() {
        match character {
            ' ' => url.push('_'),
            '?' => url.push_str("%3F"),
            '#' => url.push_str("%23"),
            '%' => url.push_str("%25"),
            other => url.push(other),
        }
    }
    url
}

impl From<EntityProfileRow> for EntityProfile {
    fn from(row: EntityProfileRow) -> Self {
        let image = row.image_thumb_url.map(|thumb_url| EntityProfileImage {
            thumb_url,
            page_url: row.image_page_url,
            artist: row.image_artist,
            license: row.image_license,
        });
        Self {
            wikidata_url: format!("https://www.wikidata.org/wiki/{}", row.qid),
            entity_id: row.entity_id,
            qid: row.qid,
            description: row.description,
            image,
            facts: row
                .facts
                .0
                .into_iter()
                .map(|fact| EntityProfileFact {
                    label: fact.label,
                    values: fact.values,
                })
                .collect(),
            official_website: row.official_website,
            wikipedia_url: row.wikipedia_title.as_deref().map(wikipedia_url),
            wikipedia_extract: row.wikipedia_extract,
            fetched_at: row.fetched_at.to_rfc3339(),
        }
    }
}

/// An evidence entity id, bare (`ent_…`) or as an Atlas id (`organization:ent_…`).
fn bare_entity_id(raw: &str) -> &str {
    raw.rsplit_once(':').map_or(raw, |(_, id)| id)
}

fn found(row: Option<EntityProfileRow>, what: &str) -> Result<Response, ApiError> {
    row.map(|row| Json(EntityProfile::from(row)).into_response())
        .ok_or_else(|| ApiError::not_found(format!("no profile has been read for {what}")))
}

#[utoipa::path(
    get, path = "/api/wiki/profiles/entities/{entity_id}",
    operation_id = "get_entity_profile_api_wiki_profiles_entities__entity_id__get",
    params(("entity_id" = String, Path, description = "Evidence entity id, bare or as an Atlas id")),
    responses((status = 200, body = EntityProfile), (status = 404, description = "No profile read yet")),
    tag = "wiki"
)]
pub(crate) async fn entity_profile(
    State(database): State<Database>,
    Path(entity_id): Path<String>,
) -> Result<Response, ApiError> {
    let id = bare_entity_id(&entity_id);
    let row = database
        .entity_profile(id)
        .await
        .map_err(ApiError::internal)?;
    found(row, id)
}

#[utoipa::path(
    get, path = "/api/wiki/profiles/sources/{source_name}",
    operation_id = "get_source_profile_api_wiki_profiles_sources__source_name__get",
    params(("source_name" = String, Path, description = "Catalog source name")),
    responses((status = 200, body = EntityProfile), (status = 404, description = "No profile read yet")),
    tag = "wiki"
)]
pub(crate) async fn source_profile(
    State(database): State<Database>,
    Path(source_name): Path<String>,
) -> Result<Response, ApiError> {
    let row = database
        .source_profile(&source_name)
        .await
        .map_err(ApiError::internal)?;
    found(row, &source_name)
}

#[cfg(test)]
mod tests {
    use super::{bare_entity_id, wikipedia_url};

    #[test]
    fn atlas_ids_and_bare_ids_name_the_same_entity() {
        assert_eq!(bare_entity_id("organization:ent_12b9"), "ent_12b9");
        assert_eq!(bare_entity_id("ent_12b9"), "ent_12b9");
    }

    #[test]
    fn wikipedia_titles_become_article_urls() {
        assert_eq!(
            wikipedia_url("Fox News"),
            "https://en.wikipedia.org/wiki/Fox_News"
        );
        assert_eq!(
            wikipedia_url("Who? 100%"),
            "https://en.wikipedia.org/wiki/Who%3F_100%25"
        );
    }
}
