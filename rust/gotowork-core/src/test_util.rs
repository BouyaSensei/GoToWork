/// Shared test scaffolding: a stub network with canned responses, so every
/// source/provider path is exercised without a window, a model, or the network.
/// This is the equivalent of the fake `fetch` the TypeScript tests use.
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;

use crate::provider::{Fetch, Log};
use crate::types::{LogLevel, ProviderConfig, ProviderKind};

pub struct Recorded {
    pub url: String,
    pub method: String,
    pub headers: BTreeMap<String, String>,
    pub body: String,
}

pub struct StubFetch {
    responses: Mutex<Vec<(u16, String)>>,
    calls: Mutex<Vec<Recorded>>,
}

impl StubFetch {
    pub fn new(responses: Vec<(u16, String)>) -> Arc<Self> {
        Arc::new(Self { responses: Mutex::new(responses), calls: Mutex::new(Vec::new()) })
    }
    pub fn calls(&self) -> usize {
        self.calls.lock().unwrap().len()
    }
    pub fn url_at(&self, i: usize) -> String {
        self.calls.lock().unwrap().get(i).map(|c| c.url.clone()).unwrap_or_default()
    }
    pub fn method_at(&self, i: usize) -> String {
        self.calls.lock().unwrap().get(i).map(|c| c.method.clone()).unwrap_or_default()
    }
    pub fn body_at(&self, i: usize) -> String {
        self.calls.lock().unwrap().get(i).map(|c| c.body.clone()).unwrap_or_default()
    }
    pub fn header_at(&self, i: usize, key: &str) -> String {
        self.calls
            .lock()
            .unwrap()
            .get(i)
            .and_then(|c| {
                c.headers
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case(key))
                    .map(|(_, v)| v.clone())
            })
            .unwrap_or_default()
    }
}

#[async_trait]
impl Fetch for StubFetch {
    async fn request(
        &self,
        url: &str,
        method: &str,
        headers: &BTreeMap<String, String>,
        body: Option<&str>,
    ) -> Result<(u16, String), String> {
        self.calls.lock().unwrap().push(Recorded {
            url: url.to_string(),
            method: method.to_string(),
            headers: headers.clone(),
            body: body.unwrap_or("").to_string(),
        });
        let mut q = self.responses.lock().unwrap();
        if q.is_empty() {
            return Err("no stubbed response left".into());
        }
        // Like the TS stub, the last canned response repeats once the list is used up.
        if q.len() == 1 {
            return Ok(q[0].clone());
        }
        Ok(q.remove(0))
    }
}

pub struct VecLog(pub Mutex<Vec<(LogLevel, String)>>);
impl Log for VecLog {
    fn log(&self, level: LogLevel, msg: &str) {
        self.0.lock().unwrap().push((level, msg.to_string()));
    }
}
impl VecLog {
    pub fn new() -> Self {
        VecLog(Mutex::new(vec![]))
    }
    pub fn lines(&self) -> Vec<String> {
        self.0.lock().unwrap().iter().map(|(_, m)| m.clone()).collect()
    }
}

pub fn cfg(id: &str, kind: ProviderKind, label: &str, base_url: &str, model: &str) -> ProviderConfig {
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
