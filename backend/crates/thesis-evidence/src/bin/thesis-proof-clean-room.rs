use std::path::PathBuf;

use thesis_evidence::clean_room::scan_paths;

fn main() {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        println!("usage: thesis-proof-clean-room [PATH ...]\nScan evidence pipeline source for outlet-specific benchmark facts.");
        return;
    }
    let paths = if args.is_empty() {
        let root = if PathBuf::from("backend/app").is_dir() {
            PathBuf::from("backend")
        } else {
            PathBuf::from(".")
        };
        vec![root.join("app"), root.join("crates")]
    } else {
        args.into_iter().map(PathBuf::from).collect()
    };
    let violations = scan_paths(&paths);
    for item in &violations {
        println!(
            "{}:{}: {} ({}): {}",
            item.path.display(),
            item.line_number,
            item.reason,
            item.matched_term,
            item.line
        );
    }
    if !violations.is_empty() {
        std::process::exit(1);
    }
}
