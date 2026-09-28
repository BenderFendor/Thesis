//! RSS and Atom feed fetching and parsing.

/// Bounded concurrent HTTP fetching of feed bodies.
pub mod fetcher;
/// Feed entry parsing, deduplication, and per-source statistics.
pub mod parser;
/// Request, response, and statistics types shared by the fetcher and parser.
pub mod types;
