# Plan 10: Feature gap audit of the rewrite plans

Status: audit written 2026-10-02 against plans `00` to `09`; owner decisions recorded in section 8. Parent: `00-master-plan.md`.
Scope: features the owner reports as not working (ownership, funding, reporters, materialization),
what the plans miss about them, and public prior art the rewrite can use.

Method: read every plan; traced the code paths named below in `backend/app` and `backend/crates`;
counted fields in `backend/app/data/rss_sources.json`; checked external sources on 2026-10-02 (list
in section 6). Postgres was not running, so database counts are the scratch measurements already in
plans 05 and 06.

## 1. Findings

Each finding is a feature that cannot work even if the plans are carried out as written.

| Id | Feature | Why it fails | Evidence | Plan coverage |
| --- | --- | --- | --- | --- |
| F1 | Verified ownership | The Wikidata walk, the only automatic acceptance path besides four EDGAR CIKs, starts only from publication entities that already carry a `wikidata_qid` identifier. The catalog supplies a QID for 10 of 261 sources. | `_load_wikidata_seeds` in `backend/app/services/evidence_ingest.py`; catalog count | Plan 05 sets a 60 percent target but never says how QIDs are found |
| F2 | Claim materialization | `POST .../materialize` needs `SCOOP_MATERIALIZE_TOKEN` plus an `X-Scoop-Reviewer` header, and no frontend screen calls it. Observations also need `entailment = reviewed_yes`. Nobody can review, so 452 candidates stay candidates. | `thesis-api/src/claims.rs` (`authorize_materialization`); no match for `materializ` in `frontend/app` | Plan 05 makes candidates visible (4.1) and mentions "show them for review" (4.3) with no screen, workflow, or auth model |
| F3 | Coverage outside the US and UK | The catalog spans 126 countries. US (58) and GB (13) are 27 percent of sources. EDGAR, IRS 990, FCC, USAspending and Companies House cover only those two. | catalog count | Plan 05 4.2 lists only US, UK and global sources |
| F4 | Funding | Funding is one catalog label per outlet: Commercial 132, Independent 52, Non-profit 34, State-funded 20, Public 19, Trust-owned 2, State-affiliated 2. "Independent" and "Trust-owned" describe ownership, not money. No predicate links a funder to an outlet, and no field holds an amount, a period, or a revenue share. | catalog count; predicate list in plan 05 section 5 | Plan 05 4.4 keeps one displayed value with provenance |
| F5 | Paywall statistics | Nothing writes `articles.paywall_status` (the column default is `unknown`), and no catalog entry has a paywall field, so `is_paywalled` is false for all 261 sources. Blindspot paywall concentration and the observed ledger paywall rate cannot produce real values. | no writer in `backend/crates` or `backend/app`; `rg -c paywall rss_sources.json` is 0 | Not covered (plans 03 section 6 and 07 section 3.4 consume the field) |
| F6 | Reporter identity | Tiers 1 and 6 in plan 06 need a canonical author URL, and cross-outlet linking needs shared profile links. Ingestion stores only the RSS author string; article JSON-LD is read only on demand. With outlet-scoped aliases and no linking evidence, "outlets over time" and the career timeline stay empty. | plan 06 sections 4 and 5.4; `ingest.rs` | Not covered; plan 06 also has no "numbers to beat" (master plan 7.4) |
| F7 | Material interest | The owner chose "fully featured", but no frontend code calls `material-context`, the importers are manual, and the plan defines no output signals. | no match in `frontend/` | Plan 05 4.5 gives direction only |
| F8 | Funding-versus-bias statistic | Inputs are two catalog assessments (funding label and bias label), so it measures agreement between catalog fields. Two funding categories have 2 outlets each, too few for a chi-square based Cramer's V. | catalog count | Plan 05 4.4 keeps it unchanged |
| F9 | Reporter leaning badge | `frontend/app/wiki/reporters/page.tsx` (lines 114 to 124) renders `political_leaning`, which plan 06 drops. | file | Plan 08 section 4 lists removed sections but not this badge |

## 2. Review and materialization (fixes F2)

Prior art: OpenSanctions `nomenklatura`. Its loop is `xref` (blocking index, pairwise scoring,
candidate pairs), then `dedupe` (an interactive screen that records positive, negative or unsure
judgements in a resolver graph), then re-running the pipeline, which folds the judgements in. The
FollowTheMoney statement model marks suggested additions pending human approval with an `external`
flag and records `first_seen` and `last_seen` per value. The Scoop spine already has the matching
parts: candidate claims, `entity_resolutions`, deterministic claim ids. What is missing is the
review screen and stored judgements.

Add to plan 05:

1. A review queue page, keyboard driven (accept, reject, unsure, skip, next). Each item shows the
   claim, the observation excerpt and locator, a link to the stored snapshot, and which policy gate
   it failed.
2. Accept sets `entailment = reviewed_yes` with the reviewer, then runs the existing
   materialization. Reject and unsure are stored as judgements keyed by claim id, so a re-ingest
   does not ask again and a rejected claim stays suppressed.
3. Order the queue by impact: how many catalog outlets would move from `reported` to `verified`, or
   get a complete control chain, if the item is accepted.
4. Allow accepting all statements from one evidence document in one step (one Exhibit 21, one
   registry record).
5. An "attach evidence" action: paste a URL, store it as a document and snapshot with its source
   class, link an observation, and evaluate the claim again. This is the only way a catalog-only
   candidate can become verified (see section 8).
6. Auth for a local-first, single-user product: the operator identity comes from configuration
   (`SCOOP_OPERATOR`) and mutation routes accept it from loopback clients only. Keep the token for
   any non-loopback bind. The current design (an env token plus a hand-typed header) is why nothing
   gets reviewed.
7. An LLM may pre-label entailment as `suggested_entailment` with the excerpt it relied on. It never
   sets `reviewed_yes`.
8. Show backlog size and items reviewed per week on the ingestion status page.

Entity-merge proposals (plan 05 4.3) and reporter alias links (section 5) use the same queue and the
same judgement store.

## 3. Ownership coverage (fixes F1 and F3)

### 3.1 Find QIDs first

Add a QID discovery job before the Wikidata walk. For each catalog outlet without a QID, query
Wikidata for items whose official website (P856) host equals the outlet's normalized domain. One
match attaches the QID as an identifier bridge. Zero or several matches go to the review queue. Write
reviewed QIDs back into the catalog file so later runs start from them. Measure the share of catalog
outlets with a QID before and after; this number caps every later ownership metric.

### 3.2 Country and regional datasets

All enter as `third_party_assessment` with a citation and render as `reported` unless a registry
record confirms them.

| Source | Coverage | Gives | Access |
| --- | --- | --- | --- |
| Euromedia Ownership Monitor (EurOMo) | all EU countries, more than 3,000 outlets and owners | direct and indirect ownership, funding and revenues, editorial responsibility | public database without beneficial owner names; full data after registration under project terms |
| Media Ownership Monitor (RSF and Global Media Registry) | about 30 countries, including India, Pakistan, Mexico, Brazil, Turkey, Ukraine, Germany, Lebanon | owners, shares, owner affiliations | per-country web databases; check terms per country |
| `mdiplo/Medias_francais` (Le Monde diplomatique and Acrimed) | France | seven TSV tables (people, media, organizations, and four link tables) with share percentages | GitHub; version 21.1, December 2025; confirm the licence before import |
| State Media Monitor (Media and Journalism Research Center) | state and public media in about 157 countries | one of seven models from three factors: funding ("predominantly state-funded" means state support of at least 50 percent of budget), ownership and governance, editorial control | per-outlet Global List; covers the 41 State-funded, Public and State-affiliated catalog entries |

The French tables also make a good fixture for the ownership interest math, because they carry
percentages on every edge.

### 3.3 US depth: voting control versus economic interest

Plan 05 already separates `owns_equity_in` from `controls`, but no planned source tells them apart.
Add:

- SEC Schedules 13D and 13G, which must be filed as structured XML since 2024-12-18. They list
  holders above 5 percent of a class for listed media parents. Class: `registry_filing`.
- DEF 14A proxy statements. Their ownership tables show dual-class voting control (family trusts at
  listed media companies), which is the case where economic interest and control differ.

### 3.4 A derived ownership category

Replace the hand-typed catalog `ownership_label` with a category computed from the accepted or cited
chain. Ground News uses six categories: Media Conglomerate, Private Equity, Wealthy Private Owner,
Government, Other Corporate, and Independent, where Independent means no other party holds more
than 5 percent. Use the same 5 percent threshold as Schedule 13D. When the chain is incomplete, the
category is `chain incomplete`, never a guess.

## 4. Funding (fixes F4 and F8)

Split what the single label mixes together:

1. Ownership category: section 3.4.
2. Revenue mix: what kinds of money keep the outlet running.
3. Funders: who gave money, how much, when, and for what.

### 4.1 Revenue streams

A claim per stream, with an amount or share (ranges allowed), a period, and evidence. Streams:
advertising, subscriptions and memberships, individual donations, foundation grants, government
appropriation or licence fee, state advertising and contracts, owner subsidy, platform payments,
services and events, payments from a foreign principal. The display is a revenue bar per outlet
with the evidence tier on each segment and an explicit unknown share.

### 4.2 Funder edges

Add predicate `funded_by` (subject outlet or owner, object funder, qualifiers amount, currency,
period, purpose). Sources:

| Source | What it gives | Notes |
| --- | --- | --- |
| IRS Form 990 XML (IRS bulk downloads) and ProPublica Nonprofit Explorer API v2 (`GET /organizations/:ein.json`) | revenue mix for the 34 nonprofit outlets: total revenue, contributions and grants, program service revenue | the recipient's 990 does not publish donor names, so funders come from the funder side |
| 990-PF grants paid, from the same IRS XML | foundation grants to an outlet's EIN | reverse lookup by recipient name and EIN |
| Gates Foundation committed grants spreadsheet | grants since 1994 with amounts and purpose | a direct download; a second funder-side source |
| FARA eFile supplemental statements | payments by foreign principals | for example, China Daily Distribution Corp. reports advertising and printing payments to US newspapers each half year; PDF only, so start with a curated set |
| USAspending | federal awards | already in plan 05 |
| Wikidata P8324 (funder) and P2770 (source of income) | cited funder statements | accept with the same referenced-statement rule as P127 |
| State Media Monitor funding factor | state share of budget for state and public media | `reported` tier |

The Institute for Nonprofit News publishes yearly revenue benchmarks for about 400 nonprofit
newsrooms (INN Index). Use its categories as a check that the stream list covers nonprofit cases.

### 4.3 Funding transparency instead of a funding score

Plan 07 3.2 scores funding risk from the funding type. Rate disclosure instead, using the Transparify
scale, which rates only what an organization publishes about its income:

| Stars | Criterion |
| ---: | --- |
| 5 | all donors listed with amounts for, and sources of, particular projects |
| 4 | all donors above USD 5,000 listed in 4 or more brackets; anonymous donors at most 15 percent |
| 3 | all or most donors listed in 2 or 3 broad brackets |
| 2 | all or many donors listed with little or no financial information |
| 1 | some donors listed |
| 0 | no relevant information, or the latest is 3 or more years old |

Inputs are the outlet's own pages (plan 07 3.5) and its 990. The rating is about disclosure, so it
does not judge the funding model, which fits the product rules.

### 4.4 The funding-versus-bias statistic

Feed it the derived ownership category (3.4) and the dominant revenue stream (4.1), each with its
provenance, instead of two catalog labels. Merge or drop categories whose expected cell count is
below 5 and report what was merged. Show the input tiers next to the result.

## 5. Reporters and paywall data (fixes F5, F6, F9)

### 5.1 Read the article head once, at ingest

The Open Graph image job (plan 02 section 6) already fetches up to 100,000 bytes of article HTML
with a 4 second timeout. Turn it into an "article head metadata" job that runs for every new
article and records:

- JSON-LD `author`: each Person or Organization with `name`, `url` and `sameAs`. Google's article
  markup guidance asks publishers for one `author` object per person, a `url` that uniquely
  identifies the author (or `sameAs`), and only the name in `author.name`. Where publishers follow
  it, the structured authors are already split and carry profile URLs, so they beat parsing the RSS
  byline.
- `meta name="author"`, `link rel="author"`, `article:author`.
- `isAccessibleForFree` from paywalled-content markup, stored as the article's observed paywall
  status (fixes F5).
- `og:image` as today.

Fall back to the plan 06 byline parser only when no structured author exists. An author typed as
Organization is a collective byline, which lowers the load on the exact agency list.

Paywall status precedence: observed on the article (markup, or an extraction barrier from plan 02
section 7 written back to the article), then a reviewed catalog field `paywall_model` (`hard`,
`metered`, `freemium`, `free`), then `unknown`.

### 5.2 Link aliases to people

Follow the S2AND pattern (Semantic Scholar author disambiguation): block aliases by normalized
name, score pairs, then cluster. Pair features available in Scoop: identical author page URL,
shared `sameAs` URL, co-author overlap, outlets in the same ownership family, topic overlap, and
overlapping byline periods. Google's documented way to reconcile authors is a common profile URL
across author pages, so an identical `sameAs` URL is strong link evidence. Ambiguous pairs go to the
review queue in section 2. This is what makes cross-outlet timelines possible under outlet-scoped
identity.

### 5.3 Numbers to beat (add to plan 06)

Measure on the owner's database before work starts, then after each milestone:

- share of articles with at least one parsed author
- share of authors with a profile URL
- share of aliases at each confidence tier
- duplicate-name groups within one outlet scope (Python documented 375 groups and 399 excess rows;
  target 0)

Remove the leaning badge in `frontend/app/wiki/reporters/page.tsx` (F9) and add it to the plan 08
removal list.

## 6. Material interest as disclosure signals (fixes F7)

Define the feature as typed signals, each with a source, tier and denominator. Order by the data
already available:

1. Owner overlap: an organization mentioned in the article is in the outlet's ownership chain
   ("this article mentions X; the outlet's ultimate owner is X; verified chain"). Needs article-to-
   entity linking against the evidence graph and the fixes in section 3.
2. Funder overlap: the same check against `funded_by` edges (section 4.2).
3. Foreign principal: the article's subject is a FARA principal that paid the outlet.
4. Country context: stored GDELT events between mentioned countries. Trade and commodity context
   stay `source unavailable` until a loader exists.

Show the signals as a disclosure box in the article modal and on the source page. The model may only
summarize the listed signals with citations.

## 7. Plan edits

Applied on 2026-10-02 to plans 00, 01, 02, 03, 05, 06, 07, 08 and 09. Each plan cites this audit
where it changed.

| Plan | Change |
| --- | --- |
| 01 | Add jobs: QID discovery (daily), article head metadata (continuous, same limits as the OG job), funder imports (weekly). Add the `SCOOP_OPERATOR` setting and loopback rule. |
| 02 | Replace the OG image job with the article head metadata job; write paywall status and structured authors. |
| 03 | Paywall concentration reads observed status; report coverage of known statuses with the card. |
| 05 | Add sections 2, 3 and 4 of this audit: review queue, QID discovery, regional datasets, 13D/13G and DEF 14A, derived ownership category, revenue streams, `funded_by`, funding-bias inputs. Measure the QID share as the milestone 2 baseline. |
| 06 | Add 5.1 to 5.3: structured authors at ingest, alias linking with judgements, numbers to beat. |
| 07 | Replace the funding axis with the disclosure rating (4.3). Ledger paywall rate shows its denominator of known statuses. |
| 08 | Add pages: review queue, revenue bar, disclosure box. Remove the leaning badge. |
| 09 | Fixture corpora for EurOMo, MOM, `Medias_francais`, 990 XML, 990-PF, 13D/13G XML, FARA, JSON-LD author pages. |

Suggested order, by yield per effort: QID discovery, review queue, article head metadata job,
funding model, disclosure signals.

## 8. Owner decisions (recorded 2026-10-02)

1. Review: a review queue in the app. The operator identity comes from configuration
   (`SCOOP_OPERATOR`) and mutation routes accept it from loopback clients only. The token stays
   for any non-loopback bind. The queue includes an "attach evidence" action: the reviewer pastes a
   URL (annual report, registry page, own-site page), Scoop stores it as a document with the right
   source class, and the claim is evaluated again. Reason: 433 of the 452 candidates have only
   catalog or third-party evidence, which the policy rejects even after review, so confirming
   alone cannot verify them.
2. Dataset licences: anything that only requires attribution and does not conflict with the
   repository's MIT licence. Rules:
   - Committed fixtures and assets: CC0, public domain, CC BY, ODC-By only. Credit each source in
     the UI and in `backend/data` metadata.
   - Share-alike data (LittleSis, believed CC BY-SA; confirm at import) is fetched at run time
     into the local database and never committed.
   - EurOMo: public database only. Do not use the registered full database, whose use is limited
     to the project's terms.
   - Media Ownership Monitor, State Media Monitor and the Gates grants spreadsheet publish no
     licence. Use them as cited links shown to the user, not bulk imports, unless the publisher
     grants reuse.
   - `Medias_francais`: ODC-By 1.0; import allowed with attribution.
3. Funding: revenue stream model (4.1) plus the `funded_by` predicate (4.2).
4. Article head metadata: fetch for every new article, with the existing OG job limits.
5. Ownership label: derived category (3.4); when the chain is incomplete, show the catalog label
   marked as catalog.

## 9. Sources checked on 2026-10-02

- OpenSanctions nomenklatura tutorial and README: https://nomenklatura.followthemoney.tech/tutorial/
- FollowTheMoney statement model: https://followthemoney.tech/docs/statements
- S2AND, described in the Semantic Scholar Open Data Platform paper: https://arxiv.org/abs/2301.10140
- Splink (Fellegi-Sunter record linkage): https://github.com/moj-analytical-services/splink
- Euromedia Ownership Monitor: https://media-ownership.eu/
- Media Ownership Monitor: https://www.mom-gmr.org/en/
- Medias_francais: https://github.com/mdiplo/Medias_francais
- State Media Monitor typology and methodology: https://statemediamonitor.com/2026/07/typology/ and https://statemediamonitor.com/methodology/
- Ground News rating system (ownership categories): https://ground.news/rating-system
- SEC beneficial ownership modernization (structured 13D/13G): https://www.sec.gov/rules-regulations/2023/10/33-11180 and EDGAR Release 23.4
- IRS Form 990 series downloads: https://www.irs.gov/charities-non-profits/form-990-series-downloads
- ProPublica Nonprofit Explorer API v2: https://projects.propublica.org/nonprofits/api
- Gates Foundation committed grants: https://www.gatesfoundation.org/about/committed-grants
- FARA eFile, China Daily Distribution Corp. supplemental statements (registration 3457): https://efile.fara.gov/
- Wikidata P8324 funder and P2770 source of income: https://www.wikidata.org/wiki/Property:P8324, https://www.wikidata.org/wiki/Property:P2770
- INN Index 2026: https://inn.org/inn_reports_pages/2026-index
- Transparify methodology: https://onthinktanks.org/initiative/transparify/transparify-methodology/
- Google article structured data, author best practices: https://developers.google.com/search/docs/appearance/structured-data/article

Follow-up (2026-10-02): the owner approved showing the `cited` and `reported` tiers, made keyed
sources such as Companies House optional, and delegated the remaining open decisions in plans 01 to
09 to best judgement. They are resolved at the end of each plan and summarized in plan 09 section 8.
