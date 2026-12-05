# 2026-12-05: Android audit fixes

Audit: `docs/plans/android/02-audit.md` (items 1 to 17). Branch `android-sqlite`.

Security, battery, memory, correctness:

- Every route sits under a random path prefix made at launch (`/<64 characters>`),
  passed to the pages as part of `window.thesisApiUrl`. Other apps on the phone can
  reach the port but get 404 without the prefix (`THESIS_RUST_API_TOKEN`,
  `serve::behind_token`). The desktop server without the setting is unchanged.
- The phone profile no longer starts the research jobs (Wikidata, ownership, GLEIF,
  EDGAR, nonprofit, funding, profile, LittleSis); they come with the desktop snapshot.
- The phone caches 3,000 articles (desktop 10,000). Articles a refresh fetches beyond the
  cache are still stored. The index payload drops the duplicated `article_id` and
  `image_url` fields. The BM25 index keeps term ids instead of strings, and the search model
  is released after 5 idle minutes on the phone. Debug build, dev data, 5 s after start:
  424 MB before, 342 MB desktop and 309 MB phone profile after; the phone index payload
  fell from 12.1 MB to 3.5 MB.
- Server logs reach logcat on Android (tag `scoop`, level `info` unless `RUST_LOG`).
- Article text leaves out page controls: paragraphs inside `button`, `nav`, `aside` and
  `form`, and inside share, newsletter and reading-list widgets.
- Publish dates later than five minutes after fetching are clamped to the fetch time;
  `http://` image URLs become `https://`. A migration fixes stored rows.

Phone screens:

- Saved fits a phone: a "Saved" title with a round refresh button and a tab row that
  scrolls sideways (the page was 722 px wide at 411 px).
- Latest & Trending in Browse is a sideways shelf of cards.
- The apps leave out Research, the review queue and inline definitions, which need an AI
  provider the apps do not bundle (`SCOOP_APP_BUILD`).
- Frontend debug reports are sent only from development builds (or with
  `NEXT_PUBLIC_ENABLE_AGENTIC_LOGGING=true`) and stop after the first refusal.
- World: the switch offers Earth, Dark and Map. The dark globe is the same scene with a
  near-black sea, land as a dot grid in sand, a sand coastline and gold city lights. On
  phones the globe is centred between the switch and the stories sheet.

Platform and release:

- The server's jobs pause while the activity is paused and resume with it
  (`JobControl`). WorkManager runs `RefreshWorker` hourly (network, battery not low):
  in the app's server when the process has one, else as a one-shot refresh with no
  server (`thesis_server::refresh_news`). Both are recorded in `job_runs`.
- The APK leaves out the full-size Earth textures (23 MB). The manifest drops the
  Android TV entries and turns backup off.
- Release builds sign with the key named by `SCOOP_ANDROID_SIGNING`;
  `app/scripts/android-release-key` makes one outside the repository (`app/README.md`).
