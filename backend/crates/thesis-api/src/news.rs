use std::collections::{BTreeMap, HashMap};

use axum::extract::{Query, State};
use axum::http::header::{HeaderValue, CACHE_CONTROL, VARY};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use base64::alphabet;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
use base64::Engine as _;
use chrono::{DateTime, NaiveDateTime, SecondsFormat, TimeZone, Utc};
use serde::Serialize;
use serde_json::{json, Value};
use thesis_db::{
    NewsArticleRecord, NewsCursor, NewsFilter, NewsIndexRequest, NewsPageRequest, NewsSortOrder,
    RecentNewsRequest,
};
use utoipa::openapi::schema::{
    AdditionalProperties, AnyOfBuilder, ArrayBuilder, ObjectBuilder, Type,
};
use utoipa::openapi::{RefOr, Schema};
use utoipa::{IntoParams, PartialSchema, ToSchema};

use crate::models::{HttpValidationError, ValidationError, ValidationLocation};
use crate::AppState;

fn free_form_articles_schema() -> RefOr<Schema> {
    ArrayBuilder::new()
        .items(
            ObjectBuilder::new()
                .schema_type(Type::Object)
                .additional_properties(Some(AdditionalProperties::FreeForm(true)))
                .build(),
        )
        .build()
        .into()
}

fn free_form_object_schema() -> RefOr<Schema> {
    ObjectBuilder::new()
        .schema_type(Type::Object)
        .additional_properties(Some(AdditionalProperties::FreeForm(true)))
        .build()
        .into()
}

fn optional_free_form_object_schema() -> RefOr<Schema> {
    Schema::from(
        AnyOfBuilder::new()
            .item(free_form_object_schema())
            .item(ObjectBuilder::new().schema_type(Type::Null).build())
            .build(),
    )
    .into()
}
const DEFAULT_LIMIT: i64 = 50;
const MAX_LIMIT: i64 = 500;

/// The persisted article response deliberately keeps the aliases consumed by
/// existing frontend clients while giving required fields explicit Rust types.
#[derive(Clone, Debug, Serialize, ToSchema)]
#[schema(as = PersistedNewsArticle)]
pub(super) struct NewsArticleResponse {
    pub id: i64,
    pub title: String,
    pub source: String,
    pub source_id: Option<String>,
    pub country: Option<String>,
    pub credibility: Option<String>,
    pub bias: Option<String>,
    pub summary: Option<String>,
    pub content: Option<String>,
    pub description: String,
    pub image: Option<String>,
    pub image_url: Option<String>,
    pub published: String,
    pub published_at: String,
    #[schema(required = false, default = "general")]
    pub category: String,
    pub url: String,
    pub link: String,
    pub author: Option<String>,
    pub authors: Vec<String>,
    pub tags: Vec<String>,
    pub original_language: Option<String>,
    pub translated: bool,
    pub chroma_id: Option<String>,
    pub embedding_generated: bool,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
    pub source_country: Option<String>,
    pub mentioned_countries: Vec<String>,
}

/// The lightweight card `/news/index` returns (`_browse_article_to_dict`).
#[derive(Clone, Debug, Serialize, ToSchema)]
pub(super) struct BrowseArticleResponse {
    pub id: i64,
    pub title: String,
    pub source: String,
    pub source_id: Option<String>,
    pub country: Option<String>,
    pub credibility: Option<String>,
    pub bias: Option<String>,
    pub summary: Option<String>,
    pub description: Option<String>,
    pub image: Option<String>,
    pub image_url: Option<String>,
    pub published: String,
    pub published_at: String,
    pub category: String,
    pub url: String,
    pub link: String,
    pub author: Option<String>,
    pub authors: Vec<String>,
    pub author_urls: Vec<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
#[schema(as = PaginatedResponse)]
pub(super) struct PaginatedNewsResponse {
    #[schema(schema_with = free_form_articles_schema)]
    pub articles: Vec<NewsArticleResponse>,
    pub total: i64,
    pub limit: i64,
    pub next_cursor: Option<String>,
    pub prev_cursor: Option<String>,
    #[schema(required = false, default = false)]
    pub has_more: bool,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
#[schema(as = BrowseIndexResponse)]
pub(super) struct BrowseIndexNewsResponse {
    #[schema(schema_with = free_form_articles_schema)]
    pub articles: Vec<BrowseArticleResponse>,
    pub total: i64,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
#[schema(as = RecentPageResponse)]
pub(super) struct RecentNewsResponse {
    #[schema(schema_with = free_form_articles_schema)]
    pub articles: Vec<NewsArticleResponse>,
    pub limit: i64,
    pub next_cursor: Option<String>,
    #[schema(required = false, default = false)]
    pub has_more: bool,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
#[schema(as = SourceInfo)]
pub(super) struct NewsSourceResponse {
    pub id: Option<String>,
    pub slug: Option<String>,
    pub name: String,
    pub url: String,
    pub category: String,
    #[schema(required = false, default = "US")]
    pub country: String,
    pub funding_type: Option<String>,
    pub source_type: Option<String>,
    #[schema(required = false, default = false)]
    pub is_paywalled: bool,
    pub bias_rating: Option<String>,
    pub ownership_label: Option<String>,
    pub factual_rating: Option<String>,
    pub credibility_score: Option<f64>,
    #[schema(required = false, schema_with = optional_free_form_object_schema)]
    pub extra: Option<BTreeMap<String, Value>>,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub(super) struct CategoriesResponse {
    pub categories: Vec<String>,
}

/// OpenAPI marker matching FastAPI's `dict[str, list[str]]` response schema.
#[derive(Debug)]
pub(super) struct CategoriesMapSchema;

impl PartialSchema for CategoriesMapSchema {
    fn schema() -> RefOr<Schema> {
        ObjectBuilder::new()
            .schema_type(Type::Object)
            .additional_properties(Some(ArrayBuilder::new().items(String::schema())))
            .build()
            .into()
    }
}

impl ToSchema for CategoriesMapSchema {}

#[derive(Debug, IntoParams)]
#[into_params(parameter_in = Query)]
#[expect(
    dead_code,
    reason = "OpenAPI metadata; handlers preserve raw query parsing"
)]
struct NewsPageParameters {
    #[param(required = false, minimum = 1, maximum = 500, default = 50)]
    limit: Option<i64>,
    #[param(required = false, nullable = true)]
    cursor: Option<String>,
    #[param(required = false, nullable = true)]
    category: Option<String>,
    #[param(required = false, nullable = true)]
    source: Option<String>,
    #[param(required = false, nullable = true)]
    sources: Option<String>,
    #[param(required = false, nullable = true)]
    search: Option<String>,
    #[param(required = false, default = "desc")]
    sort_order: Option<String>,
}

#[derive(Debug, IntoParams)]
#[into_params(parameter_in = Query)]
#[expect(
    dead_code,
    reason = "OpenAPI metadata; handlers preserve raw query parsing"
)]
struct RecentNewsParameters {
    #[param(required = false, minimum = 1, maximum = 500, default = 50)]
    limit: Option<i64>,
    #[param(required = false, nullable = true)]
    cursor: Option<String>,
    #[param(required = false, nullable = true)]
    category: Option<String>,
    #[param(required = false, nullable = true)]
    source: Option<String>,
}

#[derive(Clone, Debug)]
struct ParsedBrowseQuery {
    limit: i64,
    cursor: Option<NewsCursor>,
    filter: NewsFilter,
    sort_order: NewsSortOrder,
}

fn query_error(field: &str, input: Value, error_type: &str, message: &str) -> HttpValidationError {
    HttpValidationError {
        detail: vec![ValidationError {
            loc: vec![
                ValidationLocation::Text("query".to_owned()),
                ValidationLocation::Text(field.to_owned()),
            ],
            msg: message.to_owned(),
            error_type: error_type.to_owned(),
            input,
            ctx: None,
        }],
    }
}

fn query_string(params: &HashMap<String, String>, field: &str) -> Option<String> {
    params
        .get(field)
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

fn parse_limit(params: &HashMap<String, String>) -> Result<i64, HttpValidationError> {
    let Some(value) = params.get("limit") else {
        return Ok(DEFAULT_LIMIT);
    };
    let parsed = value.parse::<i64>().map_err(|_| {
        query_error(
            "limit",
            Value::String(value.clone()),
            "int_parsing",
            "Input should be a valid integer",
        )
    })?;
    if parsed < 1 {
        return Err(query_error(
            "limit",
            Value::String(value.clone()),
            "greater_than_equal",
            "Input should be greater than or equal to 1",
        ));
    }
    if parsed > MAX_LIMIT {
        return Err(query_error(
            "limit",
            Value::String(value.clone()),
            "less_than_equal",
            "Input should be less than or equal to 500",
        ));
    }
    Ok(parsed)
}

fn normalize_category(value: Option<String>) -> Option<String> {
    value.filter(|value| !value.eq_ignore_ascii_case("all"))
}

fn parse_sources(params: &HashMap<String, String>) -> Vec<String> {
    if let Some(values) = params.get("sources") {
        let selected = values
            .split(',')
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
            .fold(Vec::new(), |mut selected, value| {
                if !selected.iter().any(|existing| existing == &value) {
                    selected.push(value);
                }
                selected
            });
        if !selected.is_empty() {
            return selected;
        }
    }
    query_string(params, "source").into_iter().collect()
}

fn parse_sort_order(
    params: &HashMap<String, String>,
) -> Result<NewsSortOrder, HttpValidationError> {
    let raw = params
        .get("sort_order")
        .map(String::as_str)
        .unwrap_or("desc");
    match raw {
        "asc" => Ok(NewsSortOrder::Asc),
        "desc" => Ok(NewsSortOrder::Desc),
        _ => Err(query_error(
            "sort_order",
            Value::String(raw.to_owned()),
            "literal_error",
            "Input should be 'asc' or 'desc'",
        )),
    }
}

fn parse_browse_query(
    params: &HashMap<String, String>,
    include_pagination: bool,
    include_search: bool,
) -> Result<ParsedBrowseQuery, HttpValidationError> {
    let limit = if include_pagination {
        parse_limit(params)?
    } else {
        DEFAULT_LIMIT
    };
    let cursor = if include_pagination {
        match query_string(params, "cursor") {
            Some(raw) => Some(decode_cursor(&raw).map_err(|message| {
                query_error("cursor", Value::String(raw), "value_error", &message)
            })?),
            None => None,
        }
    } else {
        None
    };
    let search = if include_search {
        query_string(params, "search")
            .map(|value| value.split_whitespace().collect::<Vec<_>>().join(" "))
    } else {
        None
    };
    Ok(ParsedBrowseQuery {
        limit,
        cursor,
        filter: NewsFilter {
            category: normalize_category(query_string(params, "category")),
            sources: parse_sources(params),
            search,
        },
        sort_order: if include_pagination {
            parse_sort_order(params)?
        } else {
            NewsSortOrder::Desc
        },
    })
}

fn timestamp(value: &DateTime<Utc>) -> String {
    value.to_rfc3339_opts(SecondsFormat::AutoSi, false)
}

/// Python `datetime.isoformat()` of a naive value: six fractional digits only when non-zero.
fn python_isoformat(value: &DateTime<Utc>) -> String {
    let naive = value.naive_utc();
    let microseconds = naive.and_utc().timestamp_subsec_micros();
    let base = naive.format("%Y-%m-%dT%H:%M:%S");
    if microseconds == 0 {
        base.to_string()
    } else {
        format!("{base}.{microseconds:06}")
    }
}

fn description(article: &NewsArticleRecord) -> String {
    article
        .summary
        .as_deref()
        .filter(|value| !value.is_empty())
        .or(article.content.as_deref())
        .unwrap_or_default()
        .to_owned()
}

/// `_compact_summary`: collapse whitespace and cut at 280 characters on a word boundary.
fn compact_summary(summary: &str) -> String {
    const LIMIT: usize = 280;
    let normalized = summary.split_whitespace().collect::<Vec<_>>().join(" ");
    if normalized.chars().count() <= LIMIT {
        return normalized;
    }
    let head: String = normalized.chars().take(LIMIT).collect();
    let truncated = match head.rsplit_once(' ') {
        Some((words, _)) if !words.trim().is_empty() => words.trim().to_owned(),
        _ => head.trim().to_owned(),
    };
    format!("{truncated}...")
}

fn or_default(value: String, default: &str) -> String {
    if value.is_empty() {
        default.to_owned()
    } else {
        value
    }
}

fn article_response(article: NewsArticleRecord) -> NewsArticleResponse {
    let published = python_isoformat(&article.published_at);
    let article_description = description(&article);
    NewsArticleResponse {
        id: article.id,
        title: or_default(article.title, "Untitled article"),
        source: or_default(article.source, "Unknown"),
        source_id: article.source_id,
        country: article.country.clone(),
        credibility: article.credibility,
        bias: article.bias,
        summary: article.summary,
        content: article.content,
        description: article_description,
        image: article.image_url.clone(),
        image_url: article.image_url,
        published: published.clone(),
        published_at: published,
        category: or_default(article.category, "general"),
        url: article.url.clone(),
        link: article.url,
        author: article.author,
        authors: article.authors,
        tags: article.tags,
        original_language: article.original_language,
        translated: article.translated,
        chroma_id: article.chroma_id,
        embedding_generated: article.embedding_generated,
        created_at: article.created_at.as_ref().map(python_isoformat),
        updated_at: article.updated_at.as_ref().map(python_isoformat),
        source_country: article.country,
        mentioned_countries: article.mentioned_countries,
    }
}

fn browse_article_response(article: NewsArticleRecord) -> BrowseArticleResponse {
    let published = python_isoformat(&article.published_at);
    let summary = article.summary.as_deref().map(compact_summary);
    BrowseArticleResponse {
        id: article.id,
        title: or_default(article.title, "Untitled article"),
        source: or_default(article.source, "Unknown"),
        source_id: article.source_id,
        country: article.country,
        credibility: article.credibility,
        bias: article.bias,
        description: summary.clone(),
        summary,
        image: article.image_url.clone(),
        image_url: article.image_url,
        published: published.clone(),
        published_at: published,
        category: or_default(article.category, "general"),
        url: article.url.clone(),
        link: article.url,
        author: article.author,
        authors: article.authors,
        author_urls: article.author_urls,
    }
}

fn slug(value: &str) -> String {
    value
        .split_whitespace()
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join("-")
}

fn with_cache_headers(mut response: Response, cache_control: &'static str) -> Response {
    response
        .headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static(cache_control));
    response
        .headers_mut()
        .insert(VARY, HeaderValue::from_static("Accept-Encoding"));
    response
}

fn encode_cursor(cursor: &NewsCursor) -> String {
    let payload = json!({
        "published_at": timestamp(&cursor.published_at),
        "id": cursor.article_id,
        "search_rank": cursor.search_rank,
    });
    encode_base64(&serde_json::to_vec(&payload).expect("cursor JSON is serializable"))
}

fn decode_cursor(raw: &str) -> Result<NewsCursor, String> {
    let bytes = decode_base64(raw).ok_or_else(|| "Invalid cursor encoding".to_owned())?;
    let value: Value =
        serde_json::from_slice(&bytes).map_err(|_| "Invalid cursor JSON".to_owned())?;
    let object = value
        .as_object()
        .ok_or_else(|| "Cursor must be a JSON object".to_owned())?;
    let published_at = object
        .get("published_at")
        .and_then(Value::as_str)
        .ok_or_else(|| "Cursor is missing published_at".to_owned())?;
    let published_at = parse_timestamp(published_at)
        .ok_or_else(|| "Cursor published_at must be an RFC 3339 timestamp".to_owned())?;
    let article_id = object
        .get("id")
        .and_then(Value::as_i64)
        .filter(|value| *value > 0)
        .ok_or_else(|| "Cursor id must be a positive integer".to_owned())?;
    let search_rank = match object.get("search_rank") {
        None | Some(Value::Null) => None,
        Some(value) => {
            let rank = value
                .as_f64()
                .filter(|rank| rank.is_finite())
                .ok_or_else(|| "Cursor search_rank must be finite".to_owned())?;
            Some(rank)
        }
    };
    Ok(NewsCursor {
        published_at,
        article_id,
        search_rank,
    })
}

fn parse_timestamp(value: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(value)
        .map(|parsed| parsed.with_timezone(&Utc))
        .ok()
        .or_else(|| {
            ["%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%d %H:%M:%S%.f"]
                .iter()
                .find_map(|format| {
                    NaiveDateTime::parse_from_str(value, format)
                        .ok()
                        .map(|parsed| Utc.from_utc_datetime(&parsed))
                })
        })
}

/// URL-safe base64 with padding on output; padding is optional on input.
const CURSOR_BASE64: GeneralPurpose = GeneralPurpose::new(
    &alphabet::URL_SAFE,
    GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
);

fn encode_base64(bytes: &[u8]) -> String {
    CURSOR_BASE64.encode(bytes)
}

fn decode_base64(value: &str) -> Option<Vec<u8>> {
    CURSOR_BASE64.decode(value).ok()
}

#[utoipa::path(
    get,
    path = "/news/page",
    operation_id = "get_news_paginated_news_page_get",
    params(NewsPageParameters),
    responses(
        (status = 200, description = "Successful Response", body = PaginatedNewsResponse),
        (status = 422, description = "Validation Error", body = HttpValidationError)
    )
)]
pub(crate) async fn get_news_paginated(
    State(state): State<AppState>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    let parsed = match parse_browse_query(&params, true, true) {
        Ok(parsed) => parsed,
        Err(error) => return error.into_response(),
    };
    let result = state
        .database
        .list_news_page(NewsPageRequest {
            limit: parsed.limit,
            cursor: parsed.cursor,
            filter: parsed.filter,
            sort_order: parsed.sort_order,
        })
        .await;
    match result {
        Ok(page) => with_cache_headers(
            Json(PaginatedNewsResponse {
                articles: page.articles.into_iter().map(article_response).collect(),
                total: page.total,
                limit: parsed.limit,
                next_cursor: page.next_cursor.as_ref().map(encode_cursor),
                prev_cursor: None,
                has_more: page.has_more,
            })
            .into_response(),
            "public, max-age=30, stale-while-revalidate=60",
        ),
        Err(error) => {
            tracing::error!(%error, "persisted news page query failed");
            (StatusCode::INTERNAL_SERVER_ERROR, "Internal Server Error").into_response()
        }
    }
}

#[utoipa::path(
    get,
    path = "/news/index",
    operation_id = "get_browse_index_news_index_get",
    params(
        ("category" = Option<String>, Query, nullable = true),
        ("source" = Option<String>, Query, nullable = true),
        ("sources" = Option<String>, Query, nullable = true),
        ("search" = Option<String>, Query, nullable = true)
    ),
    responses(
        (status = 200, description = "Successful Response", body = BrowseIndexNewsResponse),
        (status = 422, description = "Validation Error", body = HttpValidationError)
    )
)]
pub(crate) async fn get_browse_index(
    State(state): State<AppState>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    let parsed = match parse_browse_query(&params, false, true) {
        Ok(parsed) => parsed,
        Err(error) => return error.into_response(),
    };
    match state
        .database
        .list_news_index(NewsIndexRequest {
            filter: parsed.filter,
        })
        .await
    {
        Ok(articles) => with_cache_headers(
            Json(BrowseIndexNewsResponse {
                total: articles.len() as i64,
                articles: articles.into_iter().map(browse_article_response).collect(),
            })
            .into_response(),
            "public, max-age=30, stale-while-revalidate=60",
        ),
        Err(error) => {
            tracing::error!(%error, "persisted news index query failed");
            (StatusCode::INTERNAL_SERVER_ERROR, "Internal Server Error").into_response()
        }
    }
}

#[utoipa::path(
    get,
    path = "/news/recent",
    operation_id = "get_recent_news_news_recent_get",
    params(RecentNewsParameters),
    responses(
        (status = 200, description = "Successful Response", body = RecentNewsResponse),
        (status = 422, description = "Validation Error", body = HttpValidationError)
    )
)]
pub(crate) async fn get_recent_news(
    State(state): State<AppState>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    let parsed = match parse_browse_query(&params, true, false) {
        Ok(parsed) => parsed,
        Err(error) => return error.into_response(),
    };
    let source = parsed.filter.sources.first().cloned();
    match state
        .database
        .list_recent_news(RecentNewsRequest {
            limit: parsed.limit,
            cursor: parsed.cursor,
            category: parsed.filter.category,
            source,
        })
        .await
    {
        Ok(page) => Json(RecentNewsResponse {
            articles: page.articles.into_iter().map(article_response).collect(),
            limit: parsed.limit,
            next_cursor: page.next_cursor.as_ref().map(encode_cursor),
            has_more: page.has_more,
        })
        .into_response(),
        Err(error) => {
            tracing::error!(%error, "persisted recent news query failed");
            (StatusCode::INTERNAL_SERVER_ERROR, "Internal Server Error").into_response()
        }
    }
}

#[utoipa::path(
    get,
    path = "/news/sources",
    operation_id = "get_sources_news_sources_get",
    responses(
        (status = 200, description = "Successful Response", body = [NewsSourceResponse])
    )
)]
pub(crate) async fn get_sources(State(state): State<AppState>) -> Response {
    match state.database.list_source_ratings().await {
        Ok(ratings) => Json(
            crate::source_catalog::configured_catalog()
                .iter()
                .map(|entry| catalog_source_response(entry, ratings.get(&entry.name)))
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(error) => {
            tracing::error!(%error, "persisted source ratings query failed");
            (StatusCode::INTERNAL_SERVER_ERROR, "Internal Server Error").into_response()
        }
    }
}

/// `_source_info`: configured catalog fields plus the persisted ratings of the source.
fn catalog_source_response(
    entry: &crate::source_catalog::SourceCatalogEntry,
    rating: Option<&thesis_db::SourceRating>,
) -> NewsSourceResponse {
    let source_slug = slug(&entry.name);
    NewsSourceResponse {
        id: Some(source_slug.clone()),
        slug: Some(source_slug),
        name: entry.name.clone(),
        url: entry.site_url.clone(),
        category: entry.category.clone(),
        country: if entry.country.is_empty() {
            "US".to_owned()
        } else {
            entry.country.clone()
        },
        funding_type: Some(entry.funding_type.clone()),
        source_type: None,
        is_paywalled: false,
        bias_rating: Some(entry.bias_rating.clone()),
        ownership_label: Some(entry.ownership_label.clone()),
        factual_rating: rating.and_then(|rating| rating.factual_rating.clone()),
        credibility_score: rating.and_then(|rating| rating.credibility_score),
        extra: None,
    }
}

#[utoipa::path(
    get,
    path = "/news/categories",
    operation_id = "get_categories_news_categories_get",
    responses(
        (status = 200, description = "Successful Response", body = inline(CategoriesMapSchema))
    )
)]
pub(crate) async fn get_categories() -> Response {
    let mut categories: Vec<String> = Vec::new();
    for entry in crate::source_catalog::configured_catalog() {
        if !categories.contains(&entry.category) {
            categories.push(entry.category.clone());
        }
    }
    Json(CategoriesResponse { categories }).into_response()
}

#[cfg(test)]
mod payload_format_tests {
    use chrono::{TimeZone, Utc};

    use super::{compact_summary, python_isoformat};

    #[test]
    fn isoformat_matches_python_naive_datetimes() {
        let whole = Utc.with_ymd_and_hms(2026, 1, 2, 3, 4, 5).unwrap();
        assert_eq!(python_isoformat(&whole), "2026-01-02T03:04:05");
        let half = whole + chrono::Duration::milliseconds(500);
        assert_eq!(python_isoformat(&half), "2026-01-02T03:04:05.500000");
        let micros = whole + chrono::Duration::microseconds(957_105);
        assert_eq!(python_isoformat(&micros), "2026-01-02T03:04:05.957105");
    }

    #[test]
    fn compact_summary_matches_python_word_boundary_cut() {
        assert_eq!(compact_summary("  a   b\n c "), "a b c");
        let long = vec!["word"; 100].join(" ");
        let compact = compact_summary(&long);
        assert_eq!(compact.chars().count(), 282);
        assert!(compact.ends_with("word word..."));
        let unbroken = compact_summary(&"x".repeat(300));
        assert_eq!(unbroken.chars().count(), 283);
        assert!(unbroken.ends_with("xx..."));
    }
}
