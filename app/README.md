# Scoop app shell

Tauri v2 app for desktop and Android. Plan: `docs/plans/android/00-plan.md`.

The app runs the Scoop server in-process (`src-tauri/src/server.rs`) on a free
loopback port chosen at launch, with the AI features compiled out. The database
(`thesis.sqlite`) and the MiniLM model live in the app data directory; the image,
source-research and debug-log caches live in the app cache directory.

The window opens on the bundled splash page (`splash/`). Every page gets the
server's address as `window.thesisApiUrl` before its scripts run. Once the server
accepts connections the window opens the bundled static frontend
(`frontend` built with `npm run build:app`, copied to `app/dist` by
`scripts/build-frontend`).

## First run

With no database yet, the splash page offers two choices:

- Download a snapshot of a desktop database. On the desktop, run
  `backend/target/release/thesis-server snapshot share` (from `backend/`, so it reads
  `backend/.env`) and enter the address it prints, for example
  `http://192.168.1.20:8765/snapshot/1a2b3c4d5e6f`. The share serves one compact
  copy of the database under a random code on port 8765, refuses everything after 20
  wrong codes, stops after 30 minutes or on Ctrl-C, and deletes the copy when it stops.
  `--bind <addr>` changes the address. The printed address is the one on the default
  route; with a VPN up that is the VPN's, so bind to the LAN address instead
  (`--bind 10.0.0.53:8765`, from `ip -4 addr`). The app checks the file's integrity and schema
  before installing it; a failed download leaves no database behind.
- Start empty. The app creates the database and fetches news itself.

`thesis-server snapshot export <file>` writes the same copy to a file instead.

The splash page is plain JavaScript loaded as a module. `npm --prefix frontend run lint`
lints it and type-checks it against `app/splash/tsconfig.json` and `globals.d.ts`, which
declares the three commands and their results. The root Oxlint config allows Tauri's
`__TAURI__` global in `app/splash` only.

## Desktop

```bash
npm --prefix app ci
cd app && npx tauri dev       # or: npx tauri build
```

`beforeDevCommand` and `beforeBuildCommand` rebuild the frontend into `app/dist`.
A plain `cargo build` in `src-tauri` embeds whatever `app/dist` holds; run
`scripts/build-frontend` first after frontend or splash changes.

Cargo features: `embeddings` (default, MiniLM semantic search) and `llm` (the AI
features, off).

## Android (S22 Ultra, arm64)

Requires the Android SDK, NDK 27.2 and JDK 21 (Gradle does not run on JDK 27).

```bash
export ANDROID_HOME=$HOME/Android/Sdk
export NDK_HOME=$ANDROID_HOME/ndk/27.2.12479018
export JAVA_HOME=/usr/lib/jvm/java-21-openjdk
cd app
npx tauri android build --debug --apk --target aarch64
adb install -r src-tauri/gen/android/app/build/outputs/apk/universal/debug/app-universal-debug.apk
```

### Background work

The server's jobs pause when the activity pauses (Tauri `WindowEvent::Suspended`) and
resume with it (`src/background.rs`, `thesis_server::JobControl`). `RefreshWorker.kt`
(WorkManager, hourly, on a network, battery not low) calls `refreshNews` over JNI: in a
process whose server is running it runs that server's RSS refresh; in a process
WorkManager started alone it refreshes once with no server
(`thesis_server::refresh_news`). Runs appear in `job_runs` as `rss_refresh`. To run the
worker now: `adb shell cmd jobscheduler run -f dev.thesis.scoop <job id>` (the id is in
`adb shell dumpsys jobscheduler dev.thesis.scoop`).

### Release build and signing

A release APK (`npx tauri android build --apk --target aarch64`) is signed with the
key named by `SCOOP_ANDROID_SIGNING`, a properties file outside the repository.
`scripts/android-release-key` makes the key and that file under
`~/.config/scoop/android` (mode 600); back both up, since an app signed with a lost key
cannot be updated. Without `SCOOP_ANDROID_SIGNING` the release APK is unsigned; for
testing, align and sign it with the debug key:

```bash
apk=src-tauri/gen/android/app/build/outputs/apk/universal/release/app-universal-release-unsigned.apk
zipalign -P 16 -f 4 "$apk" scoop-aligned.apk
apksigner sign --ks ~/.android/debug.keystore --ks-pass pass:android --out scoop.apk scoop-aligned.apk
```

A phone holding a debug-signed install must uninstall it (which deletes its data)
before the first release-signed APK installs. `versionCode` follows `version` in
`tauri.conf.json` (0.1.0 is 1000); raise the version for each release.

The app bundles no AI provider: the static build (`SCOOP_APP_BUILD`) leaves out
Research, the review queue and inline definitions. Android keeps no backup of the
app's data (`res/xml/data_extraction_rules.xml`).

`MainActivity.kt` hides the status bar, and sets `HOME` to the app's files directory
before the Rust code runs: Android gives apps no `HOME`, and `hf-hub` (the search
model download) panics without one. When Android recreates the activity (after
Back) while the server keeps running, `startup_state` sends the new splash page on
to the frontend.

The phone and the desktop must share a network for the snapshot download. The
download runs in Rust, outside the Android network stack, so the release
network-security config (plain HTTP only to `127.0.0.1` and `localhost`, in
`gen/android/app/src/main/res/xml/network_security_config.xml`) does not block it;
that config governs the WebView, which only calls the loopback server.

## Checking the desktop app without a display

`WebKitWebDriver` drives the real webview when the app runs with
`TAURI_WEBVIEW_AUTOMATION=true`; a headless Sway session gives it a display (use the
`wayland-N` socket Sway creates in `$XDG_RUNTIME_DIR`):

```bash
WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WAYLAND_DISPLAY= sway &
WAYLAND_DISPLAY=wayland-2 TAURI_WEBVIEW_AUTOMATION=true \
  XDG_DATA_HOME=/path/to/empty/data XDG_CACHE_HOME=/path/to/empty/cache \
  WebKitWebDriver --port=4445
```

Create a session with the capability
`{"webkitgtk:browserOptions": {"binary": "<path to scoop-app>"}}`. Synthetic input
from `wtype` or `swaymsg seat ... cursor` does not reach the headless webview.
