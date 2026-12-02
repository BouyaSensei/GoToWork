// La suite complète sur un fichier réel : lire le JSON écrit par le script Scrapling,
// appliquer la zone géographique, noter avec un CV, dire ce qui reste.
// Sans fenêtre, sans réseau : c'est la preuve que la source « fichier d'offres » est lue
// par le meme code que la source JSON en ligne.

use gotowork_core::cv::parse::parse_cv_file;
use gotowork_core::location::filter_jobs;
use gotowork_core::matcher::match_jobs_with_query;
use gotowork_core::sources::{JobSource, LocalFileJobSource};
use gotowork_core::types::{LocationFilter, SearchMode};

#[tokio::main]
async fn main() {
    let file = std::env::args().nth(1).unwrap_or_else(|| "D:/tmp/gtw/offres-li.json".to_string());
    let cv_path = std::env::args().nth(2).unwrap_or_else(|| "D:/tmp/gtw/real-cv.pdf".to_string());
    let zone = std::env::args().nth(3).unwrap_or_else(|| "Paris".to_string());
    let query = std::env::args().nth(4).unwrap_or_else(|| "".to_string());

    let src = LocalFileJobSource::new(file.clone(), Some("Scrapling".to_string()));
    let jobs = match src.search("").await {
        Ok(j) => j,
        Err(e) => {
            println!("échec de la source {file} : {e}");
            return;
        }
    };
    println!("offres lues depuis le fichier : {}", jobs.len());

    let cv = match parse_cv_file(&cv_path) {
        Ok(cv) => cv,
        Err(e) => {
            println!("échec de lecture du CV {cv_path} : {e}");
            return;
        }
    };
    println!(
        "CV : {} | {} | niveau {:?} | {} an(s)",
        cv.contact.name.as_deref().unwrap_or("?"),
        cv.title.as_deref().unwrap_or("?"),
        cv.seniority,
        cv.estimated_years_of_experience
    );

    let zone = LocationFilter {
        country: Some("France".to_string()),
        region: Some(zone),
    };
    let kept = filter_jobs(jobs, &zone);
    println!("offres dans la zone {} : {}", zone.region.clone().unwrap(), kept.len());

    let mut scored = match_jobs_with_query(&cv, &kept, SearchMode::Basic, &query);
    // l'interface trie par note décroissante, l'exemple montre le meme ordre
    scored.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
    println!("offres notées : {} (recherche « {} »)", scored.len(), if query.is_empty() { "aucune" } else { &query });
    let by_id: std::collections::HashMap<_, _> = kept.iter().map(|j| (j.id.as_str(), j)).collect();
    let full = scored.iter().filter(|s| gotowork_core::matcher::is_fullstack_title(by_id[s.job_id.as_str()].title.as_str())).count();
    println!("offres full-stack dans le classement : {full}");
    for s in scored.iter().take(10) {
        let j = by_id[s.job_id.as_str()];
        println!(
            "{:>5.0}  {} | {} ({})",
            s.score * 100.0,
            j.title,
            j.company,
            j.location.as_str()
        );
    }
    if let Some(worst) = scored.last() {
        println!("dernière note : {:.0}", worst.score * 100.0);
    }
}
