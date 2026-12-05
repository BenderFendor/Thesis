//! First run: the app has no database yet. The splash page offers to download a snapshot
//! that `thesis-server snapshot share` serves on the desktop, or to start empty and fetch
//! news on this device. Both then start the server.

use tauri::State;

use crate::{launch, open_when_ready, show_status, AppState, Phase};

/// Report a download's progress only when the whole percent (or, without a total, the
/// megabyte count) changes, so the splash page is not updated for every chunk.
struct Progress {
    shown: Option<u64>,
}

impl Progress {
    fn line(&mut self, received: u64, total: Option<u64>) -> Option<String> {
        let (step, line) = match total {
            Some(total) if total > 0 => {
                let percent = received * 100 / total;
                (percent, format!("Downloading the snapshot: {percent}%"))
            }
            _ => {
                let megabytes = received / 1_000_000;
                (
                    megabytes,
                    format!("Downloading the snapshot: {megabytes} MB"),
                )
            }
        };
        if self.shown == Some(step) {
            return None;
        }
        self.shown = Some(step);
        Some(line)
    }
}

/// Move from first run to `next`; refused once a download or the server has started.
fn leave_first_run(state: &AppState, next: Phase) -> Result<(), String> {
    let mut phase = state.phase.lock().map_err(|_| "app state is poisoned")?;
    if !matches!(*phase, Phase::FirstRun) {
        return Err("the app has already started".to_owned());
    }
    *phase = next;
    Ok(())
}

fn start_server(state: &AppState) -> Result<(), String> {
    let running = launch(state)?;
    *state.phase.lock().map_err(|_| "app state is poisoned")? = running;
    Ok(())
}

/// Whether the splash page should ask how to start (no database yet).
///
/// Android recreates the activity, after Back for example, with a new webview on the splash
/// page while the process and its server keep running. When the server is already running
/// the splash page is sent on to the frontend again; otherwise it would wait forever.
#[tauri::command]
pub fn startup_state(state: State<'_, AppState>) -> Result<bool, String> {
    let phase = state.phase.lock().map_err(|_| "app state is poisoned")?;
    if matches!(*phase, Phase::Running { .. }) {
        let window = state.window.clone();
        let address = state.address;
        std::thread::spawn(move || open_when_ready(&window, address));
    }
    Ok(matches!(*phase, Phase::FirstRun))
}

/// Download the snapshot at `url`, install it as the database and start the server.
/// Returns a one-line summary; on failure the splash page may try again.
#[tauri::command]
pub async fn install_snapshot(state: State<'_, AppState>, url: String) -> Result<String, String> {
    leave_first_run(&state, Phase::Installing)?;
    let window = state.window.clone();
    let mut progress = Progress { shown: None };
    let installed = thesis_server::snapshot::install(
        url.trim(),
        &state.directories.database(),
        move |received, total| {
            if let Some(line) = progress.line(received, total) {
                show_status(&window, &line);
            }
        },
    )
    .await;
    match installed {
        Ok(summary) => {
            start_server(&state)?;
            Ok(format!("Installed {} articles", summary.articles))
        }
        Err(error) => {
            *state.phase.lock().map_err(|_| "app state is poisoned")? = Phase::FirstRun;
            Err(format!("The snapshot was not installed: {error}"))
        }
    }
}

/// Start with an empty database; news arrives with the first refresh.
#[tauri::command]
pub fn start_empty(state: State<'_, AppState>) -> Result<String, String> {
    leave_first_run(&state, Phase::Installing)?;
    start_server(&state)?;
    Ok("Created an empty database".to_owned())
}

#[cfg(test)]
mod tests {
    use super::Progress;

    #[test]
    fn progress_reports_each_percent_once() {
        let mut progress = Progress { shown: None };
        let lines: Vec<_> = [(0, 200), (1, 200), (2, 200), (100, 200), (200, 200)]
            .into_iter()
            .filter_map(|(received, total)| progress.line(received, Some(total)))
            .collect();
        assert_eq!(
            lines,
            [
                "Downloading the snapshot: 0%",
                "Downloading the snapshot: 1%",
                "Downloading the snapshot: 50%",
                "Downloading the snapshot: 100%"
            ]
        );
    }

    #[test]
    fn progress_without_a_total_counts_megabytes() {
        let mut progress = Progress { shown: None };
        assert_eq!(
            progress.line(2_500_000, None).as_deref(),
            Some("Downloading the snapshot: 2 MB")
        );
        assert_eq!(progress.line(2_900_000, None), None);
    }
}
