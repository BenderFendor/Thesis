# Rust migration completion debug trace

Goal: replace remaining unavailable or legacy-backed Rust feature paths.
Baseline: isolated PostgreSQL port 58463; Rust service port 58464.
Observed: all five live blindspot routes return HTTP 503.
Observed: unconfigured POST /api/news/research returns bare HTTP 500.
Observed: wiki indexing triggers are mounted but absent from exported OpenAPI.
Status: baseline captured before implementation; post-fix checks pending.

## Reproduction

Started the pre-change executable with a clean environment from a private scratch directory, against a newly initialized PostgreSQL database. No user configuration or credentials were read. Startup applied SQLx migrations and readiness returned HTTP 200.

Curl GET /blindspots/source/Reuters, /blindspots/topics, /blindspots/report, /blindspots/dashboard and POST /blindspots/update-stats each returned 503 with detail "Blindspot analysis provider is not available". POST /api/news/research with JSON {"query":"climate"} returned plain "Internal Server Error", HTTP 500. POST /api/wiki/index/reporters?limit=0 returned the route's 422 validation error.

## First invalid states

- Server wiring supplies no BlindspotAnalysisProvider, despite existing analysis routes.
- Non-stream research checks provider.is_configured and deliberately returns bare 500 instead of an unavailable response.
- Wiki router mounts its indexing routes, but ApiDoc omits their handlers, so the legacy route coverage estimate understated mounted coverage.

## Fix and verification

Source changes attach a database-backed blindspot provider, preserve complete cluster membership, and register both existing wiki triggers in ApiDoc. Research unavailable handling is under implementation. Changed-runtime verification is pending; no post-fix HTTP success is claimed. Full baseline curl output is in the private scratch directory `baseline.json`; no credentials were captured.

## Interrupted-source recovery

The first resumed `cargo check --offline --locked --manifest-path backend/Cargo.toml -p thesis-server --all-targets --message-format short` failed on an unclosed delimiter in cache_stream.rs. Rustfmt located the missing close for the admission error branch at line 1629. After that correction, the compiler found an unclosed conditional in review.rs around line 556; the evidence worker corrected it.

The next compiler pass reached ApiDoc and rejected `modifiers(&protocols::ProtocolMetadata)`. Importing the type and using `modifiers(&ProtocolMetadata)` corrected the macro input. Final compilation still depends on the remaining feature implementations.

The first targeted embedding repository test run stopped at test compilation: review.rs lacked CLAIM_REVIEW and ClaimReviewOutcome imports. The evidence worker owns that correction. No embedding test pass is claimed from this run.

## Correction race

Source inspection found that `articles_needing_embedding` selected missing model rows only, while feed upserts changed article text without invalidating existing vectors. The new text-revision migration and guarded storage reject stale in-flight work. The regression test must pass before this is treated as fixed.

## 2026-10-18: IRS XML document boundary

- Reproduction: a rebuilt PyO3 wheel accepted empty input, `<Return><EIN>123</EIN>`, two roots, text outside the root, an unquoted attribute, and a NUL character. ElementTree rejected all seven inputs.
- First invalid transition: `parse_irs_990_xml` broke on `Event::Eof` without checking document/root completion; text outside its stack was ignored. Start events did not parse attributes, and text characters were not checked.
- Failing regression: `irs_990::tests::rejects_incomplete_documents_extra_roots_and_invalid_tokens` failed on the empty byte slice before the patch.
- Fix: `XmlFields` tracks a single root and open elements, validates attribute tokens and XML text characters, and rejects unsupported content outside the root. Parsing and record projection are separate functions.
- Verification: four IRS unit tests passed, including valid prolog/comments/trailing XML whitespace. The rebuilt PyO3 smoke rejected the seven original malformed inputs and accepted a complete return containing an escaped name.
- Trace source: structured Python boundary probe and Rust regression-test output; no debugger session or live IRS request was used.

## 2026-10-18: SEC company-fact fallback

- Reproduction: input contained a first quarterly value `900`, then two annual values `100` and `200` with filing dates but no end dates. Native Rust returned `Some("900")`; the Python contract selected `"200"`.
- First invalid transition: the Rust selector filtered annual rows by end-date presence, found none, then used `entries.first()` from the unfiltered input.
- Fix: shared `thesis-ingest::sec_facts` selects the latest filing within eligible annual rows when end dates are missing. First-row ties, tag order, null/empty values, and zero are explicit.
- Verification: the original native regression passed after cutover, then moved into the shared core to avoid duplicate coverage. Three core tests, 20 native entity-research tests, and 112 Python funding/adapter/wiki tests passed. A seeded rebuilt-PyO3 smoke matched 2,000 examples against the old Python selector.
- Trace source: failing-before/passing-after Rust output and structured Python differential output; no live SEC request was used.

## 2026-10-18: RSS audio enclosure projected as an image

- Reproduction: an RSS item with an `audio/mpeg` enclosure produced image `https://example.test/podcast.mp3`; the contract test expected no lead image.
- First invalid transition: `pick_image` returned the first media content URL without checking its MIME type.
- Fix: skip declared non-image media, scan later content for an eligible URL, and preserve the existing untyped/octet-stream compatibility behavior.
- Verification: five RSS contract tests passed, including audio-only exclusion, video-before-image selection, untyped media, dates, and source variants. The final rebuilt PyO3 HTTP smoke returned two loopback articles: audio image null, photo image JPEG, both with the expected RFC 3339 date and unchanged source variant.
- Trace source: parser regression output, source inspection, and a loopback HTTP fixture; no live publisher feed or browser request was used.
- Fixture friction: a Python HTTP server thread could not respond during the blocking PyO3 call. A one-shot threaded child also exited before its daemon handler finished. A separate process using `HTTPServer.handle_request` completed the response and the smoke passed. Both constraints are recorded in `papercuts.md`.

## 2026-10-18: Category control whitespace and repeated Google News queries

- Category reproduction: native stream parsing returned a category containing
  U+001C/ALL/U+001F where Python normalization returned no filter. The regression
  failed before the shared `python_whitespace` predicate was used and passed
  afterward. Native news, stream, blindspots and PyO3 now share that rule.
- Scope reproduction: a Google News URL with an initial unscoped `q` and a later
  `q=site:example.test` produced a native source mismatch. The old selector only
  inspected one query value. The shared parser scans decoded values and retains
  the captured case-insensitive site-token grammar; the native regression passes.
- Verification: full Rust workspace passed 935 tests with 2 ignored. Rebuilt
  Python wrapper probes matched 500 category and 500 scope examples; the scoped
  source guard returned `site_scoped_aggregator_matches_inferred_website`.
- Trace source: failing-before/passing-after tests and rebuilt-extension runtime
  probes. No debugger session or live Google feed request was used.
