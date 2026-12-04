// Desktop entry point; Android and iOS enter through `scoop_app_lib::run`.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    scoop_app_lib::run();
}
