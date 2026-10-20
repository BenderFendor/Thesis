//! Immutable response metadata shared by captured source adapters.

/// One HTTP response supplied to an offline-capable evidence adapter.
#[derive(Clone, Copy, Debug)]
pub struct CapturedEvidence<'a> {
    pub source_url: &'a str,
    pub raw_snapshot: &'a [u8],
    pub retrieved_at: chrono::NaiveDateTime,
    pub http_status: Option<i32>,
    pub content_type: Option<&'a str>,
}
