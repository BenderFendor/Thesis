# Plan 06: Reporters and byline identity

Parent: `00-master-plan.md`. Priority: high. Depends on plans 01, 02 (article persistence) and 05
(ownership for shared-owner detection).

## 1. Intent

Show, for each article and outlet, who wrote it; give each real journalist one stable profile
(identity, outlets over time, co-authors, topics, public profile links); attach only evidence-backed
facts; and say plainly when a byline could not be resolved to a public person.

Product rules that apply (see master plan section 3): no fabricated profile text, no judgment about
named people without evidence, tiers of confidence are visible, "unmatched" is a valid answer.

## 2. What exists

Python (about 7,000 lines across `reporter_*`, `entity_wiki_service`, `wiki_indexer` parts):
a startup chain of repair stages followed by an indexer. Rust: byline summary, career timeline and
shared-owner findings in `thesis-server/src/providers/wiki/enrichment.rs`, a reporter indexer in
`providers/wiki/indexer.rs` (1,673 lines), dossier reads in `thesis-api::wiki`, and a reporter
scorer in `providers/wiki/scorer.rs`. These are literal ports. A real defect was found in this effort:
the dossier route returned 500 for any reporter with byline data because the ownership query had an
invalid `GROUP BY` (fixed). The code path had never run with data.

Production scale (from the Python docs): about 156,000 articles and 55,893 `article_authors` rows.
Measured in the scratch database: 8,957 articles, 5,252 with an author string, 17 reporters,
2 byline links (the link table is filled only by a worker that had not run).

## 3. Why it works badly (root causes)

1. Identity keyed by a normalized name string, scoped per RSS feed entry. The same person gets one
   row per feed variant (for example "The Guardian" and "The Guardian - UK") and per syndication
   client. The Python documents 375 duplicate-name groups and 399 excess rows.
2. Raw byline text becomes a reporter row. Bylines carry several authors ("A and B", "X, Y and Z"),
   agency credits ("Gene Johnson, Associated Press"), titles, emails ("BY DASHAN HENDRICKS Business
   content manager hendricksd@jamaicaobserver.com"), and live-blog annotations ("(earlier) Lucy
   Campbell"). 1,343 composite rows and about 350 dirty rows existed.
3. Five band-aid stages run at every startup, each an "audit recommendation": outlet repair for a
   `feedburner.com` collision, name cleanup, agency flag, composite split backfill, duplicate merge.
   Order matters ("cleanup before merge") and each is stateful.
4. Resolution against Wikidata is name search plus weighted scoring, and anything below the
   threshold falls back to a "local byline profile" with generated-looking sections.
5. The "deep dossier" has sections about named people that need strong evidence and rarely have
   any: `topics_avoided`, `advertiser_alignment`, `controversies`, `revolving_door`. In the schema
   they default to `analysis: null, confidence: low`. These are risky to present and were mostly empty.
6. Political leaning is derived from the employer outlet's MBFC rating and stored on the person.

## 4. Target design

Model the problem as three layers so no repair stages are needed.

```text
byline_observation  (one per article x author string; immutable; raw text kept)
   -> parsed authors (pure function: split, clean, agency context)
      -> author_alias (normalized name + outlet scope; many observations)
         -> reporter (a resolved person, optional; one per real person)
```

- Structured authors come first (owner decision 2026-10-02). The article head metadata job (plan
  02 section 6) fetches every new article's page head and records JSON-LD `author` entries (each
  Person or Organization with `name`, `url`, `sameAs`), `meta name="author"`, `link rel="author"`
  and `article:author`. Google's article markup guidance asks publishers for one `author` object per
  person, a `url` that uniquely identifies the author (or `sameAs`), and only the name in
  `author.name`, so where publishers follow it the authors are already split and carry profile
  URLs. Each structured author becomes a byline observation with `source = structured`. An author
  typed as Organization is a collective byline (wire or staff).
- When no structured author exists, the RSS byline is parsed once at ingestion by a pure function
  (`thesis-reporters::byline`), producing zero or more author names plus an optional agency context
  (`source = rss_byline`). Raw text is stored on the observation, so no data is lost and re-parsing
  is possible when rules improve.
- `author_alias` identifies "this name at this outlet". Same normalized name at different outlets
  stays separate until evidence links them (a shared profile URL, Wikidata QID, or the same author
  page). Duplicate rows by feed variant disappear because the scope is the outlet (the catalog base
  name before ` - `), not the feed entry.
- `reporter` exists only when there is identity evidence beyond the byline (author page, Wikidata
  match, repeated consistent byline across enough articles). Everything else is shown as an
  "unresolved byline" with its article list and outlet, which is honest and still useful.
- Aliases link to people by the S2AND pattern (Semantic Scholar author disambiguation): block
  aliases by normalized name, score pairs, then cluster. Pair features: identical author page URL,
  shared `sameAs` URL, co-author overlap, outlets in the same ownership family (plan 05), topic
  overlap, overlapping byline periods. An identical author URL or `sameAs` URL links automatically,
  because a common profile URL across author pages is the reconciliation signal Google documents.
  Weaker pairs above a threshold go to the shared review queue (plan 05 4.7) as alias-link items;
  judgements are stored so they are not asked again. This is what makes cross-outlet timelines
  possible under outlet-scoped identity.
- Agency and wire credits are never people. They are an exact, reviewed list (section 5.3), shown as
  "wire service" and excluded from person counts and the graph.
- Confidence tier is computed from evidence (section 5.4) and displayed. It is not stored as a
  guess.
- Remove the startup repair chain. A one-time migration converts existing rows into the new layers
  (and records what it merged), then the stages are deleted.

Crate: `thesis-reporters` with modules `byline` (parse), `identity` (alias and resolution rules),
`confidence` (tier rules), `wikidata` (candidate scoring), `profile` (assembly). Pure logic has no
I/O. The worker lives in the job supervisor (plan 01).

## 5. Behavior specification (carry these rules)

### 5.1 Byline parsing (pure; test with the examples)

1. Collapse whitespace. Empty input yields no authors.
2. Split on ` and ` (case-insensitive) and on `&`. These are unambiguous multi-author separators.
3. Peel a trailing wire-agency credit, either its own part ("... Anna Betts and agencies") or
   comma-attached to the last part ("GENE JOHNSON, Associated Press"). Record it as `agency_context`,
   never as an author.
4. Within each part, split on commas only if every comma-separated piece looks like a person name:
   one to four tokens, each starting with an uppercase letter and containing only letters, `'`, `.`,
   `-` (so `Senior Correspondent`, `Jr`, or `Associated Press` fail and stay attached as context).
5. A single name with a trailing agency segment ("Gene Johnson, Associated Press") yields one author
   plus context, `was_split = false`.
6. Agency segments (lowercase match): `associated press`, `ap`, `reuters`, `afp`,
   `agence france-presse`, `agence france-press` (typo present in the corpus), `bloomberg`,
   `bloomberg news`, `agencies`, `staff`, `guardian staff`.
7. Required cases: `ALANNA DURKIN RICHER and GENE JOHNSON, Associated Press` is exactly two people
   with context `Associated Press`; `X, Y and Z` with three names is three people; `John Smith, Senior
   Correspondent` is one person.

### 5.2 Name cleaning (conservative, reversible)

Applied to a single author name (never to a string that still contains ` and ` or ` & `):

- Remove a leading `BY ` (case-insensitive), a leading `(earlier)` or `(later)`, and a trailing email
  address.
- Remove a trailing role run only when the name starts with two or more ALL-CAPS tokens followed by a
  token that is not all caps (the Jamaica Observer shape). Never touch ordinary mixed-case names such
  as `Lucy Campbell` or `Van Der Berg`.
- Keep the original text on the observation. Cleaning an already clean name does nothing.

### 5.3 Wire and agency names (exact list)

Normalized (lowercase, collapsed whitespace) exact names: `ap`, `rt`, `sg`, `afp`, `reuters`,
`agencies`, `bloomberg news`, `associated press`, `the associated press`, `agence france-presse`,
`agence france-press`. These are collective bylines: excluded from person nodes and from the
coverage denominator, never merged with each other, and never given an `authored_by` claim to a client
outlet (that reads as "AP is employed by NewsNation"). Do not broaden this to heuristics, because
a false positive would hide a real journalist.

### 5.4 Confidence tiers (ordered rules; first match wins; then boosts)

A name must look like a person (has a person-like name) or the result is `unmatched` 0.10.

| Order | Rule | Tier | Score |
| --- | --- | --- | ---: |
| 1 | canonical author URL is a person-level profile and a verified author-page citation exists | verified | 0.95 |
| 2 | Wikidata match and journalism evidence, identity edges of 3 or more kinds, 1 or more claims | strong | 0.88 |
| 3 | identity edges of 3 or more kinds and 3 or more claims | strong | 0.85 |
| 4 | Wikidata match and 1 or more claims | strong | 0.80 |
| 5 | Wikidata match (journalism evidence) | strong | 0.78 |
| 6 | canonical author URL is a person-level profile | strong | 0.80 |
| 7 | verified byline evidence and 5 or more article observations | strong | 0.70 |
| 8 | 5 or more article observations and 1 or more claims | strong | 0.70 |
| 9 | 3 or more claims across 2 or more source types | strong | 0.75 |
| 10 | a Wikidata identity edge (strong 0.75) or a sameAs edge (likely 0.60) | strong or likely | 0.75 or 0.60 |
| 11 | 1 or more claims | likely | 0.50 |
| 12 | article observations: 3 or more 0.60, 2 is 0.55, 1 is 0.45 | likely | as listed |
| default | none | unmatched | 0.10 |

Boosts, capped at a score of 1.0: `+0.05` per extra source type beyond the first (max `+0.10`),
`+0.05` author page URL, `+0.05` Wikipedia extract, `+0.03` social links. Person-level URL rules:
path segments such as `author`, `authors`, `bio`, `by`, `byline`, `columnist`, `contributor`,
`people`, `person`, `profile`, `reporter`, `staff` count as profile hints; feed paths do not; example
and test hosts (`example.com`, `localhost`, `.invalid`, `.local`, `.test`) never count; Wikidata and
Wikipedia hosts are identity links, not author pages. Display labels: Verified, Strong, Likely,
Unmatched. A simpler ladder (verified, strong, likely, unmatched with five rules) is acceptable if the
owner prefers; keep the evidence summary visible either way.

### 5.5 Resolving a name to a Wikidata person

1. Search Wikidata for the normalized name (strip a leading `By`). Fetch up to 8 candidates.
2. Score each candidate: name similarity (sequence ratio, case-insensitive) weight 0.30; is a human
   (instance of Q5) 0.18; has a journalism occupation 0.26; employer overlaps the outlet (Jaccard on
   tokens) 0.14; article-context similarity 0.12 (embedding cosine mapped to 0 to 1 when an embedder
   is available, else token overlap). Subtract 0.4 if the occupations are only non-journalistic.
3. Journalism terms: journalist, reporter, correspondent, editor, columnist, writer, news, anchor,
   commentator, broadcaster, presenter. Non-journalist terms: researcher, scientist, physician,
   doctor, engineer, attorney, lawyer, musician, actor, actress, athlete, professor, teacher, artist.
4. Consider only candidates with a journalism occupation. `matched` if the best score is at least
   0.65 when there is a single candidate or 0.55 when there are several, and the lead over the next
   best is at least 0.08. Otherwise `ambiguous` with an explanation. If no journalist candidate
   exists, report "bylines are from a news outlet, not a known public entity".
5. Wikidata properties read for a match: P31, P106 occupation, P108 employer, P69 educated at, P27
   citizenship, P856 website, P2002 Twitter, P6634 LinkedIn, P2003 Instagram, P101 field, P1416
   affiliation, P102 party, P1142 ideology, P463 member of, P937 work location, P166 awards, P800
   notable works, P512 degrees, P1412 languages, P569 birth date, P19 birth place, P2031 and P2032
   work period. Use Wikipedia's summary endpoint for the lead text, keeping the URL as a citation.
6. A name that matches more than one stored reporter must not auto-link evidence (hundreds of
   duplicate normalized names exist); leave it unlinked and show it.

### 5.6 Enrichment sources: keep, change, drop

| Source | Decision | Reason |
| --- | --- | --- |
| Wikidata and Wikipedia | keep | public identity and bio with citations |
| Publisher author pages (profile scrape, JSON-LD, CMS endpoints) | keep, polite and cached | the only source that proves outlet-level identity |
| Wayback snapshots of author pages | keep as a citation fallback | stable evidence |
| OpenAlex | keep for academic-style authors only | low cost, clear scope |
| LittleSis affiliations | keep as labelled `reported` data | crowd-sourced; show tier |
| Web search and social-handle guessing | drop | unreliable, privacy risk, hard to cite |
| Awards and conference crawlers | defer | marginal value |
| MBFC-derived leaning on the person | drop (show outlet rating on the outlet) | not a fact about the person |

### 5.7 Profile sections

Keep descriptive, denominator-backed sections: outlets by first and last byline date with article
counts, co-authors with shared article counts, topics covered with counts, byline timeline, shared
ultimate owner across outlets (using plan 05 ownership chain, cycle-guarded, depth at most 12),
public profile links with their citations. Drop or hide until evidence exists: `topics_avoided`,
`advertiser_alignment`, `controversies`, and any statement that characterises a named person. The
"coverage comparison" across employers may remain only as counts and shares with the corpus window
shown.

### 5.8 Indexing cadence

Reporter data goes stale after 7 days; a failed item retries after 6 hours; delay between external
lookups is 0.3 seconds. Index in batches with a per-outlet option. Seeding from Wikidata SPARQL (20
employer labels per query, journalists with occupation journalist Q1930187) can bootstrap known
reporters for catalog outlets.

### 5.9 Legacy migration and source-adapter capture

These are migration contracts, not permission to run a global name merge or
delete the Python stages before the populated-data audit.

- `reporter_merge` considers active, non-collective, covered reporters with
  exactly equal normalized names. Winner order is descending article count,
  earliest created time (null last), then lowest ID. Re-point article-author,
  reporter-claim, and identity-edge links. Delete only redundant article-author
  collisions, retire the losing reporter as merged, and record its winner.
  The new outlet-scoped observation model must not reintroduce a global
  same-name merge as a steady-state operation.
- The five feedburner catalog entries now have publisher site URLs:
  The Atlantic - National and The Atlantic Wire use theatlantic.com;
  RealClearPolitics uses realclearpolitics.com; Breitbart uses breitbart.com;
  Ekathimerini uses ekathimerini.com. Confirmed in `backend/data/rss_sources.json`.
  Existing database misattributions still need the populated-data audit.
- Author profiles use a 15-second fetch, preserve the final URL/access status,
  and extract recursive JSON-LD Person nodes. Fields include name, job title,
  description, affiliation, sameAs URLs, and alumniOf names. Recognized title
  forms include `Name, Author at`, `Read All The Stories Written/Published by`,
  `Name: Read All The Stories ...`, and `Name: Read Latest News from`.
  HTML fallbacks use person-like H1 names and bio/biography/about classes.
  Do not carry the old Cloudflare bypass into Rust; blocked fetches stay blocked.
- CMS discovery tries WordPress
  `/wp-json/wp/v2/users?search=<name>&per_page=3`, then Drupal
  `/jsonapi/user/user?filter[name]=<name>`, with a 10-second request timeout each.
  A display name must contain the requested name case-insensitively.
  WordPress yields bio (0.7) and author URL/sameAs (0.8); Drupal yields bio (0.7).
  Shared queries and parsing now live in `thesis-ingest::reporter_cms`. Python
  calls them through PyO3 and retains its legacy HTTP/claim-store boundary.
  Native reporter enrichment fetches at most six unique article outlet origins,
  concurrently across outlets, using `SafeHttpFetcher` with a 1 MiB response cap.
  It exposes cited candidates as `activity_summary.cms_claims` and safe author
  links under `author_pages`; no accepted claim or identity-tier upgrade follows.
  Existing article-observed author links keep priority; displayed links cap at eight.
  Unsupported endpoints, unsafe URLs, non-JSON and non-200 results are logged and
  leave other candidates intact. No shortened-name retry or anti-bot bypass is added.
- OpenAlex search uses `GET https://api.openalex.org/authors?search=<name>&per_page=5`,
  timeout 15 seconds, a 1 MiB response cap, and a 7-day source cache. It captures
  ID/name, work/citation counts, institution, topics, and up to five yearly count
  records; cited candidates include affiliation (0.7), topic (0.6), work_count
  (0.8), and citation_count (0.8). Native use stays in
  `providers/entity_research/openalex.rs`: it requires a Wikidata-matched person
  and an explicit academic occupation. The transport accepts only HTTPS responses
  from the OpenAlex authors endpoint; a successful empty result is `missing`,
  while failed or malformed lookups are `unavailable`. Do not repeat this search
  in wiki reporter enrichment, whose request has no matched-identity/occupation gate.
- Wayback queries only article-page and CMS-derived `author_pages`, with a cap of
  eight unique candidates; it rejects non-HTTP(S), credentialed, IP-literal, and
  local-host targets. It uses `GET https://web.archive.org/cdx/search/cdx` with
  `url`, JSON output, limit 5, fields `timestamp,original,statuscode,digest`,
  and `filter=statuscode:200`; `SafeHttpFetcher` applies a 15-second timeout and
  a 256 KiB response cap, and valid JSON is cached for seven days. Matching,
  validated CDX rows are deduplicated by timestamp and exposed as cited snapshot
  claims under `activity_summary.wayback_claims`. `wayback_status` is
  `unavailable` when no candidate can be queried or all queries fail, `missing`
  after a successful query with no matching snapshot, and `available` when at
  least one cited claim is returned. The claim says only that the page was
  archived; snapshot content is not fetched and archive presence is not current
  employment, authorship, or accepted identity.
- The reporter-byline bridge picks greatest article published time then article
  ID per active, non-collective reporter. A person is keyed by scoop_reporter_id
  and linked to its domain-keyed outlet, not a headline-named organization.
  Capture time uses the article's publication time. The `article_byline` marker
  skips completed reporters; retries keep stable claim inputs. Rust article
  evidence supports this record shape, but the legacy bulk run is not yet replaced.
- Native career timelines merge first/last outlet byline dates and counts with
  named institutional affiliations, sorting dated entries first. Native
  shared-owner findings require two distinct outlets and deduplicate cited claims.
  Source: `providers/wiki/enrichment.rs` and its production-kernel tests.
- CMS native retrieval and shared parsing are implemented as described above.
  OpenAlex is already native in the gated entity-research path, while Wayback is
  now integrated into native reporter enrichment. The bulk byline bridge remains
  required before the Python reporter workflow can be removed. A live WordPress
  request proved retrieval and a cited author link; no live Drupal author response
  was verified.

## 6. Milestones

0. Measure the baseline on the owner's database (numbers to beat, below).
1. Byline parser, cleaner, agency list in `thesis-reporters` with the tests in section 5.1 to 5.3.
2. Schema migration: `byline_observation` (with `source` = `structured` or `rss_byline`, author
   URL, `sameAs` list), `author_alias`, link to `reporter`; migration of existing rows with an audit
   report of merges and splits.
3. Ingestion writes observations at article persistence time (plan 02); the article head metadata
   job adds structured authors when it completes.
4. Resolver and confidence rules with tests (section 5.4, 5.5) and a real-data run reporting how many
   aliases reach each tier.
5. Alias linking (section 4) with automatic links on identical author or `sameAs` URLs and review
   queue items for weaker pairs.
6. Worker in the job supervisor (plan 01), run ledger, stale and failure retry rules.
7. Frontend: unresolved bylines, tier badges, outlet-scoped profiles, removal of the
   `political_leaning` badge in `frontend/app/wiki/reporters/page.tsx` (plan 08).
8. Delete the startup repair chain and the Python rules after the capture checklist is ticked.

Numbers to beat (measure before milestone 1 and after milestones 3, 5 and 7):

| Measure | Python reference | Target |
| --- | --- | --- |
| Share of articles with at least one parsed author | not measured | report; rises after milestone 3 |
| Share of authors with a profile URL | not measured | report; rises after milestone 3 |
| Aliases at each confidence tier | not measured | report per tier |
| Duplicate-name groups within one outlet scope | 375 groups, 399 excess rows | 0 |
| Composite bylines stored as one person | 1,343 rows | 0 |
| Articles linked to a byline observation (scratch database) | 2 of 5,252 authored articles | all authored articles |

## 7. Capture checklist

- [x] Byline split, clean, agency rules and required cases (5.1 to 5.3).
- [x] Reporter source-verification feed counts and bounded RSS/Atom candidate extraction use the
      Rust parser; Python still fetches feeds and performs profile/source verification.
- [x] Confidence rules and boosts (5.4).
- [x] Wikidata candidate scoring, thresholds, properties (5.5).
- [x] Enrichment source decisions (5.6).
- [x] `reporter_merge` winner, retirement, link-repointing, and collision rules
      are captured in section 5.9; real migration outcomes remain unverified.
- [x] The five feedburner-collision catalog site URLs are corrected and checked
      in section 5.9. Do not drop legacy database repair until its audit passes.
- [x] Author-profile, CMS, OpenAlex, and Wayback request shapes, timeouts,
      accepted fields/page patterns are captured in section 5.9. Native CMS and
      Wayback enrichment are implemented; OpenAlex remains on the existing
      matched-person/academic-occupation-gated entity-research path.
- [x] Native career-timeline and shared-owner rules are captured in section 5.9
      and covered by the `providers::wiki::enrichment` tests.
- [x] The reproducible reporter-byline bridge contract is captured in section 5.9.
      Native article adapters support its record shape; bulk-run replacement is
      still required before deleting the Python stage.
- [x] Python splitter, cleanup, merge, agency, confidence and indexer tests reviewed;
      rules are captured in sections 5.1 through 5.9 and `test-triage.md`. The rebuilt-extension
      category/source/funding/reporter reference run passed 200 tests. Native workflow and
      representative-data migration gates remain separate.

## 8. Decisions

Decided (2026-10-02, audit `10-feature-gap-audit.md`): fetch every new article's page head for
structured authors (plan 02 section 6); alias links use the shared review queue (plan 05 4.7).

Resolved (2026-10-02, owner delegated to best judgement):

1. Drop `topics_avoided`, `advertiser_alignment`, `controversies` and any statement that
   characterises a named person until a claim with evidence exists. Reason: product rule against
   judgements about named people without evidence.
2. Outlet-scoped identity: the same name at two outlets is two aliases until evidence links them
   (section 4). Reason: removes the 375 duplicate groups at the root; profile URL linking restores
   cross-outlet timelines.
3. Keep the four display tiers (Verified, Strong, Likely, Unmatched) and implement the ordered rules
   in 5.4 as specified, with the evidence summary visible. Re-check the rules after the first
   real-data run reports the tier distribution (milestone 4). Reason: the rules are already written
   and tested in Python; simplify only on evidence.
4. Wikidata SPARQL seeding is a lookup index for resolution (5.5), not a source of reporter pages.
   A seeded journalist appears only after a byline in the corpus resolves to them. Reason: no
   profiles for people Scoop has never seen write anything.
