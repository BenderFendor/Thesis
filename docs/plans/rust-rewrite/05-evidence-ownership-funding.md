# Plan 05: Evidence, ownership, funding, proofs, Atlas

Parent: `00-master-plan.md`. Priority: high. The owner reports that tracking sources, funding and
ownership "basically doesn't work". This plan explains why from the data and code, keeps what is
sound, and redesigns what is not.

## 1. Intent (what the Python was trying to do)

Scoop should show, for each news outlet, who owns it, who funds it, how it is rated, and how strong
the evidence is for each claim. The design (documented in `docs/scoop-evidence-spine.md`,
`docs/intelligence-atlas.md`) has two layers:

1. Candidate layer: everything found, including catalog metadata, crowd-sourced data and
   unreferenced Wikidata statements. It renders, clearly labelled.
2. Accepted layer: only facts that trace through
   `document -> snapshot (sha256) -> observation (locator) -> claim -> accepted relationship`
   and pass a predicate-specific evidence gate.

On top of that: bitemporal queries (`as_of`, `known_at`), ownership-interest math with ranges and
cycle detection, a catalog-wide funding-versus-bias statistic, six corpus measurements per outlet,
a force-directed graph plus a directory, entity dossiers, and downloadable proof bundles.

## 2. What exists in Rust today

- Acceptance policy, ownership math, claim comparison: `thesis-evidence`. Sound, tested, keep.
- Evidence reads, relationships, interest, claim materialization, proof bundle:
  `thesis-api`, `thesis-db`. Works; verified against real data in this effort.
- Atlas graph, search, entity detail, connections, ingestion status: `thesis-api::wiki_atlas`.
  Works; graph, stats, index, export, funding bias, media measurements are implemented but
  unverified (contract differences, never compared).
- Funding evidence ingestion is implemented in `thesis-server/src/funding_job.rs`. Its daily job reads
  Wikidata P8324/P2770, USAspending awards by exact UEI, configured IRS 990-PF XML, and a reviewed
  FARA manifest; it records `funded_by` claims through the evidence spine and reports unconfigured
  optional sources as blocked. USAspending, IRS 990-PF, and FARA amounts are normalized and stored
  as exact decimal strings; the funder API accepts both these strings and legacy numeric qualifiers
  while retaining its numeric response contract. `nonprofit_job.rs` records ProPublica-derived IRS
  990 revenue shares. Parser and API tests pass; live provider runs and funding-job database writes
  remain unverified. Broader 13D/13G, DEF 14A, and FCC adapters remain unverified or unimplemented.

## 3. Measured outcome and root causes

Measured on a scratch database after one startup ingest (not the owner's production data, so
treat counts as a floor):

| Measure | Value |
| --- | ---: |
| Publication entities | 242 (one merged) |
| Legal-entity entities | 660 |
| Person entities | 31 |
| Claims | 479 (27 accepted, 452 candidate) |
| Accepted relationships | 27: 12 `directly_owns`, 8 `founded_by`, 7 `controls` |
| Evidence documents | 487: 454 `third_party_assessment`, 33 `wikidata_referenced_statement` |
| Organizations (legacy table) | 78, all with a funding type, none with a parent link, none researched |
| `source_metadata` rows | 0 |
| `country_resources`, `trade_flows`, `commodity_prices` | 0 each. Manual importer scripts exist for trade and commodities; nothing runs them, and nothing fills `country_resources` |

Root causes, all structural:

1. Only two tiers can accept a fact automatically: Wikidata statements that carry a reference, and
   SEC EDGAR Exhibit 21 subsidiary lists for four hard-coded parent companies
   (`1437107` Warner Bros. Discovery, `1166691` Comcast, `1564708` News Corp, `1564709` Fox Corp).
   Everything else (LittleSis, MBFC ownership, unreferenced Wikidata, ads.txt) is created as a
   candidate and waits for a human review queue that nobody operates. 433 of 452 candidates are
   `directly_owns` claims whose only evidence is catalog or third-party material, which the policy
   correctly refuses to accept ("catalog or generated evidence cannot establish an accepted fact").
2. Entity resolution matches on external identifiers only, never on names. That is safe but it
   fragments the graph: a LittleSis entity and a Wikidata entity for the same company never merge
   unless one of them records the other's identifier. 660 legal entities exist for 242 outlets.
3. Rust now runs the funding adapters in `thesis-server/src/funding_job.rs` and nonprofit revenue
   ingestion in `nonprofit_job.rs`. Optional IRS 990-PF and curated FARA inputs report blocked when
   unconfigured. The Rust tests cover parser rules and redirect policy; production provider responses
   and end-to-end database writes have not been exercised for these adapters.
4. Funding and bias values in the UI mostly come from the RSS catalog fields and a 34-entry
   hand-curated table (`KNOWN_ORGS`, saved as `assets/known_orgs.json`), not from evidence.
5. The "material interest" analysis reads three tables that are empty in practice, then asks an LLM to
   write conclusions from near-empty context. Two manual importers exist (`import_oec_trade.py`, a
   roughly 200 MB HS4 bilateral trade CSV from the pyOEC GitHub repository, and
   `import_unctad_commodities.py`, a commodity price CSV from the `datasets/commodity-prices` GitHub
   repository); neither runs automatically and nothing loads `country_resources`. Both source URLs are
   third-party repositories that may be stale. Using empty context to produce conclusions is the
   opposite of the product rule (no fabricated conclusions).
6. The ownership graph pipeline order is fragile: a startup task chain with leader election,
   an interval guard stored in `wiki_index_status`, and per-source try/except that records
   "partial" runs.
7. The Wikidata walk starts only from publication entities that already carry a `wikidata_qid`
   identifier (`_load_wikidata_seeds` in `evidence_ingest.py`). The catalog supplies a QID for 10 of
   261 sources, so the main automatic acceptance path reaches very few outlets (audit F1, plan 10).
8. Approving a candidate needs `SCOOP_MATERIALIZE_TOKEN` plus an `X-Scoop-Reviewer` header, and no
   frontend screen calls the endpoint, so nothing gets reviewed (audit F2).
9. Planned primary sources cover the US and UK, which are 27 percent of a catalog spanning 126
   countries (audit F3).
10. Funding is one catalog label per outlet. No predicate links a funder to an outlet, and nothing
    stores an amount, a period, or a revenue share (audit F4).

## 4. Target design

Principle: keep the evidence spine and acceptance policy; change what feeds it and how results are
shown.

### 4.1 A visible confidence ladder

The ladder makes unreviewed data visible. The review queue in 4.7 is how items move up it.

Replace "accepted or invisible candidate" with four user-visible tiers, computed from existing data:

1. `verified`: accepted relationship (registry or cited statement passed the gate).
2. `cited`: a candidate whose evidence is a cited third-party statement (for example a referenced
   Wikidata statement that failed another gate, or two independent catalog sources agreeing).
3. `reported`: a candidate from one crowd-sourced or assessment source (LittleSis, MBFC, catalog).
4. `unknown` / `not researched` / `chain incomplete`.

The API returns the tier and the evidence summary for every ownership or funding statement. The UI
always labels the tier. Nothing in `reported` is called a fact. The acceptance policy still decides
`verified`; the ladder only makes weaker evidence visible and honest. This answers the owner's
complaint that most data is invisible while keeping the trust rules.

### 4.2 Wider, live ingestion

First, find QIDs. A QID discovery job runs before the Wikidata walk. For each catalog outlet
without a QID, query Wikidata (SPARQL) for items whose official website (P856) host equals the
outlet's normalized domain. One match attaches the QID as an identifier bridge. Zero or several
matches go to the review queue (4.7). Reviewed QIDs are written back into the catalog file so later
runs start from them. Record the share of catalog outlets with a QID before and after; it caps every
later ownership number.

Then run these adapters live, with caching and a run ledger, in priority order of yield:

| Source | Gives | Auth | Notes |
| --- | --- | --- | --- |
| Wikidata (SPARQL and entity JSON) | owner (P127), parent (P749), founder (P112), CEO (P169), proportion qualifier (P1107), identifiers | none | Existing logic; add identifier bridges (LEI, SEC CIK, OpenCorporates, LittleSis) and confirm property ids against Wikidata at build time |
| GLEIF | legal-entity direct and ultimate parent relationships | none | Free API. Highest-value upgrade: parent relationships come from regulated filings |
| SEC EDGAR | Exhibit 21 subsidiary lists, company facts | User-Agent with contact | Replace the four hard-coded CIKs with CIKs discovered from GLEIF and Wikidata for US-listed owners |
| Companies House (UK) | persons with significant control, officers | API key | Optional; ledger records `blocked` without a key |
| IRS 990 / ProPublica Nonprofit Explorer | nonprofit funding, grants, compensation | none | For nonprofit and public-media outlets |
| USAspending, FCC | government awards, broadcast ownership and political files | none | FCC for US broadcasters |
| ads.txt and sellers.json | ad supply chain | none | Candidate-only by policy |
| LittleSis bulk, MBFC dataset | crowd-sourced relationships, bias and factuality labels | none | Candidate-only; labelled `reported` |
| SEC Schedules 13D and 13G (structured XML required since 2024-12-18) | holders above 5 percent of a class of a listed media parent | User-Agent with contact | `registry_filing`; gives `owns_equity_in` with a percentage |
| SEC DEF 14A proxy statements | beneficial ownership tables, voting power by share class | User-Agent with contact | Separates voting control from economic interest (dual-class companies); gives `controls` |
| `mdiplo/Medias_francais` (France) | seven TSV tables with share percentages per edge | none | ODC-By 1.0; import with attribution; `third_party_assessment` (`reported` tier); also a fixture for interest math |
| Euromedia Ownership Monitor, public database | direct and indirect owners of more than 3,000 EU outlets | none | Public tier only; the registered full database is out of scope (licence rule, 4.9); `reported` tier |
| Media Ownership Monitor, State Media Monitor | owners in about 30 countries; state media model per outlet | none | No published licence: show as cited links on the outlet page, do not bulk import (4.9) |

Each adapter is a small module: `fetch` (HTTP with timeout, cache, conditional requests, polite
rate limit, exact User-Agent), `parse` (pure, tested on captured fixtures), `write` (idempotent
spine writes). The shared writer already exists in spirit (`get_or_create_document/snapshot/
observation/claim`); rewrite it once in Rust with typed ids and content-hash ids.

### 4.3 Entity resolution that can merge safely

Keep external-id matching as the only automatic merge rule. Add a second, explicit tier:

- Identifier bridging: when a source record carries another source's identifier (Wikidata QID with a
  LEI or CIK; GLEIF record with a QID), attach it so entities merge by id.
- Name-and-context candidates: propose merges (same normalized name plus same jurisdiction or same
  domain) into the existing `entity_resolutions` table with status `candidate`; show them in the
  review queue (4.7); never merge automatically. Record how many proposals exist so the backlog is visible.

### 4.4 Funding and bias

Owner decision (2026-10-02): funding is modelled as a revenue mix plus funder links, not one label.
The catalog `funding_type` mixes ownership ("Independent", "Trust-owned") with money, so it becomes
a fallback assessment only.

Revenue streams. One claim per stream with an amount or share (ranges allowed, never midpoints), a
period, and evidence. Stream enum: `advertising`, `subscriptions`, `individual_donations`,
`foundation_grants`, `government_appropriation` (including licence fees), `state_advertising`
(including government contracts), `owner_subsidy`, `platform_payments`, `services_and_events`,
`foreign_principal_payments`. Predicate `revenue_share` (subject outlet or operating company, value
the stream and share, qualifiers period and currency). The UI shows a revenue bar per outlet with
the tier on each segment and an explicit `unknown` share.

Funder links. Predicate `funded_by` (subject outlet or owner, object funder entity, qualifiers
amount, currency, period, purpose). Evidence classes and sources:

| Source | Gives | Class | Notes |
| --- | --- | --- | --- |
| IRS Form 990 XML (IRS bulk downloads) and ProPublica Nonprofit Explorer API v2 (`GET /organizations/:ein.json`) | revenue streams for nonprofit outlets: total revenue, contributions and grants, program service revenue | `government_record` | Prefer the IRS XML (public domain); ProPublica as a lookup aid under its data terms. The recipient's 990 does not publish donor names |
| IRS 990-PF grants paid (same XML) | foundation grants to an outlet's EIN, with amount and purpose | `government_record` | Funder-side lookup: this is where funder names come from |
| FARA eFile supplemental statements | payments from a foreign principal, and payments it makes to US outlets for advertising and printing | `government_record` | PDF only; start with a curated set of registrants (for example registration 3457, China Daily Distribution Corp.) |
| USAspending | federal awards to outlets and owners | `government_record` | |
| Wikidata P8324 (funder), P2770 (source of income) | cited funder and income statements | `wikidata_referenced_statement` when referenced | Same acceptance rule as P127 |
| Gates Foundation committed grants | grants since 1994 with amount and purpose | cited link only | No published licence (4.9) |
| State Media Monitor funding factor | "predominantly state-funded" (state support at least 50 percent of budget) | cited link only | No published licence |

Funding transparency is rated, not scored. See plan 07 3.2: a 0 to 5 disclosure rating replaces the
funding risk axis.

- `bias_rating`, `factual_reporting` come from claims. A catalog value or an MBFC
  label is an assessment attributed to its source (`asserted_by`), shown as "MBFC rates this outlet
  center-left", never as the outlet's verified property. Priority when several exist: accepted
  claim, then curated table, then catalog, then absent. Keep one function that computes the
  displayed value and its provenance, tested.
- MBFC label mapping to preserve (from the Python): bias: `left`, `leftcenter`/`left-center` to
  `left-center`, `center` and `least biased` to `center`, `rightcenter`/`right-center` to
  `center-right`, `right`, `satire`, `pro-science` to `center`, `conspiracy` and `questionable
  sources` to `conspiracy-pseudoscience`. Factuality: `very low`, `low`, `mixed` and `mostly factual`
  to `mixed`, `high`, `very high`. Names are normalized by lowercasing and stripping everything
  except `a-z0-9` and spaces, then collapsing spaces. Dataset URL base
  `https://huggingface.co/datasets/zainmujahid/mbfc-media-outlets/resolve/main` with files
  `factuality.csv`, `bias.csv`, `ownership.csv` (CC BY 4.0; credit it in the UI). MBFC data carries
  provenance `mbfc_dataset_v1` and weight 0.15 in credibility scoring.
- Do not infer a person's political leaning from their employer's outlet bias and show it as a
  property of the person. The Python did this (`attach_mbfc_to_reporters`,
  `compute_weighted_mbfc_bias`: employer weights 1, 0.5, 0.25 by recency; `high` confidence when the
  top label holds more than 70 percent of weight). Keep, if at all, as an outlet-association label
  on the reporter page ("works at outlets rated X"), not as `political_leaning`.
- The funding-versus-bias statistic stays (`thesis-funding-bias`): pre-registered methodology,
  contingency table, Cramer's V, limitations, and the fixed caption "correlation shown, not proven
  causation". Change its inputs: use the derived ownership category (4.8) and the dominant revenue
  stream (above), each with its provenance tier, instead of two catalog labels. Merge or drop
  categories whose expected cell count is below 5 and report what was merged. Show the input tiers
  next to the result. This is a methodology version bump.

### 4.5 Material interest: decide, then either feed it or remove it

Intent: warn readers when an outlet's owners or a country's economic ties may colour coverage, using
trade flows between mentioned countries, GDELT economic events (CAMEO root codes 1 to 6
cooperation, 7 to 13 conflict, 14 to 20 economic), country resources, commodity prices, and the
outlet's owner interests.

Problem: the three data tables are empty because their importers are manual and unscheduled, so the
analysis can only be an LLM guess.

Owner decision (2026-10-01): keep material interest and make it a fully featured feature. Design it
as deterministic conflict and context signals with real data, with the model limited to summarizing
those signals with citations. Earlier recommendation, still the safe first step: ship only the parts with real data now
(owner interests from accepted ownership, GDELT event context from stored events) and present
trade and commodity context as `source unavailable` until an importer exists. If a trade importer
is wanted, use a public bilateral trade dataset (for example UN Comtrade or the OEC) with a loader
that records source, year and licence, and a commodity price loader (World Bank pink sheet or UNCTAD).
The LLM step may only summarize provided facts and must cite them; it must not add facts.

Output: typed disclosure signals (audit section 6), each with a source, tier and denominator, built
in this order of data availability:

1. `owner_overlap`: a canonical organization name mentioned in the text matches an owner in the
   outlet's ownership chain. The signal records the matched span, depth, accepted/cited tier, and
   whether the owner is ultimate.
2. `funder_overlap`: a canonical funder name mentioned in the text matches an evidence-backed
   `funded_by` edge for the outlet or one of its owners. Provenance comes from the stored source
   document; accepted claims are `verified`, candidates are `cited`.
3. `foreign_principal`: a matched FARA supplemental-payment record is classified separately from
   ordinary funder overlap.
4. `country_context`: the text mentions at least two countries and stored GDELT economic events
   (root codes 14–20) are found between those countries in the last 90 days. Each result includes
   its event title/URL and event provenance. The API reports incomplete funding/FARA/GDELT coverage
   separately from matches; trade and commodity context remain unavailable until a loader exists.

Matching currently uses canonical names, not aliases. No match is not proof that no relationship
exists. The API returns `signals[]` per article and per outlet; the frontend disclosure box remains
pending plan 08. No signal means no box, not an empty claim.

### 4.6 Atlas

Keep the current endpoints and semantics (graph bounded to 350 nodes and 1,500 edges, directory
first, cursor paging, dossier sections, ownership chain, controls rollup, sibling-via-owner, six
corpus measurements, export as JSON or CSV). Work needed:

- Finish and verify `graph`, `stats`, `index`, `export`, `media-measurements`, `funding-bias` against
  real data, then test with the frontend.
- Replace `Value` and free-form schemas in these responses with typed structs so the OpenAPI shape is
  real.
- Move projection, dossier, ownership context, and proof-bundle logic out of `thesis-api` into the
  domain crate (`thesis-evidence` or a new `thesis-atlas` once it has two users).
- Proof bundle: keep BODS, PROV-O, RO-Crate, manifest with file hashes, human report, deterministic
  zip. Drop the Python `json.dumps` byte layout; use canonical JSON (sorted keys, compact) because
  the bundle only needs to be self-consistent, not match Python.

### 4.7 Review queue (owner decision 2026-10-02)

Prior art: OpenSanctions `nomenklatura` (candidate pairs from a blocking index, an interactive
judgement screen, judgements stored in a resolver and folded in on every re-run) and the
FollowTheMoney statement model (`external` statements pending human approval, `first_seen` and
`last_seen` per value).

- One queue for claim review, entity-merge proposals (4.3), QID matches (4.2) and reporter alias
  links (plan 06). Keyboard driven: accept, reject, unsure, skip, next.
- Each item shows the claim, the observation excerpt and locator, a link to the stored snapshot,
  and which policy gate it failed.
- Accept sets `entailment = reviewed_yes` with the reviewer, then runs the existing
  materialization.
- Attach evidence: the reviewer pastes a URL (annual report, registry page, own-site page). Scoop
  fetches it through `safe_http`, stores document and snapshot with the chosen source class, links
  an observation with the excerpt the reviewer marks, and evaluates the claim again. This is the
  only way a catalog-only candidate becomes verified: 433 of the 452 measured candidates have only
  catalog or third-party evidence, which the policy rejects even after review.
- Judgements (`accept`, `reject`, `unsure`) are stored keyed by claim id or entity pair, with
  reviewer and time. Re-ingest never asks again about a judged item, and a rejected claim stays
  suppressed until new evidence arrives.
- Order by impact: how many catalog outlets would move from `reported` to `verified`, or get a
  complete control chain, if the item were accepted.
- Batch accept: all statements from one evidence document in one step.
- Auth: the operator identity comes from `SCOOP_OPERATOR` (plan 01). Review and materialization
  routes accept it from loopback clients only. `SCOOP_MATERIALIZE_TOKEN` plus `X-Scoop-Reviewer` is
  still required for any non-loopback client.
- An LLM may pre-label entailment as `suggested_entailment` with the excerpt it relied on. It never
  sets `reviewed_yes`.
- The ingestion status page shows backlog size and items reviewed per week.

### 4.8 Derived ownership category (owner decision 2026-10-02)

Replace the hand-typed catalog `ownership_label` with a category computed from the ownership chain.
Categories follow Ground News: `media_conglomerate`, `private_equity`, `wealthy_private_owner`,
`government`, `other_corporate`, `independent`. `independent` means no other party holds more than
5 percent (the Schedule 13D threshold). The computation reads accepted and cited links, records which
tier decided it, and is one tested function. When the chain is incomplete, the API returns the
catalog label with `source: catalog` and the UI marks it as a catalog value. Never infer a category
from a partial chain.

### 4.9 Data licences (owner decision 2026-10-02)

The repository is MIT. Allowed: data that requires attribution at most.

- Committed fixtures and assets: CC0, public domain, CC BY, ODC-By only. Credit each source in the
  UI and in the metadata file next to the data in `backend/data`.
- Share-alike data (LittleSis; confirm its licence at import) is fetched at run time into the local
  database and never committed.
- Euromedia Ownership Monitor: public database only; the registered full database is out of scope.
- Sources without a published licence (Media Ownership Monitor, State Media Monitor, Gates grants
  spreadsheet): cited links shown to the user, no bulk import, unless the publisher grants reuse.
- Every import records source, retrieval time, version and licence in its run ledger row.

## 5. Behavior rules to carry (from the Python, reviewed)

Acceptance and spine (already implemented in Rust, listed so the spec stands alone):

- Policy version `evidence-policy/2.0`. Evidence classes are decided from each observation's linked
  document `source_class`. An observation counts only if `entailment = reviewed_yes` and a reviewer
  is recorded. Independent evidence roots are counted after resolving document lineage (a document
  derived from another counts as one root; cycles resolve to themselves).
- Default policy allows `registry_filing`, `government_record`, `court_record`, `audited_statement`,
  `own_site`, `article_structured_data`. Catalog-only classes (`catalog_metadata`, `generated`,
  `third_party_assessment`, `model_general_knowledge`) cannot establish a fact unless the predicate
  sets `permits_catalog_only` (only `bias_rating` and `factual_reporting` do).
- `owns_equity_in`, `directly_owns`, `controls`, `ultimate_control` accept registry classes plus
  `wikidata_referenced_statement`; `ultimate_control` also needs a complete accepted control path.
- Direction: for ownership claims the subject is the owned entity and the object is the owner.
- Claim ids are `claim_` plus the first 32 hex of the SHA-256 over the canonical JSON of subject,
  predicate, object, value, qualifiers and method version. Ids for documents, snapshots (by content
  hash) and observations are deterministic so re-runs deduplicate.
- A new claim that contradicts an accepted relationship opens an adjudication item and is not an
  error. Contradiction classes that do not conflict: `compatible`, `temporal_successor`,
  `different_relation`, `different_share_class`.
- Lifecycle states are separate from acceptance: `current`, `historical`, `proposed`, `pending`,
  `disputed`, `rejected`, `superseded`.
- Ownership percentages are exact decimals or ranges; a range never becomes a midpoint.

Wikidata handling to keep:

- Statements read: P127 (owned by) and P749 (parent organization) become `directly_owns`; P112
  (founded by) becomes `founded_by`. P169 (CEO) is not read (2026-10-21): a chief executive is
  not control, and `controls` feeds ownership chains and `ultimate_control`. P1107 (proportion) gives the
  percentage. A statement with a non-empty `references` block is `wikidata_referenced_statement`
  and auto-accepts; one without is `third_party_assessment` and stays a candidate. One document and
  snapshot per statement, because citation status differs per statement.
- Walk ownership ancestors only, depth at most 3, from catalog outlets. Visited items are tracked to
  stop cycles. Re-runs must not duplicate (deterministic ids).

EDGAR Exhibit 21: find the latest 10-K, locate the exhibit 21 link (an `href` containing `ex21` or
`ex-21` ending `.htm` or `.html`), strip tags, find the header pair "entity name" and "country or
state of ...", then read alternating name and jurisdiction tokens. Free-form HTML varies, so keep
fixtures from several filers and test the parser on all of them. SEC requires a descriptive
User-Agent with contact information.

ads.txt: the exact publisher domain, seller account id, DIRECT or RESELLER, and capture time are
kept; maximum file size is enforced; the adapter never accepts anything automatically.

### 5.1 Legacy funding research capture

The rules below record `funding_researcher.py`; they do not approve Python deletion
or make catalog/text/AI output accepted evidence. `test_funding_researcher.py`
covers the legacy merge and lookup behavior. The native company-fact selector
is shared with that caller.

- Wikipedia ownership patterns, tried in order, are `owned by ([A-Z][A-Za-z\s&]+)`,
  `subsidiary of ([A-Z][A-Za-z\s&]+)`, `parent company (?:is )?([A-Z][A-Za-z\s&]+)`,
  and `acquired by ([A-Z][A-Za-z\s&]+)`. Matching is case-sensitive. Funding text
  checks are lowercase, in order: `non-profit`/`nonprofit`, `public broadcasting`,
  then `state-owned`/`government-funded`. These produce `non-profit`, `public`,
  and `state-funded`, respectively.
- Ownership-change text splits after `.`, `!`, or `?` followed by whitespace.
  Keep the first three sentences containing `acquired`, `acquisition`,
  `agreed to be sold`, `merged`, `merger`, `spin-off`, or `spun off`.
  Pending transaction text must not become completed ownership.
- Organization matching removes complete Inc/LLC/Corp/Corporation/Company/Co/
  Ltd/Limited tokens, case-folds, replaces comma/period/semicolon/colon with
  spaces, and collapses whitespace. A ProPublica exact normalized match passes.
  A single-token non-exact query passes only for a 2–4 ASCII-letter uppercase
  acronym matching the candidate's first token. Multi-token matches pass for
  containment in either direction or token-set Jaccard overlap at least 0.5.
- SEC reads only USD units. Prefer 10-K facts, then rows with period-end dates,
  then the greatest `(end, filed)` key, preserving the first input tie. Revenue
  tag priority is `RevenueFromContractWithCustomerExcludingAssessedTax`,
  `Revenues`, `SalesRevenueNet`; assets use `Assets`. The shared Rust selector
  preserves missing/null/empty/zero behavior.
- Merge order is known table, Wikipedia, Wikidata, SPARQL fallback, ProPublica,
  SEC. Known identity/funding/parent fields win when supplied. Wikipedia fills
  missing parent/funding/description and sets its URL/change text. Wikidata
  supplies relation lists and fills missing identity/type/parent/site/proportion.
  SPARQL fills missing identity fields but replaces nonempty relation lists.
  ProPublica is skipped for known commercial organizations and human/person
  types; otherwise its EIN/revenue may replace values. SEC sets CIK, fills
  missing EIN/type/funding, and uses revenue then assets only when revenue is absent.
- Legacy keyword conflicts compare lowercase topic text with lowercase owner/
  parent labels using substring matches for oil, gas, petroleum, defense,
  military, pharma, pharmaceutical, bank, finance, telecom, media, insurance,
  healthcare, tech, technology, real estate, and retail. They emit an unsupported
  `high` severity; do not port that judgement as accepted evidence. Section 4.5
  replaces it with cited disclosure signals.
- Missing AI-enrichment fields are org_type, parent_org, ownership_percentage,
  funding_type, annual_revenue, media_bias_rating, and factual_reporting. The
  saved prompt remains in plan 04 assets. Legacy AI output is non-authoritative;
  it must not fill source-grounded ownership, advertisers, donors, or stakes.

## 6. Milestones

1. Spec capture complete (section 7) and fixtures gathered (licence rule 4.9).
2. QID discovery job (4.2). Measure the share of catalog outlets with a QID before and after; this
   is the baseline for milestone 3.
3. Typed spine writer and run ledger in Rust; Wikidata ingestion with identifier bridges; GLEIF
   ingestion. Target: at least 60 percent of catalog outlets with a verified or cited owner (state
   the baseline measured on the owner's database first).
4. Review queue (4.7) with judgements, attach evidence, loopback operator auth; entity-resolution
   and QID proposals flow into it.
5. Confidence ladder in the API and dossier; frontend shows tiers. Derived ownership category with
   catalog fallback (4.8).
6. EDGAR driven by discovered CIKs, 13D/13G and DEF 14A; IRS 990 and 990-PF; FCC for broadcasters;
   `Medias_francais` and the EurOMo public tier.
7. Funding model (4.4): revenue streams, `funded_by`, FARA curated set, USAspending; funding-bias
   methodology bump.
8. Atlas endpoints finished, typed and verified; proof bundle simplified.
9. Material interest disclosure signals (4.5): `owner_overlap` first, then `funder_overlap`,
   `foreign_principal`, `country_context`.

## 7. Capture checklist (must be complete before Python is deleted)

- [x] Acceptance policy table and rules (this plan section 5; code is in `thesis-evidence`).
- [x] Spine id and hashing rules (section 5).
- [x] Wikidata, LittleSis, MBFC, EDGAR, ads.txt behavior (sections 4, 5).
- [x] MBFC mapping tables and dataset URLs (section 4.4).
- [x] `KNOWN_ORGS` data saved to `assets/known_orgs.json` (34 outlets).
- [x] LittleSis bulk format: `entities.json.gz`, `relationships.json.gz` at
      `https://littlesis.org/database/public_data`; relationship categories 1 to 12 (position,
      education, membership, family, donation, transaction, lobbying, social, professional,
      ownership, hierarchy, generic). `littlesis_job` ingests categories 10 and 11 as
      `directly_owns` and, since 2026-10-21, category 5 donations as `funded_by`, all as
      `third_party_assessment` candidates. Licence confirmed as CC BY-SA 4.0 from the API metadata.
- [x] Primary-source field mappings for GLEIF, Companies House, IRS 990 XML, USAspending, FCC,
      sellers.json, sponsorship, and article evidence have fixtures and parser/adapter tests. The
      pure parsers use `thesis-ingest` through PyO3. Python still owns provider HTTP retrieval and
      candidate database writes. Companies House authenticated response parity remains unverified.
- [x] `funding_researcher` lookup patterns, matching thresholds, SEC fields, merge
      priority, conflict keywords, and missing-field list are captured in section 5.1.
      The enrichment prompt is saved in plan 04 assets. Legacy tests remain until
      native source/merge parity and the deletion gates pass.
- [x] SEC USD fact selection uses shared `thesis-ingest::sec_facts` from Rust and Python:
      prefer 10-K rows, then dated rows, then greatest `(end, filed)`; first input wins ties.
      Missing annual end dates fall back to annual filing dates, not a quarterly input row.
      Revenue tag priority and null/empty/zero handling have Rust regressions.
- [ ] `entity_backfill` rules: one publication entity per catalog source (first config per base name
      before ` - `), `rss_catalog_key` external id equals `outlet:` plus the first 12 hex of the
      SHA-1 of the casefolded name (implemented in `thesis-search::entity_id`), domain and Wikidata
      identifiers attached, publisher-type organizations merged on exact domain, ambiguous cases open
      an adjudication item.
- [ ] `funding_bias_analysis` methodology v1 versus v2 differences (Rust runner owns v2).
- [ ] Six corpus measurements: definitions, denominators, method versions (already in Rust
      `media_measurements`; add a spec sentence per measurement).
- [ ] Python tests for the area: `test_evidence_policy`, `test_evidence_export`,
      `test_ownership_math`, `test_claim_comparison`, `test_proof_suite_registry`,
      `test_clean_room_scanner`, entity and ingest tests. Port or summarize each.
- [ ] Proof-suite corpus (20 public cases, captures, reviewer gate): Rust validation and the
      `thesis-db` replay now use production adapters, claim review, acceptance, and materialization.
      The `thesis-proof-replay` command creates and migrates a disposable SQLx database, then checks
      aggregate counts, six measurements, and the CNN dossier API. Release mode remains blocked
      until independent reviewers approve the pending manifest cases and the native command passes.
      Keep both Python workflows until then.
- [ ] Field mappings and fixtures for the new sources: Wikidata P856 domain match, 13D/13G XML,
      DEF 14A ownership tables, 990 and 990-PF XML, FARA supplemental statements,
      `Medias_francais` TSV, EurOMo public records.

## 8. Decisions

Decided (2026-10-01): material interest stays and becomes fully featured (4.5).

Decided (2026-10-02, audit `10-feature-gap-audit.md`):

- Review: review queue with loopback operator identity and attach evidence (4.7).
- Licences: attribution-only data allowed under the rules in 4.9.
- Funding: revenue streams plus `funded_by` (4.4).
- Ownership label: derived category with catalog fallback (4.8).

Decided by the owner (2026-10-02):

- Show the `cited` and `reported` tiers in the UI, always labelled (4.1).
- Companies House is optional: the adapter runs when `COMPANIES_HOUSE_API_KEY` is set and records a
  `blocked` run naming the variable when it is not. The same rule applies to every keyed source.

Resolved (2026-10-02, owner delegated to best judgement):

- Reporter political leaning is never derived from outlet labels or stored on a person. The reporter
  page may say "works at outlets rated X by MBFC", attributed, on the outlet association only.
  Reason: an employer's rating is not a fact about the person.
- The proof suite (20 public cases) stays as data and as a Rust replay test that runs in CI (plan 08
  decision 2). Its human reviewer gate becomes documentation of method for the thesis, not a
  release requirement. Reason: the replay is a cheap regression oracle; a manual sign-off on every
  release would block work without adding checks the test does not already make.
