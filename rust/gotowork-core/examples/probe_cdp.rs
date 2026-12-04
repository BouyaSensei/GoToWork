//! Sonde CDP : ouvrir une page, envoyer Runtime.evaluate, imprimer la réponse.

use serde_json::json;
use std::io::{Read, Write};
use std::net::TcpStream;
use tungstenite::Message;

fn req(method: &str, path: &str) -> String {
    let mut s = TcpStream::connect("127.0.0.1:9222").unwrap();
    s.set_read_timeout(Some(std::time::Duration::from_millis(1200))).unwrap();
    let _ = s.write_all(format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n").as_bytes());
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

fn main() {
    let body = req("GET", "/json");
    eprintln!("1. page créée: {}", body.lines().next().unwrap_or(""));
    let targets: Vec<serde_json::Value> = serde_json::from_str(&body).unwrap();
    let v = targets.iter().find(|t| t["type"].as_str() == Some("page") && t["url"].as_str().unwrap_or("").contains("linkedin.com")).unwrap();
    let raw = v["webSocketDebuggerUrl"].as_str().unwrap_or("").to_string();
    let path = raw.splitn(4, '/').nth(3).map(|p| format!("/{p}")).unwrap_or_default();
    let ws = format!("ws://127.0.0.1:9222{path}");
    let mut sock = tungstenite::connect(&ws).expect("ws").0;
    eprintln!("2. connecté au page");
    std::thread::sleep(std::time::Duration::from_secs(9));
    let q = json!({"id": 1, "method": "Runtime.evaluate", "params": {"expression": "(() => document.title + ' | cartes: ' + document.querySelectorAll('div.job-search-card').length + ' | liens: ' + document.querySelectorAll('a[href*=\"/jobs/view/\"]').length + ' | url: ' + location.href)()", "returnByValue": true}});
    sock.send(Message::text(q.to_string())).unwrap();
    for i in 0..5 {
        let m = sock.read().expect("msg");
        if let Message::Text(t) = m {
            eprintln!("{} réponse: {}", i, &t[..t.len().min(160)]);
        }
    }
    eprintln!("3. titre lu");
    req("GET", &format!("/json/close/{}", v["id"].as_str().unwrap_or("")));
}
