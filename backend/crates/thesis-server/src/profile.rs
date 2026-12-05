//! How much work the server does at once. The desktop profile runs every background job
//! concurrently and uses every core; the phone profile runs one job at a time with a few
//! threads, so refreshes stay inside a phone's power and memory budget.
//!
//! SQLite has one writer connection either way: concurrent jobs overlap their network and
//! parsing work and queue only for writes.

use std::fmt;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileName {
    Desktop,
    Phone,
}

impl ProfileName {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Desktop => "desktop",
            Self::Phone => "phone",
        }
    }
}

impl fmt::Display for ProfileName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Profile {
    pub name: ProfileName,
    /// Background job runs in progress at once; `None` lets every job run whenever it is due.
    pub job_slots: Option<usize>,
    /// Feed URLs fetched at once during an RSS refresh; `None` fetches every feed at once.
    pub feed_fetches: Option<usize>,
    /// Threads for feed parsing and other CPU-parallel work; `None` uses one per core.
    pub parser_threads: Option<usize>,
    /// Article pages fetched at once for head metadata.
    pub head_fetches: usize,
    /// Whether the ownership, funding and entity research jobs (Wikidata, GLEIF, EDGAR,
    /// nonprofit filings, funding, profiles) run. The phone takes that research from the
    /// desktop snapshot: on the phone it took most of the job time and blocked news fetching.
    pub research_jobs: bool,
    /// Newest articles held in memory and served by the feed index.
    pub cache_articles: usize,
    /// Release the embedding model after this long unused; `None` keeps it loaded.
    pub model_idle_release: Option<Duration>,
}

impl Profile {
    pub const DESKTOP: Self = Self {
        name: ProfileName::Desktop,
        job_slots: None,
        feed_fetches: None,
        parser_threads: None,
        head_fetches: 48,
        research_jobs: true,
        cache_articles: 10_000,
        model_idle_release: None,
    };

    pub const PHONE: Self = Self {
        name: ProfileName::Phone,
        job_slots: Some(1),
        feed_fetches: Some(8),
        parser_threads: Some(2),
        head_fetches: 8,
        research_jobs: false,
        cache_articles: 3_000,
        model_idle_release: Some(Duration::from_secs(5 * 60)),
    };

    /// `desktop` or `phone`, case-insensitive.
    pub fn named(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "desktop" => Some(Self::DESKTOP),
            "phone" => Some(Self::PHONE),
            _ => None,
        }
    }

    /// This profile with at most `slots` job runs at once.
    pub fn with_job_slots(mut self, slots: usize) -> Self {
        self.job_slots = Some(slots);
        self
    }
}

impl Default for Profile {
    fn default() -> Self {
        Self::DESKTOP
    }
}

#[cfg(test)]
mod tests {
    use super::Profile;

    #[test]
    fn profiles_are_named_case_insensitively() {
        assert_eq!(Profile::named(" Phone "), Some(Profile::PHONE));
        assert_eq!(Profile::named("desktop"), Some(Profile::DESKTOP));
        assert_eq!(Profile::named("tablet"), None);
    }
}
