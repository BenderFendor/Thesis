# Plan 04: LLM layer (providers, research agent, verification, summaries)

Parent: `00-master-plan.md`. Priority: medium. The owner wants the logic complete but treats live
LLM behaviour as the least interesting feature and will test it later with real keys. Provider client
code is out of date and is rewritten, not ported. Prompts are in `assets/prompts.md`.

## 1. Feature inventory

| Feature | Endpoint (current contract) | LLM role | Priority |
| --- | --- | --- | --- |
| Research chat | `GET /api/news/research/stream`, `POST /api/news/research`, `GET /api/news/research/models` | tool-calling agent over internal archive, GDELT, web | high of the LLM set |
| Inline definition | `POST /api/inline/define` | short context-aware definition | small, easy |
| Reading digest | `POST /api/queue/digest` | markdown digest of saved articles | small |
| Article analysis | `POST /api/article/analyze` | structured analysis of one article | restructure (section 5.3) |
| Verification | `POST /api/verification/verify`, `/verify/stream`, `/verify/json`, `GET /status`, `/domains`, `DELETE /cache` | none today (deterministic) | restructure (section 5.4) |
| Source research | indexing and source profile builds | planner, extractor, synthesizer | fold into plan 07 |
| Source analysis scoring | wiki indexing | three-axis scoring | restructure (plan 07) |
| Material interest | `POST /research/entity/material-context` | summarize supplied context | per plan 05 decision |
| Funding enrichment | organization research | fill missing org fields from model knowledge | drop (plan 05) |

## 2. State today

The Rust shadow now has an explicit unconfigured-provider contract: `POST /api/news/research`
returns HTTP 503 with a JSON `detail`; the SSE endpoint returns a starting event followed by an
`error` event with `code=provider_unavailable` and `retryable=false`. Configured providers require
both an available chat client and a nonempty model catalog. Regression tests cover missing and
explicitly unconfigured providers. These checks do not exercise live credentials or model responses.
The earlier bare-500 observation describes the FastAPI reference behavior at the time of that probe;
FastAPI remains public until the overall Rust cutover is complete.

Python configuration to preserve in meaning (environment variables):

| Variable | Default | Meaning |
| --- | --- | --- |
| `LLM_BACKEND` | `openrouter` | `openrouter`, `llamacpp`, or `opencode` |
| `OPEN_ROUTER_API_KEY`, `OPEN_ROUTER_MODEL` | none, `z-ai/glm-4.5-air:free` | OpenRouter; the default model id is old and free models rotate |
| `OPENCODE_API_KEY`, `OPENCODE_BASE_URL`, `OPENCODE_MODEL` | none, `https://opencode.ai/zen/v1`, `mimo-v2.5-free` | OpenCode Zen gateway; free model availability rotates |
| `OPENCODE_RESEARCH_MODELS` | empty | comma list offered in the research model picker |
| `LLAMACPP_BASE_URL`, `LLAMACPP_MODEL`, `LLAMACPP_API_KEY` | `http://localhost:8080/v1`, `local`, `no-key` | local llama.cpp server (owner says this one is fine) |
| llama.cpp sampling | temperature 1.0, top_p 0.95, top_k 20, min_p 0.0, presence penalty 1.5, repetition penalty 1.0 | "instruct mode" settings for reasoning tasks |
| `GEMINI_API_KEY`, `GEMINI_MODEL` | none, `gemini-3-flash-preview` | Gemini (old; used by article analysis and grounded search) |
| `SOURCE_RESEARCH_MODEL`, `SOURCE_RESEARCH_CACHE_TTL_HOURS` | free GLM id, 168 | source research |
| `BACKGROUND_LLM_SCORING_ENABLED` | off | allow background scoring jobs to call a model |
| `VERIFICATION_*` | see 5.4 | verification limits |

## 3. Target design: crate `thesis-llm`

Small, boring, testable.

```text
LlmProvider (trait)         chat(request) -> ChatResponse
                            chat_stream(request) -> Stream<ChatEvent>
                            list_models() -> Vec<ModelInfo>
ChatRequest                 model, messages, tools, temperature/top_p/..., response_format, max_tokens
ChatEvent                   TextDelta, ReasoningDelta, ToolCall{id,name,args}, Usage, Done{finish_reason}
Unavailable                 typed reason: NotConfigured, Disabled, QuotaExceeded, Unreachable
```

- One OpenAI-compatible client covers OpenRouter, OpenCode Zen, llama.cpp, and many others, because
  they share the chat completions shape (including streaming deltas and tool calls). Verify the
  exact request and stream fields against each provider's current documentation when implementing;
  do not copy the old client. A native Gemini client is optional and only worth building if the owner
  wants Google grounding for article analysis.
- Model catalogs are fetched (`list_models`) and cached, not hard-coded. The default model comes from
  configuration. If the configured model disappears, return an `Unavailable` that names it.
- Configuration is a typed struct built once at startup (plan 01). Missing keys produce
  `Unavailable::NotConfigured { provider }` and the API returns a clear body, never a bare 500. The
  frontend already maps rate-limit and quota text to a friendly message; keep a stable `code` field
  on errors (`rate_limited`, `not_configured`).
- Timeouts and retries: one policy object (connect timeout, total timeout, retries on 429 and 5xx
  with jittered backoff, no retry on 4xx). Streaming has an idle timeout.
- Structured output: ask for JSON, parse into a typed struct with `serde`, and on failure run one
  repair attempt, then return a typed `InvalidModelOutput`. Never regex-extract the first `{...}`
  blob from prose (the Python did).
- Prompts are files in `backend/prompts/*.md` loaded at startup (embedded with `include_str!` for
  release). The style block (the copy style guide) is a shared prompt file. Prompt versions are
  recorded with each call.
- Call log: append one JSON line per call to the session log with `timestamp`, `request_id`,
  `service`, `model`, `messages`, `duration_ms`, `success`, and either `finish_reason` or
  `error_type` and `error_message`; failures also go to a second error log. The debug routes
  `/debug/logs/llm` and `/debug/logs/errors` read these files (pagination: newest-first tail with
  offset, filters `service` and `success`). Redact keys; consider truncating long message bodies.
- Tests use a `FakeProvider` implementing the trait with scripted responses and recorded
  transcripts. No network in unit tests.

## 4. Research agent (the main LLM feature)

Implement as an explicit state machine in Rust, not a port of a graph framework. The behaviour below
is the specification, taken from the Python agent.

### 4.1 Tools

| Tool | Arguments | Behaviour |
| --- | --- | --- |
| `search_internal_news` | `query`, `top_k` (1 to 10, default 5) | search the archive (database keyword and recent cache; semantic when available); returns title, publisher, date, URL, excerpt; messages: "Query too vague for internal search." (no usable terms), "No relevant articles found in internal archive." |
| `fetch_article_content` | `url` | archive text first (up to 12,000 characters), else fetch and extract the publisher page; output has URL, title, source, published, text; cache by normalized URL |
| `gdelt_context_search` | `query`, `max_results`, `timespan` | GDELT Context 2.0 snippets |
| `gdelt_doc_search` | `query`, `max_results`, `timespan` | GDELT DOC 2.0 articles |
| `news_search` | `keywords`, `max_results`, `region` (default `wt-wt`) | GDELT current news first, DuckDuckGo news fallback |
| `web_search` | `query`, `num_results` (default 10) | DuckDuckGo text search |
| `rag_index_documents` | `documents` | add fresh documents to the vector index for later internal search |

Replace DuckDuckGo scraping with a documented search provider if the owner supplies one (open
decision); keep the tool names and result shape (`title`, `url`, `snippet`, `source`, `published`,
`provider`, `type`).

### 4.2 Policy (the rules that make it behave)

1. Limits: at most 3 model iterations, at most 10 unique tool calls per session, final answer at least
   120 characters and containing an "Answer" section.
2. Order: the first tool is always `search_internal_news`, called alone. If it finds results, read up
   to 2 of the returned internal URLs with `fetch_article_content` before any external search. For
   current events prefer `gdelt_context_search`, then `gdelt_doc_search`, and use `news_search` only
   when GDELT is sparse or unavailable. External search (`web_search`, `news_search`) is blocked until
   internal search is done and, when it succeeded, the required internal fetches are done.
3. Duplicate protection: the same tool with the same arguments is rejected ("Already called with the
   same arguments; use prior results"). A search query whose significant terms overlap an earlier
   query by more than 70 percent of the smaller term set is rejected. Over the call cap, the tool
   reply tells the model to synthesize a final answer.
4. Automatic fallback when a search tool returns nothing: `gdelt_context_search` falls back to
   `gdelt_doc_search` then `news_search`; `gdelt_doc_search` falls back to `news_search`.
5. A final answer is rejected and regenerated when it denies available context. Denial phrases:
   `provided context does not contain`, `without additional details`, `impossible to describe`,
   `impossible to summarize`, `only repeats the question`, `cannot answer from the provided context`,
   `not enough information in the provided context`.
6. Finalizer: a clean two-message call (system prompt plus a human message). The human message holds
   `Question:`, the instruction "Write a direct answer from the evidence below. If the evidence is
   mixed or incomplete, say what is confirmed and what remains unclear. Do not claim the context is
   missing if article excerpts or tool evidence are present. Cite the most relevant URLs inline.",
   then `Article references:` and `Extracted evidence:` blocks, then `Return the final response.`
7. For "latest" questions the answer must disclose stale evidence by comparing publication dates with
   today's date. Do not infer an outlet's bias from one story.

### 4.3 Stream protocol (what the frontend consumes)

The frontend reads `data:` lines of JSON with a `type`:

| `type` | Payload | UI effect |
| --- | --- | --- |
| `status` | `message` | status line |
| `thinking`, `thinking_step` | text or `step {type, content}` with step types `thought`, `action`, `observation` | activity list (only when `include_thinking=true`) |
| `tool_start`, `tool_result` | tool name, args, result summary | activity list |
| `model_delta` | text delta | live answer text |
| `articles_json` | `data`: JSON string (or a fenced `json:articles` block) of structured articles | article cards |
| `referenced_articles` | `articles` | referenced articles list |
| `complete` | `result {answer, referenced_articles, articles_searched, success}` | final answer |
| `error` | `message`, optional `code` | error state; `rate_limited` is shown as a friendly message |

Query parameters: `query`, `include_thinking`, `history` (JSON array of `{type, content}` for user and
assistant turns), `model`. The frontend also runs `GET /api/search/semantic` in parallel with
minimum score 0.55 and limit 5 to show related coverage. Cancel on client disconnect, and drop the
session cleanly. The stream should start with a `status` event quickly so the UI never looks hung (it
shows "Still working" after 30 seconds of silence).

## 5. Other features

### 5.1 Inline definition

`POST /api/inline/define` with a term and surrounding context. System prompt in the assets. Return
`{success, term, definition, error}`. If the provider is unavailable, return `success: false` with the
reason (as now). Cache by term and a context hash for a short time. This is the simplest feature to
implement and test first.

### 5.2 Reading digest

Input: saved queue articles. Group by category; build the prompt in the assets (executive summary of
two to three sentences, sections by category, bullets, three to five takeaways, next actions,
disagreements across sources, Markdown links using the article title). Must include each article's
URL as a Markdown link, or the source name in parentheses when no URL exists. Deterministic
fallback when no model is available: a plain grouped list with links and no generated prose.

### 5.3 Article analysis (restructure)

Current output mixes facts the model cannot know (ownership, funding, reporter background, "known
biases", "evidence found via Google Search") with analysis of the text. New rule: the model only
writes what it can ground in the article text it was given. Fill these from stored evidence instead:
`source_analysis` (plan 05 and 07: owner, funding, ratings with tier), `reporter_analysis` (plan 06:
identity tier, outlets, co-authors), and fact-check results (only when an actual search result is
attached). The model writes `summary`, `tone_bias`, `framing_bias`, `selection_bias`,
`source_diversity` (as observations about quoted sources), claims worth checking, `context`, and
`missing_perspectives`, each marked as an observation, not a verdict. Keep the response schema
compatible with the frontend, with new optional fields for evidence tier. Article text is limited
to the first 4,000 characters in the prompt.

### 5.4 Verification (rename or deepen)

Python behaviour (no LLM, deterministic):

- Extract claims: split the answer into sentences; keep sentences of 20 to 500 characters that carry
  a signal (a number, a quote, a month or year, a reporting verb such as said, stated, reported,
  announced, according to, claims, confirmed, denied, or a comparison word such as more than, less
  than, increased, decreased, rose, fell, dropped, surged); drop meta sentences that start with
  note, remember, keep in mind, it's important, in summary, to summarize, in conclusion, for more
  information, see also, related.
- Cache by SHA-256 (first 32 hex) of the lowercased, whitespace-collapsed claim, time to live 24
  hours.
- Find sources: internal articles (keyword match plus vector similarity), then external web results
  (first 12 words of the claim as the query) up to 5 sources per claim; at most 10 claims; total time
  budget 15 seconds; stop early when under 500 ms remain.
- Confidence: from source credibility (plan 07). Level: at least 0.8 high, at least 0.5 medium, at
  least 0.2 low, else very low. A claim with no sources gets 0.2 and "needs recheck: No sources
  found". Needs recheck when confidence is under 0.4. Overall confidence is the average of claim
  confidences weighted by each claim's source count (plain average if there are no sources).
- Output: a markdown report with numbered footnotes, plus structured JSON.
- Settings: `ENABLE_VERIFICATION` (default on), `VERIFICATION_MAX_DURATION_SECONDS` 15,
  `VERIFICATION_MAX_CLAIMS` 10, `VERIFICATION_MAX_SOURCES_PER_CLAIM` 5, `VERIFICATION_CACHE_TTL_HOURS`
  24, `VERIFICATION_RECHECK_THRESHOLD` 0.4, `VERIFICATION_ALLOWED_DOMAINS` (default includes
  reuters.com, apnews.com, bbc.com, bbc.co.uk, npr.org, pbs.org and others; 23 in total).

Flaw to fix: any source found by keyword or vector search is marked as supporting the claim
(`supports_claim` defaults to true). Finding a related article does not verify a claim. Options:
(a) rename the feature "source cross-reference" and show related sources without a support verdict;
(b) add an entailment step (an NLI model or an LLM judge) that labels each source `supports`,
`contradicts`, or `unrelated`, and only then compute confidence. Recommended: ship (a) now, add (b)
behind the provider trait later. The sandbox (temporary read-only workspace per session with no shell
execution and no credential access) is unnecessary in Rust if no code runs; drop it.

### 5.5 Queue digest, definitions, and others: failure behaviour

Every feature returns a typed unavailable response when the provider is missing, with the reason, so
the frontend can show a clear state.

## 6. Milestones

1. `thesis-llm` crate: trait, OpenAI-compatible client, fake provider, call log, config, prompts.
2. Inline definition and digest on the new layer (smallest end-to-end slice).
3. Research agent state machine with tools backed by existing search code, tested with scripted
   transcripts; stream protocol verified against the frontend.
4. Article analysis restructure (needs plans 05, 06 evidence).
5. Verification: relabel and output reshaping; optional entailment later.
6. Remove the old provider code and the Python once covered.

## 7. Capture checklist

- [x] Capture Python prompt sources and asset references; note that Rust prompt files are not yet
      extracted from inline constants.
- [x] Capture the seven research tool schemas, constants, ordering, normalization, fallback, denial
      phrases, and stream references (sections 4.1 to 4.3).
- [x] Capture verification source rules, exact settings and domains, legacy output, API errors, and
      the resolved source-cross-reference verdict (section 5.4 and details below).
- [x] Capture Python provider settings, catalog selection, and llama.cpp recovery; record the
      current Rust differences below.
- [x] Capture source research flow and cache schema version 4; preserve plan 07's verdict that
      model results are review candidates, not accepted facts.
- [x] Capture retrieval defaults, result ordering, deduplication, and current Rust retrieval gaps.
- [x] Triage the named Python tests and current Rust coverage. Test gaps are recorded below; this is
      capture only, not evidence of a test run.
- [x] Capture legacy verification formatter output. The Rust formatter is intentionally a source
      cross-reference; no focused Rust formatter-layout test was found in the reviewed source.

### Research tool contract and policy

Python tool implementations and agent policy are in `backend/news_research_agent.py`; GDELT
defaults and result normalization are in `backend/app/services/gdelt_query.py`; internal
retrieval is in `backend/app/services/news_research.py`. Rust schemas, agent limits, prompts,
fallbacks, and execution are in `backend/crates/thesis-server/src/providers/news_research.rs`,
with retrieval in `backend/crates/thesis-server/src/providers/news_research/retrieval.rs`.
Rust's seven request schemas are objects with `additionalProperties: false`; the listed arguments
are properties and the first argument in each row is required. Python declares the corresponding
function signatures; its generated schema serialization is not asserted here.

| Tool | Arguments and defaults | Source behavior |
| --- | --- | --- |
| `search_internal_news` | `query: string` required; `top_k: integer = 5` | Clamp `top_k` to 1..10. Search database keyword matches, then matching in-memory article cache. Return title, publisher/source, date, URL, excerpt, provider and retrieval metadata. Empty usable terms: `Query too vague for internal search.` No matches: `No relevant articles found in internal archive.` |
| `gdelt_context_search` | `query: string` required; `max_results: integer = 10`; `timespan: string = 24h` | GDELT Context 2.0 snippets. Blank query: `Query too vague for GDELT search.` Empty results: `No results found.` Errors use `GDELT context search failed: {error}`. |
| `gdelt_doc_search` | `query: string` required; `max_results: integer = 10`; `timespan: string = 24h` | GDELT DOC 2.0 articles. Blank query: `Query too vague for GDELT search.` Empty results: `No results found.` Errors use `GDELT doc search failed: {error}`. |
| `web_search` | `query: string` required; `num_results: integer = 10` | Legacy DuckDuckGo text search. Missing DDGS or no hits return `No results found.` Errors use `Web search failed: {error}`. |
| `news_search` | `keywords: string` required; `max_results: integer = 10`; `region: string = wt-wt` | Legacy GDELT current-news search, then DuckDuckGo news fallback. Blank input: `Query too vague for news search.` No hits: `No results found.` Errors use `News search failed: {error}`. |
| `fetch_article_content` | `url: string` required | Normalize URL by stripping trailing `/` for the Python lookup cache. Read archive content first, preferring stored content, then summary, then description; excerpt is capped at 12,000 characters. Otherwise fetch and extract the publisher page. Return URL, title, source, publication date, and text. |
| `rag_index_documents` | `documents: array<object>` required; item objects permit arbitrary fields | Add supplied documents to the vector index. Python responses include `Invalid documents payload.`, `Vector store is disabled or unavailable.`, success with indexed count, or `No documents were indexed.` |

Limits and execution rules from `backend/news_research_agent.py`:

- `MAX_ITERATIONS = 3`, `MAX_TOOL_CALLS_PER_SESSION = 10`,
  `MIN_FINAL_ANSWER_CHARS = 120`, and `QUERY_SIMILARITY_THRESHOLD = 0.7`.
  Python accepts any case-insensitive substring `answer` as its required section marker.
- The first tool call is `search_internal_news`, by itself. External search waits until internal
  search has completed. If internal search succeeded, fetch up to two returned internal article
  URLs before external search. Calls are serialized.
- Empty or failed GDELT Context search falls back to GDELT DOC then `news_search`; empty or failed
  GDELT DOC falls back to `news_search`.
- Python `_normalize_query` strips outer whitespace only. Internal terms are lowercased tokens from
  `re.findall(r"[\w-]+", query)` with terms of length 2 or less removed. Search duplicate keys use
  stripped, lowercased query text. Other tool arguments are JSON serialized with sorted keys;
  `fetch_article_content` only canonicalizes trailing `/` before exact-argument comparison.
  Similar-query comparison uses distinct significant terms and rejects when intersection divided
  by the smaller set size is strictly greater than 0.7. The duplicate/cap replies are:
  `Already called with the same arguments; use prior results already in context.`;
  `A very similar search query was already run. Reuse prior search results in context instead of
  repeating {query}.`; and `Tool call limit reached (10 unique calls per session). Synthesize a
  final answer from the context already gathered.`
- With referenced articles, Python reruns the finalizer if a draft contains any of these
  case-insensitive substrings: `provided context does not contain`; `without additional details`;
  `impossible to describe`; `impossible to summarize`; `only repeats the question`;
  `cannot answer from the provided context`; `not enough information in the provided context`.
  Short, blank, or sectionless drafts also go to the finalizer.
- The finalizer is a clean system/user pair. Its user content has `Question:`, the instruction to
  answer directly from the evidence, state mixed or incomplete evidence plainly, not deny present
  context, cite URLs inline, then `Article references:` (up to 8 article snippets),
  optional `Extracted evidence:` (up to 6 snippets, 1,800 characters each), and
  `Return the final response.` With no article references, the block says
  `No article context available.` Python prompt text is in
  `backend/news_research_agent.py` and captured baseline in
  `docs/plans/rust-rewrite/assets/prompts.md` (captured 2026-10-01).
- The shared prompt block order is current date and role, task, grounding rules, `COPY_STYLE_GUIDE`,
  then output rules. The asset records `FACT_GROUNDING_RULES`, `PROVIDED_CONTEXT_ONLY_RULES`,
  answer-section and text/JSON output rules. Research system, tool router, and finalizer prompts
  are in `assets/prompts.md` section 8. Verification is deterministic and has no prompt (section 9).
  Rust currently constructs the news research prompts inline in
  `backend/crates/thesis-server/src/providers/news_research.rs`; no `backend/prompts/` directory
  was present in the reviewed tree. The plan's startup-loaded `backend/prompts/*.md` target remains
  unimplemented.

Stream contract references remain in section 4.3: `status`, optional thinking/activity events,
`tool_start`, `tool_result`, `model_delta`, `articles_json`, `referenced_articles`, `complete`, and
`error`; request fields are `query`, `include_thinking`, JSON `history`, and `model`. The
client-disconnect behavior and parallel semantic coverage search are frontend contract items, not
claims established by this capture.

Rust-specific bounds in `backend/crates/thesis-server/src/providers/news_research.rs` include at
most 5 referenced results per search and 50 total per session, 8 article references and 6 tool
evidence snippets in the finalizer, 1,800 characters per evidence snippet, 2,000 characters per
tool-result activity event, 12,000 characters per internal article, 8,000-character article
preview, 500-character article summary, 5 MiB article HTML, and 2 MiB each for DuckDuckGo and
GDELT response bodies. These are current Rust bounds; they are not all Python parity rules.

### Retrieval and source research

`backend/app/services/news_research.py` captures 20 semantic results, 50 keyword results, and up
to 40 recent results, with a 150-item combined cap. Results are appended semantic, keyword,
recent. Recent results are added only when keyword hits are below `max(10, keyword_limit // 2)`,
trailing slashes, and supplies exact defaults: missing title becomes `Untitled article`, description
falls back to summary, and category becomes `general`.
Current Rust retrieval constants and path are
`backend/crates/thesis-server/src/providers/news_research.rs` and
`backend/crates/thesis-server/src/providers/news_research/retrieval.rs`: the same 20/50/40/150
caps and keyword floor 25, ordered hybrid, keyword, recent. Rust labels hybrid/BM25 retrieval and
keeps semantic scores when available.

Python source-research stages are `backend/app/services/source_research.py`,
`source_document_collector.py`, `source_query_generator.py`, `source_field_extractor.py`,
`source_profile_extractor.py`, and `source_profile_synthesizer.py`. The query generator asks for
6 to 8 specific queries spanning ownership, funding, bias, factual reporting, editorial stance,
reach, affiliations, and history; without a model or parseable response it supplies up to eight
rule-based queries. The extractor asks for field/value/source URL/evidence entries across
`funding`, `ownership`, `political_bias`, `factual_reporting`, `editorial_stance`,
`corrections_history`, `major_controversies`, `reach_traffic`, `affiliations`, `founded`,
`headquarters`, `official_website`, and `nonprofit_filings`; each document is capped at 3,000
characters. The synthesizer receives existing fields and documents, uses document-only grounding,
and returns field entries with value, source URLs, and notes. Missing provider/documents or invalid
output can yield no generated fields.

`backend/app/services/source_research.py` sets `SOURCE_PROFILE_CACHE_SCHEMA_VERSION = 4`, stores
slug-named JSON files under `SOURCE_RESEARCH_CACHE_DIR` (default
`/tmp/thesis_source_research_cache`), and uses `SOURCE_RESEARCH_CACHE_TTL_HOURS` (default 168).
Cache entries older than the TTL or with schema version below 4 are not reused. This is legacy
cache behavior, not a requirement to retain its persistence format. The resolved plan 07 rule is
`docs/plans/rust-rewrite/07-wiki-sources-credibility.md` section 3.8: keep source research only as
an optional, clearly labelled assistant that proposes candidate claims with source URLs for review;
never write its output as accepted fact. Do not carry the legacy model's outside-knowledge
assumptions into accepted source data.

### Provider settings, catalog, and recovery

Python settings are summarized in section 2 and defined in `backend/app/core/config.py`.
`LLM_BACKEND` defaults to `openrouter`; provider keys default absent except llama.cpp's `no-key`.
Defaults are OpenRouter `z-ai/glm-4.5-air:free`, OpenCode Zen
`https://opencode.ai/zen/v1` / `mimo-v2.5-free`, llama.cpp
`http://localhost:8080/v1` / `local`, and legacy Gemini `gemini-3-flash-preview`.
OpenCode headers include the Scoop User-Agent, `x-opencode-client=scoop`, a unique request id,
and the supplied or install-scoped session id. Llama.cpp instruct sampling is temperature 1.0,
top_p 0.95, top_k 20, min_p 0.0, presence penalty 1.5, repetition penalty 1.0; the config
test checks which values are top-level versus `extra_body`.

`backend/app/services/research_models.py` only offers models for the active provider and requires
its key except for llama.cpp. OpenCode offers its configured default followed by distinct
`OPENCODE_RESEARCH_MODELS`; OpenRouter offers only `OPEN_ROUTER_MODEL`; Gemini offers its configured
model; llama.cpp offers its configured/discovered local model. IDs are `provider:model`; default
is the active provider's first option. Empty catalog raises
`No research model is configured on the backend.` and an unknown selected ID raises
`That research model is not configured on the backend.` Python does not call a provider model-list
endpoint. Research client construction uses temperature 0.2. OpenCode Zen uses current request
headers and 30 seconds; `research_models.py` passes `max_retries=2`, while
`backend/app/core/config.py::create_openai_client` sets `max_retries=0` and 30 seconds. OpenRouter
and llama.cpp use their configured base URL/key without explicit retry/timeout in the research
builder. Llama tool binding requests `parallel_tool_calls=False`, retrying bind without that option
if the backend raises `TypeError`. OpenCode clients are not process-cached because request/session
headers vary.

Llama.cpp recovery in `backend/app/services/research_models.py` and
`backend/news_research_agent.py` applies only to provider `llamacpp`. Recoverable text includes
`cannot have 2 or more assistant messages at the end of the list`, `jinja`, `chat template`,
`template error`, `system message must be`, `conversation roles must alternate`, or an
`invalid_request_error` mentioning a model not found. On the one retry, consecutive assistant
messages are coalesced by keeping the last, trailing assistant runs are trimmed, and all system
messages are moved before non-system messages. A model-not-found error refreshes the local model
through `check_llamacpp_server`; LLM instances are reset before retry.

Current Rust chat configuration is in `backend/crates/thesis-server/src/providers/chat.rs`:
OpenRouter uses `https://openrouter.ai/api/v1`, requires `OPEN_ROUTER_API_KEY`, and defaults to
`z-ai/glm-4.5-air:free`; llama.cpp uses the configurable localhost OpenAI-compatible URL, model
`local`, and key `no-key`; OpenCode Zen requires `OPENCODE_API_KEY`, defaults to its Zen URL/model,
and has a 30-second request timeout. OpenRouter and llama.cpp use 600 seconds; llama model
discovery uses 5 seconds. Gemini remains configurable at the Google Generative Language endpoint
and uses a 600-second timeout, contrary to the resolved drop verdict. The Rust chat client does
not retry upstream requests on the caller's behalf. Rust model catalog selection is implemented
in `backend/crates/thesis-api/src/news_research.rs`; it only offers active-provider configured
models, includes the same Gemini branch, and does not fetch a provider model list.

Decision 1 in section 8 is still the target: rewrite the shared OpenAI-compatible client from
current official provider documentation for OpenRouter, OpenCode Zen, and llama.cpp. Do not port
the old client or claim a live request succeeded. Section 8 also drops native Gemini and Google
grounding. Missing keys/configuration must produce a typed unavailable/clear API error; never
invent or return fabricated model output as a substitute for a missing key.

### Verification source contract and output

Python verification implementation is `backend/app/services/verification_agent.py`; settings,
domain parsing, and default values are in `backend/app/core/config.py`; routes are in
`backend/app/api/routes/verification.py`; models are in `backend/app/models/verification.py`;
legacy formatting is in `backend/app/services/verification_output.py`. It is deterministic, not
an LLM call.

- `ENABLE_VERIFICATION` defaults true; values `0`, `false`, `False`, and empty string disable it.
  Defaults: max duration 15 seconds, max claims 10, max sources per claim 5, cache TTL 24 hours,
  workspace `/tmp/thesis_verification`, recheck threshold 0.4.
- `VERIFICATION_ALLOWED_DOMAINS` defaults to these 23 entries, in this order:
  `reuters.com`, `apnews.com`, `bbc.com`, `bbc.co.uk`, `npr.org`, `pbs.org`, `factcheck.org`,
  `snopes.com`, `politifact.com`, `mediabiasfactcheck.com`, `nytimes.com`,
  `washingtonpost.com`, `theguardian.com`, `wsj.com`, `economist.com`, `nature.com`,
  `science.org`, `gov.uk`, `usa.gov`, `who.int`, `un.org`, `wikipedia.org`,
  `en.wikipedia.org`. Config parsing trims entries and drops empty entries without normalizing
  case, order, or duplicates. URL matching lowercases the parsed network location, removes a port,
  and accepts exact domain or dot-boundary subdomains, not suffix lookalikes.
- Claim extraction splits on sentence punctuation followed by whitespace, retains lengths
  20..500 characters inclusive, then requires a numeric, quote, month/year, reporting-verb, or
  comparison signal. It drops sentence prefixes matching note/remember/keep in mind/it's
  important, in summary/to summarize/in conclusion, or for more information/see also/related.
  The first 10 qualifying claims are processed, stopping when under 500 ms remain within the
  15-second budget.
- Cache key is the first 32 hex characters of SHA-256 over lowercased, whitespace-collapsed claim
  text. Internal keyword search (up to 5) and vector results (up to 5) are deduplicated; external
  search uses the claim's first 12 words, requests up to twice the remaining source capacity, then
  filters to the allowlist. Total sources per claim are capped at 5. Legacy sources default to
  `supports_claim = true`; this is the documented false-verification flaw, not a rule to preserve.
- Legacy Python confidence levels are `>=0.8 high`, `>=0.5 medium`, `>=0.2 low`, else very low.
  No sources yields confidence 0.2, level low, `needs_recheck=true`, reason `No sources found`.
  Recheck applies below 0.4 with reason `Low confidence`. Overall confidence is weighted by
  supporting plus conflicting source count, or plain average when total source count is zero.
  These are captured for history only: section 8 resolves Rust shipping to source cross-reference,
  with no support/contradiction or claim-confidence verdict. Plan 07 section 3.3 supplies the
  documented source-tier table direction; do not revive the rejected composite credibility score.
- Legacy Markdown from `verification_output.py`: direct formatting of no claims gives
  `No claims were verified.`; `VerificationAgent.verify` instead returns
  `No verifiable claims found in the response.` before calling the formatter. Otherwise the
  formatter emits `## Verification Summary`, overall confidence percent plus `[HIGH]`, `[MEDIUM]`,
  `[LOW]`, `[VERY LOW]` or `[?]`, then `## Verified Claims` with confidence-badged bullets and
  numbered footnote references. Recheck reason is a nested note. `## Sources` definitions preserve
  first-seen footnote order and render title/domain, URL, supports/contradicts, and credibility
  percent. Annotation output wraps claims in `verified-claim` plus confidence color class and
  `data-claim-id`, `data-confidence` (two decimals), and `data-level`; claims are processed longest
  first and only their first matching occurrence is wrapped. Legacy JSON `summary` keys are
  `overall_confidence`, `overall_level`, `total_claims`, `high_confidence`, `medium_confidence`,
  `low_confidence`, and `total_sources`; claims carry `id`, `text`, `confidence`, `level`,
  `supporting_sources`, `conflicting_sources`, `needs_recheck`, and `recheck_reason`; `sources`
  is keyed by id and carries `url`, `title`, `domain`, `credibility`, `type`, `supports_claim`,
  and `excerpt`. These legacy confidence/support labels are intentionally absent from the new Rust
  formatter.
- Python `/verify` and `/verify/stream` reject disabled verification with HTTP 503 and
  `{"detail":"Verification is disabled"}`. `/verify` adds five seconds to the configured timeout,
  returns 504 `{"detail":"Verification timed out"}`, and maps uncaught exceptions to 500
  `{"detail":"Verification failed: {error}"}`. Stream emits `started`, per-claim progress,
  `complete`, or `error` with error content, and sets `text/event-stream`, `Cache-Control: no-cache`,
  `Connection: keep-alive`, and `X-Accel-Buffering: no`. `/verify/json` returns the formatter's
  structured object. `/status` reports enabled, duration, claim/source limits, TTL, recheck
  threshold, and domain count; `/domains` returns count and list. `DELETE /cache` returns
  `deleted_cache_entries` and `workspace_cleanup: scheduled`, deleting expired cache rows and
  scheduling stale workspace cleanup after 24 hours.
- The Python sandbox (`backend/app/services/verification_sandbox.py`) creates a per-session
  temporary writable area and exposes only read-only whitelisted project paths; it has no shell
  execution or credential access. The resolved Rust design drops the sandbox because no code runs.

Current Rust verification contract is in `backend/crates/thesis-api/src/verification.rs`, with
provider/output in `backend/crates/thesis-server/src/providers/verification.rs`. Rust retains the
23-domain default, limits, URL boundary rule, deterministic claim extraction, allowlist filtering,
cache, and source cross-reference. Its `VerifiedClaim` has `related_sources`, footnotes, and
recheck fields, not legacy confidence or support/contradiction. No related sources sets
`needs_recheck=true` with reason `No related sources found`. Markdown uses
`## Source Cross-Reference`, `## Claims`, bullets with numbered related-source footnotes, optional
recheck notes, and `## Sources` definitions in first-seen order with title (falling back to domain),
URL, domain, and source-credibility percent. Empty claims read `No claims were cross-referenced.`
The JSON summary reports total claims, claims with/without related sources, and total sources.
Disabled routes
return 503 with the same detail; `/verify` returns 504 `Verification timed out` or 500
`Verification failed: {error}`; stream errors carry `content`. `/verify/json` maps provider
failures to static 500 `Internal Server Error`. `/cache` returns 503 if cache or workspace-cleaner
adapters are absent; a cache deletion failure is logged and reported as zero entries, while stale
cleanup is scheduled. Status lacks the legacy recheck threshold; the implementation is
intentionally not a truth scorer.
- `backend/crates/thesis-server/src/providers/verification.rs` still constructs an HTML
  DuckDuckGo client for external verification searches. Section 8's `SearchProvider` decision names
  research tools; whether it also replaces verification's external lookup is not resolved here.
- Rust retains a workspace-cleaner adapter and schedules stale cleanup for the configured
  verification workspace, although section 5.4 drops the sandbox because Rust runs no code.

### Test triage and current Rust gaps

Python test inventory reviewed, not run in this capture:

- `backend/tests/test_news_research_agent_tools.py` uses fake search/vector providers to check
  seven registered tools, result shapes, and GDELT Context error to DOC to news fallback.
- `backend/tests/test_news_research_agent_stream.py` exercises duplicate/cap/order guards,
  internal URL fetch before external search, serialized calls, stream events, cancellation,
  iteration limit, evidence, denial refinalization, and provider attribution with fakes.
- `backend/tests/test_news_research_agent_recovery.py` covers llama message recovery and known
  error classes, retry path, and supporting agent state behavior with mocked responses.
- `backend/tests/test_research_models.py` covers active-provider catalog, rejecting an
  unconfigured model, sanitized outage and rate-limit payloads, and reasoning deltas.
  `backend/tests/test_llm_client_params.py` checks sampling argument placement;
  `backend/tests/test_llm_backend_opencode.py` mocks client construction, keys, headers, and
  model binding. These are config/client unit tests, not live provider requests.
- `backend/tests/test_research_stream.py` covers stream parsing, including literal `data: ` inside
  JSON. `backend/tests/test_verification_output_properties.py` checks confidence threshold mapping
  and monotonicity only; it does not assert legacy Markdown, JSON, or annotation layout. No
  `verification_agent`/formatter layout test was found in the reviewed `backend/tests` search.
- `backend/tests/test_source_research_cache.py` checks rejection of old cache schema versions and
  round-tripping the current schema, not the whole planner/extractor/synthesizer flow. A search
  for retrieval/deduper caps and ordering found route/stream tests that stub
  `load_articles_for_research`, but no direct ArticleDeduper or retrieval-order test.

Rust implementation gaps and differences, separate from the captured specification:

- `backend/crates/thesis-server/src/providers/news_research.rs` still offers `web_search` and
  `news_search` using DuckDuckGo scraping, with no documented `SearchProvider` key gate. Section 8
  requires internal/GDELT by default and optional documented API-key-backed search, with scraping
  removed. Current tools also retain native Gemini: `backend/crates/thesis-server/src/providers/chat.rs`
  and `backend/crates/thesis-api/src/news_research.rs`; section 8 drops it.
- Rust query normalization lowercases alphanumerics, drops punctuation, and collapses whitespace.
  Its query similarity uses Jaccard overlap `>=0.7`; Python preserves punctuation for query keys
  and uses term overlap divided by the smaller set, strictly `>0.7`. Rust applies the same
  punctuation-stripping normalizer to fetch URL duplicate keys, unlike Python's trailing-slash-only
  normalization. Rust final-answer detection requires an actual `Answer` heading (or `Answer:`),
  unlike Python's case-insensitive substring check.
- Rust denial triggers are a different list: `no context was provided`, `no articles were provided`,
  `i don't have access to`, `i do not have access to`, `there is no context`,
  `cannot access the articles`, `can't access the articles`; Python's seven phrases above are not
  all checked. Rust will run the finalizer for a short/sectionless or denied response, then create a
  deterministic grounded fallback if that still fails. This fallback uses retrieved query/article
  context and is not a model response for a missing key. Missing/unconfigured provider continues
  to return the explicit unavailable error recorded in section 2; never use fallback text to
  conceal absent configuration.
- Rust `search_internal_news` returns the first `top_k` snapshot articles when DB/native/cache
  matching returns no matches, unlike Python's no-match result. See
  `backend/crates/thesis-server/src/providers/news_research.rs::search_internal_news`.
- Rust llama.cpp recovery retries once and refreshes the model on model-not-found, but transforms
  Tool messages into User messages and coalesces adjacent same-role messages in
  `recover_llamacpp_messages`; Python coalesces only assistant runs, trims trailing assistant
  runs, and moves system messages to the front. Add focused fixtures if exact intended parity is
  required.
- Rust research catalog logic in `backend/crates/thesis-api/src/news_research.rs` matches
  configured-only provider selection, but still has the Gemini branch. Its current focused tests
  include `model_catalog_tracks_only_models_available_for_the_active_provider`,
  `missing_or_unconfigured_post_returns_clear_unavailable_json`, and
  `unconfigured_stream_emits_start_then_provider_error`. These tests do not establish live model
  availability or live provider output.
- Rust verification tests in `backend/crates/thesis-api/src/verification.rs` and
  `backend/crates/thesis-server/src/providers/verification.rs` cover route/config boundaries,
  disabled/unavailable cases, extraction, allowlist parsing, DDG fixtures, cache, and cleanup.
  A focused Rust formatter-layout regression and parity tests for the new research denial phrases,
  normalization differences, and internal-search no-match fallback were not found in the reviewed
  test source. No test, compiler, or live provider command was run while capturing this section.

### Rust unconfigured research responses
- `backend/crates/thesis-api/src/news_research.rs::tests::missing_or_unconfigured_post_returns_clear_unavailable_json` and `unconfigured_stream_emits_start_then_provider_error`.
- Run from the repository root: `cargo test --manifest-path backend/Cargo.toml -p thesis-api news_research::tests`.
- Covers: missing and explicitly unconfigured provider states, HTTP 503 JSON response, and SSE start/error events with stable unavailable code and retryability.
- The focused suite passed 11 tests. It does not call live model providers or prove FastAPI's current public response.

## 8. Decisions (resolved 2026-10-02, owner delegated to best judgement)

1. OpenAI-compatible providers only: OpenRouter, OpenCode Zen and llama.cpp share one client. Reason:
   one client covers all three; nothing else is configured today.
2. Web search: default tools are the internal archive and GDELT. `web_search` and `news_search`
   become optional behind a `SearchProvider` trait, enabled only when a documented search API key
   is configured; without a key the tools are not offered to the model. DuckDuckGo scraping is
   removed. Reason: same pattern as Companies House (optional with an API key), and scraping a
   search page is fragile and hard to cite.
3. Verification ships as "source cross-reference" (option a in 5.4): related sources with no
   support verdict. Entailment (option b) comes later behind the provider trait. Reason: finding a
   related article does not verify a claim.
4. Drop the native Gemini client and Google grounding. Article analysis runs on the
   OpenAI-compatible provider; source, reporter and ownership facts come from stored evidence (5.3).
   Reason: grounding added model-sourced facts the product rules forbid, and Gemini can still be
   reached through OpenRouter.
