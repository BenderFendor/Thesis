# Plan 03: Embeddings, search, clustering, trending, blindspots

Parent: `00-master-plan.md`. Priority: high. Depends on plans 01 and 02.

## 1. Intent

Let a reader find related coverage by meaning, see which stories are trending or breaking, and see
which outlets or regions are not covering a story ("blindspots") through several lenses. All of it
works on one machine with CPU embeddings and degrades honestly when embeddings are missing.

## 2. State

Rust implements trending, breaking, clusters, cluster detail, search suggestions, similarity routes
(related articles, source coverage), semantic search plumbing, and cluster snapshots reads. These
match the Python. Unproven or stubbed: the blindspot routes (503, no provider), semantic search
(`/api/search/semantic`, needs a vector store), and the compute worker that writes cluster snapshots.
The vector store is Chroma over HTTP in Python and an HTTP client in Rust (`chroma.rs`).

Important correction to the common assumption: clustering for trending does not use Chroma. The Python
flag `USE_CHROMA_CLUSTER_QUERY` is false and the live path is lexical clustering over title keywords
(already in Rust). Chroma is needed only for semantic search, similar-article lookups, the
embedding-based blindspot lens, and GDELT matching.

## 3. Embeddings and vector store

Python: model `all-MiniLM-L6-v2` (384 dimensions) served by a separate embedding process on
`http://127.0.0.1:8002`; vectors in Chroma (host `localhost`, port 8001) with cosine distance;
documents added per article with metadata. Chroma data lived under a temporary directory by default,
which caused drift after wipes.

Decision for the owner (section 9): replace Chroma and the Python embedder with Rust-native parts, or
keep them behind traits. Note (2026-10-01): deleting the Python backend does not remove Chroma, because
Chroma runs as its own server process that Rust already talks to over HTTP. At about 156,000 vectors of
384 dimensions (roughly 240 MB as 32-bit floats) an exact in-process or pgvector search is feasible, so
an approximate-neighbour server may be unnecessary. Measure before choosing.

Verified 2026-10-01 against Chroma's documentation: the server can run from a standalone `chroma` CLI
binary (installer script) or the `chromadb/chroma` Docker image, with no Python install needed;
clients talk to it over HTTP, and an official Rust client crate exists; Chroma's default embedding
function runs the MiniLM model client-side, so the server does not compute embeddings. The `fastembed`
Rust crate (ONNX Runtime) lists `all-MiniLM-L6-v2` (384 dimensions), so a Rust embedder for the same
model exists. Data written by an older Python-package Chroma may not be readable by a newer server;
the safe path is to re-index from Postgres, which is the source of truth.

Recommended path (updated): run Chroma from the standalone `chroma` binary (owner decision: no Docker); spike `fastembed` for a
day and compare vectors and neighbours with the Python sidecar on a fixed sample; if it is close and
fast enough, drop Python entirely, else keep a minimal embedding sidecar behind the trait.

Original recommended path:

1. Define two traits in `thesis-search`: `Embedder` (`embed(&[String]) -> Vec<Vec<f32>>`, dimension)
   and `VectorIndex` (`upsert`, `delete`, `nearest(vector, k, filter)`, `count`, `list_ids`).
2. Keep the existing Chroma client and Python embedding sidecar as one implementation so nothing
   breaks.
3. Add a Rust embedder behind the same trait (evaluate an ONNX runtime wrapper such as fastembed and
   the candle framework; measure CPU throughput and memory against the sidecar on this machine, and
   check that nearest-neighbour results agree on a fixed sample of articles). Add a Postgres-backed
   index (pgvector, if the extension can be installed) or an in-process HNSW index persisted to the
   data directory. Choose by measurement: query latency at 156,000 vectors, rebuild time, memory.
4. Remove the sidecar and Chroma only after the Rust implementation passes the retrieval checks.

Rules to keep:

- Embedding text per article is title plus summary (truncate to the model's limit).
- Embeddings are generated in batches by the worker with the rate limit from plan 01. The article row
  records `embedding_generated`. A drift check compares index count with database count and re-embeds
  missing ids newest first.
- Connection failures use exponential backoff (5 s start, doubling, 5 min cap) with log throttling
  (log every fifth failure). A cheap reachability probe (socket connect) runs before heavy calls.
- Never query the vector store at request time for cluster pages; read precomputed snapshots.

## 4. Search

- Semantic search: query embedding, `k` nearest by cosine, returns article plus `similarityScore`. The
  frontend shows results with score at least 0.55, at most 5, alongside the research chat.
- Hybrid search: BM25 over a lightweight in-memory index combined with vector rank by reciprocal rank
  fusion, `score = sum(1 / (60 + rank))` over the two rankings, falling back to vector only when BM25
  has no index. Keep this; it is simple and sound.
- Similar by article id: use the stored embedding; related-articles, search suggestions and
  per-source coverage routes read from it.
- Search suggestions come from nearest cluster labels for the typed prefix.
- Honest state: when the index is empty or unreachable, return an empty result with an
  `unavailable` reason, not a 500.

## 5. Clustering and trending (already in Rust; rules recorded)

Lexical clustering over a window of recent articles:

- Keywords come from the title with a normalization: strip `-/'"` from the ends; `ies` (length over 5)
  becomes `y`; `es` (over 5) is dropped; trailing `s` (over 4) is dropped; `ian` (over 5) is dropped.
  Generic tokens are ignored: about, after, amid, against, along, also, around, been, between, could,
  despite, direct, during, east, first, follow, following, from, home, including, into, latest,
  middle, more, most, much, news, over, part, report, reportedly, return, said, since, some, states,
  than, that, their, them, there, these, they, this, through, today, united, week, weekend, week's,
  west, what, will, with, would.
- Two articles join a cluster when they share at least 2 tokens and either Jaccard is at least 0.18 or
  they share 3 or more tokens. A token is ignored if it appears in more than 250 articles. At most
  3,000 articles are clustered per window. Connected components (union-find) form clusters; the anchor
  is the representative article; minimum cluster size 2.
- Windows: `1d`, `1w`, `1m`. Compute every 300 s after a 30 s start delay; keep the latest 5 snapshots
  per window; write by inserting the new snapshot and pruning old ones in one transaction.
- Label: choose the best title by a score (length band 40 to 100 characters scores highest; credibility
  and recency add; implemented in `title_score`) and generate the label from the scored titles.

Trending score: `window_count * (1 + 0.1 * source_diversity) * recency_bonus * (1 + 0.05 * external_count)`,
where `window_count` is the number of cluster articles inside the window, `source_diversity` is the
count of distinct sources, `recency_bonus` is 1.5 when the representative is under 24 hours old, 1.2
under 72 hours, else 1.0, and `external_count` counts matched GDELT events (plan 02).

Breaking: window 3 hours; baseline is `max(members / 7, 1)`; spike is `window_count / baseline`; a
cluster is breaking at spike 2.0 or more; `is_new` when the representative is under 6 hours old.

Improvements to consider: weight recency continuously rather than three steps; make the window and
thresholds configuration; add a stability test so cluster ids do not churn between snapshots (anchor
choice must be deterministic).

## 6. Blindspot viewer (the reader-facing feature)

Intent: for each multi-outlet story, show whether coverage leans to one side of a chosen lens, and
list stories that one side is missing.

Data: clusters from the latest snapshot; each article carries the outlet's bias label, factual
reporting label, source country, and paywall status.

Lenses and buckets (pole A, shared, pole B):

| Lens | Label | Pole A | Shared | Pole B |
| --- | --- | --- | --- | --- |
| `bias` | Left vs Right | left, left-center, center-left | center | right, right-center, center-right, libertarian |
| `credibility` | Credible vs Uncredible | factual reporting very-high or high | empty, unknown, mixed, mostly-factual, medium | low, very-low |
| `geography` | Global North vs Global South | source country in the Global North set | none | any other source country |
| `institutional_populist` | Institutional vs Populist | embedding axis score high | middle band | embedding axis score low |

Global North set: US, CA, GB, IE, AU, NZ, FR, DE, IT, ES, PT, NL, BE, CH, AT, SE, NO, DK, FI, IS, LU,
JP, KR, SG, TW, HK, IL. A source without a country is excluded from the geography counts.

Eligibility: a cluster needs at least 3 articles and at least 4 sources. Counts are per source (not
per article). Lane classification: with shares `a`, `s`, `b` of total counted sources, the card goes
in the `pole_a` lane when `count_b >= 2`, `count_a <= 1`, and `share_b - share_a >= 0.35`; in the
`pole_b` lane when the mirror holds; otherwise `shared`. Lane score for a pole lane is
`(opposite share - own share) * total`; for shared it is `min(share_a, share_b) * total`. Each lane
shows up to 10 cards and each card up to 8 articles with one preview per source.

Lane copy (labels and descriptions) is product text; keep it in a data file:

- bias: "For the Left" (stories getting little or no coverage from left-leaning sources), "Shared
  Coverage", "For the Right".
- credibility: "For High Credibility", "Shared Coverage", "For Low Credibility".
- geography: "For the Global North", "Shared Coverage", "For the Global South".
- institutional_populist: "For Institutional", "Shared Coverage", "For Populist".

Embedding lens (SemAxis): build an axis as the normalized difference between the mean embedding of
institutional words (institution, official, ministry, regulator, authority, policy, diplomat,
government, cabinet, parliament) and populist words (grassroots, outsider, protest, worker, crowd,
local, movement, insurgent, activist, people). Score each article by the dot product of its normalized
embedding with the axis, average per source within a cluster, then set thresholds at the 30th and 70th
percentiles of all source scores: at or below the low threshold is pole B, at or above the high
threshold is pole A, otherwise shared. Needs at least 4 embedded sources; otherwise the lens reports
"unavailable" with a reason.

Paywall concentration per card: counts of paywalled (`hard_paywall`, `paywalled`, `metered`,
`subscription_required`), free (`free`, `open`, `available`) and unknown articles; share paywalled is
at least 0.6 `high`, at least 0.3 `mixed`, else `low`, `unknown` with no articles; list up to 4 free
sources as "best free sources".

Paywall input (audit F5): read the article's observed `paywall_status` from plan 02 section 6
(markup, extraction write-back, then catalog `paywall_model`). Today nothing writes that field, so
this section has no real input until the plan 02 head metadata job lands. Compute the paywalled share
over articles with a known status only, return the known count with the card, and report `unknown`
when fewer than half of the card's articles have a known status. "Best free sources" lists only
sources whose free status is known.

Filters: by source, source ids, category. Response includes lens list with availability, lanes,
summary counts, and an "initializing" payload when no snapshot exists yet.

## 7. Topic blindspots (older routes)

`/blindspots/topics`, `/blindspots/source/{name}`, `/blindspots/report`, `/blindspots/dashboard`,
`/blindspots/update-stats`: a topic is a blindspot for a source when major clusters lack that source.
Python rules: use clusters of the last week (at least 2 articles, up to 200); expected sources are
those with an analysis timestamp, else sources seen in the last week; a cluster is a blindspot when at
least 4 sources cover it and at least one expected source does not. Severity: high when the cluster has
15 or more articles, 6 or more covering sources and a blind ratio of at least 0.4; medium at 8 or more
articles, 3 or more covering sources and ratio at least 0.25; else low. Source-level severity: 20 or
more articles high, 10 or more medium, else low. Daily coverage stats are stored per source
(`source_coverage_stats`), and a report ranks sources.

Flaw to fix: "all expected sources" treats every outlet as if it should cover every story, so regional
and niche outlets always look blind. Define expected coverers per story by relevance (same category,
same region, or an outlet that covered similar stories before), and say so in the UI. Keep the daily
stats table. Decide whether these routes survive next to the lens viewer (open decision).

## 8. Story lineage

See plan 02 section 10. Cluster detail includes lineage when the user opens the compare view.

## 9. Milestones

1. `Embedder` and `VectorIndex` traits; Chroma and sidecar implementations behind them; honest
   unavailable states.
2. Cluster compute job and snapshot writer in the supervisor (Rust already reads snapshots).
3. Blindspot viewer service in Rust from snapshots plus metadata (no embeddings needed for three
   lenses); SemAxis lens when the embedder is available.
4. [x] Rust `all-MiniLM-L6-v2` embedding and exact in-memory vector index measured against the
   Python model: 1,000-text vector cosine and top-10 neighbour overlap both 1.000; 383 versus 423
   texts/second; production-scale index scan 8.7 ms unfiltered. Measurements and reproduction
   commands are in `docs/Log.md`.
5. Topic blindspot redesign (relevance-based expected coverers) or removal.
5a. Paywall concentration on observed status with known-count denominators (after plan 02
    milestone 6).
6. Global Chroma/Python removal remains gated on FastAPI and legacy caller cutover. Rust news research
   and verification now use the native `SearchIndex`; the Python embedding sidecar and Chroma are not
   dependencies of those Rust providers. Rust Chroma remains for the debug collection-inspection
   endpoint only.

## 10. Capture checklist

- [x] Clustering rules, generic token list, thresholds, windows, snapshots (section 5).
- [x] Trending and breaking formulas (5).
- [x] Blindspot lenses, buckets, lane rules, SemAxis, paywall concentration (6).
- [x] Topic blindspot rules and severity (7).
- [x] Hybrid search constant (4).
- [ ] `title_score` and `generate_cluster_label` exact scoring (already in Rust; add a unit test per band).
- [ ] `bm25_search` parameters (k1, b, tokenization) and index build rules.
- [ ] Source coverage computation in `vector_store.compute_source_coverage` (embedding-space coverage
      per source) used by `/api/similarity/source-coverage`.
- [ ] Search suggestion rules (`get_search_suggestions`, `find_nearest_cluster_labels`).
- [ ] Python tests: `chroma_topics_fallback`, `cluster_cache`, `blindspot_viewer`, `blindspots_api`,
      `vector_store_init`, `vector_store_logging`, `search_backend`, `chroma_sync*`,
      `embedding_service_boundary`, `embedding_batch_loop_block`, `rust_topic_boundary`.

## 11. Decisions (resolved 2026-10-02, owner delegated to best judgement)

1. The Rust `LocalEmbedder` and `FlatIndex` passed the recorded same-model retrieval and throughput
   checks and back `SearchIndex`. Rust news research and verification use that shared native index.
   Keep Chroma and the Python implementation only for the still-public FastAPI/reference paths and
   their debug tooling until cutover gates pass; do not hold the Rust research/verification port on
   those legacy dependencies.
2. Keep the per-source view (`/blindspots/source/{name}`) and the daily `source_coverage_stats`,
   redesigned with relevance-based expected coverers (section 7). Drop `/blindspots/topics`,
   `/report`, `/dashboard` and `/update-stats` if the plan 08 crawl shows no UI caller. Reason: the
   lens viewer covers the story view; the per-source view belongs on the source page.
3. SemAxis ships as soon as any embedder is available through the trait (the sidecar counts), and
   reports `unavailable` with a reason otherwise. Reason: the lens depends on vectors, not on the
   embedder being Rust.
