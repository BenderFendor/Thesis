// Globals the splash page uses. Tauri defines `__TAURI__` (`app.withGlobalTauri`); the
// Rust shell calls `setStatus` (`show_status` in app/src-tauri/src/lib.rs).

/** The app's commands (app/src-tauri/src/first_run.rs) and what each resolves to. */
interface ScoopCommands {
  readonly invoke: {
    (command: "startup_state"): Promise<boolean>;
    (command: "install_snapshot", args: Readonly<{ url: string }>): Promise<string>;
    (command: "start_empty"): Promise<string>;
  };
}

interface Window {
  readonly __TAURI__: Readonly<{ core: ScoopCommands }>;
  setStatus?: (text: string) => void;
}
