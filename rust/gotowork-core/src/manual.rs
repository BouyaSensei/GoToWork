/// Manual postings parser — the pasted-blob source.
///
/// Accepts one or many blocks separated by blank lines. Each block's first line
/// may be `Title | Company | Location | URL`, with the description on the
/// following lines. Behaviour is the TypeScript parser's, test for test: the
/// ids, the `remote` sniffing and the seniority keywords must not move.
use crate::hash::hash_string;
use crate::types::{JobPosting, SeniorityBand};

pub fn parse_manual_postings(blob: &str) -> Vec<JobPosting> {
    let blocks = split_blocks(blob);
    let now = iso_now();
    let mut postings = Vec::new();
    for (i, block) in blocks.iter().enumerate() {
        let lines: Vec<&str> = block.split('\n').collect();
        let mut title = lines[0].trim().to_string();
        let mut company = String::new();
        let mut location = String::new();
        let mut url = String::new();

        if lines[0].contains('|') && lines.len() > 1 {
            let parts: Vec<String> = lines[0].split('|').map(|p| p.trim().to_string()).collect();
            title = parts.first().filter(|t| !t.is_empty()).cloned().unwrap_or(format!("Posting {}", i + 1));
            company = parts.get(1).cloned().unwrap_or_default();
            location = parts.get(2).cloned().unwrap_or_default();
            url = parts.get(3).cloned().unwrap_or_default();
        }

        let description = {
            let joined = lines[1..].join("\n").trim().to_string();
            if joined.is_empty() { title.clone() } else { joined }
        };
        // "Remote" often lives in the header's location field, so scan the whole block.
        let remote = block.to_lowercase().contains("remote")
            || block.to_lowercase().contains("télétravail")
            || block.to_lowercase().contains("telecommute");

        let seniority = detect_required_seniority(&format!("{}\n{}", title, description));
        postings.push(JobPosting {
            id: format!("manual_{}_{}", i, hash_string(block)),
            title,
            company: if company.is_empty() { "Unknown".into() } else { company },
            location: if location.is_empty() { "—".into() } else { location },
            remote,
            required_seniority: seniority,
            url: if url.is_empty() { "#".into() } else { url },
            source: "manual".into(),
            description,
            posted_at: Some(now.clone()),
            salary: None,
        });
    }
    postings
}

/// Split on blank lines, trimming and dropping empties (same as `/\n\s*\n+/`).
fn split_blocks(blob: &str) -> Vec<String> {
    let mut blocks = Vec::new();
    let mut current: Vec<String> = Vec::new();
    for line in blob.lines() {
        if line.trim().is_empty() {
            if !current.is_empty() {
                let joined = current.join("\n").trim().to_string();
                if !joined.is_empty() {
                    blocks.push(joined);
                }
                current.clear();
            }
        } else {
            current.push(line.to_string());
        }
    }
    if !current.is_empty() {
        let joined = current.join("\n").trim().to_string();
        if !joined.is_empty() {
            blocks.push(joined);
        }
    }
    blocks
}

pub fn detect_required_seniority(text: &str) -> SeniorityBand {
    let t = text.to_lowercase();
    if re_lead().is_match(&t) {
        SeniorityBand::Lead
    } else if re_senior().is_match(&t) {
        SeniorityBand::Senior
    } else if re_junior().is_match(&t) {
        SeniorityBand::Junior
    } else {
        SeniorityBand::Mid
    }
}

fn re_lead() -> regex::Regex {
    regex::Regex::new(r"\b(lead|principal|staff|architect|head of|vp|director)\b").unwrap()
}
fn re_senior() -> regex::Regex {
    regex::Regex::new(r"\bsenior\b").unwrap()
}
fn re_junior() -> regex::Regex {
    regex::Regex::new(r"\b(junior|jun\.|entry[- ]level|intern|graduate|débutant|stagiaire)\b").unwrap()
}

pub fn iso_now() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    // ISO-8601 UTC, the shape the TS version produced with toISOString().
    let days = secs / 86_400;
    let (y, m, d) = civil_from_days(days as i64);
    let time = secs % 86_400;
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.000Z", time / 3600, (time % 3600) / 60, time % 60)
}

/// Howard Hinnant's civil-from-days (proleptic Gregorian).
pub fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = (if z >= 0 { z } else { z - 146_096 }) / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// La date civile est exacte : `posted_at` et les tableaux CSV dependent de ce compteur.
    #[test]
    fn la_date_civile_est_exacte() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(20_422), (2025, 11, 30));
        assert_eq!(civil_from_days(20_423), (2025, 12, 1));
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
    }

    /// Ported from `test/search.test.ts:1` — parseManualPostings parses titled blocks.
    #[test]
    fn parses_titled_blocks() {
        let blob = "Senior Frontend Dev | Acme Corp | Paris | https://acme.dev/jobs/1\n\
                    React, TypeScript, 5 years of experience. Docker, AWS.\n\
                    \n\
                    Junior Backend | StartupX | Remote | https://sx.io/jobs/2\n\
                    Python, FastAPI, PostgreSQL.";
        let posts = parse_manual_postings(blob);
        assert_eq!(posts.len(), 2);
        assert_eq!(posts[0].title, "Senior Frontend Dev");
        assert_eq!(posts[0].company, "Acme Corp");
        assert_eq!(posts[0].location, "Paris");
        assert_eq!(posts[0].url, "https://acme.dev/jobs/1");
        assert_eq!(posts[0].required_seniority, SeniorityBand::Senior);
        assert!(posts[1].remote);
        assert_eq!(posts[1].required_seniority, SeniorityBand::Junior);
    }

    /// Ported from `test/search.test.ts:2`.
    #[test]
    fn handles_a_single_untitled_block() {
        let posts = parse_manual_postings("Just a description line with no header.");
        assert_eq!(posts.len(), 1);
        assert!(!posts[0].title.is_empty());
    }

    /// Ported from `test/search.test.ts:3`.
    #[test]
    fn seniority_keywords_map_to_bands() {
        assert_eq!(detect_required_seniority("Staff Engineer"), SeniorityBand::Lead);
        assert_eq!(detect_required_seniority("Senior Dev"), SeniorityBand::Senior);
        assert_eq!(detect_required_seniority("Débutant stagiaire"), SeniorityBand::Junior);
        assert_eq!(detect_required_seniority("Mid-level developer"), SeniorityBand::Mid);
    }

    /// The id is stable across runs (the store and the tests compare them).
    #[test]
    fn ids_are_stable_and_prefixed_with_the_block_index() {
        let blob = "Dev | Acme | Paris | https://a.b\nReact, TypeScript.";
        let a = parse_manual_postings(blob);
        let b = parse_manual_postings(blob);
        assert_eq!(a[0].id, b[0].id);
        assert!(a[0].id.starts_with("manual_0_"));
    }
}
