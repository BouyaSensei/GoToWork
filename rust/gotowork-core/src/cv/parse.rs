/// The CV parser: text → structured CV.
///
/// Deliberately heuristic and deterministic — no AI in the structural pass. The
/// text is split into sections on known headers, contact fields come out with
/// regexes, skills are mined from a curated vocabulary, seniority is inferred
/// from years plus title keywords. The AI layer enriches this afterwards; the
/// structure itself is reproducible and testable offline, which is the property
/// the tool needs: the seniority gate is decided here, not by a model.
use std::collections::HashMap;

use regex::Regex;

use crate::cv::read::read_document_text;
use crate::types::{ContactInfo, ParsedCV, SeniorityBand};

/// Known section headers, matched on the lowercase line without trailing colons.
fn section_headers() -> Vec<(&'static str, &'static str)> {
    vec![
        ("summary", "Summary"),
        ("profile", "Profile"),
        ("experience", "Experience"),
        ("employment", "Employment"),
        ("work", "Work History"),
        ("education", "Education"),
        ("skills", "Skills"),
        ("skillset", "Skill Set"),
        ("projects", "Projects"),
        ("certifications", "Certifications"),
        ("languages", "Languages"),
        ("awards", "Awards"),
    ]
}

const EMAIL_RE: &str = r"[a-zA-Z0-9._%+-]+@[a-zA-Z0-9.-]+\.[a-zA-Z]{2,}";
const PHONE_RE: &str = r"\+?\d{1,3}(?:[\s.-]\d{1,4}){3,}";
const LINKEDIN_RE: &str = r"(?i)linkedin\.com\/(?:in|pub)\/[a-zA-Z0-9_\-/%.]+";
const URL_RE: &str = r"(?i)\bhttps?://[^\s)]+|\bwww\.[^\s)]+";

/// A curated skill vocabulary (English + French, common tech roles).
pub fn skill_vocab() -> &'static [&'static str] {
    &[
        "typescript", "javascript", "python", "go", "rust", "java", "c++", "c#", "php", "ruby",
        "react", "next.js", "vue", "angular", "svelte", "node.js", "electron", "express",
        "docker", "kubernetes", "aws", "azure", "gcp", "terraform", "ansible", "git", "ci/cd",
        "postgresql", "mysql", "mongodb", "redis", "graphql", "rest", "grpc", "sql", "nosql",
        "linux", "bash", "powershell", "kafka", "rabbitmq", "elasticsearch", "nginx",
        "machine learning", "pytorch", "tensorflow", "llm", "nlp", "data analysis",
        "figma", "ui/ux", "html", "css", "tailwind", "vite", "webpack", "jest", "cypress",
        "agile", "scrum", "microservices", "system design", "testing", "tdd",
    ]
}

/// Read a CV file and parse it.
pub fn parse_cv_file(path: &str) -> Result<ParsedCV, String> {
    let text = read_document_text(path)?;
    parse_cv_text(&text, &file_name(path))
}

fn file_name(path: &str) -> String {
    path.replace('\\', "/").split('/').next_back().unwrap_or(path).to_string()
}

/// Parse known text into a structured CV. `source_file` is the display name.
pub fn parse_cv_text(text: &str, source_file: &str) -> Result<ParsedCV, String> {
    let normalized = normalize_whitespace(text);
    if normalized.trim().chars().count() < 40 {
        return Err("Le document semble vide ou sans texte extractible".to_string());
    }
    let contact = extract_contact(&normalized);
    let sections = split_sections(&normalized);
    let skills = mine_skills(&normalized, &sections.get("skills").cloned().unwrap_or_default());
    let years = estimate_years(&normalized, &sections.get("experience").cloned().unwrap_or_default());
    let seniority = infer_seniority(years, &normalized);
    let title = detect_title(&normalized);
    Ok(ParsedCV {
        source_file: source_file.to_string(),
        raw_text: normalized,
        contact,
        sections,
        seniority,
        estimated_years_of_experience: years,
        skills,
        title,
    })
}

/* ------------------------- contact extraction ---------------------- */

pub fn extract_contact(text: &str) -> ContactInfo {
    let email = first_match(text, EMAIL_RE);
    let linkedin = first_match(text, LINKEDIN_RE);
    let website = first_match(text, URL_RE);

    // Phone: prefer a token with a country code and 9–15 digits.
    let phone = Regex::new(PHONE_RE)
        .unwrap()
        .find_iter(text)
        .map(|m| m.as_str().trim().to_string())
        .find(|c| {
            let digits = c.chars().filter(|ch| ch.is_ascii_digit()).count();
            (9..=15).contains(&digits)
        });

    let location = detect_location(text);
    // Missing fields stay absent (the TS version set them to undefined), so the
    // ATS contact check sees a real gap.
    ContactInfo {
        email: email.filter(|e| !e.is_empty()),
        phone,
        linkedin: linkedin.filter(|l| !l.is_empty()),
        location,
        website: website.filter(|w| !w.is_empty()),
    }
}

fn first_match(text: &str, pattern: &str) -> Option<String> {
    Regex::new(pattern).unwrap().find(text).map(|m| m.as_str().to_string())
}

/// A line that looks like "City, Country" near the top of the document.
fn detect_location(text: &str) -> Option<String> {
    let re = Regex::new(r"^[A-ZÀ-Ý][\w'’-]+(,\s*[A-ZÀ-Ý][\w'’-]+)+$").unwrap();
    let email = Regex::new(EMAIL_RE).unwrap();
    for line in text.lines().take(12) {
        let t = line.trim();
        if t.chars().count() < 40 && re.is_match(t) && !email.is_match(t) {
            return Some(t.to_string());
        }
    }
    None
}

/* --------------------------- section split ------------------------- */

pub fn split_sections(text: &str) -> HashMap<String, String> {
    let mut sections: HashMap<String, String> = HashMap::new();
    let mut current = "overview".to_string();
    sections.insert(current.clone(), String::new());
    for raw_line in text.lines() {
        let line = raw_line.trim();
        let lower = line.to_lowercase().trim_end_matches(|c: char| c == ':' || c == '：' || c.is_whitespace()).to_string();
        if line.chars().count() < 30 && section_headers().iter().any(|(k, _)| *k == lower) {
            current = lower;
            sections.insert(current.clone(), String::new());
            continue;
        }
        let entry = sections.entry(current.clone()).or_default();
        entry.push_str(raw_line);
        entry.push('\n');
    }
    for v in sections.values_mut() {
        *v = v.trim().to_string();
    }
    sections
}

/* ----------------------------- skill mining ------------------------ */

pub fn mine_skills(full_text: &str, skills_section: &str) -> Vec<String> {
    let haystack = format!("{skills_section}\n{full_text}");
    let mut found: Vec<String> = Vec::new();
    for skill in skill_vocab() {
        // Word-boundary match so "go" does not match inside "google".
        let escaped = regex::escape(skill);
        let re = Regex::new(&format!(r"(?i)\b{}\b", escaped)).unwrap();
        if re.is_match(&haystack) {
            found.push((*skill).to_string());
        }
    }
    found.sort();
    found
}

/* --------------------------- seniority logic ----------------------- */

pub fn estimate_years(text: &str, experience_section: &str) -> u32 {
    // A direct "X years of experience" statement wins — English or French.
    if let Some(cap) = Regex::new(r"(?i)(\d{1,2})\s*\+?\s*(years?|ans)\b").unwrap().captures(text) {
        if let Some(n) = cap.get(1).and_then(|m| m.as_str().parse::<u32>().ok()) {
            return n;
        }
    }
    // Fallback: estimate from the number of role blocks (blank-line-separated).
    let blocks = Regex::new(r"\n\s*\n").unwrap().find_iter(experience_section).count();
    (blocks * 2).clamp(1, 40) as u32
}

pub fn infer_seniority(years: u32, text: &str) -> SeniorityBand {
    let t = text.to_lowercase();
    // Explicit title keywords override the years heuristic.
    if Regex::new(r"\b(lead|principal|staff|architect|head of|vp|director)\b").unwrap().is_match(&t) {
        return SeniorityBand::Lead;
    }
    if Regex::new(r"\bsenior\b").unwrap().is_match(&t) {
        return SeniorityBand::Senior;
    }
    if Regex::new(r"\b(junior|jun\.|entry[- ]level|intern|graduate|débutant)\b").unwrap().is_match(&t) {
        return SeniorityBand::Junior;
    }
    if years >= 8 {
        SeniorityBand::Senior
    } else if years >= 4 {
        SeniorityBand::Mid
    } else {
        SeniorityBand::Junior
    }
}

fn detect_title(text: &str) -> Option<String> {
    // The first short, non-contact line is usually the title.
    let lines: Vec<String> = text.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
    let role = Regex::new(r"(?i)\b(developer|engineer|designer|analyst|manager|consultant|scientist|architect|devops)\b").unwrap();
    let email = Regex::new(EMAIL_RE).unwrap();
    let linkedin = Regex::new(LINKEDIN_RE).unwrap();
    let phone = Regex::new(PHONE_RE).unwrap();
    let section = Regex::new(r"(?i)^(summary|profile|experience|education|skills)").unwrap();
    for line in lines.iter().take(6) {
        if line.chars().count() > 40 {
            continue;
        }
        if email.is_match(line) || linkedin.is_match(line) || phone.is_match(line) {
            continue;
        }
        if section.is_match(line) {
            continue;
        }
        if role.is_match(line) {
            return Some(line.clone());
        }
    }
    None
}

/* ------------------------------ utils ------------------------------ */

pub fn normalize_whitespace(text: &str) -> String {
    let mut out = text.replace("\r\n", "\n");
    out = Regex::new(r"[ \t]+\n").unwrap().replace_all(&out, "\n").to_string();
    out.replace('\u{a0}', " ")
}

#[cfg(test)]
mod tests {
    use super::*;

    const CV: &str = "Axel Pierre\nFrontend Developer\naxel@example.com\n+33 6 12 34 56 78\nhttps://linkedin.com/in/axel\nParis, France\n\nSummary\nFrontend developer with 5 years of experience.\n\nExperience\nFrontend Developer at Acme, 2021-2024. Built React apps in TypeScript.\n\nEducation\nMaster in Computer Science, 2020.\n\nSkills\nTypeScript, React, Node.js, GraphQL, Docker, AWS, PostgreSQL, CSS, HTML, Vite, Jest, Tailwind";

    /// The contact block is extracted from the head of the document.
    #[test]
    fn contact_fields_are_extracted() {
        let c = extract_contact(CV);
        assert_eq!(c.email.as_deref(), Some("axel@example.com"));
        assert_eq!(c.phone.as_deref(), Some("+33 6 12 34 56 78"));
        assert!(c.linkedin.as_deref().unwrap().contains("linkedin.com/in/axel"));
        assert_eq!(c.location.as_deref(), Some("Paris, France"));
    }

    /// Section headers split the document; the parser must find Experience,
    /// Education and Skills because the ATS engine checks them.
    #[test]
    fn sections_are_split_on_known_headers() {
        let sections = split_sections(CV);
        assert!(sections.contains_key("overview"));
        assert!(sections.contains_key("experience"));
        assert!(sections.contains_key("education"));
        assert!(sections.contains_key("skills"));
        assert!(sections["experience"].contains("Acme"));
    }

    /// Skills are mined from the vocabulary with word boundaries: "go" must not
    /// come from "google".
    #[test]
    fn skills_are_mined_with_word_boundaries() {
        let skills = mine_skills("Google, Golang, React, TypeScript", "");
        assert!(skills.contains(&"react".to_string()));
        assert!(skills.contains(&"typescript".to_string()));
        assert!(!skills.contains(&"go".to_string()), "google must not produce go: {:?}", skills);
    }

    /// An explicit "X years of experience" statement is used for the estimate.
    #[test]
    fn explicit_years_win_over_the_block_heuristic() {
        assert_eq!(estimate_years("5 years of experience", ""), 5);
        // A French CV is the normal case here: "5 ans d'expérience" must count.
        assert_eq!(estimate_years("Développeur avec 5 ans d'expérience", ""), 5);
        assert_eq!(estimate_years("2 ans + d'expérience", ""), 2);
        // Fallback: each blank-line-separated role block counts as ~2 years, so
        // two separators (three blocks) read as 4.
        assert_eq!(estimate_years("no statement", "role one\n\nrole two\n\nrole three"), 4);
    }

    /// Seniority is read from title keywords first, then from years.
    #[test]
    fn seniority_is_inferred_from_keywords_then_years() {
        assert_eq!(infer_seniority(10, "Lead Engineer"), SeniorityBand::Lead);
        assert_eq!(infer_seniority(1, "Senior Dev"), SeniorityBand::Senior);
        assert_eq!(infer_seniority(1, "Débutant"), SeniorityBand::Junior);
        assert_eq!(infer_seniority(8, "Engineer"), SeniorityBand::Senior);
        assert_eq!(infer_seniority(5, "Engineer"), SeniorityBand::Mid);
        assert_eq!(infer_seniority(2, "Engineer"), SeniorityBand::Junior);
    }

    /// A full parse produces the structured CV the matching engine consumes.
    #[test]
    fn a_full_parse_produces_the_structured_cv() {
        let cv = parse_cv_text(CV, "cv.txt").unwrap();
        assert_eq!(cv.source_file, "cv.txt");
        assert_eq!(cv.skills.len(), 12);
        assert_eq!(cv.title.as_deref(), Some("Frontend Developer"));
        assert_eq!(cv.seniority, SeniorityBand::Mid);
        assert_eq!(cv.estimated_years_of_experience, 5);
    }

    /// An empty document is refused with a clear message, not a crash.
    #[test]
    fn an_empty_document_is_refused() {
        let err = parse_cv_text("axel@example.com", "cv.txt").unwrap_err();
        assert!(err.contains("vide"), "{err}");
    }

    /// A .txt file on disk is read and parsed end to end.
    #[test]
    fn a_txt_file_on_disk_is_parsed() {
        let path = std::env::temp_dir().join("gotowork-cv-test.txt");
        std::fs::write(&path, CV).unwrap();
        let cv = parse_cv_file(&path.to_string_lossy()).unwrap();
        assert_eq!(cv.source_file, "gotowork-cv-test.txt");
        assert_eq!(cv.title.as_deref(), Some("Frontend Developer"));
        let _ = std::fs::remove_file(&path);
    }
}
