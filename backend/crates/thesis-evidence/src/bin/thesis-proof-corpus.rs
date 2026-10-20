use std::path::PathBuf;

use thesis_evidence::corpus::{default_corpus_path, validate_corpus};

fn main() {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        println!("usage: thesis-proof-corpus [CORPUS_DIR]\nValidate frozen evidence captures and independent-review gates; does not replay.");
        return;
    }
    if args.len() > 1 {
        eprintln!("usage: thesis-proof-corpus [CORPUS_DIR]");
        std::process::exit(2);
    }
    let corpus = args
        .first()
        .map(PathBuf::from)
        .unwrap_or_else(default_corpus_path);
    match validate_corpus(&corpus) {
        Ok(result) => println!(
            "validated {} cases and {} immutable captures for {}; replay is not performed",
            result.case_count, result.capture_count, result.version
        ),
        Err(error) => {
            eprintln!("evidence corpus blocked: {error}");
            std::process::exit(2);
        }
    }
}
