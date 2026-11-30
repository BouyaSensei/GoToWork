//! Prints the raw text the CV reader extracts, for inspecting a real CV.
use gotowork_core::cv::read::read_document_text;

fn main() {
    let path = std::env::args().nth(1).expect("give a cv path");
    match read_document_text(&path) {
        Ok(text) => println!("{text}"),
        Err(e) => println!("erreur : {e}"),
    }
}
