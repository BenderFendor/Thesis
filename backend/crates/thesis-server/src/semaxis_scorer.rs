//! Scores articles on the institutional-to-populist axis from their stored embeddings.

use std::collections::HashMap;
use std::sync::Arc;

use thesis_api::blindspots::{SemAxisFuture, SemAxisScorer};
use thesis_db::Database;
use thesis_search::semaxis::{axis_score, build_axis, INSTITUTIONAL_WORDS, POPULIST_WORDS};
use thesis_search::vector::Embedder;
use tokio::sync::OnceCell;

use crate::embedder::{LocalEmbedder, MODEL_NAME};

struct Inner {
    database: Database,
    embedder: LocalEmbedder,
    axis: OnceCell<Vec<f32>>,
}

/// Cheap to clone; clones share the cached axis.
#[derive(Clone)]
pub(crate) struct StoredEmbeddingScorer {
    inner: Arc<Inner>,
}

impl StoredEmbeddingScorer {
    pub(crate) fn new(database: Database, embedder: LocalEmbedder) -> Self {
        Self {
            inner: Arc::new(Inner {
                database,
                embedder,
                axis: OnceCell::new(),
            }),
        }
    }
}

impl Inner {
    /// The axis, built once from the two word lists and kept for the life of the process.
    async fn axis(&self) -> Result<&Vec<f32>, String> {
        self.axis
            .get_or_try_init(|| async {
                let words = |list: &[&str]| -> Vec<String> {
                    list.iter().map(|word| (*word).to_owned()).collect()
                };
                let institutional = self
                    .embedder
                    .embed(&words(&INSTITUTIONAL_WORDS))
                    .await
                    .map_err(|error| error.to_string())?;
                let populist = self
                    .embedder
                    .embed(&words(&POPULIST_WORDS))
                    .await
                    .map_err(|error| error.to_string())?;
                build_axis(&institutional, &populist)
                    .ok_or_else(|| "the SemAxis word lists produced no axis".to_owned())
            })
            .await
    }
}

impl SemAxisScorer for StoredEmbeddingScorer {
    fn scores(&self, article_ids: Vec<i64>) -> SemAxisFuture {
        let inner = Arc::clone(&self.inner);
        Box::pin(async move {
            let axis = inner.axis().await?;
            let ids: Vec<i32> = article_ids
                .iter()
                .filter_map(|id| i32::try_from(*id).ok())
                .collect();
            let rows = inner
                .database
                .embeddings_by_ids(MODEL_NAME, &ids)
                .await
                .map_err(|error| error.to_string())?;
            let scores: HashMap<i64, f32> = rows
                .into_iter()
                .filter_map(|(id, vector)| Some((i64::from(id), axis_score(&vector, axis)?)))
                .collect();
            Ok(scores)
        })
    }

    fn unavailable_reason(&self) -> Option<String> {
        self.inner.embedder.unavailable_reason()
    }
}
