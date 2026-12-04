//! The local text embedder: all-MiniLM-L6-v2 (384 numbers per text) through ONNX Runtime.
//!
//! Measured against the Python sentence-transformers model on 1,000 real headlines: per-text cosine
//! 1.00000, top-10 neighbour overlap 1.000, top-1 agreement 1.000, and 383 against 423 texts per
//! second on the same CPU. Loading takes a few seconds (plus a one-time model download), so it
//! happens in the background and the embedder reports "still loading" until it is ready. A failed
//! load (offline first boot, interrupted download) is retried with a growing wait. Builds without
//! the `local-embeddings` feature report that the model is not part of the build.

use std::path::PathBuf;
use std::sync::{Arc, RwLock};
#[cfg(any(feature = "local-embeddings", test))]
use std::time::Duration;

use thesis_search::vector::{Embedder, VectorError, VectorFuture};

/// Length of every vector all-MiniLM-L6-v2 returns.
pub(crate) const DIMENSION: usize = 384;
/// Name stored with every embedding, so a model change re-embeds the archive.
pub(crate) const MODEL_NAME: &str = "all-MiniLM-L6-v2";

/// Where model files and other durable state live: `SCOOP_DATA_DIR`, else
/// `~/.local/share/scoop`. Never the temp directory, which is wiped.
pub(crate) fn data_dir() -> PathBuf {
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
    Failed(String),
}

/// An [`Embedder`] whose model loads in the background.
#[derive(Clone)]
pub(crate) struct LocalEmbedder {
    state: Arc<RwLock<State>>,
}

impl LocalEmbedder {
    /// Start loading the model; model files are cached under `cache_dir`.
    #[cfg(feature = "local-embeddings")]
    pub(crate) fn start(cache_dir: PathBuf) -> Self {
        let embedder = Self {
            state: Arc::new(RwLock::new(State::Loading)),
        };
        let state = Arc::clone(&embedder.state);
        let set = move |next: State| {
            *state
                .write()
                .unwrap_or_else(|poisoned| poisoned.into_inner()) = next;
        };
        tokio::spawn(async move {
            let load = || {
                let cache_dir = cache_dir.clone();
                async move {
                    tokio::task::spawn_blocking(move || {
                        fastembed::TextEmbedding::try_new(
                            fastembed::TextInitOptions::new(
                                fastembed::EmbeddingModel::AllMiniLML6V2,
                            )
                            .with_cache_dir(cache_dir)
                            .with_show_download_progress(false),
                        )
                        .map_err(|error| error.to_string())
                    })
                    .await
                    .map_err(|error| error.to_string())?
                }
            };
            let report = |reason: String, wait: Duration| {
                tracing::warn!(%reason, retry_in_seconds = wait.as_secs(), "embedding model did not load");
                set(State::Failed(format!(
                    "the embedding model did not load: {reason}; retrying in {} s",
                    wait.as_secs()
                )));
            };
            let engine = retry_until_loaded(load, report, LOAD_RETRY_INITIAL, LOAD_RETRY_MAX).await;
            set(State::Ready(Arc::new(std::sync::Mutex::new(engine))));
        });
        embedder
    }

    /// Without the feature there is no model to load.
    #[cfg(not(feature = "local-embeddings"))]
    pub(crate) fn start(_cache_dir: PathBuf) -> Self {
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
            State::Ready(_) => None,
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
            let engine = match &*self
                .state
                .read()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
            {
                State::Ready(engine) => Arc::clone(engine),
                State::Loading => {
                    return Err(VectorError::Unavailable(
                        "the embedding model is still loading".to_owned(),
                    ))
                }
                State::Failed(reason) => return Err(VectorError::Unavailable(reason.clone())),
            };
            let texts = texts.to_vec();
            tokio::task::spawn_blocking(move || {
                let mut engine = engine
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                engine
                    .embed(texts, Some(BATCH_SIZE))
                    .map_err(|error| VectorError::Backend(error.to_string()))
            })
            .await
            .map_err(|error| VectorError::Backend(error.to_string()))?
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

        let embedder = LocalEmbedder::start(PathBuf::from("unused"));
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
        let embedder = LocalEmbedder::start(cache);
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
