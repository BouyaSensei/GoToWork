/// Vérifie la source LinkedIn vivante : la page d'invité est lue, les cartes
/// sont parseés, les zones respectées. Ce n'est pas un test : il touch le réseau.
use std::sync::Arc;
use gotowork_core::provider::HttpFetch;
use gotowork_core::sources::{JobSource, LinkedinJobSource};

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let query = args.get(1).cloned().unwrap_or_else(|| "développeur full stack".to_string());
    let zone = args.get(2).cloned().unwrap_or_else(|| "Paris, France".to_string());
    let src = LinkedinJobSource::new(zone, Some("LinkedIn (lecture directe)".to_string()), Arc::new(HttpFetch::new()));
    match src.search(&query).await {
        Ok(jobs) => {
            println!("offres lues : {}", jobs.len());
            for j in jobs.iter().take(6) {
                println!("- {} | {} | {} | note-skills: {} caractères", j.title, j.company, j.location, j.description.len());
            }
        }
        Err(e) => println!("erreur : {e}"),
    }
}
