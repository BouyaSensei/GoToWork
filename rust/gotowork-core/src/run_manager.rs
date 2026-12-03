/// Search-run state machine.
///
/// One run drives one query through its lifecycle:
/// `idle → searching → [awaiting-approval] → applying → done | error`.
///
/// How far the machine goes on its own is the mode:
/// - `basic`: stop after scoring; results are recommendations only.
/// - `hybrid`: stop at `awaiting-approval` for each eligible job; the user
///   approves, then we apply.
/// - `total`: run straight through, applying every eligible job.
///
/// The side effects (search, apply, approval, status events) are injected, so
/// the machine is unit-tested without a window, a network, or a browser — the
/// same discipline the TypeScript version used, kept for the port.
use std::sync::{Arc, Mutex};

use async_trait::async_trait;

use crate::hash::unique_id;
use crate::types::{Application, JobPosting, LogLevel, MatchScore, PendingApproval, RunStatus, SearchMode, SearchRun};

#[async_trait]
pub trait RunCallbacks: Send + Sync {
    /// Fetch candidate postings for a query.
    async fn search(&self, query: &str) -> Result<Vec<JobPosting>, String>;
    /// Apply to one job; returns the created application.
    async fn apply(&self, job: &JobPosting, score: &MatchScore) -> Result<Application, String>;
    /// Ask the user to approve a job (hybrid mode). true = proceed.
    async fn request_approval(&self, _job: &JobPosting, _score: &MatchScore) -> bool {
        false
    }
    /// Emit a progress snapshot to the UI.
    fn on_status(&self, _run: &SearchRun) {}
}

pub struct SearchRunManager {
    run: Arc<Mutex<SearchRun>>,
    cb: Arc<dyn RunCallbacks>,
    jobs_by_id: Mutex<Vec<(String, JobPosting)>>,
}

impl SearchRunManager {
    pub fn new(query: &str, mode: SearchMode, cb: Arc<dyn RunCallbacks>) -> Self {
        let run = SearchRun {
            id: unique_id("run_"),
            mode,
            query: query.to_string(),
            created_at: now_millis(),
            status: RunStatus::Idle,
            jobs: Vec::new(),
            results: Vec::new(),
            applied_job_ids: Vec::new(),
            log: Vec::new(),
            pending_approval: None,
        };
        Self { run: Arc::new(Mutex::new(run)), cb, jobs_by_id: Mutex::new(Vec::new()) }
    }

    pub fn current(&self) -> SearchRun {
        self.run.lock().unwrap().clone()
    }

    fn log(&self, level: LogLevel, message: &str) {
        {
            let mut run = self.run.lock().unwrap();
            run.log.push(crate::types::LogEntry { ts: now_millis(), level, message: message.to_string() });
        }
        self.emit();
    }

    fn set_status(&self, status: RunStatus) {
        {
            let mut run = self.run.lock().unwrap();
            run.status = status;
        }
        self.emit();
    }

    /// A structural snapshot, so the UI sees a stable state (the TS version
    /// cloned the arrays; here the clone is the snapshot).
    fn emit(&self) {
        let snapshot = self.current();
        self.cb.on_status(&snapshot);
    }

    /// Append to the run journal (the service logs per-source progress around the run).
    pub fn add_log(&self, level: LogLevel, message: &str) {
        self.log(level, message);
    }

    /// End the run in error without searching (e.g. no sources configured).
    pub fn fail(&self, message: &str) -> SearchRun {
        self.log(LogLevel::Error, message);
        self.set_status(RunStatus::Error);
        self.current()
    }

    /// Inject pre-computed match scores before `execute()` — keeps the run
    /// manager decoupled from the matcher, which needs the whole parsed CV.
    pub fn set_matches(&self, matches: Vec<MatchScore>) {
        {
            let mut run = self.run.lock().unwrap();
            run.results = matches;
        }
        self.emit();
    }

    /// Execute the full run for the active mode.
    pub async fn execute(&self) -> SearchRun {
        self.set_status(RunStatus::Searching);
        let (mode, query) = {
            let run = self.run.lock().unwrap();
            (run.mode, run.query.clone())
        };
        self.log(LogLevel::Info, &format!("Recherche de « {query} » (mode {})…", mode.label_fr()));

        match self.cb.search(&query).await {
            Ok(jobs) => {
                {
                    let mut run = self.run.lock().unwrap();
                    run.jobs = jobs;
                }
                let jobs = self.current().jobs.clone();
                {
                    let mut map = self.jobs_by_id.lock().unwrap();
                    *map = jobs.iter().map(|j| (j.id.clone(), j.clone())).collect();
                }
                self.log(LogLevel::Success, &format!("{} offre(s) candidate(s) trouvée(s).", jobs.len()));
                if jobs.is_empty() {
                    self.set_status(RunStatus::Done);
                    self.log(LogLevel::Warn, "Aucune offre trouvée — élargissez la recherche.");
                    return self.current();
                }
            }
            Err(msg) => {
                self.log(LogLevel::Error, &format!("La recherche a échoué : {msg}"));
                self.set_status(RunStatus::Error);
                return self.current();
            }
        }

        let ranked = {
            let mut run = self.run.lock().unwrap();
            if run.results.is_empty() {
                self.log_inline(&mut run, LogLevel::Warn, "Aucun score fourni — rien à traiter.");
                run.status = RunStatus::Done;
                return run.clone();
            }
            // Stable sort by score, descending.
            run.results.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
            run.results.clone()
        };
        self.emit();

        if mode == SearchMode::Basic {
            self.log(LogLevel::Info, "Mode Basique : recommandations seulement, aucune candidature automatique.");
            self.set_status(RunStatus::Done);
            return self.current();
        }

        for score in ranked {
            let job = {
                let map = self.jobs_by_id.lock().unwrap();
                map.iter().find(|(id, _)| *id == score.job_id).map(|(_, j)| j.clone())
            };
            let Some(job) = job else { continue };

            if mode == SearchMode::Hybrid {
                if !score.eligible_for_auto_apply {
                    self.log(LogLevel::Info, &format!("« {} » chez {} : non éligible à la validation, ignoré.", job.title, job.company));
                    continue;
                }
                self.set_status(RunStatus::AwaitingApproval);
                {
                    let mut run = self.run.lock().unwrap();
                    run.pending_approval = Some(PendingApproval { job_id: job.id.clone(), title: job.title.clone(), company: job.company.clone() });
                }
                self.emit();
                let approved = self.cb.request_approval(&job, &score).await;
                {
                    let mut run = self.run.lock().unwrap();
                    run.pending_approval = None;
                }
                if !approved {
                    self.log(LogLevel::Info, &format!("L'utilisateur a refusé « {} » chez {}.", job.title, job.company));
                    continue;
                }
            } else if !score.eligible_for_auto_apply {
                self.log(LogLevel::Warn, &format!("« {} » chez {} : non éligible à la candidature automatique — ignoré.", job.title, job.company));
                continue;
            }

            self.set_status(RunStatus::Applying);
            self.log(LogLevel::Info, &format!("Candidature à « {} » chez {}…", job.title, job.company));
            match self.cb.apply(&job, &score).await {
                Ok(_) => {
                    {
                        let mut run = self.run.lock().unwrap();
                        run.applied_job_ids.push(job.id.clone());
                    }
                    self.log(LogLevel::Success, &format!("Candidature envoyée à « {} » chez {}.", job.title, job.company));
                }
                Err(msg) => {
                    // A failed application is recorded; the run keeps going.
                    self.log(LogLevel::Error, &format!("Candidature échouée pour « {} » : {}", job.title, msg));
                }
            }
        }

        self.set_status(RunStatus::Done);
        let n = self.current().applied_job_ids.len();
        self.log(LogLevel::Success, &format!("Recherche terminée : {n} candidature(s) envoyée(s)."));
        self.current()
    }

    /// Log while a lock is held (the "nothing to act on" path).
    fn log_inline(&self, run: &mut SearchRun, level: LogLevel, message: &str) {
        run.log.push(crate::types::LogEntry { ts: now_millis(), level, message: message.to_string() });
    }
}

fn now_millis() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{ApplicationStatus, MatchScore, SeniorityBand};

    fn job(title: &str, seniority: SeniorityBand) -> JobPosting {
        JobPosting {
            id: format!("j_{}", title),
            title: title.into(),
            company: "Acme".into(),
            location: "Paris".into(),
            remote: false,
            required_seniority: seniority,
            salary: None,
            url: "https://x".into(),
            source: "test".into(),
            description: title.into(),
            posted_at: None,
        }
    }

    fn match_score(id: &str, score: f64, eligible: bool) -> MatchScore {
        MatchScore {
            job_id: id.into(),
            score,
            seniority_fit: SeniorityBand::Mid,
            skill_matches: vec![],
            skill_gaps: vec![],
            reasons: vec![],
            eligible_for_auto_apply: eligible,
        }
    }

    /// A stub run backend: records what was applied and what the UI saw.
    #[derive(Default)]
    struct Stub {
        jobs: Vec<JobPosting>,
        applied: Mutex<Vec<String>>,
        approve: bool,
        status_seen: Mutex<Vec<RunStatus>>,
    }

    #[async_trait]
    impl RunCallbacks for Stub {
        async fn search(&self, _q: &str) -> Result<Vec<JobPosting>, String> {
            Ok(self.jobs.clone())
        }
        async fn apply(&self, job: &JobPosting, _s: &MatchScore) -> Result<Application, String> {
            self.applied.lock().unwrap().push(job.id.clone());
            Ok(Application {
                id: format!("app_{}", job.id),
                job_id: job.id.clone(),
                job_title: job.title.clone(),
                company: job.company.clone(),
                url: job.url.clone(),
                status: ApplicationStatus::Submitted,
                submitted_at: Some(0),
                note: None,
                email: None,
            })
        }
        async fn request_approval(&self, _job: &JobPosting, _score: &MatchScore) -> bool {
            self.approve
        }
        fn on_status(&self, run: &SearchRun) {
            self.status_seen.lock().unwrap().push(run.status);
        }
    }

    fn stub(jobs: Vec<JobPosting>, approve: bool) -> Arc<Stub> {
        Arc::new(Stub { jobs, applied: Mutex::new(vec![]), approve, status_seen: Mutex::new(vec![]) })
    }
    fn applied(stub: &Arc<Stub>) -> Vec<String> {
        stub.applied.lock().unwrap().clone()
    }
    fn status_seen(stub: &Arc<Stub>) -> Vec<RunStatus> {
        stub.status_seen.lock().unwrap().clone()
    }

    /// Ported from `test/search.test.ts:4` — basic mode surfaces results, never applies.
    #[tokio::test]
    async fn basic_mode_surfaces_results_and_never_applies() {
        let stub = stub(vec![job("A", SeniorityBand::Junior)], false);
        let mgr = SearchRunManager::new("q", SearchMode::Basic, stub.clone());
        mgr.set_matches(vec![match_score("j_A", 0.9, false)]);
        let run = mgr.execute().await;
        assert_eq!(run.status, RunStatus::Done);
        assert_eq!(applied(&stub), Vec::<String>::new());
    }

    /// Ported from `test/search.test.ts:5` — total mode applies only to eligible jobs.
    #[tokio::test]
    async fn total_mode_applies_only_to_eligible_jobs() {
        let stub = stub(vec![job("Good", SeniorityBand::Junior), job("Bad", SeniorityBand::Lead)], false);
        let mgr = SearchRunManager::new("q", SearchMode::Total, stub.clone());
        mgr.set_matches(vec![match_score("j_Good", 0.9, true), match_score("j_Bad", 0.3, false)]);
        let run = mgr.execute().await;
        assert_eq!(run.status, RunStatus::Done);
        assert_eq!(applied(&stub), vec!["j_Good"]);
        assert_eq!(run.applied_job_ids.len(), 1);
    }

    /// Ported from `test/search.test.ts:6` — hybrid blocks on approval and respects the decision.
    #[tokio::test]
    async fn hybrid_mode_blocks_on_approval_and_respects_the_decision() {
        let stub = stub(vec![job("H", SeniorityBand::Junior)], true);
        let mgr = SearchRunManager::new("q", SearchMode::Hybrid, stub.clone());
        mgr.set_matches(vec![match_score("j_H", 0.8, true)]);
        let run = mgr.execute().await;
        assert_eq!(run.status, RunStatus::Done);
        assert_eq!(applied(&stub), vec!["j_H"]);
        assert!(status_seen(&stub).contains(&RunStatus::AwaitingApproval), "the UI must see the approval gate");
        // The gate is released after the decision.
        assert_eq!(run.pending_approval, None);
    }

    /// A declined job in hybrid mode is not applied, and the refusal is logged.
    #[tokio::test]
    async fn a_declined_approval_in_hybrid_mode_is_not_applied() {
        let stub = stub(vec![job("H", SeniorityBand::Junior)], false);
        let mgr = SearchRunManager::new("q", SearchMode::Hybrid, stub.clone());
        mgr.set_matches(vec![match_score("j_H", 0.8, true)]);
        let run = mgr.execute().await;
        assert_eq!(run.status, RunStatus::Done);
        assert!(applied(&stub).is_empty());
        assert!(run.log.iter().any(|l| l.message.contains("refusé")), "the refusal is in the journal");
    }

    /// Ported from `test/search.test.ts:7` — a failing apply is logged, the run continues.
    #[tokio::test]
    async fn a_failing_apply_is_logged_and_does_not_abort_the_run() {
        struct Failing;
        #[async_trait]
        impl RunCallbacks for Failing {
            async fn search(&self, _q: &str) -> Result<Vec<JobPosting>, String> {
                Ok(vec![job("X", SeniorityBand::Junior)])
            }
            async fn apply(&self, _job: &JobPosting, _s: &MatchScore) -> Result<Application, String> {
                Err("network down".to_string())
            }
        }
        let mgr = SearchRunManager::new("q", SearchMode::Total, Arc::new(Failing));
        mgr.set_matches(vec![match_score("j_X", 0.9, true)]);
        let run = mgr.execute().await;
        assert_eq!(run.status, RunStatus::Done);
        assert!(run.log.iter().any(|l| l.level == LogLevel::Error), "the failure must be in the journal");
    }

    /// The run journal is in French: the reader understands what happened.
    #[tokio::test]
    async fn the_journal_is_in_french() {
        let stub = stub(vec![job("A", SeniorityBand::Junior)], false);
        let mgr = SearchRunManager::new("react", SearchMode::Basic, stub.clone());
        mgr.set_matches(vec![match_score("j_A", 0.9, false)]);
        let run = mgr.execute().await;
        let lines = run.log.iter().map(|l| l.message.clone()).collect::<Vec<_>>().join(" | ");
        assert!(lines.contains("Mode Basique"), "{lines}");
        assert!(lines.contains("offre(s) candidate(s) trouvée(s)"), "{lines}");
    }

    /// A run that cannot start (no sources) ends in error, in French, journal intact.
    #[tokio::test]
    async fn a_run_without_sources_fails_in_french() {
        let mgr = SearchRunManager::new("q", SearchMode::Basic, stub(vec![], false));
        let run = mgr.fail("Aucune source d'offres activée : ajoutez-en dans Réglages.");
        assert_eq!(run.status, RunStatus::Error);
        assert!(run.log.iter().any(|l| l.message.contains("Aucune source d'offres activée")));
    }
}
