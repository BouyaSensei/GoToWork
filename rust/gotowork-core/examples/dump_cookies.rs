//! Dépose les cookies du navigateur connecté (port 9222) dans un fichier JSON,
//! pour qu'un moteur sans fenêtre puisse postuler avec la même session.
//!
//! `cargo run -p gotowork-core --example dump_cookies -- --port 9222 --out D:/tmp/gtw/li-cookies.json`

use serde_json::json;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;
use tungstenite::Message;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let port: u16 = arg(&args, "--port").and_then(|s| s.parse().ok()).unwrap_or(9222);
    let out = arg(&args, "--out").unwrap_or_else(|| "D:/tmp/gtw/li-cookies.json".into());

    let body = http_get(port, "/json");
    let targets: Vec<serde_json::Value> = serde_json::from_str(&body).unwrap_or_default();
    let page = targets
        .iter()
        .find(|t| t["type"].as_str() == Some("page"))
        .expect("au moins une page ouverte dans le navigateur");
    let raw = page["webSocketDebuggerUrl"].as_str().expect("adresse de débogage");
    let path = raw.splitn(4, '/').nth(3).expect("chemin");
    let ws = format!("ws://127.0.0.1:{port}/{path}");

    // le délai de lecture est posé avant l'ouverture : le pilote WebSocket ne l'expose pas
    let addr = format!("127.0.0.1:{port}");
    let tcp = TcpStream::connect(&addr).expect("port de débogage ouvert");
    tcp.set_read_timeout(Some(Duration::from_millis(4000))).ok();
    let mut sock = tungstenite::client(&ws, tcp).expect("connexion au protocole de débogage").0;
    let req = json!({ "id": 1, "method": "Network.getAllCookies", "params": {} });
    sock.send(Message::text(req.to_string())).expect("envoyer");
    let mut cookies: Vec<serde_json::Value> = Vec::new();
    for _ in 0..60 {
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
                cookies = v["result"]["cookies"].as_array().cloned().unwrap_or_default();
                break;
            }
        }
    }
    let n = cookies.len();
    std::fs::write(&out, serde_json::to_string_pretty(&cookies).unwrap_or_default()).expect("écrire");
    println!("{n} cookies écrits dans {out}");
}

fn http_get(port: u16, path: &str) -> String {
    let mut s = TcpStream::connect(("127.0.0.1", port)).ok().expect("port de débogage ouvert");
    let req = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n");
    let _ = s.write_all(req.as_bytes());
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

fn arg(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).map(|i| args[i + 1].clone())
}