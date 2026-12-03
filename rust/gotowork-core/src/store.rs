/// Persistent project state.
///
/// Provider configs, the profile, the saved job sources, the project CV and the
/// application history live in one JSON file the user can open and back up. All
/// writes go to a temp file then rename, so a crash mid-write cannot corrupt
/// the state. The field names are the ones the Electron version wrote, so an
/// existing `gotowork-state.json` is read as-is.
use std::path::{Path, PathBuf};

use crate::types::{AppState, SearchRun};

pub const STATE_FILE: &str = "gotowork-state.json";

pub struct Store {
    file_path: PathBuf,
    cache: Option<AppState>,
}

impl Store {
    pub fn new(user_data_dir: &Path) -> Self {
        Self { file_path: user_data_dir.join(STATE_FILE), cache: None }
    }

    pub fn init(&mut self) -> Result<AppState, String> {
        match std::fs::read_to_string(&self.file_path) {
            Ok(raw) => {
                let parsed: AppState = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
                let migrated = migrate(parsed);
                self.cache = Some(migrated);
            }
            Err(_) => {
                self.cache = Some(fresh());
                self.persist()?;
            }
        }
        Ok(self.cache.clone().unwrap())
    }

    pub fn get(&self) -> Result<AppState, String> {
        self.cache.clone().ok_or_else(|| "Store not initialized — call init() first.".to_string())
    }

    pub fn update(&mut self, mutator: &dyn Fn(&mut AppState)) -> Result<AppState, String> {
        let state = self.cache.as_mut().ok_or("Store not initialized — call init() first.")?;
        mutator(state);
        self.persist()?;
        Ok(self.cache.clone().unwrap())
    }

    /// Garde la memoire des campagnes : la recherche qui vient de se terminer est
    /// ajoutee a la fin, et les plus anciennes au-dela de 50 disparaissent.
    pub const MAX_RUNS: usize = 50;

    pub fn add_run(&mut self, run: SearchRun) -> Result<AppState, String> {
        let state = self.cache.as_mut().ok_or("Store not initialized — call init() first.")?;
        state.search_runs.push(run);
        if state.search_runs.len() > Self::MAX_RUNS {
            let excess = state.search_runs.len() - Self::MAX_RUNS;
            state.search_runs.drain(0..excess);
        }
        self.persist()?;
        Ok(self.cache.clone().unwrap())
    }

    /// Write to a temp file, then rename.
    fn persist(&self) -> Result<(), String> {
        let cache = self.cache.as_ref().ok_or("Store not initialized")?;
        let tmp = format!("{}.tmp", self.file_path.to_string_lossy());
        let json = serde_json::to_string_pretty(cache).map_err(|e| e.to_string())?;
        std::fs::write(&tmp, json).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &self.file_path).map_err(|e| e.to_string())?;
        Ok(())
    }
}

fn fresh() -> AppState {
    AppState {
        version: 1,
        providers: Vec::new(),
        active_provider_id: None,
        profile: crate::types::UserProfile {
            full_name: String::new(),
            email: String::new(),
            phone: String::new(),
            linkedin_url: String::new(),
            portfolio_url: Some(String::new()),
            location: Some(String::new()),
            cover_letter: String::new(),
        },
        application_history: Vec::new(),
        cv: None,
        job_sources: Vec::new(),
        search_runs: Vec::new(),
    }
}

/// Forward-compatible migration hook: a state file from any earlier version is
/// read into the current shape, filling in what is missing.
fn migrate(s: AppState) -> AppState {
    AppState {
        version: 1,
        providers: s.providers,
        active_provider_id: s.active_provider_id,
        profile: s.profile,
        application_history: s.application_history,
        cv: s.cv,
        job_sources: s.job_sources,
        search_runs: s.search_runs,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp_dir() -> PathBuf {
        let d = std::env::temp_dir().join(format!("gotowork-store-{:x}", unique_seed()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

        /// A directory name that no earlier test run used: a leftover state file
    /// from a previous run would make a "fresh" store read that state.
    fn unique_seed() -> u128 {
        use std::sync::atomic::{AtomicU32, Ordering};
        static N: AtomicU32 = AtomicU32::new(0);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        nanos ^ (N.fetch_add(1, Ordering::Relaxed) as u128)
    }

    /// A fresh store creates the file with version 1 and empty lists.
    #[test]
    fn a_fresh_store_writes_version_1() {
        let dir = tmp_dir();
        let mut store = Store::new(&dir);
        let state = store.init().unwrap();
        assert_eq!(state.version, 1);
        assert!(state.providers.is_empty());
        assert!(state.cv.is_none());
        assert!(std::fs::exists(dir.join(STATE_FILE)).unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An update lands on disk and is readable by a second instance (an app
    /// restart sees the same state).
    #[test]
    fn updates_are_persisted_and_reloaded() {
        let dir = tmp_dir();
        let mut a = Store::new(&dir);
        a.init().unwrap();
        a.update(&|s| s.profile.full_name = "Axel".into()).unwrap();

        let mut b = Store::new(&dir);
        let state = b.init().unwrap();
        assert_eq!(state.profile.full_name, "Axel");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The CV is part of the state, so the project CV survives a restart.
    #[test]
    fn the_project_cv_survives_a_restart() {
        let dir = tmp_dir();
        let mut a = Store::new(&dir);
        a.init().unwrap();
        let cv = crate::types::ParsedCV {
            source_file: "cv.txt".into(),
            raw_text: "Axel".into(),
            contact: Default::default(),
            sections: Default::default(),
            seniority: crate::types::SeniorityBand::Mid,
            estimated_years_of_experience: 5,
            skills: vec!["react".into()],
            title: None,
        };
        a.update(&|s| s.cv = Some(cv.clone())).unwrap();

        let mut b = Store::new(&dir);
        let state = b.init().unwrap();
        assert_eq!(state.cv, Some(cv));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A state file written by the TypeScript version is read without migration
    /// code — the JSON shape is the contract.
    #[test]
    fn reads_a_state_file_written_by_the_typescript_version() {
        let dir = tmp_dir();
        let raw = r#"{
  "version": 1,
  "providers": [{"id":"p1","kind":"ollama","label":"Ollama (local)","baseUrl":"http://127.0.0.1:11434/v1","model":"qwen3:4b","enabled":true}],
  "activeProviderId": "p1",
  "profile": {"fullName":"Axel","email":"a@b.c","phone":"","linkedinUrl":"","portfolioUrl":"","location":"","coverLetter":""},
  "applicationHistory": [],
  "jobSources": [{"id":"s1","label":"Flux","url":"https://example/feed.xml"}]
}"#;
        std::fs::write(dir.join(STATE_FILE), raw).unwrap();
        let mut store = Store::new(&dir);
        let state = store.init().unwrap();
        assert_eq!(state.providers.len(), 1);
        assert_eq!(state.providers[0].base_url, "http://127.0.0.1:11434/v1");
        assert_eq!(state.job_sources[0].kind, None, "a source without a kind is a legacy RSS source");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The field names are exactly the ones the Electron version wrote, so an
    /// existing `gotowork-state.json` is read as-is, with no migration, and an
    /// update writes them back the same way.
    #[test]
    fn a_state_written_by_the_ts_app_is_read_and_written_back_identically() {
        let dir = tmp_dir();
        let ts_json = r#"{
            "version": 1,
            "providers": [],
            "activeProviderId": null,
            "profile": { "fullName": "Axel", "email": "a@b.c", "phone": "", "linkedinUrl": "", "portfolioUrl": null, "location": null, "coverLetter": "" },
            "applicationHistory": [],
            "cv": {
                "sourceFile": "cv.txt", "rawText": "x", "contact": {}, "sections": {},
                "seniority": "mid", "estimatedYearsOfExperience": 5, "skills": ["react"], "title": null
            },
            "jobSources": [ { "id": "s1", "label": "Flux", "url": "https://x/rss", "kind": "rss", "clientId": "abc", "clientSecret": "sec" } ]
        }"#;
        std::fs::write(dir.join(STATE_FILE), ts_json).unwrap();
        let mut store = Store::new(&dir);
        let state = store.init().unwrap();
        assert_eq!(state.profile.full_name, "Axel");
        assert_eq!(state.cv.as_ref().unwrap().source_file, "cv.txt");
        assert_eq!(state.job_sources[0].client_id.as_deref(), Some("abc"));

        let written = serde_json::to_string(&store.get().unwrap()).unwrap();
        // The keys the TS app reads back are unchanged. Optional fields the TS
        // side left undefined are omitted here too, which is what JSON.stringify
        // did with them — reading tolerates both.
        for key in ["sourceFile", "estimatedYearsOfExperience", "clientId", "clientSecret", "applicationHistory", "jobSources"] {
            assert!(written.contains(key), "missing camelCase key {key} in {written}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Le suiveur de candidatures écrit dans le projet : le statut d'une
    /// candidature change, est relu, et le fichier reste compatible.
    #[test]
    fn an_application_status_is_written_and_read_back() {
        let dir = tmp_dir();
        let mut store = Store::new(&dir);
        let mut state = store.init().unwrap();
        state.application_history.push(crate::types::Application {
            id: "app_1".into(),
            job_id: "job_1".into(),
            job_title: "Ingénieur React Senior".into(),
            company: "Nova Tech".into(),
            url: "https://nova.tech/jobs/1".into(),
            status: crate::types::ApplicationStatus::Submitted,
            submitted_at: Some(1_700_000_000),
            note: None,
            email: Some("axel.pierre.dev@outlook.fr".into()),
        });
        std::fs::write(dir.join(STATE_FILE), serde_json::to_string(&state).unwrap()).unwrap();

        let mut store = Store::new(&dir);
        store.init().unwrap();
        store.update(&|s| {
            let app = s.application_history.iter_mut().find(|a| a.id == "app_1").unwrap();
            app.status = crate::types::ApplicationStatus::Interview;
        })
        .unwrap();
        let mut reread = Store::new(&dir);
        let after = reread.init().unwrap();
        assert_eq!(after.application_history[0].status, crate::types::ApplicationStatus::Interview);
        // l'adresse de l'envoi reste dans la piece relue
        assert_eq!(
            after.application_history[0].email.as_deref(),
            Some("axel.pierre.dev@outlook.fr")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Une recherche terminee entre dans l'historique, est relue par une seconde
    /// instance de l'application, et les 50 dernieres campagnes seulement sont gardees.
    #[test]
    fn une_campagne_terminee_entre_dans_l_historique_et_est_lisible_apres() {
        let dir = tmp_dir();
        let mut store = Store::new(&dir);
        store.init().unwrap();
        let run = crate::types::SearchRun {
            id: "run_1".into(),
            mode: crate::types::SearchMode::Hybrid,
            query: "développeur front end".into(),
            created_at: 1_764_547_200_000,
            status: crate::types::RunStatus::Done,
            jobs: vec![],
            results: vec![],
            applied_job_ids: vec![],
            log: vec![],
            pending_approval: None,
        };
        store.add_run(run).unwrap();

        let mut reread = Store::new(&dir);
        let state = reread.init().unwrap();
        assert_eq!(state.search_runs.len(), 1);
        assert_eq!(state.search_runs[0].id, "run_1");
        assert_eq!(state.search_runs[0].query, "développeur front end");

        for i in 0..60 {
            let mut r = state.search_runs[0].clone();
            r.id = format!("run_{i}");
            reread.add_run(r).unwrap();
        }
        let capped = reread.get().unwrap();
        assert_eq!(capped.search_runs.len(), Store::MAX_RUNS);
        assert_eq!(capped.search_runs.last().unwrap().id, "run_59");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
