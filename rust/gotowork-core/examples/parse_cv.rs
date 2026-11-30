//! Prints the parsed CV as JSON — the shape the app persists in `gotowork-state.json`.
//! Usage: cargo run -p gotowork-core --example parse_cv -- <cv file>

fn main() {
    let path = match std::env::args().nth(1) {
        Some(p) => p,
        None => {
            eprintln!("usage: parse_cv <cv file>");
            std::process::exit(2);
        }
    };
    match gotowork_core::cv::parse::parse_cv_file(&path) {
        Ok(cv) => println!(
            "{}",
            serde_json::to_string_pretty(&cv).expect("serialize")
        ),
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
}
