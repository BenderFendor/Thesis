# Scoop app shell

Tauri v2 shell for the desktop and Android app. Plan:
`docs/plans/android/00-plan.md`.

The main window opens on the bundled splash page (`splash/`), waits until the app
server accepts connections, then navigates to it. Until the server runs
in-process (plan phase 4), the server is external: `THESIS_APP_URL` at build time,
default `http://127.0.0.1:3000/` (the frontend from `./runlocal.sh`).

## Desktop

```bash
npm --prefix app ci
./runlocal.sh                      # in another terminal
cd app && npx tauri dev
```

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

To try the current UI on the phone before phase 4, build with the PC's LAN
address and start the frontend on all interfaces:
`THESIS_APP_URL=http://192.168.1.20:3000/ npx tauri android build --debug --apk --target aarch64`.
The frontend still calls the API at `NEXT_PUBLIC_API_URL`, so set that to the
PC's address as well when starting it.

Release builds allow plain HTTP only to `127.0.0.1` and `localhost`
(`gen/android/app/src/main/res/xml/network_security_config.xml`); debug builds
allow it to any host.
