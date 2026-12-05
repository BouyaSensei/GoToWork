//! Postuler en série sur LinkedIn avec la session déjà connectée du navigateur.
//!
//! Brave est lancé avec `--remote-debugging-port=9222 --remote-allow-origins=*`.
//! Ce programme se branche sur cette session (cookies et connexion conservés) et
//! pilote les pages via le protocole de débogage : une page par offre, un appel
//! par geste, sans passer par l'automatisation Windows.
//!
//! `cargo run -p gotowork-core --example apply_linkedin -- --targets ... --max 20`

use serde::{Deserialize, Serialize};
use serde_json::json;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;
use tungstenite::Message;

#[derive(Deserialize, Serialize)]
struct Cible {
    note: f64,
    title: String,
    company: String,
    location: String,
    url: String,
}

const EMAIL: &str = "axel.pierre.dev@outlook.fr";

// LinkedIn rend ses composants dans des arbres de shadow DOM : `document.querySelectorAll`
// ne les voit pas. On collecte toutes les racines, puis on cherche dans chacune.
const SHADOW: &str = "const SH=(n)=>{let a=[];for(const e of n.querySelectorAll('*')){if(e.shadowRoot)a.push(...SH(e.shadowRoot));}return a;};const ALL=()=>[document,...SH(document)];const LAB=(x)=>((x.getAttribute('aria-label')||'')+' '+x.textContent).trim();";

const FIND_EASY: &str = "(() => { const b = ALL().flatMap(r => [...r.querySelectorAll('button,[role=\\\"button\\\"]')]).find(x => LAB(x).startsWith('Candidature simplifiée')); if (!b) return 'none'; b.click(); return 'ok'; })()";

const FIND_SUBMIT: &str = "(() => { const b = ALL().flatMap(r => [...r.querySelectorAll('button,[role=\\\"button\\\"]')]).find(x => LAB(x).startsWith('Envoyer la candidature')); if (!b) return 'none'; b.click(); return 'ok'; })()";

const FIND_NEXT: &str = "(() => { const b = ALL().flatMap(r => [...r.querySelectorAll('button,[role=\"button\"]')]).find(x => LAB(x) == 'Suivant'); if (!b) return 'none'; b.click(); return 'ok'; })()";

const CHECK_SENT: &str = "(() => ALL().map(r => r.innerText).join(' ').includes('Candidature envoyée') ? 'done' : 'none')()";

/// Lit les cartes de la page de recherche. Les cartes sont dans des arbres de
/// shadow DOM : on traverse les racines. L'étiquette d'accessibilité du lien porte
/// l'intitulé, la société et le lieu.
const READ_CARDS: &str = "(() => JSON.stringify(ALL().flatMap(r => [...r.querySelectorAll('a[href*=\"/jobs/view/\"]')]).map(a => ({ t: (a.getAttribute('aria-label') || a.textContent).trim(), co: '', lo: '', u: a.href })).slice(0, 60)))()";

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let targets_path = arg(&args, "--targets").unwrap_or_else(|| "D:/tmp/gtw/cibles.json".into());
    let out_path = arg(&args, "--out").unwrap_or_else(|| "D:/tmp/gtw/envois-rust.csv".into());
    let max: usize = arg(&args, "--max").and_then(|s| s.parse().ok()).unwrap_or(20);
    let port: u16 = arg(&args, "--port").and_then(|s| s.parse().ok()).unwrap_or(9222);

    let search = arg(&args, "--search");
    let harvest = arg(&args, "--harvest");
    let cookies_path = arg(&args, "--cookies");
    let cookies: Vec<serde_json::Value> = cookies_path
        .as_deref()
        .and_then(|p| fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    let cibles: Vec<Cible> = if let Some(url) = harvest {
        // on lit la liste depuis une page de recherche filtrée : on fait défiler pour
        // charger les pages, puis on collecte tous les liens d'offres, racines ombrées comprises
        // un onglet déjà ouvert porte l'état de l'application : un onglet neuf reçoit
        // une coque vide. On attache donc l'onglet existant quand il existe.
        let tab = match existing_ws(port, "linkedin.com") {
            Some(ws) => Tab { ws, id: String::new() },
            None => open_tab_blank(port),
        };
        if !cookies.is_empty() {
            inject_cookies(&tab, &cookies);
        }
        tab.eval(format!("(() => {{ location.assign('{url}'); return 'ok'; }})()").as_str());
        std::thread::sleep(Duration::from_millis(6000));
        let titre = tab.eval("(() => document.title)()");
        let adresse = tab.eval("(() => location.href)()");
        let iframes = tab.eval("JSON.stringify(Array.from(document.querySelectorAll('iframe')).map(function (f) { return f.src; }))");
        let dom = tab.eval(DIAG);
        println!("page de récolte : {titre} — {adresse} — iframes : {iframes} — {dom}");
        let raw = tab.eval(HARVEST);
        let urls: Vec<String> = serde_json::from_str(&raw).unwrap_or_default();
        if !tab.id.is_empty() {
            tab.close(port);
        }
        println!("offres récoltées : {}", urls.len());
        let mut seen = std::collections::HashSet::new();
        let list: Vec<Cible> = urls
            .into_iter()
            .filter(|u| seen.insert(u.clone()))
            .map(|u| Cible { note: 0.0, title: String::new(), company: String::new(), location: String::new(), url: u })
            .collect();
        fs::write("D:/tmp/gtw/cibles-harvest.json", serde_json::to_string_pretty(&list).unwrap_or_default()).ok();
        println!("offres récoltées : {}", list.len());
        if args.iter().any(|a| a == "--harvest-only") {
            return;
        }
        list
    } else if let Some(url) = search {
        // on prend un onglet LinkedIn déjà connecté, on l'amène à la page de recherche
        // (elle expose les cartes), puis on lit la liste dans cet onglet
        let ws = existing_ws(port, "linkedin.com").expect("onglet LinkedIn connecté dans le navigateur");
        let tab = Tab { ws, id: String::new() };
        tab.eval(format!("(() => {{ location.assign('{url}'); return 'ok'; }})()").as_str());
        let mut cards = String::new();
        for _ in 0..12 {
            std::thread::sleep(Duration::from_millis(1500));
            let raw = tab.eval(format!("{SHADOW}{READ_CARDS}").as_str());
            if raw.starts_with('[') {
                cards = raw;
                break;
            }
        }
        let raw: Vec<serde_json::Value> = serde_json::from_str(&cards).unwrap_or_default();
        println!("cartes lues dans l'onglet : {}", raw.len());
        raw.iter()
            .filter_map(|v| {
                Some(Cible {
                    note: 0.0,
                    title: v["t"].as_str()?.to_string(),
                    company: v["co"].as_str()?.to_string(),
                    location: v["lo"].as_str()?.to_string(),
                    url: v["u"].as_str()?.to_string(),
                })
            })
            .collect()
    } else {
        serde_json::from_str(&fs::read_to_string(&targets_path).expect("lire les cibles")).expect("format des cibles")
    };

    let mut rows = vec!["num,note,intitule,societe,lieu,url,etat,page,adresse".to_string()];
    let (mut sent, mut externe, mut multi) = (0usize, 0usize, 0usize);

    for (i, c) in cibles.iter().enumerate().take(max) {
        let tab = open_tab_blank(port);
        // sans profil de navigateur, on injecte la session du navigateur connecté
        if !cookies.is_empty() {
            inject_cookies(&tab, &cookies);
        }
        tab.navigate(port, &c.url);
        // la page charge lentement : on cherche le bouton plusieurs fois avant de conclure
        let mut easy = false;
        for _ in 0..5 {
            std::thread::sleep(Duration::from_millis(1500));
            if tab.eval(format!("{SHADOW}{FIND_EASY}").as_str()) == "ok" {
                easy = true;
                break;
            }
        }
        if !easy {
            externe += 1;
            rows.push(row(i + 1, c, "externe", "-"));
            eprintln!("[{}] externe {} — titre: {}", i + 1, c.company, tab.eval("(() => document.title)()"));
            tab.close(port);
            continue;
        }

        let mut done = false;
        let mut pages = 0;
        for _ in 0..14 {
            std::thread::sleep(Duration::from_millis(1200));
            if tab.eval(format!("{SHADOW}{FIND_SUBMIT}").as_str()) == "ok" {
                std::thread::sleep(Duration::from_millis(1500));
                done = tab.eval(format!("{SHADOW}{CHECK_SENT}").as_str()) == "done";
                break;
            }
            // formulaire à plusieurs écrans : on avance « Suivant »
            if tab.eval(format!("{SHADOW}{FIND_NEXT}").as_str()) == "ok" {
                pages += 1;
            }
        }

        if done {
            sent += 1;
            rows.push(row(i + 1, c, "envoyée", "1/1"));
            println!("[{}] ENVOYÉE  {} — {}", i + 1, c.title, c.company);
        } else {
            multi += 1;
            let page = format!("{} écrans parcourus", pages);
            rows.push(row(i + 1, c, "multi-étapes", &page));
            eprintln!("[{}] multi  {} ({})", i + 1, c.company, page);
        }
        tab.close(port);
    }

    fs::write(&out_path, rows.join("\n")).expect("écrire la preuve");
    println!("envoyées {sent} · externes {externe} · multi-étapes {multi} · preuve {out_path}");
    println!("adresse demandée : {EMAIL}");
}

struct Tab {
    ws: String,
    id: String,
}

impl Tab {
    /// Évalue du JavaScript dans la page et renvoie la chaîne retournée.
    fn eval(&self, expr: &str) -> String {
        let mut sock = match tungstenite::connect(&self.ws) {
            Ok((s, _)) => s,
            Err(_) => return "none".into(),
        };
        let req = json!({
            "id": 1,
            "method": "Runtime.evaluate",
            "params": { "expression": expr, "returnByValue": true, "awaitPromise": true }
        });
        if sock.send(Message::text(req.to_string())).is_err() {
            return "none".into();
        }
        for _ in 0..40 {
            let msg = match sock.read() {
                Ok(m) => m,
                Err(_) => break,
            };
            let text = match msg {
                Message::Text(t) => t,
                _ => continue,
            };
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) {
                if v["id"].as_i64() == Some(1) {
                    return v["result"]["result"]["value"]
                        .as_str()
                        .unwrap_or("none")
                        .to_string();
                }
            }
        }
        "none".into()
    }

    fn close(&self, port: u16) {
        let _ = http_get(port, &format!("/json/close/{}", self.id));
    }

    /// Envoie une commande CDP et attend sa réponse, sans lire de valeur.
    fn send(&self, method: &str, params: serde_json::Value) -> bool {
        let mut sock = match tungstenite::connect(&self.ws) {
            Ok((s, _)) => s,
            Err(_) => return false,
        };
        let req = json!({ "id": 1, "method": method, "params": params });
        if sock.send(Message::text(req.to_string())).is_err() {
            return false;
        }
        for _ in 0..40 {
            let msg = match sock.read() {
                Ok(m) => m,
                Err(_) => break,
            };
            let text = match msg {
                Message::Text(t) => t,
                _ => continue,
            };
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) {
                if v["id"].as_i64() == Some(1) {
                    return true;
                }
            }
        }
        false
    }

    /// Amène l'onglet vers une adresse, une fois la session déposée.
    fn navigate(&self, port: u16, url: &str) {
        let _ = port;
        self.send(
            "Page.navigate",
            json!({ "url": url }),
        );
    }
}

/// Ouvre un onglet vierge : la session est déposée avant la première navigation.
fn open_tab_blank(port: u16) -> Tab {
    open_tab(port, "about:blank")
}

/// Dépose les cookies du navigateur connecté dans l'onglet créé.
/// Seuls les champs lus par le protocole sont gardés : le reste est ignoré.
fn inject_cookies(tab: &Tab, cookies: &[serde_json::Value]) {
    let kept: Vec<serde_json::Value> = cookies
        .iter()
        .filter(|c| c["domain"].as_str().unwrap_or("").contains("linkedin.com"))
        .map(|c| {
            let same = match c["sameSite"].as_str().unwrap_or("") {
                "no_restriction" => "None",
                "strict" => "Strict",
                "lax" => "Lax",
                _ => "Lax",
            };
            json!({
                "name": c["name"],
                "value": c["value"],
                "domain": c["domain"],
                "path": c["path"].as_str().unwrap_or("/"),
                "secure": c["secure"].as_bool().unwrap_or(false),
                "httpOnly": c["httpOnly"].as_bool().unwrap_or(false),
                "sameSite": same,
            })
        })
        .collect();
    if kept.is_empty() {
        return;
    }
    tab.send("Network.setCookies", json!({ "cookies": kept }));
}

/// Ouvre une page dans le navigateur connecté et renvoie son adresse de débogage.
fn open_tab(port: u16, url: &str) -> Tab {
    // la page est créée par le navigateur, dans son propre profil : la connexion reste
    let encoded: String = url
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || "+-/=?&._%".contains(b as char) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect();
    let body = http_request(port, "PUT", &format!("/json/new?{}", encoded));
    let v: serde_json::Value = serde_json::from_str(&body).unwrap_or(json!({}));
    // le navigateur renvoie l'adresse sans le numéro de port : on le remet
    let raw = v["webSocketDebuggerUrl"].as_str().unwrap_or("").to_string();
    let path = raw.splitn(4, '/').nth(3).map(|p| format!("/{p}")).unwrap_or_default();
    Tab {
        ws: format!("ws://127.0.0.1:{port}{path}"),
        id: v["id"].as_str().unwrap_or("").to_string(),
    }
}

fn http_get(port: u16, path: &str) -> String {
    http_request(port, "GET", path)
}

/// Trouve l'adresse de débogage d'une page déjà ouverte dont l'adresse contient `needle`.
fn existing_ws(port: u16, needle: &str) -> Option<String> {
    let body = http_get(port, "/json");
    let targets: Vec<serde_json::Value> = serde_json::from_str(&body).ok()?;
    for t in targets {
        if t["type"].as_str() == Some("page") && t["url"].as_str().unwrap_or("").contains(needle) {
            let raw = t["webSocketDebuggerUrl"].as_str()?.to_string();
            let path = raw.splitn(4, '/').nth(3)?;
            return Some(format!("ws://127.0.0.1:{port}/{path}"));
        }
    }
    None
}

fn http_request(port: u16, method: &str, path: &str) -> String {
    let mut s = TcpStream::connect(("127.0.0.1", port)).ok().unwrap();
    let req = format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n");
    let _ = s.write_all(req.as_bytes());
    // le navigateur ne ferme pas la connexion : on lit jusqu'à ce que le corps JSON soit complet
    s.set_read_timeout(Some(Duration::from_millis(1200))).ok();
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        match s.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                let tail = String::from_utf8_lossy(&buf).split("\r\n\r\n").nth(1).unwrap_or("").to_string();
                if serde_json::from_str::<serde_json::Value>(&tail).is_ok() {
                    break;
                }
            }
        }
    }
    String::from_utf8_lossy(&buf).split("\r\n\r\n").nth(1).unwrap_or("").to_string()
}

fn row(i: usize, c: &Cible, etat: &str, page: &str) -> String {
    format!(
        "{},{:.3},\"{}\",\"{}\",\"{}\",{},{},\"{}\",\"{}\"",
        i, c.note, c.title, c.company, c.location, c.url, etat, page, EMAIL
    )
}

/// Collecte tous les liens d'offres de la page, racines ombrées comprises.
const HARVEST: &str = r#"(() => {
  const out = new Set();
  const walk = (r) => {
    for (const el of r.querySelectorAll('a[href*="/jobs/view/"],a[href*="/jobs/collections/"]')) {
      out.add(el.href.split('?')[0]);
    }
    for (const el of r.querySelectorAll('*')) {
      if (el.shadowRoot) walk(el.shadowRoot);
    }
  };
  walk(document);
  return JSON.stringify([...out]);
})()"#;

/// Récolte par l'API interne de recherche : la page connectée la sert elle-même,
/// donc la session voyage avec. On s'arrête dès qu'une page refuse.
const HARVEST_API: &str = r#"(async () => {
  const kw = new URLSearchParams(location.search).get('keywords') || 'full stack';
  const out = [];
  for (let start = 0; start < 500; start += 25) {
    const r = await fetch('/jobs-guest/jobs/api/seeMoreJobSearchResults?keywords=' + encodeURIComponent(kw) + '&location=France&f_EA=true&start=' + start, { credentials: 'include' });
    if (!r.ok) break;
    const t = await r.text();
    const re = /href="(https:\/\/www\.linkedin\.com\/jobs\/view\/\d+)[^"]*"/g;
    let m;
    while ((m = re.exec(t))) out.push(m[1]);
    await new Promise(function (res) { setTimeout(res, 700); });
  }
  return JSON.stringify(Array.from(new Set(out)));
})()"#;

/// Compte les sélecteurs candidats de la liste, pour savoir où vivent les cartes.
const DIAG: &str = r#"JSON.stringify({
  li: document.querySelectorAll('li').length,
  view: document.querySelectorAll('a[href*="/jobs/view/"]').length,
  coll: document.querySelectorAll('a[href*="/jobs/collections/"]').length,
  card: document.querySelectorAll('[class*="job-card"]').length,
  occl: document.querySelectorAll('[data-occludable-id]').length,
  anchors: document.querySelectorAll('a').length,
  sample: Array.from(document.querySelectorAll('a')).slice(0, 6).map(function (a) { return a.getAttribute('href'); })
})"#;

fn arg(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).map(|i| args[i + 1].clone())
}
