/// The copilot: a chat aware of the CV and of the active search run.
///
/// The context (CV summary, live search status) is injected into the system
/// message, so the assistant answers "how is my search going?", "which jobs are
/// worth applying to?", "why was I not auto-applied to X?" from real state, and
/// never from invented results. The conversation buffer is bounded: the last 20
/// turns are kept, so a long session cannot grow the prompt without limit.
use std::sync::Mutex;

use crate::provider::{LocalAiProvider, ProviderError, Log};
use crate::types::{ChatContext, ChatMessage, ChatRole, ParsedCV, SearchRun};

const MAX_TURNS: usize = 20;

pub struct Chatbot {
    provider: LocalAiProvider,
    history: Mutex<Vec<ChatMessage>>,
}

impl Chatbot {
    pub fn new(provider: LocalAiProvider) -> Self {
        Self { provider, history: Mutex::new(Vec::new()) }
    }

    /// One turn: the bounded history plus the system context is sent, the reply
    /// is appended and returned.
    pub async fn ask(&self, user_message: &str, ctx: &ChatContext, log: &dyn Log) -> Result<String, ProviderError> {
        let system = build_system_prompt(ctx);
        {
            let mut h = self.history.lock().unwrap();
            h.push(ChatMessage { role: ChatRole::User, content: user_message.to_string() });
            // Keep the window bounded.
            if h.len() > MAX_TURNS {
                let start = h.len() - MAX_TURNS;
                h.drain(0..start);
            }
        }
        let messages = {
            let h = self.history.lock().unwrap();
            let mut msgs = vec![ChatMessage { role: ChatRole::System, content: system }];
            msgs.extend(h.iter().cloned());
            msgs
        };
        let reply = self.provider.complete(&messages, Some(0.6), Some(700), log).await?;
        let mut h = self.history.lock().unwrap();
        h.push(ChatMessage { role: ChatRole::Assistant, content: reply.clone() });
        if h.len() > MAX_TURNS {
            let start = h.len() - MAX_TURNS;
            h.drain(0..start);
        }
        Ok(reply)
    }

    pub fn reset(&self) {
        self.history.lock().unwrap().clear();
    }

    pub fn history_len(&self) -> usize {
        self.history.lock().unwrap().len()
    }

    /// The last messages sent, for tests.
    pub fn last_messages(&self) -> Vec<ChatMessage> {
        self.history.lock().unwrap().clone()
    }
}

/// Build the system prompt: role, language, honesty rule, then the context.
pub fn build_system_prompt(ctx: &ChatContext) -> String {
    let mut parts: Vec<String> = vec![
        "You are GoToWork, a job-search copilot running inside a desktop app.".to_string(),
        "Be concise, practical and honest. Answer in the user's language (default French).".to_string(),
        "Never fabricate job results; only reference what is provided in context.".to_string(),
    ];
    if let Some(name) = ctx.user_name.as_deref().filter(|s| !s.is_empty()) {
        parts.push(format!("The user's name is {name}."));
    }
    if let Some(summary) = ctx.cv_summary.as_deref().filter(|s| !s.is_empty()) {
        parts.push(format!("CV summary: {summary}"));
    }
    if let Some(status) = ctx.search_status.as_deref().filter(|s| !s.is_empty()) {
        parts.push(format!("Current search status: {status}"));
    }
    // The project's application history is the number the interface displays; the
    // copilot must say the same number.
    parts.push(format!("Candidatures enregistrées dans le projet : {}.", ctx.application_count.unwrap_or(0)));
    // L'adresse des formulaires vient du profil ; le copilote ne doit pas en inventer.
    if let Some(email) = ctx.contact_email.as_deref().filter(|s| !s.is_empty()) {
        parts.push(format!("Adresse e-mail à donner aux formulaires de candidature : {email}. Ne propose aucune autre adresse."));
    }
    parts.join("\n")
}

/// Build the chat context from current state (CV summary + search status).
pub fn build_chat_context(user_name: Option<&str>, cv: Option<&ParsedCV>, active_run: Option<&SearchRun>) -> ChatContext {
    ChatContext {
        user_name: user_name.filter(|s| !s.is_empty()).map(|s| s.to_string()),
        cv_summary: cv.map(summarize_cv),
        search_status: Some(match active_run {
            Some(run) => summarize_run(run),
            None => "no active run".to_string(),
        }),
        // The caller (the app) knows the project's application history; this
        // builder only sees the run, so it starts at zero and the app fills it.
        application_count: None,
        contact_email: None,
    }
}

/// A one-paragraph CV summary in plain language, for the copilot.
pub fn summarize_cv(cv: &ParsedCV) -> String {
    let skills = cv.skills.iter().take(10).cloned().collect::<Vec<_>>().join(", ");
    format!(
        "{name} – {}, {} (~{}y). Skills: {skills}.",
        cv.title.as_deref().unwrap_or("Role"),
        cv.seniority.label_fr(),
        cv.estimated_years_of_experience,
        name = cv.contact.name.as_deref().unwrap_or("Personne non nommée"),
    )
}

/// The run status as the string the UI and the log use.
fn run_status_str(s: &crate::types::RunStatus) -> &'static str {
    use crate::types::RunStatus::*;
    match s {
        Idle => "idle",
        Searching => "searching",
        AwaitingApproval => "awaiting-approval",
        Applying => "applying",
        Done => "done",
        Error => "error",
    }
}

/// A live status line for the active run, in the same shape as the TS version
/// (`mode=…, status=…, applied=…`), extended with the top results and the last
/// journal lines so "why was I not applied to X?" is answerable from real state.
pub fn summarize_run(run: &SearchRun) -> String {
    let mut lines = vec![format!(
        "mode={}, status={}, applied={}",
        mode_str(&run.mode),
        run_status_str(&run.status),
        run.applied_job_ids.len()
    )];
    lines.push(format!("{} offre(s) analysée(s)", run.results.len()));
    for s in run.results.iter().filter(|s| s.eligible_for_auto_apply).take(6) {
        let job = run.jobs.iter().find(|j| j.id == s.job_id);
        let (title, company) = job.map(|j| (j.title.as_str(), j.company.as_str())).unwrap_or(("?", "?"));
        lines.push(format!("- {} ({}) score {:.0}%", title, company, s.score * 100.0));
    }
    for entry in run.log.iter().rev().take(5) {
        lines.push(format!("[{}] {}", level_str(&entry.level), entry.message));
    }
    lines.join("
")
}

fn mode_str(m: &crate::types::SearchMode) -> &'static str {
    use crate::types::SearchMode::*;
    match m { Basic => "basic", Hybrid => "hybrid", Total => "total" }
}

fn level_str(level: &crate::types::LogLevel) -> &'static str {
    use crate::types::LogLevel::*;
    match level { Info => "info", Success => "success", Warn => "warn", Error => "error" }
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::{StubFetch, VecLog, cfg};
    use crate::types::{ProviderKind, SeniorityBand};

    fn provider_with(content: &str) -> (Chatbot, std::sync::Arc<StubFetch>) {
        let stub = StubFetch::new(vec![(200u16, format!(r#"{{"choices":[{{"message":{{"content":"{content}"}}}}]}}"#))]);
        let cfg = cfg("c", ProviderKind::Ollama, "C", "http://127.0.0.1:11434/v1", "m");
        (Chatbot::new(LocalAiProvider::new(cfg, stub.clone())), stub)
    }

    /// Ported from `test/service.test.ts` (chat history test): the prompt is
    /// bounded to 20 turns.
    #[tokio::test]
    async fn history_is_bounded_to_20_turns() {
        let (bot, stub) = provider_with("ok");
        let ctx = ChatContext::default();
        for i in 0..25 {
            bot.ask(&format!("q{i}"), &ctx, &VecLog::new()).await.unwrap();
        }
        assert_eq!(bot.history_len(), 20);
        let sent: serde_json::Value = serde_json::from_str(&stub.body_at(24)).unwrap();
        let msgs = sent["messages"].as_array().unwrap();
        // system + 20 messages, the last question is in the window.
        assert_eq!(msgs.len(), 21);
        assert_eq!(msgs[0]["role"].as_str(), Some("system"));
        assert_eq!(msgs[20]["content"].as_str(), Some("q24"));
    }

    /// A question about the application count gets the number the interface
    /// shows, even with no active run: the project history is in the context.
    #[tokio::test]
    async fn the_prompt_carries_the_application_count() {
        let mut ctx = ChatContext::default();
        ctx.application_count = Some(2);
        ctx.search_status = Some("no active run".into());
        let prompt = build_system_prompt(&ctx);
        assert!(prompt.contains("Candidatures enregistrées dans le projet : 2."), "{prompt}");
        let (bot, stub) = provider_with("ok");
        bot.ask("combien de candidatures ?", &ctx, &VecLog::new()).await.unwrap();
        let sent: serde_json::Value = serde_json::from_str(&stub.body_at(0)).unwrap();
        let system = sent["messages"][0]["content"].as_str().unwrap();
        assert!(system.contains("projet : 2"), "{system}");
    }

    /// L'adresse des formulaires vient du profil : le prompt la donne telle quelle,
    /// et n'en propose aucune quand le profil est vide.
    #[tokio::test]
    async fn the_prompt_gives_the_profile_email_and_invents_none() {
        let mut ctx = ChatContext::default();
        ctx.application_count = Some(0);
        ctx.contact_email = Some("axel.pierre.dev@outlook.fr".into());
        let prompt = build_system_prompt(&ctx);
        assert!(
            prompt.contains("Adresse e-mail à donner aux formulaires de candidature : axel.pierre.dev@outlook.fr."),
            "{prompt}"
        );
        let mut vide = ChatContext::default();
        vide.contact_email = Some(String::new());
        let prompt = build_system_prompt(&vide);
        assert!(!prompt.contains("Adresse e-mail"), "{prompt}");
    }

    /// Ported from `test/service.test.ts` (context test): the CV summary and the
    /// run status reach the model.
    #[tokio::test]
    async fn the_system_prompt_carries_the_cv_summary_and_the_run_status() {
        let cv = ParsedCV {
            source_file: "cv.txt".into(),
            raw_text: "…".into(),
            contact: Default::default(),
            sections: Default::default(),
            seniority: SeniorityBand::Mid,
            estimated_years_of_experience: 5,
            skills: vec!["React".into(), "TypeScript".into()],
            title: Some("Développeur Frontend".into()),
        };
        let ctx = build_chat_context(Some("Axel"), Some(&cv), None);
        assert!(ctx.user_name.as_deref() == Some("Axel"));
        let summary = ctx.cv_summary.clone().unwrap();
        assert!(summary.contains("5y"), "{summary}");
        assert!(summary.contains("React"), "{summary}");
        assert!(summary.contains("mid"), "{summary}");

        let (bot, stub) = provider_with("ok");
        bot.ask("comment va ma recherche ?", &ctx, &VecLog::new()).await.unwrap();
        let sent: serde_json::Value = serde_json::from_str(&stub.body_at(0)).unwrap();
        let system = sent["messages"][0]["content"].as_str().unwrap();
        assert!(system.contains("CV summary:"), "{system}");
        assert!(system.contains("React"), "{system}");
        assert!(system.contains("no active run"), "{system}");
    }

    /// Ported from `test/service.test.ts` (summary test): the summary is written
    /// for a person, not a developer.
    #[test]
    fn the_summary_is_plain_language() {
        let cv = ParsedCV {
            source_file: "cv.txt".into(),
            raw_text: "…".into(),
            contact: Default::default(),
            sections: Default::default(),
            seniority: SeniorityBand::Senior,
            estimated_years_of_experience: 9,
            skills: (0..15).map(|i| format!("skill{i}")).collect(),
            title: Some("Ingénieur".into()),
        };
        let s = summarize_cv(&cv);
        assert!(s.contains("Ingénieur"), "{s}");
        assert!(s.contains("senior"), "{s}");
        assert!(s.contains("9y"), "{s}");
        assert!(!s.contains("skill10"), "skills must be capped at 10: {s}");
    }

    /// Ported from `test/service.test.ts` (run status test): the live run status
    /// names the mode, the applications, and the journal.
    #[tokio::test]
    async fn the_run_status_names_mode_applications_and_journal() {
        let mut run = SearchRun {
            id: "run1".into(),
            mode: crate::types::SearchMode::Hybrid,
            query: "react".into(),
            created_at: 0,
            status: crate::types::RunStatus::Idle,
            jobs: vec![],
            results: vec![],
            applied_job_ids: vec![],
            log: vec![],
            pending_approval: None,
        };
        run.status = crate::types::RunStatus::Done;
        run.log.push(crate::types::LogEntry {
            level: crate::types::LogLevel::Info,
            ts: 0,
            message: "Recherche terminée. 2 offre(s) analysée(s), 1 candidature envoyée. Le poste demandé est senior ; votre CV est senior — écart de 0 crans. 1 candidature envoyée automatiquement ; 1 offre en attente de validation.".to_string(),
        });
        let ctx = build_chat_context(None, None, Some(&run));
        let status = ctx.search_status.unwrap();
        assert!(status.contains("mode=hybrid"), "{status}");
        assert!(status.contains("applied=0"), "{status}");
        assert!(status.contains("Recherche terminée"), "{status}");
    }

    /// Reset clears the conversation.
    #[tokio::test]
    async fn reset_clears_the_conversation() {
        let (bot, _stub) = provider_with("ok");
        let ctx = ChatContext::default();
        bot.ask("bonjour", &ctx, &VecLog::new()).await.unwrap();
        assert_eq!(bot.history_len(), 2);
        bot.reset();
        assert_eq!(bot.history_len(), 0);
    }
}
