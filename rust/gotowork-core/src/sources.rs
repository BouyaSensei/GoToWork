/// Job sources: one interface, four feeds.
///
/// The manual source (a pasted block of postings) always works and needs no
/// network. RSS/Atom sources and public JSON APIs are added behind the same
/// interface, and France Travail (the official French API, OAuth2
/// client-credentials) is the operational source of French postings. Indeed and
/// LinkedIn are bot-walled: the app does not scrape them. A script
/// (`scripts/scrape_offres.py`) reads them in a browser session and writes a
/// JSON file; the `local-file` source reads that file, so the app stays off the
/// bot wall and the same parsing rules apply.
///
/// A source failure is reported, never fatal for the run: the caller keeps the
/// postings from the sources that answered.
use std::collections::BTreeMap;

use async_trait::async_trait;
use regex::Regex;
use serde_json::Value;

use crate::hash::hash_string;
use crate::manual::detect_required_seniority;
use crate::provider::Fetch;
use crate::types::JobPosting;

/// A source yields candidate postings for a free-text query.
#[async_trait]
pub trait JobSource: Send + Sync {
    fn id(&self) -> String;
    fn label(&self) -> String;
    async fn search(&self, query: &str) -> Result<Vec<JobPosting>, String>;
}

/* ------------------------------------------------------------------ */
/*  Manual source                                                      */
/* ------------------------------------------------------------------ */

pub struct ManualJobSource {
    blob: String,
}

#[async_trait]
impl JobSource for ManualJobSource {
    fn id(&self) -> String {
        "manual".into()
    }
    fn label(&self) -> String {
        "Manual / pasted postings".into()
    }
    async fn search(&self, _query: &str) -> Result<Vec<JobPosting>, String> {
        Ok(crate::manual::parse_manual_postings(&self.blob))
    }
}

impl ManualJobSource {
    pub fn new(blob: impl Into<String>) -> Self {
        Self { blob: blob.into() }
    }
}

/* ------------------------------------------------------------------ */
/*  RSS / Atom source                                                  */
/* ------------------------------------------------------------------ */

pub struct RssJobSource {
    feed_url: String,
    label: String,
    fetch: std::sync::Arc<dyn Fetch>,
}

impl RssJobSource {
    pub fn new(feed_url: impl Into<String>, label: Option<String>, fetch: std::sync::Arc<dyn Fetch>) -> Self {
        let url = feed_url.into();
        Self {
            label: label.unwrap_or_else(|| "RSS feed".to_string()),
            feed_url: url,
            fetch,
        }
    }
}

#[async_trait]
impl JobSource for RssJobSource {
    fn id(&self) -> String {
        format!("rss_{}", hash_string(&self.feed_url))
    }
    fn label(&self) -> String {
        self.label.clone()
    }
    async fn search(&self, _query: &str) -> Result<Vec<JobPosting>, String> {
        let (status, body) = self.fetch.request(&self.feed_url, "GET", &BTreeMap::new(), None).await?;
        if status >= 400 {
            return Err(format!("Feed request failed: HTTP {status}"));
        }
        Ok(parse_rss(&body, &self.label))
    }
}

/* ------------------------------------------------------------------ */
/*  JSON API source                                                    */
/* ------------------------------------------------------------------ */

pub struct JsonApiJobSource {
    api_url: String,
    label: String,
    fetch: std::sync::Arc<dyn Fetch>,
}

impl JsonApiJobSource {
    pub fn new(api_url: impl Into<String>, label: Option<String>, fetch: std::sync::Arc<dyn Fetch>) -> Self {
        let url = api_url.into();
        Self {
            label: label.unwrap_or_else(|| "JSON API".to_string()),
            api_url: url,
            fetch,
        }
    }
}

#[async_trait]
impl JobSource for JsonApiJobSource {
    fn id(&self) -> String {
        format!("json_{}", hash_string(&self.api_url))
    }
    fn label(&self) -> String {
        self.label.clone()
    }
    async fn search(&self, _query: &str) -> Result<Vec<JobPosting>, String> {
        let (status, body) = self.fetch.request(&self.api_url, "GET", &BTreeMap::new(), None).await?;
        if status >= 400 {
            return Err(format!("API request failed: HTTP {status}"));
        }
        parse_job_json(&body, &self.label)
    }
}

/// Un fichier d'offres ecrit par le script de lecture (`scripts/scrape_offres.py`).
///
/// L'application ne scrape pas elle-meme : la lecture des sites est faite par le
/// script, qui ecrit ce JSON. La source lit le fichier, et la suite est la meme
/// que pour une API JSON — meme format, meme regles, meme tests.
pub struct LocalFileJobSource {
    path: String,
    label: String,
}

impl LocalFileJobSource {
    pub fn new(path: impl Into<String>, label: Option<String>) -> Self {
        Self {
            label: label.unwrap_or_else(|| "Fichier d'offres".to_string()),
            path: path.into(),
        }
    }
}

#[async_trait]
impl JobSource for LocalFileJobSource {
    fn id(&self) -> String {
        format!("file_{}", hash_string(&self.path))
    }
    fn label(&self) -> String {
        self.label.clone()
    }
    async fn search(&self, _query: &str) -> Result<Vec<JobPosting>, String> {
        let text = std::fs::read_to_string(&self.path)
            .map_err(|e| format!("Le fichier d'offres {} n'est pas lisible : {}", self.path, e))?;
        parse_job_json(&text, &self.label)
    }
}

/// Map a JSON jobs API. The shape is auto-detected: a bare array (RemoteOK
/// style) or `{ "jobs": [...] }` (Remotive style). Stub items with neither a
/// title nor a URL are dropped — real feeds contain them.
pub fn parse_job_json(text: &str, source_label: &str) -> Result<Vec<JobPosting>, String> {
    let data: Value = serde_json::from_str(text).map_err(|_| "Réponse non-JSON de l’API d’offres.".to_string())?;
    let arr: Option<&Vec<Value>> = if data.is_array() {
        data.as_array()
    } else {
        data.get("jobs").and_then(|j| j.as_array())
    };
    let arr = arr.ok_or("Format de réponse inconnu (ni tableau, ni { jobs: [...] }).")?;
    let mut out = Vec::new();
    let mut idx = 0usize;
    for raw in arr {
        if pick(raw, &["position", "title"]).is_empty() && text_of(raw.get("url")).is_empty() {
            continue;
        }
        out.push(json_item_to_posting(raw, idx, source_label));
        idx += 1;
    }
    Ok(out)
}

fn text_of(v: Option<&Value>) -> String {
    v.and_then(|v| v.as_str()).map(|s| s.trim().to_string()).unwrap_or_default()
}

/// First non-empty string among the candidate field names (APIs differ).
fn pick(raw: &Value, keys: &[&str]) -> String {
    for k in keys {
        let s = text_of(raw.get(*k));
        if !s.is_empty() {
            return s;
        }
    }
    String::new()
}

fn json_item_to_posting(raw: &Value, i: usize, source_label: &str) -> JobPosting {
    let title = {
        let t = pick(raw, &["position", "title"]);
        if t.is_empty() { format!("Offre {}", i + 1) } else { t }
    };
    let company = {
        let c = pick(raw, &["company", "company_name"]);
        if c.is_empty() { "Unknown".to_string() } else { c }
    };
    let location = {
        let l = pick(raw, &["location", "candidate_required_location"]);
        if l.is_empty() { "—".to_string() } else { l }
    };
    let description = strip_html(&pick(raw, &["description", "job_description"]));
    let url = {
        let u = text_of(raw.get("url"));
        if u.is_empty() { "#".to_string() } else { u }
    };
    let salary = {
        let s = text_of(raw.get("salary"));
        if s.is_empty() { None } else { Some(s) }
    };
    let blob = format!("{location} {description}");
    JobPosting {
        id: format!("json_{i}_{}", hash_string(&format!("{url}{title}"))),
        title: title.clone(),
        company,
        location,
        remote: remote_re().is_match(&blob),
        required_seniority: detect_required_seniority(&format!("{title}\n{description}")),
        url,
        source: source_label.to_string(),
        description,
        posted_at: Some(now_iso()),
        salary,
    }
}

fn remote_re() -> Regex {
    Regex::new(r"(?i)remote|télétravail|worldwide|anywhere").unwrap()
}

/* ------------------------------------------------------------------ */
/*  France Travail (Pôle emploi)                                       */
/* ------------------------------------------------------------------ */

pub const FT_TOKEN_URL: &str = "https://entreprise.francetravail.fr/connexion/oauth2/access_token?realm=/partenaire";
pub const FT_SEARCH_URL: &str = "https://api.francetravail.io/partenaire/offresdemploi/v2/offres/search";

pub struct FranceTravailJobSource {
    client_id: String,
    client_secret: String,
    label: String,
    fetch: std::sync::Arc<dyn Fetch>,
}

impl FranceTravailJobSource {
    pub fn new(
        client_id: impl Into<String>,
        client_secret: impl Into<String>,
        label: Option<String>,
        fetch: std::sync::Arc<dyn Fetch>,
    ) -> Self {
        Self {
            client_id: client_id.into(),
            client_secret: client_secret.into(),
            label: label.unwrap_or_else(|| "France Travail".to_string()),
            fetch,
        }
    }

    async fn fetch_token(&self) -> Result<String, String> {
        if self.client_id.is_empty() || self.client_secret.is_empty() {
            return Err("France Travail : client ID et secret manquants (compte gratuit sur francetravail.io).".into());
        }
        let form = form_urlencode(&[
            ("grant_type", "client_credentials"),
            ("client_id", &self.client_id),
            ("client_secret", &self.client_secret),
            ("scope", "api_offresdemploiv2"),
        ]);
        let mut headers = BTreeMap::new();
        headers.insert("content-type".to_string(), "application/x-www-form-urlencoded".to_string());
        let (status, body) = self.fetch.request(FT_TOKEN_URL, "POST", &headers, Some(&form)).await?;
        if status >= 400 {
            return Err(format!(
                "Authentification France Travail échouée (HTTP {status}) — vérifiez le client ID et le secret."
            ));
        }
        let data: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
        data.get("access_token")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .ok_or("Réponse d’authentification France Travail sans access_token.".to_string())
    }
}

#[async_trait]
impl JobSource for FranceTravailJobSource {
    fn id(&self) -> String {
        format!("ft_{}", hash_string(&self.client_id))
    }
    fn label(&self) -> String {
        self.label.clone()
    }
    async fn search(&self, query: &str) -> Result<Vec<JobPosting>, String> {
        let token = self.fetch_token().await?;
        let mut params: Vec<(String, String)> = Vec::new();
        let q = query.trim();
        if !q.is_empty() {
            params.push(("motsCles".to_string(), q.to_string()));
        }
        params.push(("range".to_string(), "1-150".to_string()));
        let url = format!("{}?{}", FT_SEARCH_URL, form_urlencode_pairs(&params));
        let mut headers = BTreeMap::new();
        headers.insert("authorization".to_string(), format!("Bearer {token}"));
        let (status, body) = self.fetch.request(&url, "GET", &headers, None).await?;
        if status >= 400 {
            return Err(format!(
                "France Travail a répondu HTTP {status} — vérifiez les identifiants."
            ));
        }
        let data: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
        let offres = data.get("resultats").and_then(|r| r.as_array()).cloned().unwrap_or_default();
        Ok(parse_france_travail(&offres, &self.label))
    }
}

/// Map a `/v2/offres/search` payload to postings. Offers without a title are dropped.
pub fn parse_france_travail(offres: &[Value], source_label: &str) -> Vec<JobPosting> {
    let mut out = Vec::new();
    for o in offres {
        if text_of(o.get("intitule")).trim().is_empty() {
            continue;
        }
        out.push(ft_to_posting(o, out.len(), source_label));
    }
    out
}

fn ft_to_posting(o: &Value, i: usize, source_label: &str) -> JobPosting {
    let id = {
        let s = text_of(o.get("id"));
        if s.is_empty() { format!("ft_{i}") } else { s }
    };
    let title = {
        let t = text_of(o.get("intitule")).trim().to_string();
        if t.is_empty() { format!("Offre {}", i + 1) } else { t }
    };
    let company = {
        let c = text_of(o.get("entreprise").and_then(|e| e.get("nom")));
        if c.is_empty() { "Unknown".to_string() } else { c }
    };
    let lieu = o.get("lieuTravail").cloned().unwrap_or(Value::Null);
    let parts = [text_of(lieu.get("libelle")), text_of(lieu.get("codePostal"))]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>();
    let location = if parts.is_empty() { "France".to_string() } else { parts.join(" ") };
    // Competences join the description so the matcher can score them.
    let skills: Vec<String> = o
        .get("competences")
        .and_then(|c| c.as_array())
        .map(|arr| {
            arr.iter()
                .map(|c| text_of(c.get("nomComp")))
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let mut desc_parts: Vec<String> = Vec::new();
    let d = text_of(o.get("description"));
    if !d.is_empty() { desc_parts.push(d); }
    let contrat = text_of(o.get("typeContratLibelle"));
    if !contrat.is_empty() { desc_parts.push(format!("Contrat : {contrat}")); }
    let duree = text_of(o.get("dureeTravailLibelleConverti"));
    if !duree.is_empty() { desc_parts.push(duree); }
    if !skills.is_empty() { desc_parts.push(format!("Compétences : {}", skills.join(", "))); }
    let description = desc_parts.join("\n");
    let url = {
        let contact = o.get("contact").cloned().unwrap_or(Value::Null);
        let u = text_of(contact.get("urlPostulation"));
        if u.is_empty() {
            let r = text_of(contact.get("urlRecruteur"));
            if r.is_empty() {
                format!("https://candidat.francetravail.fr/offres/recherche/detail/{}", url_encode(&id))
            } else { r }
        } else { u }
    };
    let blob = format!("{location}\n{description}");
    JobPosting {
        id: format!("ft_{}", hash_string(&format!("{url}{title}"))),
        title: title.clone(),
        company,
        location,
        remote: Regex::new(r"(?i)télétravail|teletravail|full remote|100 ?% remote").unwrap().is_match(&blob),
        required_seniority: detect_required_seniority(&format!("{title}\n{description}")),
        url,
        source: source_label.to_string(),
        description,
        posted_at: Some(now_iso()),
        salary: None,
    }
}

/* ------------------------------------------------------------------ */
/*  RSS / Atom parsing                                                 */
/* ------------------------------------------------------------------ */

pub fn parse_rss(xml: &str, source_label: &str) -> Vec<JobPosting> {
    let items: Vec<String> = Regex::new(r"(?s)<item[\s>].*?</item>")
        .unwrap()
        .find_iter(xml)
        .map(|m| m.as_str().to_string())
        .collect();
    if items.is_empty() {
        // Atom fallback.
        return Regex::new(r"(?s)<entry[\s>].*?</entry>")
            .unwrap()
            .find_iter(xml)
            .enumerate()
            .map(|(i, m)| atom_to_posting(m.as_str(), i, source_label))
            .collect();
    }
    items.iter().enumerate().map(|(i, item)| rss_item_to_posting(item, i, source_label)).collect()
}

fn field(xml: &str, tag: &str) -> String {
    let re = Regex::new(&format!(r"(?s)<{tag}[^>]*>(.*?)</{tag}>", tag = regex::escape(tag))).unwrap();
    let m = re.captures(xml).map(|c| c.get(1).map(|m| m.as_str().to_string()).unwrap_or_default()).unwrap_or_default();
    // Unwrap CDATA first: some feeds wrap titles/descriptions in CDATA, and the
    // HTML stripper would otherwise eat the whole block.
    let no_cdata = Regex::new(r"(?s)<!\[CDATA\[(.*?)\]\]>").unwrap().replace_all(&m, "$1").to_string();
    decode_entities(no_cdata.trim())
}

fn rss_item_to_posting(item: &str, i: usize, source_label: &str) -> JobPosting {
    let title = {
        let t = field(item, "title");
        if t.is_empty() { format!("Posting {}", i + 1) } else { t }
    };
    let link = field(item, "link");
    let description = strip_html(&field(item, "description"));
    to_posting(&title, &link, &description, i, source_label, guess_company_from_title(&title))
}

fn atom_to_posting(entry: &str, i: usize, source_label: &str) -> JobPosting {
    let title = {
        let t = field(entry, "title");
        if t.is_empty() { format!("Posting {}", i + 1) } else { t }
    };
    let link = Regex::new(r#"<link[^>]*href="([^"]+)"#)
        .unwrap()
        .captures(entry)
        .map(|c| c.get(1).unwrap().as_str().to_string())
        .unwrap_or_else(|| "#".to_string());
    let summary = strip_html(&{
        let s = field(entry, "summary");
        if s.is_empty() { field(entry, "content") } else { s }
    });
    to_posting(&title, &link, &summary, i, source_label, guess_company_from_title(&title))
}

/// Many job feeds use "Company: Role" titles — recover the company from that convention.
fn guess_company_from_title(title: &str) -> String {
    if let Some(pos) = title.find(": ") {
        if pos > 0 && pos <= 40 {
            return title[..pos].trim().to_string();
        }
    }
    "Unknown".to_string()
}

fn to_posting(title: &str, url: &str, description: &str, i: usize, source_label: &str, company: String) -> JobPosting {
    let company = if company.is_empty() { "Unknown".to_string() } else { company };
    JobPosting {
        id: format!("rss_{i}_{}", hash_string(&format!("{url}{title}"))),
        title: title.to_string(),
        company,
        location: "—".to_string(),
        remote: Regex::new(r"(?i)remote|télétravail").unwrap().is_match(description),
        required_seniority: detect_required_seniority(&format!("{title}\n{description}")),
        url: url.to_string(),
        source: source_label.to_string(),
        description: description.to_string(),
        posted_at: Some(now_iso()),
        salary: None,
    }
}

fn strip_html(s: &str) -> String {
    let no_tags = Regex::new(r"<[^>]+>").unwrap().replace_all(s, " ").to_string();
    let collapsed = Regex::new(r"\s+").unwrap().replace_all(&no_tags, " ").to_string();
    collapsed.trim().to_string()
}

fn decode_entities(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
}

/// `application/x-www-form-urlencoded` (spaces as `+`), like URLSearchParams.
fn form_urlencode(pairs: &[(&str, &str)]) -> String {
    pairs.iter().map(|(k, v)| format!("{}={}", url_encode(k), url_encode_plus(v))).collect::<Vec<_>>().join("&")
}
fn form_urlencode_pairs(pairs: &[(String, String)]) -> String {
    pairs.iter().map(|(k, v)| format!("{}={}", url_encode(k), url_encode_plus(v))).collect::<Vec<_>>().join("&")
}

fn url_encode(s: &str) -> String {
    encode(s, false)
}
fn url_encode_plus(s: &str) -> String {
    encode(s, true)
}

fn encode(s: &str, plus_space: bool) -> String {
    let mut out = String::new();
    for b in s.as_bytes() {
        let c = *b as char;
        if c.is_ascii_alphanumeric() || "-_.!~*'()".contains(c) {
            out.push(c);
        } else if c == ' ' {
            out.push(if plus_space { '+' } else { ' ' });
        } else {
            out.push('%');
            out.push_str(&format!("{:02X}", b));
        }
    }
    out
}

fn now_iso() -> String {
    crate::manual::iso_now()
}



#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::StubFetch;
    use crate::types::SeniorityBand;

    const RSS_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0">
  <channel>
    <title>Offres</title>
    <item>
      <title>Frontend Developer</title>
      <link>https://jobs.example.com/frontend-dev</link>
      <description>React, TypeScript. Remote friendly.</description>
    </item>
    <item>
      <title>Senior Backend Engineer</title>
      <link>https://jobs.example.com/backend</link>
      <description><![CDATA[Python &amp; PostgreSQL, on-site in Paris.]]></description>
    </item>
  </channel>
</rss>"#;

    const ATOM_XML: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<feed xmlns="http://www.w3.org/2005/Atom">
  <title>Jobs</title>
  <entry>
    <title>Data Engineer</title>
    <link href="https://jobs.example.com/data"/>
    <summary>Kafka, Python. Télétravail possible.</summary>
  </entry>
</feed>"#;

    /// Ported from `test/sources.test.ts:1`.
    #[test]
    fn parses_rss_2_items_into_postings() {
        let jobs = parse_rss(RSS_XML, "Test feed");
        assert_eq!(jobs.len(), 2);
        assert_eq!(jobs[0].title, "Frontend Developer");
        assert_eq!(jobs[0].url, "https://jobs.example.com/frontend-dev");
        assert!(jobs[0].description.contains("React"));
        assert!(jobs[0].remote, "Remote friendly must be detected");
        assert_eq!(jobs[0].source, "Test feed");
        assert_eq!(jobs[0].required_seniority, SeniorityBand::Mid);
        assert_eq!(jobs[1].title, "Senior Backend Engineer");
        assert_eq!(jobs[1].required_seniority, SeniorityBand::Senior);
        assert!(!jobs[1].remote);
        assert!(jobs[1].description.contains("Python & PostgreSQL"), "entities decoded: {}", jobs[1].description);
    }

    /// Ported from `test/sources.test.ts:2`.
    #[test]
    fn falls_back_to_atom_entries() {
        let jobs = parse_rss(ATOM_XML, "Atom feed");
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].title, "Data Engineer");
        assert_eq!(jobs[0].url, "https://jobs.example.com/data");
        assert!(jobs[0].remote);
    }

    /// Ported from `test/sources.test.ts:3`.
    #[test]
    fn recovers_the_company_from_company_role_titles() {
        let xml = r#"<?xml version="1.0"?>
<rss version="2.0"><channel><title>Jobs</title>
<item><title>Acme Corp: Frontend Engineer</title><link>https://acme.example/fe</link><description>React.</description></item>
<item><title>Plain Title Without Company</title><link>https://x.example/j</link><description>Vue.</description></item>
</channel></rss>"#;
        let jobs = parse_rss(xml, "WWR");
        assert_eq!(jobs[0].company, "Acme Corp");
        assert_eq!(jobs[1].company, "Unknown");
    }

    /// Ported from `test/sources.test.ts:4`.
    #[test]
    fn unwraps_cdata_wrapped_titles() {
        let xml = r#"<?xml version="1.0"?>
<rss version="2.0"><channel><title>HN</title>
<item><title><![CDATA[Who is hiring? (July 2026)]]></title><link>https://news.ycombinator.com/item?id=123</link><description><![CDATA[Monthly thread. <b>Remote</b> roles welcome.]]></description></item>
</channel></rss>"#;
        let jobs = parse_rss(xml, "HN");
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].title, "Who is hiring? (July 2026)");
        assert!(jobs[0].description.contains("Monthly thread. Remote roles welcome."), "{}", jobs[0].description);
        assert!(jobs[0].remote);
    }

    /// Ported from `test/sources.test.ts:5`.
    #[tokio::test]
    async fn rss_source_fetches_the_feed_and_parses_it() {
        let stub = StubFetch::new(vec![(200, RSS_XML.to_string())]);
        let src = RssJobSource::new("https://example.com/feed.xml", Some("Example".to_string()), stub.clone());
        let jobs = src.search("frontend").await.unwrap();
        assert_eq!(jobs.len(), 2);
        assert!(jobs.iter().all(|j| j.source == "Example"));
        assert_eq!(stub.url_at(0), "https://example.com/feed.xml");
    }

    /// Le fichier écrit par le script de lecture est lu comme une source : meme
    /// format, memes regles de parsage, sans réseau. Un fichier absent ou illisible
    /// est une erreur de source, pas un plantage de la recherche.
    #[tokio::test]
    async fn un_fichier_d_offres_est_lu_comme_une_source() {
        let dir = std::env::temp_dir().join(format!(
            "gotowork-file-source-{:x}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("offres.json");
        std::fs::write(
            &path,
            r#"[{"title":"Développeur front end","company":"Pixid","location":"Paris","url":"https://pixid.jobs/1","description":"React, TypeScript, design system."}]"#,
        )
        .unwrap();
        let src = LocalFileJobSource::new(path.to_string_lossy(), Some("Scrapling".to_string()));
        let jobs = src.search("front").await.unwrap();
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].title, "Développeur front end");
        assert_eq!(jobs[0].source, "Scrapling");
        assert_eq!(jobs[0].required_seniority, SeniorityBand::Mid, "un intitulé sans marque de séniorité est noté intermédiaire");

        let missing = LocalFileJobSource::new(dir.join("absent.json").to_string_lossy(), None);
        let err = missing.search("x").await.unwrap_err();
        assert!(err.contains("n'est pas lisible"), "cause donnée en français : {err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Ported from `test/sources.test.ts:6`.
    #[tokio::test]
    async fn rss_source_reports_a_failed_feed_request() {
        let stub = StubFetch::new(vec![(503, "nope".to_string())]);
        let src = RssJobSource::new("https://example.com/feed.xml", Some("Example".to_string()), stub.clone());
        let err = src.search("x").await.unwrap_err();
        assert!(err.contains("HTTP 503"), "{err}");
    }

    /// Ported from `test/sources.test.ts:7`.
    #[tokio::test]
    async fn manual_source_parses_the_pasted_blob() {
        let blob = "Frontend Dev | Acme | Paris | https://acme.example/job1\nReact, TypeScript, 5 ans d’expérience.\n\nJunior Backend | StartupX | Remote | https://sx.example/job2\nPython, FastAPI.";
        let src = ManualJobSource::new(blob);
        let jobs = src.search("frontend").await.unwrap();
        assert_eq!(jobs.len(), 2);
        assert_eq!(jobs[0].title, "Frontend Dev");
        assert_eq!(jobs[0].company, "Acme");
        assert_eq!(jobs[0].url, "https://acme.example/job1");
        assert!(jobs[1].remote);
        assert_eq!(jobs[1].required_seniority, SeniorityBand::Junior);
    }

    // Trimmed samples of the real API payloads (fetched live), as in the TS tests.
    const REMOTEOK_SAMPLE: &str = r#"[{"tags":[],"description":""},{"id":"1137531","position":"Associate Data Scientist","company":"AlgaeCal","location":"Vancouver","url":"https://remoteOK.com/remote-jobs/remote-associate-data-scientist-algaecal-1137531","tags":["python","dev"],"description":"<p>Machine Learning Maestro: you work with data. <b>Remote</b> friendly.</p>"}]"#;

    const REMOTIVE_SAMPLE: &str = r#"{"jobs":[{"id":2069746,"title":"Tech Lead Full-Stack Rails Engineer","company_name":"Mitre Media","candidate_required_location":"USA, Canada, USA timezones","job_type":"full_time","category":"Software Development","url":"https://remotive.com/remote-jobs/software-development/tech-lead-full-stack-rails-engineer-2069746","tags":["api","docker"],"salary":"$170k - $200k","job_description":"<p>Lead a team of engineers.</p>"},{"id":1680495,"title":"Remote Office Assistant","company_name":"Coalition Technologies","candidate_required_location":"Worldwide","url":"https://remotive.com/remote-jobs/marketing/remote-office-assistant-1680495","salary":"$35k - $52k"}]}"#;

    /// Ported from `test/sources.test.ts:8`.
    #[test]
    fn maps_remoteok_style_bare_arrays_and_drops_stub_items() {
        let jobs = parse_job_json(REMOTEOK_SAMPLE, "RemoteOK").unwrap();
        assert_eq!(jobs.len(), 1, "the stub item (no position) must be dropped");
        let real = &jobs[0];
        assert_eq!(real.title, "Associate Data Scientist");
        assert_eq!(real.company, "AlgaeCal");
        assert_eq!(real.location, "Vancouver");
        assert!(real.url.contains("remoteOK.com"));
        assert!(real.remote);
        assert!(real.description.contains("Machine Learning Maestro"));
        assert!(!real.description.contains("<p>"), "HTML stripped");
    }

    /// Ported from `test/sources.test.ts:9`.
    #[test]
    fn maps_remotive_style_wrapped_payloads() {
        let jobs = parse_job_json(REMOTIVE_SAMPLE, "Remotive").unwrap();
        assert_eq!(jobs.len(), 2);
        assert_eq!(jobs[0].title, "Tech Lead Full-Stack Rails Engineer");
        assert_eq!(jobs[0].company, "Mitre Media");
        assert_eq!(jobs[0].location, "USA, Canada, USA timezones");
        assert_eq!(jobs[0].salary.as_deref(), Some("$170k - $200k"));
        assert_eq!(jobs[0].required_seniority, SeniorityBand::Lead);
        assert!(jobs[1].remote, "Worldwide");
        assert_eq!(jobs[1].salary.as_deref(), Some("$35k - $52k"));
    }

    /// Ported from `test/sources.test.ts:10`.
    #[test]
    fn reports_non_json_and_unknown_shapes() {
        let e1 = parse_job_json("<html>nope</html>", "X").unwrap_err();
        assert!(e1.contains("non-JSON"), "{e1}");
        let e2 = parse_job_json(r#"{"foo": 1}"#, "X").unwrap_err();
        assert!(e2.contains("inconnu"), "{e2}");
    }

    /// Ported from `test/sources.test.ts:11`.
    #[tokio::test]
    async fn json_source_fetches_the_api_and_maps_it() {
        let stub = StubFetch::new(vec![(200, REMOTEOK_SAMPLE.to_string())]);
        let src = JsonApiJobSource::new("https://remoteok.com/api", Some("RemoteOK".to_string()), stub.clone());
        let jobs = src.search("data").await.unwrap();
        assert_eq!(jobs.len(), 1);
        assert!(jobs.iter().all(|j| j.source == "RemoteOK"));
    }

    /// Ported from `test/sources.test.ts:12`.
    #[tokio::test]
    async fn json_source_reports_a_failed_api_request() {
        let stub = StubFetch::new(vec![(500, "nope".to_string())]);
        let src = JsonApiJobSource::new("https://example.com/api", Some("X".to_string()), stub.clone());
        let err = src.search("x").await.unwrap_err();
        assert!(err.contains("HTTP 500"), "{err}");
    }

    // Trimmed sample of the real /v2/offres/search payload.
    const FT_SAMPLE: &str = r#"{"resultats":[{"id":"209WHZN","intitule":"Développeur Frontend React (H/F)","description":"Conception et développement d’interfaces. Télétravail 3 jours/semaine.","typeContratLibelle":"CDI","dureeTravailLibelleConverti":"Temps plein","lieuTravail":{"libelle":"Paris","codePostal":"75001"},"entreprise":{"nom":"ACME SAS"},"contact":{"urlPostulation":"https://recruitment.acme.example/postuler/209WHZN"},"competences":[{"nomComp":"React"},{"nomComp":"TypeScript"}]},{"id":"201FXSR","intitule":"Ingénieur Maintenance (H/F)","description":"Maintenance du réseau ferré national.","typeContratLibelle":"CDI","lieuTravail":{"libelle":"Lyon","codePostal":"69000"},"entreprise":{"nom":"SNCF"}},{"intitule":""}]}"#;

    /// Ported from `test/sources.test.ts:13`.
    #[test]
    fn maps_france_travail_offers_and_drops_title_less_stubs() {
        let data: serde_json::Value = serde_json::from_str(FT_SAMPLE).unwrap();
        let jobs = parse_france_travail(data["resultats"].as_array().unwrap(), "France Travail");
        assert_eq!(jobs.len(), 2);
        assert_eq!(jobs[0].title, "Développeur Frontend React (H/F)");
        assert_eq!(jobs[0].company, "ACME SAS");
        assert_eq!(jobs[0].location, "Paris 75001");
        assert!(jobs[0].remote, "Télétravail in description");
        assert_eq!(jobs[0].url, "https://recruitment.acme.example/postuler/209WHZN");
        assert!(jobs[0].description.contains("Contrat : CDI"));
        assert!(jobs[0].description.contains("Compétences : React, TypeScript"));
        assert_eq!(jobs[1].url, "https://candidat.francetravail.fr/offres/recherche/detail/201FXSR");
        assert!(!jobs[1].remote);
    }

    /// Ported from `test/sources.test.ts:14`.
    #[tokio::test]
    async fn france_travail_authenticates_then_queries_with_bearer_and_mots_cles() {
        let stub = StubFetch::new(vec![
            (200, r#"{"access_token":"tok-123","token_type":"Bearer"}"#.to_string()),
            (200, FT_SAMPLE.to_string()),
        ]);
        let src = FranceTravailJobSource::new("client-id", "secret", Some("France Travail".to_string()), stub.clone());
        let jobs = src.search("développeur frontend").await.unwrap();
        assert_eq!(jobs.len(), 2);
        assert_eq!(stub.calls(), 2);
        assert_eq!(stub.method_at(0), "POST");
        assert!(stub.body_at(0).contains("grant_type=client_credentials"));
        assert!(stub.body_at(0).contains("client_id=client-id"));
        let url2 = stub.url_at(1);
        assert!(url2.contains("api.francetravail.io/partenaire/offresdemploi/v2/offres/search"));
        assert!(url2.contains("motsCles=d%C3%A9veloppeur+frontend"), "{url2}");
        assert!(url2.contains("range=1-150"));
        assert_eq!(stub.header_at(1, "authorization"), "Bearer tok-123");
    }

    /// Ported from `test/sources.test.ts:15`.
    #[tokio::test]
    async fn france_travail_rejects_when_credentials_are_missing() {
        let stub = StubFetch::new(vec![]);
        let src = FranceTravailJobSource::new("", "", Some("X".to_string()), stub.clone());
        let err = src.search("x").await.unwrap_err();
        assert!(err.contains("client ID et secret manquants"), "{err}");
    }

    /// Ported from `test/sources.test.ts:16`.
    #[tokio::test]
    async fn france_travail_surfaces_auth_failures() {
        let stub = StubFetch::new(vec![(401, "invalid client".to_string())]);
        let src = FranceTravailJobSource::new("bad", "creds", Some("X".to_string()), stub.clone());
        let err = src.search("x").await.unwrap_err();
        assert!(err.contains("Authentification France Travail échouée (HTTP 401)"), "{err}");
    }
}
