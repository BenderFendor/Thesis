# Android app audit (2026-12-05)

Measured on the S22 Ultra (release APK at `63f8117`, desktop snapshot plus the
phone's own fetching) and in Chrome at 411 x 882. Ordered by priority. Each item
names its evidence and the fix.

## Status (2026-12-05)

Every item is fixed; the change log is `docs/Log/2026-12-05-android-audit-fixes.md`.

| Item | Commit |
| --- | --- |
| 1 route token | `7712364` |
| 2, 3 phone jobs, cache, index fields, idle model | `9ae9c7f` |
| 4 logcat | `f76c209` |
| 5 page controls in article text | `fccbc4d` |
| 6 Saved | `44ca1e9` |
| 7 Latest & Trending shelf | `41c9c55` |
| 8 app build without AI features | `5e13799` |
| 9 debug reports | `e8632c4` |
| 10 World view | `f58cc86` |
| 11 background pause, WorkManager | `fc48452` |
| 12, 13, 14 textures, manifest, signing | `e84b1d5` |
| 15, 16 future dates, HTTPS images | `e3ccf42` |

Item 5 correction: the Al Jazeera labels sit in `div.rich-share` and
`div.update-reading-list`, not in a `<button>`; the fix matches widget class words
too. Item 14: `versionCode` was 1000, not 1 (it follows the `tauri.conf.json`
version); the bundle carries `NEXT_PUBLIC_API_URL` from `.env.local` (a loopback
address the app overrides with `window.thesisApiUrl`), not the host suffix.

## Priority 1: security, battery, memory, correctness

1. **Other apps can read and change the app's data.** The server listens on the
   phone's loopback address with no credential. A process running as another user
   (`adb shell`, `toybox nc 127.0.0.1 <port>`) read
   `/api/preferences/favorite-sources`; any app with the internet permission can
   do the same, and write likes, bookmarks and the queue. The random port is not
   protection: it can be scanned. Fix: a random token per launch, injected next to
   `window.thesisApiUrl` and required on every request (header for fetch, query
   parameter for WebSocket and server-sent events).
2. **The phone runs the desktop's research jobs.** In about 14 minutes the phone
   spent 343 s on the Wikidata ownership walk and 204 s on Wikidata resolution, but
   ran the RSS refresh once (25 s). The phone profile allows one job at a time, so
   research blocks news fetching. The process used 103 s of CPU in 11 minutes and
   wrote in bursts of up to 54 MB per 4 s (`io_stats`). The wiki index job wakes
   every 15 s. Fix: the phone profile starts RSS refresh, page metadata, clusters,
   embeddings and the wiki index only; ownership, GLEIF, EDGAR, nonprofit, funding,
   Wikidata and profile research come from the desktop snapshot. Measure CPU and
   writes again after.
3. **733 MB of memory.** Total memory use (PSS) is 733 MB, 528 MB of it in native
   heap; the desktop server holds 684 MB on the same data. The server caches
   10,000 articles (`STARTUP_CACHE_ARTICLES`), and the frontend downloads the
   whole index on every launch: 8.8 MB on the phone (0.6 to 0.9 s to serve), 12 MB
   on the desktop (3.3 MB compressed). Duplicated fields (`image` and `image_url`,
   `id` and `article_id`) are 15 % of it. Android stops large apps first when
   memory runs short. Fix: a phone-sized cache (for example 3,000 articles plus
   favourite sources), no duplicated fields in the index; measure memory and launch
   time before and after.
4. **Server logs never reach the phone's log.** Rust `tracing` writes to stdout,
   which Android discards. `wikidata_entity_profiles` failed on the phone with no
   visible reason. Fix: send tracing output to logcat on Android.
5. **Button text in article bodies.** Al Jazeera's "Save" and "Share" labels are
   `<p>` elements inside a `<button>` and a share widget
   (`p.update-reading-list__button-text`, `p.rich-share__social-text`);
   `thesis-ingest/src/html_extract.rs` keeps every `<p>` in the article. Fix: skip
   paragraphs inside `button`, `nav`, `aside`, `form` and share widgets; regression
   test on that markup.

## Priority 2: phone screens

6. **Saved is the desktop page.** The header squeezes into three columns, the tab
   row runs off the right edge, and the page has no bottom tab bar.
7. **"Latest & Trending" in Browse** still uses the three-column grid with 20 px
   buttons. Make it a shelf like the sources below it.
8. **The More sheet offers features the app does not have.** Research returns 503
   ("News research provider is not configured"), inline definitions return
   "OpenRouter API key not configured", and the Review Queue is an admin tool. Hide
   them in the app build, or label them as desktop only.
9. **Debug reports on every load.** `browser-telemetry.tsx` and
   `performance-logger.ts` post to `/debug/logs/frontend`, which the app's server
   does not serve (404) and the dev server refuses (no CORS header on debug
   routes). Send only when debug routes are on.
10. **World view: both globes behind a switch** (plan phase 5, not started).

## Priority 3: platform and release

11. **Background refresh and backgrounding.** News is fetched only while the app
    runs, and the jobs keep running after the app goes to the background. Add a
    WorkManager refresh (plan phase 6) and pause the job loop when the app is in the
    background (`lifecycle-process` is already a dependency and unused).
12. **23 MB of unused textures in the APK.** `app/dist/3dmodel/textures` holds the
    full-size Earth images (8.2, 6.2, 4.4, 3.0, 1.4 MB) that no code loads; the
    globe uses the 2048 px copies in `textures/optimized`. Leave them out in
    `app/scripts/build-frontend`. The APK is 79 MB, 76 MB of it the native library
    with the pages embedded.
13. **Manifest.** Android TV entries (`leanback`) serve no purpose. Backup is on by
    default: the database is over Android's 25 MB backup limit, so backups fail,
    and a smaller one would copy reading history to the cloud. Exclude the database,
    models and caches (`dataExtractionRules`) or turn backup off.
14. **Release signing.** APKs are signed with the debug key and `versionCode` is
    always 1. A release key is needed before the APK goes to anyone else, and
    `frontend/.env.local` (`NEXT_PUBLIC_FRONTEND_HOST_SUFFIX`) is built into the
    bundle.
15. **Future dates.** One article is dated 2026-12-07, two days ahead, so it sorts
    above everything else. Clamp future publish dates at ingest.
16. **Plain-HTTP images.** 50 images (all `images.euronews.com`) use `http://`,
    which the release network config blocks. Request them over HTTPS.

## Housekeeping

17. The phone is still set to stay awake for testing. Restore it when this work
    ends: `adb shell settings put system screen_off_timeout 30000` and
    `adb shell svc power stayon false`.

## Checked and fine

- Cold start: the server listens 1.9 s after launch; the activity starts in 225 ms.
- Feed position, held refresh, favourites, reader and Browse shelves work on the
  phone (`56ee778`, `c38c9ae`, `1479264`).
- The phone's fetching keeps the feed current: 1,886 articles dated today.
- Release network config allows plain HTTP only to the loopback server; the app
  grants no Tauri plugin permissions; the activity is the only exported component.
- The phone's log shows no app crashes, only WebView codec and permission notices.
