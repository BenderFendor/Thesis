//! Scoop app for desktop and Android.
//!
//! The app runs the Scoop server in-process (`server.rs`) on a loopback port chosen at launch
//! and opens the main window on the bundled splash page. Every page gets the server's address,
//! with a secret path prefix made at launch, as `window.thesisApiUrl` before its scripts run:
//! other apps on the device can reach the port but not the routes. On first run, with no
//! database yet, the splash page offers to download a desktop snapshot or to start empty
//! (`first_run.rs`).
//! Once the server accepts connections the window opens the bundled frontend.

mod background;
mod first_run;
mod server;

use std::net::{SocketAddr, TcpStream};
use std::sync::mpsc;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::{App, AppHandle, Manager, RunEvent, WebviewWindow, WebviewWindowBuilder};

const CONNECT_TIMEOUT: Duration = Duration::from_millis(500);
const RETRY_DELAY: Duration = Duration::from_millis(500);
/// How long the app waits on exit for the server to drain requests and stop its jobs.
const STOP_TIMEOUT: Duration = Duration::from_secs(10);

/// Where the app is in starting its server.
enum Phase {
    /// No database yet: the splash page asks how to start.
    FirstRun,
    /// A snapshot is downloading.
    Installing,
    Running {
        server: server::Server,
        stopped: mpsc::Receiver<()>,
    },
}

struct AppState {
    directories: server::Directories,
    address: SocketAddr,
    token: thesis_server::ApiToken,
    window: WebviewWindow,
    phase: Mutex<Phase>,
}

/// Replace the splash page status line; ignored until the page has loaded.
fn show_status(window: &WebviewWindow, text: &str) {
    let literal = serde_json::Value::String(text.to_owned()).to_string();
    let _ = window.eval(format!("window.setStatus && window.setStatus({literal})"));
}

/// Wait until the server accepts connections, then open the frontend. Runs on its own
/// thread. The server binds its port only after migrating and loading its cache, so an open
/// port means it is ready.
fn open_when_ready(window: &WebviewWindow, address: SocketAddr) {
    let started = Instant::now();
    while TcpStream::connect_timeout(&address, CONNECT_TIMEOUT).is_err() {
        let waited = started.elapsed().as_secs();
        show_status(window, &format!("Starting the news server ({waited} s)"));
        std::thread::sleep(RETRY_DELAY);
    }
    let opened = window
        .url()
        .map_err(|error| error.to_string())
        .and_then(|splash| splash.join("/").map_err(|error| error.to_string()))
        .and_then(|home| window.navigate(home).map_err(|error| error.to_string()));
    if let Err(error) = opened {
        show_status(window, &format!("Could not open the app: {error}"));
    }
}

/// Start the server and open the frontend once it is ready.
fn launch(state: &AppState) -> Result<Phase, String> {
    let (stopped_sender, stopped) = mpsc::channel();
    let window = state.window.clone();
    let server = server::start(
        &state.directories,
        state.address,
        &state.token,
        move |result| {
            // A server that stops on its own leaves the splash page waiting; say why.
            if let Err(error) = result {
                show_status(&window, &format!("The news server stopped: {error}"));
            }
            let _ = stopped_sender.send(());
        },
    )?;
    let window = state.window.clone();
    let address = state.address;
    std::thread::spawn(move || open_when_ready(&window, address));
    Ok(Phase::Running { server, stopped })
}

fn setup(app: &mut App) -> Result<(), Box<dyn std::error::Error>> {
    let window_config = app
        .config()
        .app
        .windows
        .first()
        .ok_or("tauri.conf.json defines no window")?
        .clone();
    let directories = server::Directories {
        data: app.path().app_data_dir()?,
        cache: app.path().app_cache_dir()?,
    };
    directories.prepare()?;
    let address = server::free_address()?;
    let token = thesis_server::ApiToken::generate();
    let api_url =
        serde_json::Value::String(format!("http://{address}/{}", token.as_str())).to_string();
    let window = WebviewWindowBuilder::from_config(app.handle(), &window_config)?
        .initialization_script(format!("window.thesisApiUrl = {api_url};"))
        .build()?;
    let first_run = !directories.database().exists();
    let state = AppState {
        directories,
        address,
        token,
        window,
        phase: Mutex::new(Phase::FirstRun),
    };
    if !first_run {
        let running = launch(&state)?;
        *state.phase.lock().map_err(|_| "app state is poisoned")? = running;
    }
    app.manage(state);
    Ok(())
}

/// Stop the server and give it time to finish its jobs before the process ends.
fn stop_server(app: &AppHandle) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let Ok(mut phase) = state.phase.lock() else {
        return;
    };
    if let Phase::Running { server, stopped } = &mut *phase {
        server.stop();
        let _ = stopped.recv_timeout(STOP_TIMEOUT);
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            first_run::startup_state,
            first_run::install_snapshot,
            first_run::start_empty
        ])
        .setup(setup)
        .build(tauri::generate_context!());
    match app {
        Ok(app) => app.run(|handle, event| match event {
            RunEvent::Exit => stop_server(handle),
            // Android: the activity paused (another app, the home screen, the screen off) or
            // resumed. Jobs wait meanwhile; the WorkManager worker refreshes news.
            #[cfg(mobile)]
            RunEvent::WindowEvent {
                event: tauri::WindowEvent::Suspended,
                ..
            } => background::job_control().pause(),
            #[cfg(mobile)]
            RunEvent::WindowEvent {
                event: tauri::WindowEvent::Resumed,
                ..
            } => background::job_control().resume(),
            _ => {}
        }),
        Err(error) => {
            eprintln!("Scoop app failed to start: {error}");
            std::process::exit(1);
        }
    }
}
