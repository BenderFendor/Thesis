#![deny(missing_docs)]

//! Pure HTML, article metadata, and GDELT domain logic for ingestion.

/// Deterministic article extraction and access-barrier classification for fetched HTML.
pub mod article_analysis;
/// Extract byline authors and correction or retraction notices from captured HTML.
pub mod article_records;
/// HTML text cleanup shared by feed parsing and article extraction.
pub mod cleaner;
/// Companies House company, PSC, and officer response normalization.
pub mod companies_house;
/// Normalization for captured corporate relationship records.
pub mod corporate;
/// RSS and Atom feed fetching and parsing.
pub mod feed;
/// Deterministic parsing and filtering of GDELT event exports.
pub mod gdelt;
/// CAMEO root labels, GDELT scale buckets, and stable root aggregation.
pub mod gdelt_taxonomy;
/// Bounded asynchronous Google News publisher redirect decoding.
pub mod google_news;
/// Authors, paywall markup, publisher and image from an article page head.
pub mod head_metadata;
/// Article body, metadata, and image extraction from HTML documents.
pub mod html_extract;
/// IRS Form 990 XML field extraction.
pub mod irs_990;
/// IRS Form 990-PF filer and paid-grant extraction.
pub mod irs_990pf;
/// LittleSis bulk entities, bridge identifiers and candidate relationship claims.
pub mod littlesis;
/// Topic-scoped, cited mentions on official publisher policy pages.
pub mod policy_pages;
/// Normalization for captured GLEIF, USAspending, and FCC API records.
pub mod primary_source;
/// Adaptive fetch deadlines, poll scheduling, and cache publication rules for RSS refresh.
pub mod refresh;
/// Publisher CMS author discovery queries and cited candidate normalization.
pub mod reporter_cms;
/// Captured OpenAlex academic-author records and cited candidate claims.
pub mod reporter_openalex;
/// Captured archive snapshots and historical page-existence citations.
pub mod reporter_wayback;
/// USD company-fact selection for SEC funding research.
pub mod sec_facts;
/// Host normalization and source-host identity matching.
pub mod source_url_guard;
