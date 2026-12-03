/// The provider layer: one client, three backends (Ollama, LM Studio, any
/// OpenAI-compatible endpoint), spoken over the raw `/chat/completions` wire —
/// no SDK. Keeping the HTTP shape visible is what lets the empty-completion
/// guard and the JSON-only instruction be enforced in code.
use std::collections::BTreeMap;

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::json_repair::extract_json;
use crate::types::{ChatMessage, ChatRole, LogLevel, ProviderConfig, ProviderKind, ProviderHealth};

/// The network boundary, injected. Tests use a stub with canned answers, so the
/// provider logic (retry, repair, auth, payload) runs without a model — the same
/// trick the TypeScript tests use with a fake `fetch`.
#[async_trait]
pub trait Fetch: Send + Sync {
    async fn request(
        &self,
        url: &str,
        method: &str,
        headers: &BTreeMap<String, String>,
        body: Option<&str>,
    ) -> Result<(u16, String), String>;
}

#[cfg(feature = "net")]
pub struct HttpFetch {
    client: reqwest::Client,
}

#[cfg(feature = "net")]
impl Default for HttpFetch {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(feature = "net")]
impl HttpFetch {
    pub fn new() -> Self {
        Self {
            client: reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(120))
                .build()
                .expect("reqwest client"),
        }
    }
}

#[cfg(feature = "net")]
#[async_trait]
impl Fetch for HttpFetch {
    async fn request(
        &self,
        url: &str,
        method: &str,
        headers: &BTreeMap<String, String>,
        body: Option<&str>,
    ) -> Result<(u16, String), String> {
        let method = reqwest::Method::from_bytes(method.as_bytes()).map_err(|e| e.to_string())?;
        let mut req = self.client.request(method, url);
        for (k, v) in headers {
            req = req.header(k, v);
        }
        if let Some(b) = body {
            req = req.header("content-type", "application/json").body(b.to_string());
        }
        let res = req.send().await.map_err(|e| e.to_string())?;
        let status = res.status().as_u16();
        let text = res.text().await.map_err(|e| e.to_string())?;
        Ok((status, text))
    }
}

/// The journal sink, so an empty completion is visible in the run log with its
/// `finish_reason` (the only way to tell "the model refused" from "the model
/// ran out of tokens").
pub trait Log: Send + Sync {
    fn log(&self, level: LogLevel, msg: &str);
}

impl Log for std::sync::mpsc::Sender<(LogLevel, String)> {
    fn log(&self, level: LogLevel, msg: &str) {
        let _ = self.send((level, msg.to_string()));
    }
}

/// A provider failure, surfaced as a readable message with the provider it came from.
#[derive(Debug, Clone, PartialEq)]
pub struct ProviderError {
    pub message: String,
    pub provider_id: String,
}

impl std::fmt::Display for ProviderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ProviderError {}

/// Extra attempts after an empty completion before giving up.
const MAX_EMPTY_RETRIES: u32 = 2;

pub struct LocalAiProvider {
    config: ProviderConfig,
    fetch: std::sync::Arc<dyn Fetch>,
}

/// Turn a transport failure into a sentence the user can act on. The technical
/// detail (URL, status) stays visible; only the wording is ours.
pub fn french_failure(raw: &str) -> String {
    let low = raw.to_lowercase();
    let cause = if low.contains("connection refused") {
        "connexion refusée par le serveur"
    } else if low.contains("sending request") {
        // reqwest writes "error sending request for url (…)" when nothing answers.
        "impossible d'atteindre le serveur"
    } else if low.contains("dns") || low.contains("resolve") || low.contains("getaddrinfo") {
        "nom de domaine introuvable"
    } else if low.contains("timed out") || low.contains("timeout") {
        "délai dépassé"
    } else if low.contains("ssl") || low.contains("certificate") {
        "certificat TLS refusé"
    } else if low.contains("connection") || low.contains("connect") {
        "impossible de se connecter"
    } else {
        return raw.to_string();
    };
    match regex::Regex::new(r"url[^(]*\(?([^)\s]+)").unwrap().captures(raw) {
        Some(cap) => format!("{cause} ({})", cap.get(1).unwrap().as_str()),
        None => cause.to_string(),
    }
}

impl LocalAiProvider {
    pub fn new(config: ProviderConfig, fetch: std::sync::Arc<dyn Fetch>) -> Self {
        Self { config, fetch }
    }

    pub fn config(&self) -> &ProviderConfig {
        &self.config
    }

    /// Normalize the base URL so it always ends with `/v1` (idempotent: a URL
    /// the user typed with `/v1`, `/v2` or a trailing slash is accepted as-is).
    fn resolve_endpoint(&self) -> String {
        let base = self.config.base_url.trim_end_matches('/').to_string();
        let last = base.rsplit('/').next().unwrap_or("").to_string();
        if last.starts_with('v') && last[1..].chars().all(|c| c.is_ascii_digit()) && last.len() > 1 {
            return base;
        }
        format!("{base}/v1")
    }

    fn headers(&self) -> BTreeMap<String, String> {
        let mut h = BTreeMap::new();
        h.insert("Content-Type".to_string(), "application/json".to_string());
        if let Some(k) = self.config.api_key.as_deref() {
            if !k.is_empty() {
                h.insert("Authorization".to_string(), format!("Bearer {k}"));
            }
        }
        h
    }

        pub async fn health(&self) -> ProviderHealth {
        let started = std::time::Instant::now();
        let url = format!("{}/models", self.resolve_endpoint());
        match self.fetch.request(&url, "GET", &self.headers(), None).await {
            Ok((status, body)) if status < 400 => {
                let parsed: Value = serde_json::from_str(&body).unwrap_or(json!(null));
                let models = parsed
                    .get("data")
                    .and_then(|d| d.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|m| m.get("id").and_then(|v| v.as_str()).map(|s| s.to_string()))
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                ProviderHealth {
                    provider_id: self.config.id.clone(),
                    reachable: true,
                    models: Some(models),
                    error: None,
                    latency_ms: Some(started.elapsed().as_millis() as u64),
                }
            }
            Ok((status, _)) => ProviderHealth {
                provider_id: self.config.id.clone(),
                reachable: false,
                models: None,
                error: Some(format!("HTTP {status}")),
                latency_ms: Some(started.elapsed().as_millis() as u64),
            },
            Err(e) => ProviderHealth {
                provider_id: self.config.id.clone(),
                reachable: false,
                models: None,
                error: Some(french_failure(&e)),
                latency_ms: Some(started.elapsed().as_millis() as u64),
            },
        }
    }

    /// One chat completion. Local models sometimes return an empty completion
    /// (degenerate sampling, KV hiccup, token limit); empty answers come back
    /// instantly, so retry them a couple of times before surfacing the error.
    /// Each empty attempt is logged with its `finish_reason`.
    pub async fn complete(
        &self,
        messages: &[ChatMessage],
        temperature: Option<f64>,
        max_tokens: Option<u32>,
        log: &dyn Log,
    ) -> Result<String, ProviderError> {
        let payload = json!({
            "model": self.config.model,
            "messages": messages,
            "temperature": temperature.unwrap_or(0.4),
            "max_tokens": max_tokens.unwrap_or(1500),
        });
        let body = serde_json::to_string(&payload).unwrap();
        let url = format!("{}/chat/completions", self.resolve_endpoint());
        let mut last_finish = "inconnue".to_string();
        for attempt in 0..=MAX_EMPTY_RETRIES {
            let (status, text) = match self
                .fetch
                .request(&url, "POST", &self.headers(), Some(&body))
                .await
            {
                Ok(r) => r,
                Err(e) => {
                    return Err(ProviderError {
                        message: format!("Network error contacting {}: {}", self.config.label, e),
                        provider_id: self.config.id.clone(),
                    })
                }
            };
            if status >= 400 {
                return Err(ProviderError {
                    message: format!("Provider returned HTTP {status}: {}", shorten(&text, 300)),
                    provider_id: self.config.id.clone(),
                });
            }
            let parsed: Value = serde_json::from_str(&text).unwrap_or(json!(null));
            let choice = parsed.get("choices").and_then(|c| c.get(0));
            if let Some(content) = choice.and_then(|c| c.get("message")).and_then(|m| m.get("content")).and_then(|v| v.as_str()) {
                if !content.is_empty() {
                    return Ok(content.trim().to_string());
                }
            }
            last_finish = choice
                .and_then(|c| c.get("finish_reason"))
                .and_then(|v| v.as_str())
                .unwrap_or("inconnue")
                .to_string();
            if attempt < MAX_EMPTY_RETRIES {
                log.log(
                    LogLevel::Warn,
                    &format!(
                        "Complétion vide du modèle (finish_reason: {}) — nouvelle tentative.",
                        last_finish
                    ),
                );
                tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            }
        }
        Err(ProviderError {
            message: format!(
                "Empty completion (no content in response after {} tentatives, finish_reason: {})",
                MAX_EMPTY_RETRIES + 1,
                last_finish
            ),
            provider_id: self.config.id.clone(),
        })
    }

    /// A completion that must yield JSON: append the JSON-only instruction, get
    /// the raw answer, recover the object.
    pub async fn complete_json(
        &self,
        messages: &[ChatMessage],
        log: &dyn Log,
    ) -> Result<Value, ProviderError> {
        let mut augmented: Vec<ChatMessage> = messages.to_vec();
        augmented.push(ChatMessage {
            role: ChatRole::User,
            content: "Respond with JSON only. No prose, no markdown fences.".to_string(),
        });
        let raw = self.complete(&augmented, None, None, log).await?;
        extract_json(&raw).ok_or(ProviderError {
            message: format!("Le {} n'a pas produit de JSON exploitable.", self.config.label),
            provider_id: self.config.id.clone(),
        })
    }
}

fn shorten(s: &str, max: usize) -> String {
    let one_line = s.replace('\n', " ");
    if one_line.chars().count() > max {
        one_line.chars().take(max).collect()
    } else {
        one_line
    }
}

pub fn sys(content: &str) -> ChatMessage {
    ChatMessage { role: ChatRole::System, content: content.to_string() }
}
pub fn user(content: &str) -> ChatMessage {
    ChatMessage { role: ChatRole::User, content: content.to_string() }
}

pub fn is_local(cfg: &ProviderConfig) -> bool {
    matches!(cfg.kind, ProviderKind::Ollama | ProviderKind::Lmstudio)
        || cfg.base_url.contains("localhost")
        || cfg.base_url.contains("127.0.0.1")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    /// A stub network: canned responses in order, exactly how the TS tests fake `fetch`.
    struct StubFetch {
        responses: Mutex<Vec<(u16, String)>>,
        calls: Mutex<Vec<(String, String, String)>>,
    }

    impl StubFetch {
        fn new(responses: Vec<(u16, String)>) -> Arc<Self> {
            Arc::new(Self { responses: Mutex::new(responses), calls: Mutex::new(Vec::new()) })
        }
        fn body_at(&self, i: usize) -> String {
            self.calls.lock().unwrap().get(i).map(|c| c.2.clone()).unwrap_or_default()
        }
        fn urls(&self) -> Vec<String> {
            self.calls.lock().unwrap().iter().map(|c| c.0.clone()).collect()
        }
        fn calls(&self) -> usize {
            self.calls.lock().unwrap().len()
        }
    }

    #[async_trait]
    impl Fetch for StubFetch {
        async fn request(
            &self,
            url: &str,
            method: &str,
            _headers: &BTreeMap<String, String>,
            body: Option<&str>,
        ) -> Result<(u16, String), String> {
            self.calls.lock().unwrap().push((url.to_string(), method.to_string(), body.unwrap_or("").to_string()));
            let mut q = self.responses.lock().unwrap();
            if q.is_empty() {
                return Err("no stubbed response left".into());
            }
            Ok(q.remove(0))
        }
    }

    struct VecLog(Mutex<Vec<(LogLevel, String)>>);
    impl Log for VecLog {
        fn log(&self, level: LogLevel, msg: &str) {
            self.0.lock().unwrap().push((level, msg.to_string()));
        }
    }
    fn log() -> VecLog {
        VecLog(Mutex::new(vec![]))
    }
    fn cfg(id: &str, kind: ProviderKind, label: &str, base_url: &str, model: &str) -> ProviderConfig {
        ProviderConfig {
            id: id.into(),
            kind,
            label: label.into(),
            base_url: base_url.into(),
            api_key: None,
            model: model.into(),
            enabled: true,
        }
    }
    fn completion(content: &str) -> (u16, String) {
        (200, json!({ "choices": [{ "message": { "content": content } }] }).to_string())
    }
    fn completion_with_finish(content: &str, finish: &str) -> (u16, String) {
        (200, json!({ "choices": [{ "message": { "content": content }, "finish_reason": finish }] }).to_string())
    }

    /// Ported from `test/provider.test.ts:10` — `complete` returns the content, trimmed.
    #[tokio::test]
    async fn complete_returns_the_trimmed_content() {
        let stub = StubFetch::new(vec![completion("  hello world ")]);
        let p = LocalAiProvider::new(cfg("p1", ProviderKind::Ollama, "Ollama", "http://127.0.0.1:11434/v1", "m"), stub.clone());
        let out = p.complete(&[user("hi")], None, None, &log()).await.unwrap();
        assert_eq!(out, "hello world");
    }

    /// Ported from `test/provider.test.ts:11` — `resolveEndpoint` is idempotent on `/v1`.
    #[tokio::test]
    async fn the_endpoint_is_idempotent_on_v1() {
        let stub = StubFetch::new(vec![(200, json!({ "data": [{ "id": "model-a" }, { "id": "model-b" }] }).to_string())]);
        let p = LocalAiProvider::new(cfg("p2", ProviderKind::Lmstudio, "LM", "http://localhost:1234/v1", "m"), stub.clone());
        let h = p.health().await;
        assert_eq!(h.reachable, true);
        assert_eq!(h.models.unwrap(), vec!["model-a", "model-b"]);
        assert_eq!(stub.urls()[0], "http://localhost:1234/v1/models", "the /v1 suffix is not doubled");
    }

    /// Ported from `test/provider.test.ts:12` — `completeJson` parses fenced JSON.
    #[tokio::test]
    async fn complete_json_parses_fenced_json() {
        let stub = StubFetch::new(vec![completion("```json
{\"pass\": true}
```")]);
        let p = LocalAiProvider::new(cfg("p3", ProviderKind::OpenAiCompatible, "X", "http://x", "m"), stub.clone());
        let out = p.complete_json(&[user("x")], &log()).await.unwrap();
        assert_eq!(out["pass"].as_bool(), Some(true));
        // The JSON-only instruction is appended to the messages, as in the TS version.
        let body: Value = serde_json::from_str(&stub.body_at(0)).unwrap();
        assert!(body["messages"].as_array().unwrap().iter().any(|m| m["content"].as_str().unwrap_or("").contains("JSON only")));
    }

    /// Ported from `test/provider.test.ts:13` — empty completions are retried.
    #[tokio::test]
    async fn empty_completions_are_retried_and_recovered() {
        let stub = StubFetch::new(vec![completion(""), completion(""), completion("recovered")]);
        let p = LocalAiProvider::new(cfg("p4", ProviderKind::Ollama, "Ollama", "http://127.0.0.1:11434/v1", "m"), stub.clone());
        let out = p.complete(&[user("hi")], None, None, &log()).await.unwrap();
        assert_eq!(out, "recovered");
        assert_eq!(stub.calls(), 3);
    }

    /// Ported from `test/provider.test.ts:14` — gives up after 3 attempts, with the reason.
    #[tokio::test]
    async fn gives_up_after_three_attempts_with_the_finish_reason() {
        let stub = StubFetch::new(vec![
            completion_with_finish("", "length"),
            completion_with_finish("", "length"),
            completion_with_finish("", "length"),
        ]);
        let p = LocalAiProvider::new(cfg("p5", ProviderKind::Ollama, "Ollama", "http://127.0.0.1:11434/v1", "m"), stub.clone());
        let log = log();
        let err = p.complete(&[user("hi")], None, None, &log).await.unwrap_err();
        assert!(err.message.contains("Empty completion") && err.message.contains("3 tentatives"), "{}", err.message);
        assert!(err.message.contains("finish_reason: length"));
        assert_eq!(stub.calls(), 3);
        let logged = log.0.lock().unwrap().iter().map(|(_, m)| m.clone()).collect::<Vec<_>>().join(" | ");
        assert!(logged.contains("finish_reason: length"), "the journal must record the reason: {logged}");
    }

    /// Ported from `test/provider.test.ts:15` — a refused connection is an unreachable provider.
    #[tokio::test]
    async fn health_reports_a_refused_connection() {
        let stub = StubFetch::new(vec![]);
        let p = LocalAiProvider::new(cfg("p6", ProviderKind::Ollama, "Ollama", "http://127.0.0.1:11434/v1", "m"), stub.clone());
        let h = p.health().await;
        assert!(!h.reachable);
        assert!(h.error.is_some());
    }

    /// The user reads a French cause, not a reqwest dump; the URL stays visible.
    #[test]
    fn transport_failures_are_said_in_french() {
        assert_eq!(
            french_failure("error sending request for url (http://127.0.0.1:11434/v1/models)"),
            "impossible d'atteindre le serveur (http://127.0.0.1:11434/v1/models)"
        );
        assert_eq!(
            french_failure("connection refused on port 11434"),
            "connexion refusée par le serveur"
        );
        assert_eq!(french_failure("the request timed out"), "délai dépassé");
        // An unknown failure keeps the original text: nothing is invented.
        assert_eq!(french_failure("proxy authentication required"), "proxy authentication required");
    }

    /// The request payload carries the model and the messages, as the TS version.
    #[tokio::test]
    async fn the_request_carries_the_model_and_the_messages() {
        let stub = StubFetch::new(vec![completion("{\"ok\":true}")]);
        let p = LocalAiProvider::new(cfg("p7", ProviderKind::Ollama, "Ollama", "http://127.0.0.1:11434", "qwen3:4b"), stub.clone());
        p.complete(&[user("x")], None, None, &log()).await.unwrap();
        let body: Value = serde_json::from_str(&stub.body_at(0)).unwrap();
        assert_eq!(body["model"].as_str(), Some("qwen3:4b"));
        assert_eq!(body["messages"].as_array().unwrap().len(), 1);
        assert_eq!(stub.urls()[0], "http://127.0.0.1:11434/v1/chat/completions");
    }

    /// The CV must never be sent to a remote endpoint: only local providers, or
    /// an explicitly localhost OpenAI-compatible one.
    #[test]
    fn local_endpoints_are_recognised() {
        assert!(is_local(&cfg("a", ProviderKind::Ollama, "O", "http://127.0.0.1:11434/v1", "m")));
        assert!(is_local(&cfg("b", ProviderKind::OpenAiCompatible, "vLLM", "http://localhost:8000/v1", "m")));
        assert!(!is_local(&cfg("c", ProviderKind::OpenAiCompatible, "OpenAI", "https://api.openai.com/v1", "m")));
    }
}
