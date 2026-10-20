#![deny(missing_docs)]

//! Typed article search, ranking, and topic clustering functions.

/// Deterministic article-to-article comparison logic and response types.
pub mod article_comparison;
/// Incremental BM25 lexical retrieval and reciprocal-rank fusion.
pub mod bm25;
/// Shared category-query sentinel and whitespace normalization.
pub mod category_filter;
/// Frequency-based keyword extraction for article comparison.
pub mod comparison_keywords;
/// Country alias matching and article text composition.
pub mod country_mentions;
/// Python-faithful entity-label normalization and stable outlet ids.
pub mod entity_id;
/// Contingency tables and Cramer's V for catalog analysis.
pub mod funding_bias;
/// Reciprocal-rank fusion across lexical and vector candidate lists.
pub mod hybrid;
/// Deterministic sentence-level diagnostics for article language.
pub mod language_diagnostics;
/// MinHash duplicate detection and article grouping.
pub mod minhash;
/// Personalized article ranking and priority bucketing.
pub mod ranking;
/// Axis construction, scoring and pole thresholds for the SemAxis blindspot lens.
pub mod semaxis;
/// Lexical topic clustering and title keyword extraction.
pub mod topics;
/// Embedding and nearest-neighbour traits with an exact in-memory index.
pub mod vector;
