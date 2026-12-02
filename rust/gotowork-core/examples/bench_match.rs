//! Measures scoring 40 postings, the stated success criterion (< 100 ms).
//! Run: cargo run -q -p gotowork-core --example bench_match

use gotowork_core::matcher::match_jobs_with_query;
use gotowork_core::types::{JobPosting, ParsedCV, SeniorityBand};
use std::time::Instant;

fn main() {
    let cv = ParsedCV {
        source_file: "bench".into(),
        raw_text: String::new(),
        contact: Default::default(),
        sections: Default::default(),
        seniority: SeniorityBand::Mid,
        estimated_years_of_experience: 5,
        skills: vec!["react".into(), "typescript".into(), "nodejs".into(), "css".into()],
        title: Some("Frontend Developer".into()),
    };
    let jobs: Vec<JobPosting> = (0..40)
        .map(|i| JobPosting {
            id: format!("job_{i}"),
            title: format!("Frontend Developer {i}"),
            company: format!("Company {i}"),
            location: "Paris".into(),
            remote: i % 2 == 0,
            required_seniority: SeniorityBand::Mid,
            salary: None,
            url: format!("https://example.com/{i}"),
            source: "manual".into(),
            description: "React, TypeScript, Node.js, CSS, Vite. Mid level.".into(),
            posted_at: None,
        })
        .collect();

    // the first call builds the regexes, the measured run is the steady state
    match_jobs_with_query(&cv, &jobs, gotowork_core::types::SearchMode::Total, "développeur full stack");
    let t = Instant::now();
    let scores = match_jobs_with_query(&cv, &jobs, gotowork_core::types::SearchMode::Total, "développeur full stack");
    let ms = t.elapsed().as_secs_f64() * 1000.0;
    println!("{} offres scorées avec une recherche full-stack en {:.3} ms", scores.len(), ms);
    assert!(ms < 100.0, "le critère est < 100 ms pour 40 offres");
}
