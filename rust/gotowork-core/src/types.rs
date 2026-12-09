/// Domain types — the single source of truth for the whole application.
/// These structs are what the host (Tauri commands) returns and what the UI
/// consumes. Their JSON shape is byte-for-byte the shape the TypeScript version
/// used, so a `gotowork-state.json` written by the Electron app is read without
/// migration, and the generated TS definitions (`src/shared/gen/`) match the
/// structs exactly — the UI cannot drift from the host.
/// Field names are camelCase because JSON crossing the boundary uses camelCase
/// (`sourceFile`, `appliedJobIds`, …). Enum strings are the lowercase/kebab
/// variants the UI already renders (`junior`, `awaiting-approval`).
use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;


#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum ProviderKind {
    Ollama,
    Lmstudio,
    /// Any endpoint exposing `/chat/completions` (vLLM, llama.cpp server, …).
    #[serde(rename = "openai-compatible")]
    OpenAiCompatible,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ProviderConfig {
    pub id: String,
    pub kind: ProviderKind,
    /// Human label shown in the UI, e.g. "Ollama (local)".
    pub label: String,
    /// Base URL, e.g. http://127.0.0.1:11434/v1.
    pub base_url: String,
    /// Optional API key. Local providers usually leave this empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    pub model: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ProviderHealth {
    pub provider_id: String,
    pub reachable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub models: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latency_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum ChatRole {
    System,
    User,
    Assistant,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ChatMessage {
    pub role: ChatRole,
    pub content: String,
}


#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum SeniorityBand {
    Junior,
    Mid,
    Senior,
    Lead,
}

impl SeniorityBand {
    /// Rank used by the seniority gate: `|rank(a) - rank(b)|` is the gap in bands.
    pub fn rank(self) -> i32 {
        match self {
            SeniorityBand::Junior => 0,
            SeniorityBand::Mid => 1,
            SeniorityBand::Senior => 2,
            SeniorityBand::Lead => 3,
        }
    }

    pub fn label_fr(self) -> &'static str {
        match self {
            SeniorityBand::Junior => "junior",
            SeniorityBand::Mid => "mid",
            SeniorityBand::Senior => "senior",
            SeniorityBand::Lead => "lead",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ContactInfo {
    /// The person’s name, when the CV states one on its header line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phone: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linkedin: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub website: Option<String>,
}

/// Structured data extracted from a raw CV document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ParsedCV {
    pub source_file: String,
    pub raw_text: String,
    pub contact: ContactInfo,
    pub sections: HashMap<String, String>,
    /// Detected seniority band, inferred from years of experience + keywords.
    pub seniority: SeniorityBand,
    pub estimated_years_of_experience: u32,
    pub skills: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

/// A category of key skills as read by the AI (e.g. "Frontend", "IA", "Intérêts").
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CvSkillGroup {
    pub cat: String,
    pub items: Vec<String>,
}

/// AI-driven read of the CV (recruiter's perspective), produced by the local provider.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CvAiReport {
    /// Overall recruiter assessment, 1–2 sentences.
    pub verdict: String,
    /// ATS readability estimate (0-100) from the AI read.
    pub ats_score: u32,
    pub ats_comment: String,
    pub role: String,
    pub seniority: String,
    pub skill_groups: Vec<CvSkillGroup>,
    pub strengths: Vec<String>,
    pub weaknesses: Vec<String>,
    pub recommendations: Vec<String>,
}

/// Result of an AI CV review: a report, or the failure reason (provider connected
/// but the call failed). The host returns `null` when no provider is configured,
/// which the UI reads as "show nothing" — the same contract as the TS version.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CvAiOutcome {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report: Option<CvAiReport>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// One highlighted issue in the CV text, anchored to exact offsets in `raw_text`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CvHighlight {
    pub start: usize,
    pub end: usize,
    /// critical = bloque/dégrade le recrutement; improvement = axe facultatif.
    pub severity: CvSeverity,
    pub note: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum CvSeverity {
    Critical,
    Improvement,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CvHighlightOutcome {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub highlights: Option<Vec<CvHighlight>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}


#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum AtsSystemName {
    Workday,
    Greenhouse,
    Lever,
    Icims,
    #[serde(rename = "SAP SuccessFactors")]
    SuccessFactors,
    #[serde(rename = "SmartRecruiters")]
    SmartRecruiters,
    BambooHr,
    Taleo,
}

impl AtsSystemName {
    pub fn label(self) -> &'static str {
        match self {
            AtsSystemName::Workday => "Workday",
            AtsSystemName::Greenhouse => "Greenhouse",
            AtsSystemName::Lever => "Lever",
            AtsSystemName::Icims => "iCIMS",
            AtsSystemName::SuccessFactors => "SAP SuccessFactors",
            AtsSystemName::SmartRecruiters => "SmartRecruiters",
            AtsSystemName::BambooHr => "BambooHR",
            AtsSystemName::Taleo => "Taleo",
        }
    }
    pub fn popularity(self) -> &'static str {
        match self {
            AtsSystemName::Workday | AtsSystemName::Greenhouse | AtsSystemName::Lever => "popular",
            _ => "niche",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct AtsCheck {
    pub id: String,
    pub label: String,
    pub score: f64,
    pub passed: bool,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AtsSystemReport {
    pub system: AtsSystemName,
    pub popularity: String,
    pub overall_score: f64,
    pub checks: Vec<AtsCheck>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AtsReport {
    pub cv_file: String,
    pub aggregate_score: f64,
    pub per_system: Vec<AtsSystemReport>,
    pub top_issues: Vec<String>,
    pub recommendations: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct JobPosting {
    pub id: String,
    pub title: String,
    pub company: String,
    pub location: String,
    pub remote: bool,
    /// Detected seniority requirement from the posting text.
    pub required_seniority: SeniorityBand,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub salary: Option<String>,
    pub url: String,
    /// Which source produced this posting (label of the source).
    pub source: String,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub posted_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MatchScore {
    pub job_id: String,
    /// Overall 0..1 fit between the CV and this posting.
    pub score: f64,
    /// Effective band after down/up-weighting.
    pub seniority_fit: SeniorityBand,
    pub skill_matches: Vec<String>,
    pub skill_gaps: Vec<String>,
    pub reasons: Vec<String>,
    /// Whether the mode's guardrails allow auto-applying to this posting.
    pub eligible_for_auto_apply: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum SearchMode {
    /// Recommendations only, never applies.
    Basic,
    /// Stops at the apply link and asks for approval.
    Hybrid,
    /// Auto-applies every eligible posting.
    Total,
}

impl SearchMode {
    pub fn label_fr(self) -> &'static str {
        match self {
            SearchMode::Basic => "Basique",
            SearchMode::Hybrid => "Hybride",
            SearchMode::Total => "Total",
        }
    }
}

/// Feed format of a job source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum JobSourceKind {
    /// Classic RSS/Atom XML.
    Rss,
    /// A public JSON jobs API.
    Json,
    /// The France Travail (Pôle emploi) official API.
    FranceTravail,
    /// A file of offers written by the reading script (`scripts/scrape_offres.py`).
    LocalFile,
    /// LinkedIn guest API (no account). `url` holds the location label, e.g. "Paris, France".
    Linkedin,
}

/// A configured job source persisted for the whole project.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(default, rename_all = "camelCase")]
#[ts(export)]
pub struct JobSourceConfig {
    pub id: String,
    pub label: String,
    /// Feed/API URL. Empty for `france-travail` sources (fixed endpoints).
    pub url: String,
    /// Absent on sources saved before JSON support → treated as `rss`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<JobSourceKind>,
    /// France Travail OAuth2 client credentials (free account at francetravail.io).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_secret: Option<String>,
}

/// Geographic filter applied to the fetched postings (case-insensitive substring),
/// before scoring, so auto-apply never targets a job outside the area.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LocationFilter {
    /// e.g. "France", "Germany", "USA".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub country: Option<String>,
    /// e.g. "Paris", "Berlin", "Remote".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region: Option<String>,
}

/// Couche de filtrage des offres avant la notation : mêmes règles que la
/// campagne LinkedIn (titres senior exclus, télétravail total ou hybride
/// uniquement). Une valeur absente = pas de filtre sur ce point.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct ApplyFilters {
    /// Garder uniquement les postes en télétravail total ou hybride.
    #[serde(default)]
    pub remote_or_hybrid: bool,
    /// Écarter les offres dont le titre exige senior/lead/expert.
    #[serde(default)]
    pub no_senior_title: bool,
    /// Salaire annuel minimum en milliers d'euros, si l'offre l'annonce
    /// (une offre sans salaire annoncé n'est jamais écartée pour cela).
    #[serde(default)]
    pub min_salary_k: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum RunStatus {
    Idle,
    Searching,
    #[serde(rename = "awaiting-approval")]
    AwaitingApproval,
    Applying,
    Done,
    Error,
}

impl RunStatus {
    /// The French label the interface and the journal show. One wording for all.
    pub fn label_fr(self) -> &'static str {
        match self {
            RunStatus::Idle => "prêt",
            RunStatus::Searching => "recherche",
            RunStatus::AwaitingApproval => "validation demandée",
            RunStatus::Applying => "envoi",
            RunStatus::Done => "terminé",
            RunStatus::Error => "erreur",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum LogLevel {
    Info,
    Warn,
    Error,
    Success,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LogEntry {
    pub ts: u64,
    pub level: LogLevel,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PendingApproval {
    pub job_id: String,
    pub title: String,
    pub company: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SearchRun {
    pub id: String,
    pub mode: SearchMode,
    pub query: String,
    pub created_at: u64,
    pub status: RunStatus,
    /// The postings found during this run (for display next to the scores).
    pub jobs: Vec<JobPosting>,
    pub results: Vec<MatchScore>,
    pub applied_job_ids: Vec<String>,
    pub log: Vec<LogEntry>,
    /// The job currently awaiting user approval (hybrid mode), if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_approval: Option<PendingApproval>,
}


#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum ApplicationStatus {
    Draft,
    Submitted,
    Interview,
    Offer,
    Rejected,
    Withdrawn,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Application {
    pub id: String,
    pub job_id: String,
    pub job_title: String,
    pub company: String,
    pub url: String,
    pub status: ApplicationStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub submitted_at: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// L'adresse e-mail utilisée pour la candidature : celle du profil, sinon
    /// celle lue dans le CV. Elle est écrite dans le projet pour que la pièce
    /// jointe au formulaire soit la bonne.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct UserProfile {
    pub full_name: String,
    pub email: String,
    pub phone: String,
    pub linkedin_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub portfolio_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
    /// Cover letter body, scanned by the AI.
    pub cover_letter: String,
}


#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AppState {
    pub version: u32,
    pub providers: Vec<ProviderConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_provider_id: Option<String>,
    pub profile: UserProfile,
    pub application_history: Vec<Application>,
    /// The project CV, persisted once inserted — used by every view.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cv: Option<ParsedCV>,
    pub job_sources: Vec<JobSourceConfig>,
    /// Les dernieres recherches, pour l'historique a l'ecran et le tableau CSV.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub search_runs: Vec<SearchRun>,
}
/// What the copilot knows about the current situation: injected into the system
/// message so it can answer "how is my search going?" without inventing.
#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
#[serde(default, rename_all = "camelCase")]
#[ts(export)]
pub struct ChatContext {
    pub user_name: Option<String>,
    pub cv_summary: Option<String>,
    pub search_status: Option<String>,
    /// Applications recorded in the project, whatever the current run does. The
    /// copilot needs this to answer "how many applications have I sent?" with
    /// the same number the interface shows.
    #[ts(optional)]
    pub application_count: Option<u32>,
    /// L'adresse à donner aux formulaires de candidature. Le copilote doit la
    /// dire telle quelle, pas inventer une adresse.
    #[ts(optional)]
    pub contact_email: Option<String>,
}

