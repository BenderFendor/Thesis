use std::cmp::{Ordering, Reverse};
use std::collections::{BinaryHeap, HashMap};
use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::RwLock;

use rayon::prelude::*;

/// A boxed future returned by embedders and vector indexes, so each can be backed by a network
/// service or by memory behind the same trait object.
pub type VectorFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, VectorError>> + Send + 'a>>;

/// Why an embedding or index operation could not complete.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VectorError {
    /// The capability is not configured or reachable. The text says why, so callers can show an
    /// honest "unavailable" state instead of an error or a made-up result.
    Unavailable(String),
    /// A vector had the wrong length for this index or model.
    DimensionMismatch {
        /// Length the index or model works with.
        expected: usize,
        /// Length that was supplied.
        actual: usize,
    },
    /// A vector was all zeros or held a non-finite number, so it has no direction to compare.
    InvalidVector,
    /// The backing service failed.
    Backend(String),
}

impl fmt::Display for VectorError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable(reason) => write!(formatter, "unavailable: {reason}"),
            Self::DimensionMismatch { expected, actual } => {
                write!(
                    formatter,
                    "expected a vector of {expected} numbers, got {actual}"
                )
            }
            Self::InvalidVector => formatter.write_str("vector is all zeros or not finite"),
            Self::Backend(detail) => write!(formatter, "vector backend failed: {detail}"),
        }
    }
}

impl std::error::Error for VectorError {}

/// Turns text into fixed-length vectors.
pub trait Embedder: Send + Sync {
    /// Length of every vector this embedder returns.
    fn dimension(&self) -> usize;
    /// One vector per input text, in order.
    fn embed<'a>(&'a self, texts: &'a [String]) -> VectorFuture<'a, Vec<Vec<f32>>>;
}

/// The embedder used when none is configured: every call reports why.
#[derive(Clone, Debug)]
pub struct UnavailableEmbedder {
    reason: String,
    dimension: usize,
}

impl UnavailableEmbedder {
    /// An embedder that fails with `reason`; `dimension` is the length the index expects.
    pub fn new(reason: impl Into<String>, dimension: usize) -> Self {
        Self {
            reason: reason.into(),
            dimension,
        }
    }
}

impl Embedder for UnavailableEmbedder {
    fn dimension(&self) -> usize {
        self.dimension
    }

    fn embed<'a>(&'a self, _texts: &'a [String]) -> VectorFuture<'a, Vec<Vec<f32>>> {
        let reason = self.reason.clone();
        Box::pin(async move { Err(VectorError::Unavailable(reason)) })
    }
}

/// One vector to store, keyed by article id.
#[derive(Clone, Debug, PartialEq)]
pub struct VectorItem {
    /// Article id.
    pub id: i64,
    /// The embedding; it is normalized on the way in.
    pub vector: Vec<f32>,
    /// Lowercase category used to narrow a search, if any.
    pub category: Option<String>,
}

/// A nearest-neighbour result.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    /// Article id.
    pub id: i64,
    /// Cosine similarity, from -1 to 1; higher is closer.
    pub score: f32,
}

/// Nearest-neighbour storage for article embeddings.
pub trait VectorIndex: Send + Sync {
    /// Length of every stored vector.
    fn dimension(&self) -> usize;
    /// Insert or replace items by id.
    fn upsert<'a>(&'a self, items: Vec<VectorItem>) -> VectorFuture<'a, ()>;
    /// Remove ids; returns how many were present.
    fn delete<'a>(&'a self, ids: &'a [i64]) -> VectorFuture<'a, usize>;
    /// The `k` most similar items, best first, optionally limited to one category.
    fn nearest<'a>(
        &'a self,
        query: &'a [f32],
        k: usize,
        category: Option<&'a str>,
    ) -> VectorFuture<'a, Vec<Hit>>;
    /// Number of stored vectors.
    fn count<'a>(&'a self) -> VectorFuture<'a, usize>;
}

/// Scale `vector` to unit length. Fails for empty, all-zero or non-finite input.
fn normalized(vector: &[f32]) -> Result<Vec<f32>, VectorError> {
    let norm = vector.iter().map(|value| value * value).sum::<f32>().sqrt();
    if vector.is_empty() || !norm.is_finite() || norm == 0.0 {
        return Err(VectorError::InvalidVector);
    }
    Ok(vector.iter().map(|value| value / norm).collect())
}

/// Heap entry ordered by score, so the worst of the kept hits sits on top of a min-heap.
#[derive(PartialEq)]
struct Ranked(f32, usize);

impl Eq for Ranked {}

impl PartialOrd for Ranked {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Ranked {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.total_cmp(&other.0).then(other.1.cmp(&self.1))
    }
}

#[derive(Default)]
struct Store {
    ids: Vec<i64>,
    categories: Vec<u32>,
    data: Vec<f32>,
    slot: HashMap<i64, usize>,
    category_ids: HashMap<String, u32>,
}

/// Category id 0 means "no category".
const NO_CATEGORY: u32 = 0;
/// Rows scanned per parallel task.
const SCAN_CHUNK: usize = 4096;

impl Store {
    fn category_id(&mut self, category: Option<&str>) -> u32 {
        let Some(name) = category else {
            return NO_CATEGORY;
        };
        let next = u32::try_from(self.category_ids.len() + 1).unwrap_or(u32::MAX);
        *self.category_ids.entry(name.to_owned()).or_insert(next)
    }
}

/// Exact nearest-neighbour search over every stored vector, in memory.
///
/// Vectors are stored unit-length, so similarity is a dot product. A query scans all rows in
/// parallel and keeps the best `k`. Memory is `4 * dimension` bytes per vector plus a little
/// bookkeeping (about 240 MB for 156,000 vectors of 384 numbers).
pub struct FlatIndex {
    dimension: usize,
    store: RwLock<Store>,
}

impl FlatIndex {
    /// An empty index for vectors of `dimension` numbers.
    pub fn new(dimension: usize) -> Self {
        Self {
            dimension,
            store: RwLock::new(Store::default()),
        }
    }

    fn check(&self, vector: &[f32]) -> Result<(), VectorError> {
        if vector.len() == self.dimension {
            Ok(())
        } else {
            Err(VectorError::DimensionMismatch {
                expected: self.dimension,
                actual: vector.len(),
            })
        }
    }

    fn upsert_now(&self, items: Vec<VectorItem>) -> Result<(), VectorError> {
        let mut prepared = Vec::with_capacity(items.len());
        for item in items {
            self.check(&item.vector)?;
            prepared.push((item.id, normalized(&item.vector)?, item.category));
        }
        let mut store = self
            .store
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        for (id, vector, category) in prepared {
            let category = store.category_id(category.as_deref());
            if let Some(&row) = store.slot.get(&id) {
                let start = row * self.dimension;
                store.data[start..start + self.dimension].copy_from_slice(&vector);
                store.categories[row] = category;
            } else {
                let row = store.ids.len();
                store.ids.push(id);
                store.categories.push(category);
                store.data.extend_from_slice(&vector);
                store.slot.insert(id, row);
            }
        }
        Ok(())
    }

    fn delete_now(&self, ids: &[i64]) -> usize {
        let mut store = self
            .store
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut removed = 0;
        for id in ids {
            let Some(row) = store.slot.remove(id) else {
                continue;
            };
            removed += 1;
            let last = store.ids.len() - 1;
            if row != last {
                let (head, tail) = store.data.split_at_mut(last * self.dimension);
                head[row * self.dimension..(row + 1) * self.dimension]
                    .copy_from_slice(&tail[..self.dimension]);
                let moved = store.ids[last];
                store.ids[row] = moved;
                store.categories[row] = store.categories[last];
                store.slot.insert(moved, row);
            }
            store.ids.pop();
            store.categories.pop();
            let new_len = store.ids.len() * self.dimension;
            store.data.truncate(new_len);
        }
        removed
    }

    fn nearest_now(
        &self,
        query: &[f32],
        k: usize,
        category: Option<&str>,
    ) -> Result<Vec<Hit>, VectorError> {
        self.check(query)?;
        let query = normalized(query)?;
        let store = self
            .store
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let wanted = match category {
            None => None,
            Some(name) => match store.category_ids.get(name) {
                Some(id) => Some(*id),
                None => return Ok(Vec::new()),
            },
        };
        if k == 0 || store.ids.is_empty() {
            return Ok(Vec::new());
        }
        let dimension = self.dimension;
        let rows = store.ids.len();
        let chunk_starts: Vec<usize> = (0..rows).step_by(SCAN_CHUNK).collect();
        let partial: Vec<Vec<(f32, usize)>> = chunk_starts
            .par_iter()
            .map(|&start| {
                let end = (start + SCAN_CHUNK).min(rows);
                let mut heap: BinaryHeap<Reverse<Ranked>> = BinaryHeap::with_capacity(k + 1);
                for row in start..end {
                    if wanted.is_some_and(|id| store.categories[row] != id) {
                        continue;
                    }
                    let vector = &store.data[row * dimension..(row + 1) * dimension];
                    let score: f32 = vector.iter().zip(&query).map(|(a, b)| a * b).sum();
                    heap.push(Reverse(Ranked(score, row)));
                    if heap.len() > k {
                        heap.pop();
                    }
                }
                heap.into_iter()
                    .map(|Reverse(Ranked(score, row))| (score, row))
                    .collect()
            })
            .collect();
        let mut merged: Vec<(f32, usize)> = partial.into_iter().flatten().collect();
        merged.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        merged.truncate(k);
        Ok(merged
            .into_iter()
            .map(|(score, row)| Hit {
                id: store.ids[row],
                score,
            })
            .collect())
    }
}

impl VectorIndex for FlatIndex {
    fn dimension(&self) -> usize {
        self.dimension
    }

    fn upsert<'a>(&'a self, items: Vec<VectorItem>) -> VectorFuture<'a, ()> {
        Box::pin(async move { self.upsert_now(items) })
    }

    fn delete<'a>(&'a self, ids: &'a [i64]) -> VectorFuture<'a, usize> {
        Box::pin(async move { Ok(self.delete_now(ids)) })
    }

    fn nearest<'a>(
        &'a self,
        query: &'a [f32],
        k: usize,
        category: Option<&'a str>,
    ) -> VectorFuture<'a, Vec<Hit>> {
        Box::pin(async move { self.nearest_now(query, k, category) })
    }

    fn count<'a>(&'a self) -> VectorFuture<'a, usize> {
        Box::pin(async move {
            let store = self
                .store
                .read()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            Ok(store.ids.len())
        })
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::{Embedder, FlatIndex, UnavailableEmbedder, VectorError, VectorIndex, VectorItem};

    fn item(id: i64, vector: &[f32], category: Option<&str>) -> VectorItem {
        VectorItem {
            id,
            vector: vector.to_vec(),
            category: category.map(str::to_owned),
        }
    }

    async fn ids(index: &FlatIndex, query: &[f32], k: usize, category: Option<&str>) -> Vec<i64> {
        index
            .nearest(query, k, category)
            .await
            .expect("search")
            .into_iter()
            .map(|hit| hit.id)
            .collect()
    }

    #[tokio::test]
    async fn nearest_orders_by_cosine_similarity_regardless_of_length() {
        let index = FlatIndex::new(3);
        index
            .upsert(vec![
                item(1, &[1.0, 0.0, 0.0], None),
                item(2, &[10.0, 1.0, 0.0], None),
                item(3, &[0.0, 5.0, 0.0], None),
                item(4, &[-1.0, 0.0, 0.0], None),
            ])
            .await
            .expect("upsert");
        assert_eq!(ids(&index, &[3.0, 0.0, 0.0], 4, None).await, [1, 2, 3, 4]);
        let hits = index
            .nearest(&[1.0, 0.0, 0.0], 2, None)
            .await
            .expect("search");
        assert!((hits[0].score - 1.0).abs() < 1e-6);
        assert_eq!(index.count().await.expect("len"), 4);
    }

    #[tokio::test]
    async fn category_filter_replace_and_delete_keep_rows_consistent() {
        let index = FlatIndex::new(2);
        index
            .upsert(vec![
                item(1, &[1.0, 0.0], Some("world")),
                item(2, &[0.9, 0.1], Some("sport")),
                item(3, &[0.0, 1.0], Some("world")),
            ])
            .await
            .expect("upsert");
        assert_eq!(ids(&index, &[1.0, 0.0], 5, Some("world")).await, [1, 3]);
        assert!(ids(&index, &[1.0, 0.0], 5, Some("unknown"))
            .await
            .is_empty());

        index
            .upsert(vec![item(1, &[0.0, 1.0], Some("sport"))])
            .await
            .expect("replace");
        assert_eq!(
            index.count().await.expect("len"),
            3,
            "replacing keeps one row per id"
        );
        assert_eq!(ids(&index, &[1.0, 0.0], 5, Some("sport")).await, [2, 1]);

        assert_eq!(index.delete(&[2, 99]).await.expect("delete"), 1);
        assert_eq!(ids(&index, &[1.0, 0.0], 5, None).await, vec![1, 3]);
        assert_eq!(index.count().await.expect("len"), 2);
    }

    #[tokio::test]
    async fn bad_vectors_are_rejected_not_stored() {
        let index = FlatIndex::new(2);
        assert_eq!(
            index.upsert(vec![item(1, &[1.0, 0.0, 0.0], None)]).await,
            Err(VectorError::DimensionMismatch {
                expected: 2,
                actual: 3
            })
        );
        assert_eq!(
            index.upsert(vec![item(1, &[0.0, 0.0], None)]).await,
            Err(VectorError::InvalidVector)
        );
        assert_eq!(
            index.upsert(vec![item(1, &[f32::NAN, 1.0], None)]).await,
            Err(VectorError::InvalidVector)
        );
        assert_eq!(index.count().await.expect("len"), 0);
        assert!(index
            .nearest(&[1.0, 0.0], 3, None)
            .await
            .expect("empty")
            .is_empty());
    }

    #[tokio::test]
    async fn an_unconfigured_embedder_says_why() {
        let embedder = UnavailableEmbedder::new("no embedding service is configured", 384);
        assert_eq!(embedder.dimension(), 384);
        let error = embedder
            .embed(&["text".to_owned()])
            .await
            .expect_err("unavailable");
        assert_eq!(
            error,
            VectorError::Unavailable("no embedding service is configured".to_owned())
        );
    }

    /// Archive-scale measurement; run with
    /// `cargo test -p thesis-search --release -- --ignored --nocapture measure_flat_index`.
    #[tokio::test]
    #[ignore = "measurement, not a correctness check"]
    async fn measure_flat_index_at_archive_scale() {
        const ROWS: usize = 156_000;
        const DIMENSION: usize = 384;
        let mut state = 0x9E37_79B9_7F4A_7C15_u64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 40) as f32 / (1u64 << 24) as f32 - 0.5
        };
        let index = FlatIndex::new(DIMENSION);
        let started = Instant::now();
        for batch in 0..(ROWS / 1000) {
            let items = (0..1000)
                .map(|n| VectorItem {
                    id: (batch * 1000 + n) as i64,
                    vector: (0..DIMENSION).map(|_| next()).collect(),
                    category: Some(["world", "business", "sport", "tech"][n % 4].to_owned()),
                })
                .collect();
            index.upsert(items).await.expect("upsert");
        }
        println!("built {ROWS} x {DIMENSION} in {:?}", started.elapsed());
        let queries: Vec<Vec<f32>> = (0..50)
            .map(|_| (0..DIMENSION).map(|_| next()).collect())
            .collect();
        let started = Instant::now();
        for query in &queries {
            index.nearest(query, 10, None).await.expect("search");
        }
        println!("unfiltered query: {:?} each", started.elapsed() / 50);
        let started = Instant::now();
        for query in &queries {
            index
                .nearest(query, 10, Some("world"))
                .await
                .expect("search");
        }
        println!("category-filtered query: {:?} each", started.elapsed() / 50);
        println!("vector memory: {} MB", ROWS * DIMENSION * 4 / 1_000_000);
    }
}
