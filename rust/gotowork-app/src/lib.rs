/// The app process: the service (same orchestration as the TS main process) plus
/// the Tauri commands and events that expose it to the interface.
///
/// No business rule lives here: parsing, matching, the run machine, the sources,
/// the AI calls all come from `gotowork-core`. This file only wires state,
/// events, the browser, and the file dialog.
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::oneshot;

use gotowork_core::chatbot::{build_chat_context, Chatbot};
use gotowork_core::hash::unique_id;
use gotowork_core::location::{filter_jobs, filter_log_line};
use gotowork_core::matcher::match_jobs_with_query;
use gotowork_core::provider::{Fetch, HttpFetch, LocalAiProvider, Log};
use gotowork_core::run_manager::{RunCallbacks, SearchRunManager};
use gotowork_core::sources::{FranceTravailJobSource, JobSource, JsonApiJobSource, LinkedinJobSource, LocalFileJobSource, ManualJobSource, RssJobSource};
use gotowork_core::csv;
use gotowork_core::store::Store;
use gotowork_core::types::*;

/// Requests come from the interface in camelCase — the same shapes the TS API used.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchRunReq {
    pub mode: SearchMode,
    pub query: String,
    #[serde(default)]
    pub manual_blob: Option<String>,
    #[serde(default)]
    pub cv: Option<ParsedCV>,
    #[serde(default)]
    pub location: Option<LocationFilter>,
    /// Couche de filtrage des offres (télétravail/hybride, sans senior, salaire) :
    /// absente = aucun filtre, la recherche garde son comportement historique.
    #[serde(default)]
    pub filters: Option<ApplyFilters>,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatAskReq {
    pub message: String,
    #[serde(default)]
    pub context: ChatContext,
}

/// The hybrid approval request pushed to the interface.
#[derive(serde::Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct ApprovalEvent {
    run_id: String,
    job_id: String,
    title: String,
    company: String,
    url: String,
}

pub struct Service {
    store: Mutex<Store>,
    chatbot: Mutex<Option<Arc<Chatbot>>>,
    /// runId → jobId → the answer channel for the hybrid gate.
    approvals: Mutex<HashMap<(String, String), oneshot::Sender<bool>>>,
    active_run: Mutex<Option<Arc<SearchRunManager>>>,
    app: AppHandle,
    fetch: Arc<dyn Fetch>,
    self_handle: Mutex<Option<Arc<Service>>>,
}

impl Service {
    pub fn new(app: AppHandle) -> Arc<Self> {
        let dir = app.path().app_data_dir().expect("app data dir");
        std::fs::create_dir_all(&dir).ok();
        let mut store = Store::new(&dir);
        store.init().ok();
        let svc = Arc::new(Self {
            store: Mutex::new(store),
            chatbot: Mutex::new(None),
            approvals: Mutex::new(HashMap::new()),
            active_run: Mutex::new(None),
            app,
            fetch: Arc::new(HttpFetch::new()),
            self_handle: Mutex::new(None),
        });
        *svc.self_handle.lock().unwrap() = Some(svc.clone());
        svc
    }

    fn clone_self(&self) -> Arc<Service> {
        self.self_handle.lock().unwrap().clone().expect("self handle set at construction")
    }

    fn state(&self) -> Result<AppState, String> {
        self.store.lock().unwrap().get()
    }

    fn update(&self, f: &dyn Fn(&mut AppState)) -> Result<(), String> {
        self.store.lock().unwrap().update(f)?;
        Ok(())
    }

    /// The active provider: the selected one, else the first — only if enabled.
    fn active_provider_cfg(&self) -> Option<ProviderConfig> {
        let s = self.state().ok()?;
        let active = s.active_provider_id.unwrap_or_default();
        let cfg = s
            .providers
            .iter()
            .find(|p| p.id == active)
            .or_else(|| s.providers.first())?;
        if cfg.enabled { Some(cfg.clone()) } else { None }
    }

    fn provider_cfg(&self, id: &str) -> Result<ProviderConfig, String> {
        let s = self.state()?;
        s.providers.into_iter().find(|p| p.id == id).ok_or(format!("Unknown provider \"{id}\""))
    }

    fn provider(&self, cfg: ProviderConfig) -> LocalAiProvider {
        LocalAiProvider::new(cfg, self.fetch.clone())
    }

    /* ------------------------------- CV ------------------------------ */

    pub fn parse_cv(&self, file_path: &str) -> Result<ParsedCV, String> {
        gotowork_core::cv::parse::parse_cv_file(file_path)
    }

    pub fn get_cv(&self) -> Option<ParsedCV> {
        self.state().ok().and_then(|s| s.cv)
    }

    pub fn save_cv(&self, cv: ParsedCV) -> Result<(), String> {
        let cv = Some(cv);
        self.update(&|s| s.cv = cv.clone())
    }

    pub fn clear_cv(&self) -> Result<(), String> {
        self.update(&|s| s.cv = None)
    }

    /// AI read of the CV. `None` when no provider is enabled (the UI shows
    /// nothing); `Some(ok:false)` when the call failed, so a real failure is
    /// surfaced instead of swallowed.
    pub async fn ai_review_cv(&self, cv: ParsedCV) -> Option<CvAiOutcome> {
        let cfg = self.active_provider_cfg()?;
        let provider = self.provider(cfg);
        match gotowork_core::ai_review::analyze_cv_with_ai(&provider, &cv, self).await {
            Ok(report) => Some(CvAiOutcome { ok: true, report: Some(report), error: None }),
            Err(e) => Some(CvAiOutcome { ok: false, report: None, error: Some(e.message) }),
        }
    }

    pub async fn highlight_cv(&self, cv: ParsedCV) -> Option<CvHighlightOutcome> {
        let cfg = self.active_provider_cfg()?;
        let provider = self.provider(cfg);
        match gotowork_core::ai_highlight::highlight_cv_with_ai(&provider, &cv, self).await {
            Ok(highlights) => Some(CvHighlightOutcome { ok: true, highlights: Some(highlights), error: None }),
            Err(e) => Some(CvHighlightOutcome { ok: false, highlights: None, error: Some(e.message) }),
        }
    }

    /* ---------------------------- providers -------------------------- */

    pub fn list_providers(&self) -> Vec<ProviderConfig> {
        self.state().unwrap_or_default().providers
    }

    pub fn save_provider(&self, p: ProviderConfig) -> Result<(), String> {
        let id = p.id.clone();
        self.update(&|s| {
            match s.providers.iter().position(|x| x.id == p.id) {
                Some(i) => s.providers[i] = p.clone(),
                None => s.providers.push(p.clone()),
            }
            if s.active_provider_id.is_none() {
                s.active_provider_id = Some(id.clone());
            }
        })?;
        self.chatbot.lock().unwrap().take();
        Ok(())
    }

    pub fn remove_provider(&self, id: &str) -> Result<(), String> {
        let id = id.to_string();
        self.update(&move |s| {
            s.providers.retain(|p| p.id != id);
            if s.active_provider_id.as_deref() == Some(&id) {
                s.active_provider_id = s.providers.first().map(|p| p.id.clone());
            }
        })?;
        self.chatbot.lock().unwrap().take();
        Ok(())
    }

    pub fn set_active_provider(&self, id: &str) -> Result<(), String> {
        let id = id.to_string();
        self.update(&|s| s.active_provider_id = Some(id.clone()))?;
        self.chatbot.lock().unwrap().take();
        Ok(())
    }

    pub async fn provider_health(&self, id: &str) -> Result<ProviderHealth, String> {
        let cfg = self.provider_cfg(id)?;
        // A disabled provider is reported as down — the badge goes red instead of
        // staying green while the endpoint happens to answer.
        if !cfg.enabled {
            return Ok(ProviderHealth {
                provider_id: id.to_string(),
                reachable: false,
                models: None,
                error: Some("Provider désactivé".into()),
                latency_ms: None,
            });
        }
        Ok(self.provider(cfg).health().await)
    }

    pub async fn active_provider_health(&self) -> Option<ProviderHealth> {
        let cfg = self.active_provider_cfg()?;
        Some(self.provider(cfg).health().await)
    }

    pub async fn probe_models(&self, cfg: ProviderConfig) -> ProviderHealth {
        self.provider(cfg).health().await
    }

    /* ----------------------------- profile -------------------------- */

    pub fn get_profile(&self) -> UserProfile {
        self.state().unwrap_or_default().profile
    }

    /// L'adresse à donner aux formulaires de candidature : celle du profil si elle
    /// est réglée, sinon celle lue dans le CV. Vide quand rien n'est connu.
    pub fn contact_email(&self) -> String {
        let s = match self.state() {
            Ok(s) => s,
            Err(_) => return String::new(),
        };
        let from_profile = s.profile.email.trim();
        if !from_profile.is_empty() {
            return from_profile.to_string();
        }
        s.cv
            .as_ref()
            .and_then(|cv| cv.contact.email.as_ref())
            .map(|e| e.trim().to_string())
            .unwrap_or_default()
    }

    pub fn save_profile(&self, profile: UserProfile) -> Result<(), String> {
        let profile = profile.clone();
        self.update(&|s| s.profile = profile.clone())
    }

    /* ----------------------------- sources -------------------------- */

    pub fn list_sources(&self) -> Vec<JobSourceConfig> {
        self.state().unwrap_or_default().job_sources
    }

    pub fn save_source(&self, source: JobSourceConfig) -> Result<(), String> {
        if source.kind == Some(JobSourceKind::FranceTravail)
            && (source.client_id.as_deref().unwrap_or("").trim().is_empty()
                || source.client_secret.as_deref().unwrap_or("").trim().is_empty())
        {
            return Err("France Travail : le client ID et le secret sont requis (compte gratuit sur francetravail.io).".into());
        }
        self.update(&|s| {
            match s.job_sources.iter().position(|x| x.id == source.id) {
                Some(i) => s.job_sources[i] = source.clone(),
                None => s.job_sources.push(source.clone()),
            }
        })
    }

    pub fn remove_source(&self, id: &str) -> Result<(), String> {
        let id = id.to_string();
        self.update(&move |s| s.job_sources.retain(|x| x.id != id))
    }

    /* ----------------------------- search --------------------------- */

    /// Run a real search for the active mode: fetch every source in parallel (a
    /// dead feed never kills the run), de-duplicate, apply the geographic filter,
    /// score against the CV, then let the mode drive the run.
    pub async fn run_search(&self, req: SearchRunReq) -> Result<SearchRun, String> {
        let state = self.state()?;
        let cv = match req.cv.or(state.cv) {
            Some(cv) => cv,
            None => return Err("Aucun CV enregistré — chargez-en un dans « Analyse CV ».".into()),
        };

        let mut sources: Vec<Arc<dyn JobSource>> = Vec::new();
        if let Some(blob) = req.manual_blob.filter(|b| !b.trim().is_empty()) {
            sources.push(Arc::new(ManualJobSource::new(blob)));
        }
        for cfg in self.list_sources() {
            match cfg.kind.unwrap_or(JobSourceKind::Rss) {
                JobSourceKind::FranceTravail => sources.push(Arc::new(FranceTravailJobSource::new(
                    cfg.client_id.unwrap_or_default(),
                    cfg.client_secret.unwrap_or_default(),
                    Some(cfg.label),
                    self.fetch.clone(),
                ))),
                JobSourceKind::Json => sources.push(Arc::new(JsonApiJobSource::new(cfg.url, Some(cfg.label), self.fetch.clone()))),
                JobSourceKind::LocalFile => sources.push(Arc::new(LocalFileJobSource::new(cfg.url, Some(cfg.label)))),
                JobSourceKind::Linkedin => sources.push(Arc::new(LinkedinJobSource::new(cfg.url, Some(cfg.label), self.fetch.clone()))),
                _ => sources.push(Arc::new(RssJobSource::new(cfg.url, Some(cfg.label), self.fetch.clone()))),
            }
        }

        let cb = Arc::new(AppRunCb { service: self.clone_self(), jobs: Mutex::new(Vec::new()), run_id: Mutex::new(String::new()) });
        let manager = Arc::new(SearchRunManager::new(&req.query, req.mode, cb.clone()));
        *cb.run_id.lock().unwrap() = manager.current().id.clone();
        *self.active_run.lock().unwrap() = Some(manager.clone());

        if sources.is_empty() {
            return Ok(manager.fail("Aucune source d'offres : collez des offres ci-dessus ou ajoutez un flux (RSS/API JSON/France Travail)."));
        }

        let mut jobs: Vec<JobPosting> = Vec::new();
        let futures = sources.iter().map(|s| {
            let s = s.clone();
            let q = req.query.clone();
            let label = s.label();
            async move { (label, s.search(&q).await) }
        });
        for (label, res) in futures::future::join_all(futures).await {
            match res {
                Ok(found) => {
                    manager.add_log(LogLevel::Success, &format!("Source « {label} » : {} offre(s).", found.len()));
                    jobs.extend(found);
                }
                Err(msg) => manager.add_log(LogLevel::Warn, &format!("Source « {label} » indisponible : {msg}")),
            }
        }

        // De-duplicate: URL first, then title+company when there is no URL.
        let mut seen: HashSet<String> = HashSet::new();
        jobs.retain(|j| {
            let key = if !j.url.is_empty() && j.url != "#" { j.url.to_lowercase() } else { format!("{}|{}", j.title, j.company).to_lowercase() };
            seen.insert(key)
        });

        // The geographic filter runs before scoring: the run must never target a
        // job outside the requested area.
        if let Some(loc) = req.location.filter(|l| l.country.is_some() || l.region.is_some()) {
            let before = jobs.len();
            jobs = filter_jobs(jobs, &loc);
            manager.add_log(LogLevel::Info, &filter_log_line(&loc, jobs.len(), before));
        }

        // Then the application criteria (remote/hybrid, no senior, salary): an
        // auto-run must never target a job the user would refuse to read.
        if let Some(f) = req.filters.as_ref().filter(|f| **f != ApplyFilters::default()) {
            let before = jobs.len();
            jobs = gotowork_core::filters::apply_filters(jobs, f);
            let line = gotowork_core::filters::filters_log_line(f, jobs.len(), before);
            if !line.is_empty() {
                manager.add_log(LogLevel::Info, &line);
            }
        }

        *cb.jobs.lock().unwrap() = jobs.clone();
        // la recherche tapee par l'utilisateur fait partie de la notation
        manager.set_matches(match_jobs_with_query(&cv, &jobs, req.mode, &req.query));
        Ok(manager.execute().await)
    }

    /// The hybrid gate: push the request, then wait for the answer. The wait must be
    /// async — a run lives on the runtime, and blocking there would stall the task
    /// that answers the approval.
    async fn request_approval(&self, run_id: &str, job: &JobPosting) -> bool {
        let (tx, rx) = oneshot::channel();
        self.approvals.lock().unwrap().insert((run_id.to_string(), job.id.clone()), tx);
        let _ = self.app.emit("search:approval", ApprovalEvent {
            run_id: run_id.to_string(),
            job_id: job.id.clone(),
            title: job.title.clone(),
            company: job.company.clone(),
            url: job.url.clone(),
        });
        rx.await.unwrap_or(false)
    }

    pub fn respond_approval(&self, run_id: &str, job_id: &str, approved: bool) {
        if let Some(tx) = self.approvals.lock().unwrap().remove(&(run_id.to_string(), job_id.to_string())) {
            let _ = tx.send(approved);
        }
    }

    /* ----------------------------- chatbot -------------------------- */

    pub async fn chat_ask(&self, req: ChatAskReq) -> Result<String, String> {
        let cfg = self
            .active_provider_cfg()
            .ok_or("Aucun fournisseur IA connecté. Ajoutez-en un dans les réglages.")?;
        let bot = {
            let mut slot = self.chatbot.lock().unwrap();
            if slot.is_none() {
                *slot = Some(Arc::new(Chatbot::new(self.provider(cfg))));
            }
            slot.clone().unwrap()
        };
        let run = self.active_run.lock().unwrap().as_ref().map(|m| m.current());
        let mut ctx = build_chat_context(
            Some(self.get_profile().full_name.as_str()),
            self.get_cv().as_ref(),
            run.as_ref(),
        );
        // The project's application history is in the store: the copilot answers
        // with the same number the interface displays.
        ctx.application_count = Some(self.store.lock().unwrap().get().map(|s| s.application_history.len() as u32).unwrap_or(0));
        // le copilote donne l'adresse du profil, il n'en invente pas
        ctx.contact_email = Some(self.contact_email()).filter(|e| !e.is_empty());
        bot.ask(&req.message, &ctx, self).await.map_err(|e| e.message)
    }

    pub fn chat_reset(&self) {
        if let Some(bot) = self.chatbot.lock().unwrap().as_ref() {
            bot.reset();
        }
    }

    pub fn applications(&self) -> Vec<Application> {
        self.state().unwrap_or_default().application_history
    }

    /// L'historique des campagnes, de la plus ancienne a la plus recente.
    pub fn history(&self) -> Vec<SearchRun> {
        self.state().unwrap_or_default().search_runs
    }

    /// Les tableaux que l'application ecrit : preuve lisible d'une campagne,
    /// ouvrable dans un tableur, sans l'application.
    pub fn export_table(&self, kind: &str, run_id: Option<&str>, path: &str) -> Result<String, String> {
        let state = self.state()?;
        let csv = match kind {
            "results" => {
                let run = match run_id {
                    Some(id) => state.search_runs.iter().find(|r| r.id == id),
                    None => state.search_runs.last(),
                };
                csv::results_csv(run.ok_or("Aucune recherche à exporter : lancez une recherche.")?)
            }
            "history" => csv::history_csv(&state.search_runs),
            "applications" => csv::applications_csv(&state.application_history),
            other => return Err(format!("Tableau inconnu : {other}")),
        };
        std::fs::write(path, csv).map_err(|e| format!("Le fichier {} n'a pas pu être écrit : {}", path, e))?;
        Ok(path.to_string())
    }

    /// Le suiveur de candidatures est une action de l'interface : le statut
    /// d'une candidature est écrit dans le projet, pas dans le copiloté.
    pub fn set_application_status(&self, id: &str, status: ApplicationStatus) -> Result<Application, String> {
        let mut store = self.store.lock().unwrap();
        let state = store.update(&|s| {
            if let Some(app) = s.application_history.iter_mut().find(|a| a.id == id) {
                app.status = status;
            }
        })?;
        state
            .application_history
            .into_iter()
            .find(|a| a.id == id)
            .ok_or_else(|| "candidature introuvable dans le projet".to_string())
    }
}

impl Log for Service {
    fn log(&self, level: LogLevel, msg: &str) {
        eprintln!("[{level:?}] {msg}");
    }
}

struct AppRunCb {
    service: Arc<Service>,
    jobs: Mutex<Vec<JobPosting>>,
    run_id: Mutex<String>,
}

#[async_trait]
impl RunCallbacks for AppRunCb {
    async fn search(&self, _query: &str) -> Result<Vec<JobPosting>, String> {
        Ok(self.jobs.lock().unwrap().clone())
    }

    async fn apply(&self, job: &JobPosting, _score: &MatchScore) -> Result<Application, String> {
        let email = self.service.contact_email();
        let app = Application {
            id: unique_id("app_"),
            job_id: job.id.clone(),
            job_title: job.title.clone(),
            company: job.company.clone(),
            url: job.url.clone(),
            status: ApplicationStatus::Submitted,
            submitted_at: Some(now_ms()),
            note: None,
            // la piece de l'envoi : l'adresse donnee aux formulaires
            email: (!email.is_empty()).then_some(email),
        };
        let svc = &self.service;
        svc.update(&|s| s.application_history.insert(0, app.clone()))?;
        // Opening the posting in the browser is best-effort; the record lands in
        // the project history either way.
        if job.url.starts_with("http") {
            let _ = tauri_plugin_opener::open_url(&job.url, None::<&str>);
        }
        Ok(app)
    }

    async fn request_approval(&self, job: &JobPosting, _score: &MatchScore) -> bool {
        let run_id = self.run_id.lock().unwrap().clone();
        self.service.request_approval(&run_id, job).await
    }

    fn on_status(&self, run: &SearchRun) {
        let _ = self.service.app.emit("search:status", run);
        // la campagne terminee entre dans l'historique du projet : l'ecran et le
        // tableau CSV la relisent
        if matches!(run.status, RunStatus::Done | RunStatus::Error) {
            let mut store = self.service.store.lock().unwrap();
            let _ = store.add_run(run.clone());
        }
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/* ------------------------------------------------------------------ */
/*  Tauri commands                                                     */
/* ------------------------------------------------------------------ */

type Svc = std::sync::Arc<Service>;

#[tauri::command]
async fn parse_cv(svc: tauri::State<'_, Svc>, file_path: String) -> Result<ParsedCV, String> {
    svc.parse_cv(&file_path)
}

#[tauri::command]
async fn cv_ai_review(svc: tauri::State<'_, Svc>, cv: ParsedCV) -> Result<Option<CvAiOutcome>, String> {
    Ok(svc.ai_review_cv(cv).await)
}

#[tauri::command]
async fn cv_ai_highlight(svc: tauri::State<'_, Svc>, cv: ParsedCV) -> Result<Option<CvHighlightOutcome>, String> {
    Ok(svc.highlight_cv(cv).await)
}

#[tauri::command]
async fn cv_get(svc: tauri::State<'_, Svc>) -> Result<Option<ParsedCV>, String> {
    Ok(svc.get_cv())
}

#[tauri::command]
async fn cv_save(svc: tauri::State<'_, Svc>, cv: ParsedCV) -> Result<(), String> {
    svc.save_cv(cv)
}

#[tauri::command]
async fn cv_clear(svc: tauri::State<'_, Svc>) -> Result<(), String> {
    svc.clear_cv()
}

#[tauri::command]
async fn pick_file(app: tauri::AppHandle) -> Result<Option<String>, String> {
    // The file dialog is async; the answer is handed back through a channel.
    use tauri_plugin_dialog::DialogExt;
    let (tx, rx) = tokio::sync::oneshot::channel::<Option<String>>();
    app.dialog()
        .file()
        .add_filter("Document", &["pdf", "docx", "txt", "md"])
        .set_title("Choisir le CV")
        .pick_file(move |path| {
            let _ = tx.send(path.map(|p| p.to_string()));
        });
    rx.await.map_err(|e: tokio::sync::oneshot::error::RecvError| e.to_string())
}

#[tauri::command]
async fn pick_json_file(app: tauri::AppHandle) -> Result<Option<String>, String> {
    // le fichier d'offres produit par le script de lecture
    use tauri_plugin_dialog::DialogExt;
    let (tx, rx) = tokio::sync::oneshot::channel::<Option<String>>();
    app.dialog()
        .file()
        .add_filter("Offres", &["json"])
        .set_title("Choisir le fichier d'offres")
        .pick_file(move |path| {
            let _ = tx.send(path.map(|p| p.to_string()));
        });
    rx.await.map_err(|e: tokio::sync::oneshot::error::RecvError| e.to_string())
}

#[tauri::command]
async fn pick_save_path(app: tauri::AppHandle, name: String) -> Result<Option<String>, String> {
    // la destination du tableau est choisie par l'utilisateur, dans la fenetre du systeme
    use tauri_plugin_dialog::DialogExt;
    let (tx, rx) = tokio::sync::oneshot::channel::<Option<String>>();
    app.dialog()
        .file()
        .set_title("Enregistrer le tableau")
        .set_file_name(&name)
        .save_file(move |path| {
            let _ = tx.send(path.map(|p| p.to_string()));
        });
    rx.await.map_err(|e: tokio::sync::oneshot::error::RecvError| e.to_string())
}

#[tauri::command]
async fn provider_list(svc: tauri::State<'_, Svc>) -> Result<Vec<ProviderConfig>, String> {
    Ok(svc.list_providers())
}

#[tauri::command]
async fn provider_save(svc: tauri::State<'_, Svc>, provider: ProviderConfig) -> Result<(), String> {
    svc.save_provider(provider)
}

#[tauri::command]
async fn provider_remove(svc: tauri::State<'_, Svc>, id: String) -> Result<(), String> {
    svc.remove_provider(&id)
}

#[tauri::command]
async fn provider_set_active(svc: tauri::State<'_, Svc>, id: String) -> Result<(), String> {
    svc.set_active_provider(&id)
}

#[tauri::command]
async fn provider_health(svc: tauri::State<'_, Svc>, provider_id: String) -> Result<ProviderHealth, String> {
    svc.provider_health(&provider_id).await
}

#[tauri::command]
async fn provider_active_health(svc: tauri::State<'_, Svc>) -> Result<Option<ProviderHealth>, String> {
    Ok(svc.active_provider_health().await)
}

#[tauri::command]
async fn provider_probe_models(svc: tauri::State<'_, Svc>, provider: ProviderConfig) -> Result<ProviderHealth, String> {
    Ok(svc.probe_models(provider).await)
}

#[tauri::command]
async fn profile_get(svc: tauri::State<'_, Svc>) -> Result<UserProfile, String> {
    Ok(svc.get_profile())
}

#[tauri::command]
async fn profile_save(svc: tauri::State<'_, Svc>, profile: UserProfile) -> Result<(), String> {
    svc.save_profile(profile)
}

#[tauri::command]
async fn search_run(svc: tauri::State<'_, Svc>, req: SearchRunReq) -> Result<SearchRun, String> {
    svc.run_search(req).await
}

#[tauri::command]
async fn search_approve(svc: tauri::State<'_, Svc>, run_id: String, job_id: String, approved: bool) -> Result<(), String> {
    svc.respond_approval(&run_id, &job_id, approved);
    Ok(())
}

#[tauri::command]
async fn source_list(svc: tauri::State<'_, Svc>) -> Result<Vec<JobSourceConfig>, String> {
    Ok(svc.list_sources())
}

#[tauri::command]
async fn source_save(svc: tauri::State<'_, Svc>, source: JobSourceConfig) -> Result<(), String> {
    svc.save_source(source)
}

#[tauri::command]
async fn source_remove(svc: tauri::State<'_, Svc>, id: String) -> Result<(), String> {
    svc.remove_source(&id)
}

#[tauri::command]
async fn applications_list(svc: tauri::State<'_, Svc>) -> Result<Vec<Application>, String> {
    Ok(svc.applications())
}

#[tauri::command]
async fn history_list(svc: tauri::State<'_, Svc>) -> Result<Vec<SearchRun>, String> {
    Ok(svc.history())
}

/// Ce que l'historique du projet dit de la recherche : les compétences qui
/// reviennent le plus dans les manques, et les candidatures envoyées depuis
/// longtemps sans réponse. Rien n'est envoyé, rien n'est décidé ici.
#[tauri::command]
async fn pipeline_summary(svc: tauri::State<'_, Svc>) -> Result<serde_json::Value, String> {
    let state = svc.state()?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    Ok(serde_json::json!({
        "gaps": gotowork_core::pipeline::gap_counts(&state.search_runs, 8),
        "silent": gotowork_core::pipeline::silent_applications(&state.application_history, now),
        "followupDays": gotowork_core::pipeline::FOLLOWUP_DAYS,
    }))
}

#[tauri::command]
async fn export_table(
    svc: tauri::State<'_, Svc>,
    kind: String,
    path: String,
    run_id: Option<String>,
) -> Result<String, String> {
    svc.export_table(&kind, run_id.as_deref(), &path)
}

#[tauri::command]
async fn application_set_status(
    svc: tauri::State<'_, Svc>,
    id: String,
    status: ApplicationStatus,
) -> Result<Application, String> {
    svc.set_application_status(&id, status)
}

#[tauri::command]
async fn open_external(_app: tauri::AppHandle, url: String) -> Result<(), String> {
    tauri_plugin_opener::open_url(&url, None::<&str>).map_err(|e| e.to_string())
}

#[tauri::command]
async fn chat_ask(svc: tauri::State<'_, Svc>, req: ChatAskReq) -> Result<String, String> {
    svc.chat_ask(req).await
}

#[tauri::command]
async fn chat_reset(svc: tauri::State<'_, Svc>) -> Result<(), String> {
    svc.chat_reset();
    Ok(())
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let handle = app.handle().clone();
            app.manage(Service::new(handle));
            // The user double-clicks the app and expects to see it. A window left
            // minimized by the previous session must come back on screen.
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.set_focus();
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            parse_cv, cv_ai_review, cv_ai_highlight, cv_get, cv_save, cv_clear, pick_file,
            provider_list, provider_save, provider_remove, provider_set_active, provider_health,
            provider_active_health, provider_probe_models,
            profile_get, profile_save,
            search_run, search_approve,
            source_list, source_save, source_remove,
            applications_list,
            history_list,
            pipeline_summary,
            export_table,
            pick_json_file,
            pick_save_path,
            application_set_status,
            open_external,
            chat_ask, chat_reset
        ])
        .run(tauri::generate_context!())
        .expect("error while running GoToWork");
}
