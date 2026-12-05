//! Background work for an app that embeds the server: hold job runs while the app is out of
//! sight, and refresh news once on request (the Android WorkManager worker), with or without a
//! server running in the process.

use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};

use thesis_api::cache_stream::CacheStreamState;
use thesis_api::websocket::WebSocketHub;
use thesis_db::Database;
use tokio::sync::watch;

use crate::request_trace::RuntimeMetrics;
use crate::{ingest, jobs, persist, wiring, RuntimeConfig, ServerError};

type RefreshFuture = Pin<Box<dyn Future<Output = bool> + Send>>;
type Refresh = Arc<dyn Fn() -> RefreshFuture + Send + Sync>;

/// Shared by an app and the server it runs ([`RuntimeConfig::with_job_control`]). Clones
/// control the same server.
#[derive(Clone)]
pub struct JobControl {
    open: Arc<watch::Sender<bool>>,
    refresh: Arc<Mutex<Option<Refresh>>>,
}

impl Default for JobControl {
    fn default() -> Self {
        Self {
            open: Arc::new(watch::Sender::new(true)),
            refresh: Arc::default(),
        }
    }
}

impl fmt::Debug for JobControl {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("JobControl")
            .field("paused", &!*self.open.borrow())
            .finish_non_exhaustive()
    }
}

impl JobControl {
    /// Start no job runs until [`resume`](Self::resume). Runs in progress finish; runs that
    /// come due meanwhile wait and start on resume.
    pub fn pause(&self) {
        self.open.send_replace(false);
    }

    pub fn resume(&self) {
        self.open.send_replace(true);
    }

    /// Run one RSS refresh in the server this control was given to, recorded in `job_runs`
    /// like a scheduled run, whether or not jobs are paused. True when it succeeded; `None`
    /// when no server with ingestion on is running.
    pub async fn refresh_now(&self) -> Option<bool> {
        let refresh = self
            .refresh
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()?;
        Some(refresh().await)
    }

    pub(crate) fn opened(&self) -> watch::Receiver<bool> {
        self.open.subscribe()
    }

    fn set_refresh(&self, refresh: Option<Refresh>) {
        *self.refresh.lock().unwrap_or_else(PoisonError::into_inner) = refresh;
    }
}

/// While the returned guard lives, `control.refresh_now()` refreshes this server's cache.
pub(crate) fn serve_refresh(
    control: &JobControl,
    cache: &CacheStreamState,
    database: &Database,
    overflow: &ingest::Overflow,
    metrics: &RuntimeMetrics,
) -> RefreshServed {
    let (cache, database, overflow, metrics) = (
        cache.clone(),
        database.clone(),
        overflow.clone(),
        metrics.clone(),
    );
    let refresh: Refresh = Arc::new(move || {
        let run = ingest::rss_refresh_run(cache.clone(), database.clone(), overflow.clone());
        let (database, metrics) = (database.clone(), metrics.clone());
        Box::pin(
            async move { jobs::run_once(&ingest::RSS_REFRESH_JOB, &database, metrics, run).await },
        )
    });
    control.set_refresh(Some(refresh));
    RefreshServed(control.clone())
}

/// Withdraws the server's refresh from its [`JobControl`] when the server stops.
pub(crate) struct RefreshServed(JobControl);

impl Drop for RefreshServed {
    fn drop(&mut self) {
        self.0.set_refresh(None);
    }
}

/// Refresh news once with no server running: open and migrate the database, load the article
/// cache, fetch the feeds, store what changed and record the run in `job_runs`. For an app
/// process started only to refresh. True when the refresh succeeded; false when it failed or
/// ingestion is off.
pub async fn refresh_news(config: &RuntimeConfig) -> Result<bool, ServerError> {
    if !config.ingestion_enabled {
        return Ok(false);
    }
    let profile = config.profile;
    let database = Database::connect(config.database_url.as_str()).await?;
    database.migrate().await?;
    let overflow = ingest::Overflow::default();
    let cache = wiring::build_cache(
        WebSocketHub::new(),
        ingest::RefreshLimits {
            feed_fetches: profile.feed_fetches,
            cache_articles: profile.cache_articles,
        },
        overflow.clone(),
    );
    persist::load_cache(&cache, &database, profile.cache_articles).await?;
    let run = ingest::rss_refresh_run(cache, database.clone(), overflow);
    let succeeded = jobs::run_once(
        &ingest::RSS_REFRESH_JOB,
        &database,
        RuntimeMetrics::default(),
        run,
    )
    .await;
    database.close().await;
    Ok(succeeded)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::{JobControl, RefreshServed};

    #[tokio::test]
    async fn refresh_now_reaches_the_served_refresh_until_the_server_stops() {
        let control = JobControl::default();
        assert_eq!(control.refresh_now().await, None);
        control.set_refresh(Some(Arc::new(|| Box::pin(async { true }))));
        let served = RefreshServed(control.clone());
        assert_eq!(control.clone().refresh_now().await, Some(true));
        drop(served);
        assert_eq!(control.refresh_now().await, None);
    }

    #[test]
    fn pause_closes_the_gate_and_resume_opens_it() {
        let control = JobControl::default();
        let opened = control.opened();
        control.pause();
        assert!(!*opened.borrow());
        control.resume();
        assert!(*opened.borrow());
    }
}
