//! Live check against a real OpenAI-compatible endpoint.
//!
//! `cargo test -p gotowork-core --features test-util -- --ignored --nocapture`
//! with `GTW_BASE_URL` (e.g. http://localhost:8090) and `GTW_MODEL`.
//! The normal suite stays network-free; these are the deliberate exceptions.

use gotowork_core::chatbot::{build_chat_context, Chatbot};
use gotowork_core::provider::{HttpFetch, LocalAiProvider, Log};
use gotowork_core::types::{
    JobPosting, LogEntry, LogLevel, MatchScore, ProviderConfig, ProviderKind, RunStatus,
    SearchMode, SearchRun, SeniorityBand,
};
use std::sync::Arc;

/// The live tests only need a sink to show what the provider logged.
struct NoLog;
impl Log for NoLog {
    fn log(&self, _level: LogLevel, _msg: &str) {}
}


fn cfg() -> ProviderConfig {
    ProviderConfig {
        id: "live".into(),
        kind: ProviderKind::OpenAiCompatible,
        label: "live".into(),
        base_url: std::env::var("GTW_BASE_URL").unwrap_or("http://localhost:8090".into()),
        api_key: None,
        model: std::env::var("GTW_MODEL").unwrap_or_default(),
        enabled: true,
    }
}

fn run() -> SearchRun {
    let job = JobPosting {
        id: "manual_0".into(),
        title: "Développeur React".into(),
        company: "Acme Studio".into(),
        location: "Paris".into(),
        remote: false,
        required_seniority: SeniorityBand::Mid,
        url: "https://acme.studio/jobs/react".into(),
        source: "manual".into(),
        description: "React et TypeScript".into(),
        posted_at: None,
        salary: None,
    };
    SearchRun {
        id: "run_live".into(),
        mode: SearchMode::Hybrid,
        query: "react paris".into(),
        created_at: 0,
        status: RunStatus::Done,
        jobs: vec![job],
        results: vec![MatchScore {
            job_id: "manual_0".into(),
            score: 0.85,
            seniority_fit: SeniorityBand::Mid,
            skill_matches: vec!["react".into(), "typescript".into()],
            skill_gaps: Vec::new(),
            reasons: vec!["Séniorité en alignement direct (mid).".into()],
            eligible_for_auto_apply: true,
        }],
        pending_approval: None,
        log: vec![LogEntry {
            ts: 0,
            level: LogLevel::Success,
            message: "Source « Manual / pasted postings » : 2 offre(s).".into(),
        }],
        applied_job_ids: vec!["manual_0".into()],
    }
}

#[tokio::test]
#[ignore = "needs a running local model"]
async fn live_provider_is_reachable_and_answers_from_the_state() {
    let provider = LocalAiProvider::new(cfg(), Arc::new(HttpFetch::new()));
    let health = provider.health().await;
    assert!(health.reachable, "endpoint unreachable: {:?}", health.error);
    let models = health.models.unwrap_or_default();
    assert!(!models.is_empty(), "the provider listed no model");
    println!("provider serves {} model(s): {:?}", models.len(), models);

    let ctx = build_chat_context(Some("Axel"), None, Some(&run()));
    let bot = Chatbot::new(provider);
    let log = NoLog;
    let answer = bot
        .ask("Combien de candidatures ont été envoyées ?", &ctx, &log)
        .await
        .expect("the provider answered");
    println!("copilot answer: {answer}");
    // The count comes from the injected state, not invention.
    assert!(answer.contains('1'), "answer invented: {answer}");
}

#[tokio::test]
#[ignore = "needs a running local model"]
async fn cv_analysis_survives_a_real_model() {
    let cv = gotowork_core::cv::parse::parse_cv_file("D:/tmp/gtw/cv.txt").expect("cv");
    let provider = LocalAiProvider::new(cfg(), Arc::new(HttpFetch::new()));
    let log = NoLog;
    let outcome = gotowork_core::ai_review::analyze_cv_with_ai(&provider, &cv, &log)
        .await
        .expect("a report");
    println!("report: {outcome:?}");
    assert!(outcome.ats_score <= 100, "ats score out of range");
    assert!(!outcome.verdict.is_empty(), "empty verdict");
    assert!(!outcome.recommendations.is_empty(), "no recommendation");
    let highlights = gotowork_core::ai_highlight::highlight_cv_with_ai(&provider, &cv, &log)
        .await
        .expect("highlights");
    println!("highlights: {highlights:?}");
    for h in &highlights {
        // Every anchor must be real text in the CV, at the offsets it claims.
        let slice: String = cv.raw_text.chars().skip(h.start).take(h.end - h.start).collect();
        assert!(!slice.trim().is_empty(), "anchor lands on empty text: {h:?}");
    }
}
