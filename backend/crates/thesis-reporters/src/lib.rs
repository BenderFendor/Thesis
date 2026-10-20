//! Pure reporter logic: byline parsing, name cleaning and the wire-agency list. No I/O.

pub mod byline;
pub mod confidence;
pub mod identity;
pub mod observation;
pub mod wikidata;

/// Version of the byline rules. Raise it when `byline` or `observation` change what they produce,
/// and every article is parsed again.
pub const BYLINE_PARSER_VERSION: i32 = 2;
