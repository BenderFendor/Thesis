//! Wire contracts for the outlet-scoped byline directory and evidence profiles.

use serde::Serialize;
use serde_json::Value;
use utoipa::ToSchema;

#[derive(Serialize, ToSchema)]
pub(crate) struct BylineTier {
    pub label: &'static str,
    pub score: f64,
    pub rule: u8,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct BylineCard {
    pub alias_id: i64,
    pub name: String,
    pub outlet: String,
    pub is_collective: bool,
    pub articles: i64,
    pub first_article: Option<String>,
    pub last_article: Option<String>,
    pub tier: Option<BylineTier>,
    pub resolution: Option<String>,
    pub wikidata_qid: Option<String>,
    pub reporter_id: Option<i32>,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct BylineCoAuthor {
    pub alias_id: i64,
    pub name: String,
    pub outlet: String,
    pub shared_articles: i64,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct BylineLinkedAlias {
    pub alias_id: i64,
    pub name: String,
    pub outlet: String,
    pub reason: String,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct BylineArticle {
    pub id: i32,
    pub title: String,
    pub url: String,
    pub source: String,
    pub published_at: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct BylineWikidata {
    pub state: String,
    pub qid: Option<String>,
    pub score: Option<f64>,
    pub explanation: Option<String>,
    /// Candidate metadata retained from the external resolver's recorded response.
    pub candidates: Value,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct BylineProfile {
    #[serde(flatten)]
    pub card: BylineCard,
    pub evidence: Vec<String>,
    pub author_pages: Vec<String>,
    pub same_as: Vec<String>,
    pub co_authors: Vec<BylineCoAuthor>,
    pub linked_aliases: Vec<BylineLinkedAlias>,
    pub recent_articles: Vec<BylineArticle>,
    pub wikidata: Option<BylineWikidata>,
}
