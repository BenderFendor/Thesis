//! Scoop app shell for desktop and Android.
//!
//! The main window opens on the bundled splash page (`app/splash`), waits until
//! the app server accepts connections, then navigates to it. The server address
//! is `THESIS_APP_URL` at build time; the default is the frontend that
//! `./runlocal.sh` starts. Phase 4 of `docs/plans/android/00-plan.md` replaces
//! the wait for an external server with the in-process server.

use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use tauri::{Manager, Url, WebviewWindow};

const DEFAULT_APP_URL: &str = "http://127.0.0.1:3000/";
const CONNECT_TIMEOUT: Duration = Duration::from_millis(500);
const RETRY_DELAY: Duration = Duration::from_millis(500);

/// The address the main window opens once it accepts connections.
fn app_url() -> Result<Url, String> {
    let raw = option_env!("THESIS_APP_URL").unwrap_or(DEFAULT_APP_URL);
    Url::parse(raw).map_err(|error| format!("THESIS_APP_URL `{raw}` is not a URL: {error}"))
}

/// Replace the splash page status line; ignored until the page has loaded.
fn show_status(window: &WebviewWindow, text: &str) {
    let literal = serde_json::Value::String(text.to_owned()).to_string();
    let _ = window.eval(format!("window.setStatus && window.setStatus({literal})"));
}

fn reachable(addresses: &[SocketAddr]) -> bool {
    addresses
        .iter()
        .any(|address| TcpStream::connect_timeout(address, CONNECT_TIMEOUT).is_ok())
}

/// Wait for the server, then point the window at it. Runs on its own thread.
fn open_when_ready(window: &WebviewWindow, target: &Url) {
    let addresses = match target.socket_addrs(|| None) {
        Ok(addresses) => addresses,
        Err(error) => {
            show_status(window, &format!("Cannot resolve {target}: {error}"));
            return;
        }
    };
    let started = Instant::now();
    while !reachable(&addresses) {
        let waited = started.elapsed().as_secs();
        show_status(window, &format!("Waiting for {target} ({waited} s)"));
        std::thread::sleep(RETRY_DELAY);
    }
    if let Err(error) = window.navigate(target.clone()) {
        show_status(window, &format!("Could not open {target}: {error}"));
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let result = tauri::Builder::default()
        .setup(|app| {
            let window = app
                .get_webview_window("main")
                .ok_or("the main window is missing from tauri.conf.json")?;
            let target = app_url()?;
            std::thread::spawn(move || open_when_ready(&window, &target));
            Ok(())
        })
        .run(tauri::generate_context!());
    if let Err(error) = result {
        eprintln!("Scoop app failed to start: {error}");
        std::process::exit(1);
    }
}
