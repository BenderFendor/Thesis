//! Reader preferences kept in the database, so every app that shares it (a desktop snapshot
//! seeds the phone) ranks and marks the same favourite sources.

use std::collections::HashSet;

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa::ToSchema;

use crate::models::HttpValidationError;
use crate::AppState;

const FAVORITE_SOURCES_KEY: &str = "favorite_source_ids";
const MAX_FAVORITE_SOURCES: usize = 2_000;
const MAX_SOURCE_ID_BYTES: usize = 200;

/// The reader's favourite sources.
#[derive(Clone, Debug, Deserialize, Serialize, ToSchema)]
pub(crate) struct FavoriteSources {
    /// Source ids, without duplicates, in the order they were saved.
    pub source_ids: Vec<String>,
    /// False until a list has been saved, so a client can offer the list it kept locally.
    #[serde(default)]
    pub saved: bool,
}

/// A new favourite-source list.
#[derive(Clone, Debug, Deserialize, ToSchema)]
pub(crate) struct FavoriteSourcesUpdate {
    pub source_ids: Vec<String>,
}

fn internal_error(error: impl std::fmt::Display, context: &'static str) -> Response {
    tracing::error!(%error, context, "preference operation failed");
    (StatusCode::INTERNAL_SERVER_ERROR, "Internal Server Error").into_response()
}

fn invalid_source_ids(input: Value, message: &str) -> HttpValidationError {
    HttpValidationError::field(input, "source_ids", "value_error", message)
}

/// Trim each id and drop repeats, keeping the first occurrence.
fn normalize_source_ids(source_ids: Vec<String>) -> Result<Vec<String>, HttpValidationError> {
    if source_ids.len() > MAX_FAVORITE_SOURCES {
        return Err(invalid_source_ids(
            Value::from(source_ids.len()),
            "Too many favourite sources",
        ));
    }
    let mut seen = HashSet::new();
    let mut normalized = Vec::with_capacity(source_ids.len());
    for source_id in source_ids {
        let trimmed = source_id.trim();
        if trimmed.is_empty() || trimmed.len() > MAX_SOURCE_ID_BYTES {
            return Err(invalid_source_ids(
                Value::String(source_id),
                "Each source id must be 1 to 200 bytes",
            ));
        }
        if seen.insert(trimmed.to_owned()) {
            normalized.push(trimmed.to_owned());
        }
    }
    Ok(normalized)
}

#[utoipa::path(
    get,
    path = "/api/preferences/favorite-sources",
    operation_id = "get_favorite_sources_api_preferences_favorite_sources_get",
    tag = "preferences",
    responses((status = 200, description = "Successful Response", body = FavoriteSources))
)]
pub(crate) async fn get_favorite_sources(State(state): State<AppState>) -> Response {
    let stored = match state.database.get_preference(FAVORITE_SOURCES_KEY).await {
        Ok(stored) => stored,
        Err(error) => return internal_error(error, "favourite sources read"),
    };
    let Some(text) = stored else {
        return Json(FavoriteSources {
            source_ids: Vec::new(),
            saved: false,
        })
        .into_response();
    };
    match serde_json::from_str::<Vec<String>>(&text) {
        Ok(source_ids) => Json(FavoriteSources {
            source_ids,
            saved: true,
        })
        .into_response(),
        Err(error) => internal_error(error, "stored favourite sources"),
    }
}

#[utoipa::path(
    put,
    path = "/api/preferences/favorite-sources",
    operation_id = "put_favorite_sources_api_preferences_favorite_sources_put",
    tag = "preferences",
    request_body = FavoriteSourcesUpdate,
    responses(
        (status = 200, description = "Successful Response", body = FavoriteSources),
        (status = 422, description = "Validation Error", body = HttpValidationError)
    )
)]
pub(crate) async fn put_favorite_sources(
    State(state): State<AppState>,
    Json(update): Json<FavoriteSourcesUpdate>,
) -> Response {
    let source_ids = match normalize_source_ids(update.source_ids) {
        Ok(source_ids) => source_ids,
        Err(error) => return error.into_response(),
    };
    let text = match serde_json::to_string(&source_ids) {
        Ok(text) => text,
        Err(error) => return internal_error(error, "favourite sources encode"),
    };
    match state
        .database
        .set_preference(FAVORITE_SOURCES_KEY, &text)
        .await
    {
        Ok(()) => Json(FavoriteSources {
            source_ids,
            saved: true,
        })
        .into_response(),
        Err(error) => internal_error(error, "favourite sources write"),
    }
}

#[cfg(test)]
#[path = "preferences_tests.rs"]
mod tests;
