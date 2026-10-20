use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::RwLock;

const K1: f64 = 1.2;
const B: f64 = 0.75;

/// A document to add to the BM25 corpus.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Bm25Document {
    /// Stable article identifier.
    pub id: i64,
    /// Text indexed for lexical search.
    pub text: String,
    /// Optional lowercase category used to narrow searches.
    pub category: Option<String>,
}

/// One article and its BM25 relevance score.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bm25Hit {
    /// Stable article identifier.
    pub id: i64,
    /// BM25 relevance score, with larger values ranking first.
    pub score: f64,
}

#[derive(Default)]
struct Document {
    length: usize,
    frequencies: HashMap<String, u32>,
    category: Option<String>,
}

#[derive(Default)]
struct Store {
    documents: BTreeMap<i64, Document>,
    postings: HashMap<String, HashMap<i64, u32>>,
    total_length: usize,
}
fn prepare(document: Bm25Document) -> (i64, Document) {
    let terms = tokenize(&document.text);
    let length = terms.len();
    let mut frequencies = HashMap::with_capacity(terms.len());
    for term in terms {
        let count = frequencies.entry(term).or_insert(0_u32);
        *count = count.saturating_add(1);
    }
    (
        document.id,
        Document {
            length,
            frequencies,
            category: document.category.map(|category| category.to_lowercase()),
        },
    )
}

fn remove_document(store: &mut Store, id: i64) -> bool {
    let Some(document) = store.documents.remove(&id) else {
        return false;
    };
    store.total_length -= document.length;
    for term in document.frequencies.keys() {
        let remove_term = store.postings.get_mut(term).is_some_and(|postings| {
            postings.remove(&id);
            postings.is_empty()
        });
        if remove_term {
            store.postings.remove(term);
        }
    }
    true
}

/// Lightweight in-memory BM25 index with incremental article updates.
pub struct Bm25Index {
    store: RwLock<Store>,
}

impl Default for Bm25Index {
    fn default() -> Self {
        Self::new()
    }
}

impl Bm25Index {
    /// Create an empty BM25 index.
    pub fn new() -> Self {
        Self {
            store: RwLock::new(Store::default()),
        }
    }

    /// Insert or replace documents, returning the number of supplied documents.
    pub fn upsert(&self, documents: impl IntoIterator<Item = Bm25Document>) -> usize {
        let prepared = documents.into_iter().map(prepare).collect::<Vec<_>>();
        let supplied = prepared.len();
        let mut store = self
            .store
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        for (id, document) in prepared {
            remove_document(&mut store, id);
            store.total_length += document.length;
            for (term, frequency) in &document.frequencies {
                if let Some(postings) = store.postings.get_mut(term) {
                    postings.insert(id, *frequency);
                } else {
                    store
                        .postings
                        .insert(term.clone(), HashMap::from([(id, *frequency)]));
                }
            }
            store.documents.insert(id, document);
        }
        supplied
    }

    /// Remove indexed documents, returning the number that were present.
    pub fn delete(&self, ids: &[i64]) -> usize {
        let mut store = self
            .store
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        ids.iter()
            .filter(|id| remove_document(&mut store, **id))
            .count()
    }

    /// Return the best `limit` lexical matches, optionally restricted to one category.
    pub fn search(&self, query: &str, limit: usize, category: Option<&str>) -> Vec<Bm25Hit> {
        if limit == 0 {
            return Vec::new();
        }
        let query_terms = tokenize(query);
        if query_terms.is_empty() {
            return Vec::new();
        }
        let category = category.map(str::to_lowercase);
        let store = self
            .store
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let document_count = store.documents.len();
        if document_count == 0 {
            return Vec::new();
        }
        let average_length = store.total_length as f64 / document_count as f64;
        let mut scores = HashMap::<i64, f64>::new();
        let mut seen_terms = HashSet::with_capacity(query_terms.len());
        for term in &query_terms {
            if !seen_terms.insert(term.as_str()) {
                continue;
            }
            let Some(postings) = store.postings.get(term) else {
                continue;
            };
            let document_frequency = postings.len() as f64;
            let idf = (1.0
                + (document_count as f64 - document_frequency + 0.5) / (document_frequency + 0.5))
                .ln();
            for (id, frequency) in postings {
                let Some(document) = store.documents.get(id) else {
                    continue;
                };
                if category
                    .as_deref()
                    .is_some_and(|wanted| document.category.as_deref() != Some(wanted))
                {
                    continue;
                }
                let term_frequency = f64::from(*frequency);
                let length_norm = if average_length == 0.0 {
                    1.0
                } else {
                    1.0 - B + B * document.length as f64 / average_length
                };
                let score = idf * term_frequency * (K1 + 1.0) / (term_frequency + K1 * length_norm);
                *scores.entry(*id).or_default() += score;
            }
        }
        let mut hits = scores
            .into_iter()
            .map(|(id, score)| Bm25Hit { id, score })
            .collect::<Vec<_>>();
        hits.sort_by(|left, right| {
            right
                .score
                .total_cmp(&left.score)
                .then_with(|| left.id.cmp(&right.id))
        });
        hits.truncate(limit);
        hits
    }

    /// Return the number of indexed documents.
    pub fn count(&self) -> usize {
        self.store
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .documents
            .len()
    }

    /// Return indexed ids after `after_id` in stable order, bounded by `limit`.
    pub fn ids_page(&self, after_id: i64, limit: usize) -> Vec<i64> {
        if limit == 0 {
            return Vec::new();
        }
        self.store
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .documents
            .range((
                std::ops::Bound::Excluded(after_id),
                std::ops::Bound::Unbounded,
            ))
            .take(limit)
            .map(|(id, _)| *id)
            .collect()
    }
}

fn tokenize(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    for character in text.chars().flat_map(char::to_lowercase) {
        if character.is_alphanumeric() {
            current.push(character);
        } else if !current.is_empty() {
            tokens.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

#[cfg(test)]
mod tests {
    use super::{Bm25Document, Bm25Index};

    fn document(id: i64, text: &str, category: Option<&str>) -> Bm25Document {
        Bm25Document {
            id,
            text: text.to_owned(),
            category: category.map(str::to_owned),
        }
    }

    #[test]
    fn lexical_search_ranks_matching_terms_and_applies_category_filter() {
        let index = Bm25Index::new();
        index.upsert([
            document(1, "Harbor oil spill cleanup", Some("world")),
            document(2, "Harbor council vote", Some("politics")),
            document(3, "Oil cleanup", Some("world")),
        ]);

        let hits = index.search("oil cleanup", 10, None);
        assert_eq!(hits.iter().map(|hit| hit.id).collect::<Vec<_>>(), [3, 1]);
        assert!(hits[0].score > hits[1].score);
        assert_eq!(
            index
                .search("harbor", 10, Some("world"))
                .iter()
                .map(|hit| hit.id)
                .collect::<Vec<_>>(),
            [1]
        );
        assert!(index.search("no-match", 10, None).is_empty());
    }

    #[test]
    fn equal_scores_have_stable_id_order_and_updates_remove_old_terms() {
        let index = Bm25Index::new();
        index.upsert([
            document(9, "café climate", None),
            document(2, "café climate", None),
        ]);
        assert_eq!(
            index
                .search("CAFÉ climate", 10, None)
                .iter()
                .map(|hit| hit.id)
                .collect::<Vec<_>>(),
            [2, 9]
        );

        index.upsert([document(2, "revised headline", None)]);
        assert_eq!(index.search("café", 10, None).len(), 1);
        assert_eq!(index.search("revised", 10, None)[0].id, 2);
        assert_eq!(index.delete(&[9, 99]), 1);
        assert_eq!(index.count(), 1);
    }
}
