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

/// Documents prepared outside the write lock at a time: bounds the memory held by prepared
/// but not yet inserted documents when the whole corpus loads at startup.
const UPSERT_BATCH: usize = 512;

struct Document {
    length: usize,
    /// The document's distinct terms, as ids into `Store::terms`; kept to undo its postings.
    terms: Box<[u32]>,
    category: Option<Box<str>>,
}

/// A document's term counts before its terms have ids.
struct Prepared {
    id: i64,
    length: usize,
    frequencies: Vec<(String, u32)>,
    category: Option<Box<str>>,
}

/// Each distinct term is stored once (`terms`) and referred to by its id everywhere else:
/// per-document term strings were most of the index's memory.
#[derive(Default)]
struct Store {
    documents: BTreeMap<i64, Document>,
    terms: HashMap<Box<str>, u32>,
    /// Postings of each term id: document id to term frequency.
    postings: Vec<HashMap<i64, u32>>,
    total_length: usize,
}

impl Store {
    fn term_id(&mut self, term: String) -> u32 {
        if let Some(id) = self.terms.get(term.as_str()) {
            return *id;
        }
        let id = u32::try_from(self.postings.len()).expect("fewer than 2^32 distinct terms");
        self.terms.insert(term.into_boxed_str(), id);
        self.postings.push(HashMap::new());
        id
    }

    fn insert(&mut self, prepared: Prepared) {
        remove_document(self, prepared.id);
        self.total_length += prepared.length;
        let mut terms = Vec::with_capacity(prepared.frequencies.len());
        for (term, frequency) in prepared.frequencies {
            let term_id = self.term_id(term);
            self.postings[term_id as usize].insert(prepared.id, frequency);
            terms.push(term_id);
        }
        self.documents.insert(
            prepared.id,
            Document {
                length: prepared.length,
                terms: terms.into_boxed_slice(),
                category: prepared.category,
            },
        );
    }
}

fn prepare(document: Bm25Document) -> Prepared {
    let terms = tokenize(&document.text);
    let length = terms.len();
    let mut counts = HashMap::<String, u32>::new();
    for term in terms {
        let count = counts.entry(term).or_insert(0);
        *count = count.saturating_add(1);
    }
    Prepared {
        id: document.id,
        length,
        frequencies: counts.into_iter().collect(),
        category: document
            .category
            .map(|category| category.to_lowercase().into_boxed_str()),
    }
}

fn remove_document(store: &mut Store, id: i64) -> bool {
    let Some(document) = store.documents.remove(&id) else {
        return false;
    };
    store.total_length -= document.length;
    for term_id in document.terms.iter() {
        let postings = &mut store.postings[*term_id as usize];
        postings.remove(&id);
        if postings.is_empty() {
            // The term keeps its id; only the emptied map's storage is released.
            *postings = HashMap::new();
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
        let mut documents = documents.into_iter();
        let mut supplied = 0;
        loop {
            // Tokenize outside the lock so searches are not held up.
            let batch = documents
                .by_ref()
                .take(UPSERT_BATCH)
                .map(prepare)
                .collect::<Vec<_>>();
            if batch.is_empty() {
                return supplied;
            }
            supplied += batch.len();
            let mut store = self
                .store
                .write()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            for prepared in batch {
                store.insert(prepared);
            }
        }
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
            let Some(postings) = store
                .terms
                .get(term.as_str())
                .map(|term_id| &store.postings[*term_id as usize])
            else {
                continue;
            };
            if postings.is_empty() {
                continue;
            }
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

    #[test]
    fn a_term_whose_last_document_left_can_return_and_batches_cover_every_document() {
        let index = Bm25Index::new();
        let corpus = (0..1_300).map(|id| document(id, &format!("common token{id}"), None));
        assert_eq!(index.upsert(corpus), 1_300);
        assert_eq!(index.count(), 1_300);
        assert_eq!(index.search("common", 2_000, None).len(), 1_300);
        assert_eq!(index.search("token1299", 10, None)[0].id, 1_299);

        index.upsert([document(7, "replaced", None)]);
        assert!(index.search("token7", 10, None).is_empty());
        index.upsert([document(8, "token7 again", None)]);
        assert_eq!(
            index
                .search("token7", 10, None)
                .iter()
                .map(|hit| hit.id)
                .collect::<Vec<_>>(),
            [8]
        );
    }
}
