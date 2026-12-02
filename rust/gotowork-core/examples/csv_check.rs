use gotowork_core::csv::results_csv;
use gotowork_core::types::{JobPosting, MatchScore, RunStatus, SearchMode, SearchRun, SeniorityBand};

fn main() {
    let job = JobPosting {
        id: "b".into(),
        title: "\"Ingenieure\" Front".into(),
        company: "Helios Lab".into(),
        location: "Paris".into(),
        remote: false,
        required_seniority: SeniorityBand::Mid,
        salary: None,
        url: "https://helios/offre/2".into(),
        source: "fichier".into(),
        description: "x".into(),
        posted_at: None,
    };
    let run = SearchRun {
        id: "r".into(),
        mode: SearchMode::Hybrid,
        query: "q".into(),
        created_at: 0,
        status: RunStatus::Done,
        jobs: vec![job],
        results: vec![MatchScore {
            job_id: "b".into(),
            score: 0.53,
            seniority_fit: SeniorityBand::Mid,
            skill_matches: vec![],
            skill_gaps: vec!["Rust".into()],
            reasons: vec!["seniorite trop haute".into()],
            eligible_for_auto_apply: false,
        }],
        applied_job_ids: vec![],
        log: vec![],
        pending_approval: None,
    };
    println!("{}", results_csv(&run));
}
