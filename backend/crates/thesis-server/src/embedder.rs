//! The local text embedder: all-MiniLM-L6-v2 (384 numbers per text) through ONNX Runtime.
//!
//! Measured against the Python sentence-transformers model on 1,000 real headlines: per-text cosine
//! 1.00000, top-10 neighbour overlap 1.000, top-1 agreement 1.000, and 383 against 423 texts per
//! second on the same CPU. Loading takes a few seconds (plus a one-time model download), so it
//! happens in the background and the embedder reports "still loading" until it is ready. A failed
//! load (offline first boot, interrupted download) is retried with a growing wait. The phone
//! profile releases the model (about 90 MB) after a quiet spell and loads it again on next use.
//! Builds without the `local-embeddings` feature report that the model is not part of the build.

use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use thesis_search::vector::{Embedder, VectorError, VectorFuture};

/// Length of every vector all-MiniLM-L6-v2 returns.
pub(crate) const DIMENSION: usize = 384;
/// Name stored with every embedding, so a model change re-embeds the archive.
pub(crate) const MODEL_NAME: &str = "all-MiniLM-L6-v2";

/// Where model files and other durable state live: `SCOOP_DATA_DIR`, else
/// `~/.local/share/scoop`. Never the temp directory, which is wiped.
pub fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("SCOOP_DATA_DIR").filter(|dir| !dir.is_empty()) {
        return PathBuf::from(dir);
    }
    let home = std::env::var_os("HOME").map_or_else(|| PathBuf::from("."), PathBuf::from);
    home.join(".local/share/scoop")
}

/// Wait after the first failed model load; each later failure doubles it up to the maximum.
#[cfg(feature = "local-embeddings")]
const LOAD_RETRY_INITIAL: Duration = Duration::from_secs(30);
#[cfg(feature = "local-embeddings")]
const LOAD_RETRY_MAX: Duration = Duration::from_secs(30 * 60);

/// Run `attempt` until it succeeds. After each failure, `failed` receives the reason and the
/// wait before the next attempt.
#[cfg(any(feature = "local-embeddings", test))]
async fn retry_until_loaded<T, Fut>(
    mut attempt: impl FnMut() -> Fut,
    mut failed: impl FnMut(String, Duration),
    initial: Duration,
    max: Duration,
) -> T
where
    Fut: std::future::Future<Output = Result<T, String>>,
{
    let mut wait = initial;
    loop {
        match attempt().await {
            Ok(value) => return value,
            Err(reason) => {
                failed(reason, wait);
                tokio::time::sleep(wait).await;
                wait = (wait * 2).min(max);
            }
        }
    }
}

enum State {
    #[cfg(feature = "local-embeddings")]
    Loading,
    #[cfg(feature = "local-embeddings")]
    Ready(Arc<std::sync::Mutex<fastembed::TextEmbedding>>),
    /// Loaded before and released after a quiet spell; the next use loads it again.
    #[cfg(feature = "local-embeddings")]
    Idle,
    Failed(String),
}

/// What reloading a released model needs.
#[cfg(feature = "local-embeddings")]
struct Reload {
    cache_dir: PathBuf,
    last_used: std::sync::Mutex<std::time::Instant>,
    /// One reload at a time; the release also takes it, so it never races a reload.
    loading: tokio::sync::Mutex<()>,
}

#[cfg(feature = "local-embeddings")]
type Engine = Arc<std::sync::Mutex<fastembed::TextEmbedding>>;

#[cfg(feature = "local-embeddings")]
async fn load_model(cache_dir: PathBuf) -> Result<fastembed::TextEmbedding, String> {
    tokio::task::spawn_blocking(move || {
        fastembed::TextEmbedding::try_new(
            fastembed::TextInitOptions::new(fastembed::EmbeddingModel::AllMiniLML6V2)
                .with_cache_dir(cache_dir)
                .with_show_download_progress(false),
        )
        .map_err(|error| error.to_string())
    })
    .await
    .map_err(|error| error.to_string())?
}

/// An [`Embedder`] whose model loads in the background.
#[derive(Clone)]
pub(crate) struct LocalEmbedder {
    state: Arc<RwLock<State>>,
    #[cfg(feature = "local-embeddings")]
    reload: Arc<Reload>,
}

impl LocalEmbedder {
    /// Start loading the model; model files are cached under `cache_dir`. With
    /// `unload_after`, the model (about 90 MB of memory) is released once unused for that long
    /// and loaded again, in about a second, by the next embedding or search.
    #[cfg(feature = "local-embeddings")]
    pub(crate) fn start(cache_dir: PathBuf, unload_after: Option<Duration>) -> Self {
        let embedder = Self {
            state: Arc::new(RwLock::new(State::Loading)),
            reload: Arc::new(Reload {
                cache_dir: cache_dir.clone(),
                last_used: std::sync::Mutex::new(std::time::Instant::now()),
                loading: tokio::sync::Mutex::new(()),
            }),
        };
        let background = embedder.clone();
        tokio::spawn(async move {
            let load = || load_model(cache_dir.clone());
            let report = |reason: String, wait: Duration| {
                tracing::warn!(%reason, retry_in_seconds = wait.as_secs(), "embedding model did not load");
                background.set(State::Failed(format!(
                    "the embedding model did not load: {reason}; retrying in {} s",
                    wait.as_secs()
                )));
            };
            let engine = retry_until_loaded(load, report, LOAD_RETRY_INITIAL, LOAD_RETRY_MAX).await;
            background.set(State::Ready(Arc::new(std::sync::Mutex::new(engine))));
            if let Some(unload_after) = unload_after {
                background.release_when_idle(unload_after).await;
            }
        });
        embedder
    }

    #[cfg(feature = "local-embeddings")]
    fn set(&self, next: State) {
        *self
            .state
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = next;
    }

    #[cfg(feature = "local-embeddings")]
    fn touch(&self) {
        *self
            .reload
            .last_used
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = std::time::Instant::now();
    }

    /// Release the loaded model each time it has gone `unload_after` without use.
    #[cfg(feature = "local-embeddings")]
    async fn release_when_idle(&self, unload_after: Duration) {
        loop {
            tokio::time::sleep((unload_after / 2).max(Duration::from_secs(1))).await;
            let quiet = self
                .reload
                .last_used
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .elapsed();
            if quiet < unload_after {
                continue;
            }
            let _loading = self.reload.loading.lock().await;
            let mut state = self
                .state
                .write()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if matches!(*state, State::Ready(_)) {
                // A run still embedding keeps its own handle; the model is freed when it ends.
                *state = State::Idle;
                tracing::debug!(idle_seconds = quiet.as_secs(), "embedding model released");
            }
        }
    }

    /// The loaded model, `None` when released, or why it cannot be used.
    #[cfg(feature = "local-embeddings")]
    fn current(&self) -> Result<Option<Engine>, VectorError> {
        match &*self
            .state
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
        {
            State::Ready(engine) => Ok(Some(Arc::clone(engine))),
            State::Idle => Ok(None),
            State::Loading => Err(VectorError::Unavailable(
                "the embedding model is still loading".to_owned(),
            )),
            State::Failed(reason) => Err(VectorError::Unavailable(reason.clone())),
        }
    }

    /// The loaded model, loading it again if it was released.
    #[cfg(feature = "local-embeddings")]
    async fn engine(&self) -> Result<Engine, VectorError> {
        self.touch();
        if let Some(engine) = self.current()? {
            return Ok(engine);
        }
        let _loading = self.reload.loading.lock().await;
        if let Some(engine) = self.current()? {
            return Ok(engine);
        }
        let engine = Arc::new(std::sync::Mutex::new(
            load_model(self.reload.cache_dir.clone())
                .await
                .map_err(VectorError::Backend)?,
        ));
        self.set(State::Ready(Arc::clone(&engine)));
        tracing::debug!("embedding model loaded again");
        Ok(engine)
    }

    /// Without the feature there is no model to load.
    #[cfg(not(feature = "local-embeddings"))]
    pub(crate) fn start(_cache_dir: PathBuf, _unload_after: Option<Duration>) -> Self {
        Self {
            state: Arc::new(RwLock::new(State::Failed(
                "this build has no local embedding model (build with --features local-embeddings)"
                    .to_owned(),
            ))),
        }
    }

    /// An embedder that never loads, for tests that need the handle but not the model.
    #[cfg(test)]
    pub(crate) fn unavailable(reason: &str) -> Self {
        Self {
            state: Arc::new(RwLock::new(State::Failed(reason.to_owned()))),
            #[cfg(feature = "local-embeddings")]
            reload: Arc::new(Reload {
                cache_dir: PathBuf::new(),
                last_used: std::sync::Mutex::new(std::time::Instant::now()),
                loading: tokio::sync::Mutex::new(()),
            }),
        }
    }

    /// Why embedding cannot run right now, or `None` when the model is loaded.
    pub(crate) fn unavailable_reason(&self) -> Option<String> {
        match &*self
            .state
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
        {
            #[cfg(feature = "local-embeddings")]
            State::Loading => Some("the embedding model is still loading".to_owned()),
            State::Failed(reason) => Some(reason.clone()),
            #[cfg(feature = "local-embeddings")]
            State::Ready(_) | State::Idle => None,
        }
    }

    /// Whether the model is loaded and embedding can run.
    #[cfg(test)]
    pub(crate) fn is_ready(&self) -> bool {
        self.unavailable_reason().is_none()
    }
}

impl Embedder for LocalEmbedder {
    fn dimension(&self) -> usize {
        DIMENSION
    }

    #[cfg(feature = "local-embeddings")]
    fn embed<'a>(&'a self, texts: &'a [String]) -> VectorFuture<'a, Vec<Vec<f32>>> {
        /// Texts embedded per model call.
        const BATCH_SIZE: usize = 64;
        Box::pin(async move {
            let engine = self.engine().await?;
            let texts = texts.to_vec();
            let vectors = tokio::task::spawn_blocking(move || {
                let mut engine = engine
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                engine
                    .embed(texts, Some(BATCH_SIZE))
                    .map_err(|error| VectorError::Backend(error.to_string()))
            })
            .await
            .map_err(|error| VectorError::Backend(error.to_string()))?;
            self.touch();
            vectors
        })
    }

    #[cfg(not(feature = "local-embeddings"))]
    fn embed<'a>(&'a self, _texts: &'a [String]) -> VectorFuture<'a, Vec<Vec<f32>>> {
        let reason = self
            .unavailable_reason()
            .unwrap_or_else(|| "no embedding model".to_owned());
        Box::pin(async move { Err(VectorError::Unavailable(reason)) })
    }
}

#[cfg(test)]
mod tests {
    use thesis_search::vector::Embedder;

    use super::{retry_until_loaded, LocalEmbedder, DIMENSION};

    #[tokio::test]
    async fn a_failed_load_is_retried_with_a_doubling_capped_wait() {
        use std::time::Duration;

        let mut attempts = 0;
        let mut waits = Vec::new();
        let loaded = retry_until_loaded(
            || {
                attempts += 1;
                let result = if attempts < 4 {
                    Err(format!("offline {attempts}"))
                } else {
                    Ok("engine")
                };
                async move { result }
            },
            |reason, wait| waits.push((reason, wait)),
            Duration::from_millis(1),
            Duration::from_millis(3),
        )
        .await;
        assert_eq!(loaded, "engine");
        assert_eq!(attempts, 4);
        let millis = |ms| Duration::from_millis(ms);
        assert_eq!(
            waits,
            [
                ("offline 1".to_owned(), millis(1)),
                ("offline 2".to_owned(), millis(2)),
                ("offline 3".to_owned(), millis(3)),
            ]
        );
    }

    #[cfg(not(feature = "local-embeddings"))]
    #[tokio::test]
    async fn a_build_without_the_model_says_so_instead_of_failing_obscurely() {
        use std::path::PathBuf;

        use thesis_search::vector::VectorError;

        let embedder = LocalEmbedder::start(PathBuf::from("unused"), None);
        assert!(!embedder.is_ready());
        assert_eq!(embedder.dimension(), DIMENSION);
        let Err(VectorError::Unavailable(reason)) = embedder.embed(&["text".to_owned()]).await
        else {
            panic!("expected an unavailable error");
        };
        assert!(reason.contains("local-embeddings"), "{reason}");
    }

    /// Downloads the model on first run; use
    /// `cargo test -p thesis-server --features local-embeddings -- --ignored embeds`.
    #[cfg(feature = "local-embeddings")]
    #[tokio::test]
    #[ignore = "downloads the model on first run"]
    async fn embeds_related_headlines_closer_than_unrelated_ones() {
        let cache = super::data_dir().join("models");
        let embedder = LocalEmbedder::start(cache, None);
        for _ in 0..600 {
            if embedder.is_ready() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        assert!(embedder.is_ready(), "the model should load within a minute");
        let texts = [
            "Man City appeal Premier League financial ruling".to_owned(),
            "Manchester City challenge the league's finance decision".to_owned(),
            "Heavy rain floods villages across southern India".to_owned(),
        ];
        let vectors = embedder.embed(&texts).await.expect("embed");
        assert_eq!(vectors.len(), 3);
        assert!(vectors.iter().all(|vector| vector.len() == DIMENSION));
        let cosine = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f32>();
        assert!(cosine(&vectors[0], &vectors[1]) > cosine(&vectors[0], &vectors[2]) + 0.2);
    }
}
