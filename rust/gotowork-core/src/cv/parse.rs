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

/// Section headers, matched on the line lowercased and with spaces removed. The
/// French spellings come first: the CVs this app reads are French, and a real
/// French CV says « Expériences professionnelles », « Compétences »,
/// « Formation & Diplômes » — none of which the English list matched, so every
/// section collapsed into one block and the ATS/experience checks saw nothing.
fn section_aliases() -> Vec<(&'static str, &'static str)> {
    vec![
        ("expériences professionnelles", "experience"),
        ("expériences", "experience"),
        ("expérience professionnelle", "experience"),
        ("expérience", "experience"),
        ("parcours professionnel", "experience"),
        ("parcours", "experience"),
        ("compétences", "skills"),
        ("domaines de compétence", "skills"),
        ("savoir-faire", "skills"),
        ("formation", "education"),
        ("formation & diplômes", "education"),
        ("diplômes", "education"),
        ("éducation", "education"),
        ("contact", "contact"),
        ("informations personnelles", "contact"),
        ("langues", "languages"),
        ("projets", "projects"),
        ("centres d'intérêt", "interests"),
        ("summary", "summary"),
        ("profile", "summary"),
        ("profil", "summary"),
        ("à propos", "summary"),
        ("experience", "experience"),
        ("employment", "experience"),
        ("work history", "experience"),
        ("skills", "skills"),
        ("skill set", "skills"),
        ("education", "education"),
        ("certifications", "certifications"),
        ("languages", "languages"),
        ("projects", "projects"),
        ("awards", "awards"),
        ("interests", "interests"),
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
    let name = detect_name(text);
    // Missing fields stay absent (the TS version set them to undefined), so the
    // ATS contact check sees a real gap.
    ContactInfo {
        name,
        email: email.filter(|e| !e.is_empty()),
        phone,
        linkedin: linkedin.filter(|l| !l.is_empty()),
        location,
        website: website.filter(|w| !w.is_empty()),
    }
}

/// The person's name, read from the header region. A name is what the user expects
/// to see on their own CV, not “Intitulé non détecté”. Designed PDFs split the name
/// across lines (“AXEL” then “PIERRE | DÉVELOPPEUR …”), so words are collected
/// after the title segments are dropped, and the header must carry a real contact
/// (email, phone, LinkedIn) for a name to be accepted — a bare “PARIS / FRANCE”
/// pair is a location, not a person.
fn detect_name(text: &str) -> Option<String> {
    let name_word = Regex::new(r"^[A-ZÀ-Ý][\w'’-]+$").unwrap();
    let full_name = Regex::new(r"^[A-ZÀ-Ý][\w'’-]+(?:\s+[A-ZÀ-Ý][\w'’-]+){1,3}$").unwrap();
    let role = Regex::new(ROLE_RE).unwrap();
    // The CV must carry a contact somewhere; a header of place names alone is not a person.
    let has_contact = Regex::new(EMAIL_RE).unwrap().is_match(text)
        || Regex::new(PHONE_RE).unwrap().is_match(text)
        || Regex::new(LINKEDIN_RE).unwrap().is_match(text);
    if !has_contact {
        return None;
    }
    // Place names that appear as header lines are locations, not names.
    let places = [
        "paris", "lyon", "marseille", "toulouse", "bordeaux", "lille", "nantes", "strasbourg",
        "rennes", "nice", "cannes", "grenoble", "montpellier", "biscarrosse", "genève", "geneve",
        "bruxelles", "londres", "berlin", "madrid", "lisbonne", "amsterdam", "france", "europe",
    ];
    let is_place = |w: &str| places.contains(&w.to_lowercase().as_str());
    let mut words: Vec<String> = Vec::new();
    for line in text.lines().take(6) {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        // “Name — Title” on one line is the ordinary CV header.
        if let (Some(name), _) = split_header(t) {
            return Some(name);
        }
        let parts: Vec<String> = t
            .split(['—', '–', '|', ':', '/'])
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        for p in parts {
            if name_word.is_match(&p) && !role.is_match(&p) && !is_place(&p) {
                words.push(p);
            }
        }
        if t.chars().count() <= 40 && full_name.is_match(t) && !role.is_match(t) {
            return Some(t.to_string());
        }
        if words.len() >= 2 {
            break;
        }
    }
    if (2..=4).contains(&words.len()) {
        Some(words.join(" "))
    } else {
        None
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
        // Designed PDFs kern section titles (« F O R M A T I O N »), so the comparison
        // is done on the line with its spaces removed.
        let squashed: String = lower.chars().filter(|c| !c.is_whitespace()).collect();
        if line.chars().count() < 30 {
            if let Some((_, canonical)) = section_aliases()
                .into_iter()
                .find(|(alias, _)| alias.chars().filter(|c| !c.is_whitespace()).collect::<String>() == squashed)
            {
                current = canonical.to_string();
                sections.insert(current.clone(), String::new());
                continue;
            }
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

/// Role words in the languages the CVs here are written in. A French CV says
/// « Développeuse Front End »; matching English only made the card show
/// “Intitulé non détecté” on the user's own CV.
const ROLE_RE: &str = r"(?i)\b(developer|engineer|designer|analyst|manager|consultant|scientist|architect|devops|développeur|développeuse|developpeur|developpeuse|ingénieur|ingenieur|architecte|analyste|consultante|data scientist|chef de projet|programmeur|programmeuse|technicien|technicienne|data scientist)\b";

/// Splits a header line such as “Axelle Pierre — Développeuse Front End” into the
/// person's name and the job title. Only the segment holding a role word becomes
/// the title, so a city or a date in the same line does not contaminate it.
fn split_header(line: &str) -> (Option<String>, Option<String>) {
    let role = Regex::new(ROLE_RE).unwrap();
    let parts = line
        .split(['—', '–', '|', ':'])
        .flat_map(|s| s.split(" - "))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>();
    if parts.len() < 2 {
        return (None, None);
    }
    let title = parts.iter().find(|s| role.is_match(s)).cloned();
    let name_re = Regex::new(r"^[A-ZÀ-Ý][\w'’-]+(?:\s+[A-ZÀ-Ý][\w'’-]+){1,3}$").unwrap();
    let name = parts
        .iter()
        .find(|s| name_re.is_match(s) && !role.is_match(s))
        .cloned();
    (name, title)
}

/// A designed PDF writes its title line as “D É V E L O P P E U R   F U L L   S T A C K”:
/// one letter, one space, with two spaces between words. When a line is made of
/// such single-letter groups, the letter spacing is removed and word boundaries kept;
/// ordinary prose is left untouched.
pub fn is_kerned(line: &str) -> bool {
    let single = line.split(' ').filter(|t| t.chars().count() == 1).count();
    let total = line.split(' ').filter(|t| !t.is_empty()).count();
    total >= 6 && single as f64 >= total as f64 * 0.6
}

pub fn unkern(line: &str) -> String {
    let joined = line
        .split("  ")
        .map(|run| {
            let mut out = String::new();
            let mut prev_letter = false;
            for ch in run.chars() {
                if ch == ' ' {
                    if !prev_letter {
                        out.push(' ');
                    }
                    continue;
                }
                out.push(ch);
                prev_letter = true;
            }
            out
        })
        .collect::<Vec<_>>()
        .join(" ");
    // the layout padding is not part of the title
    joined.split(' ').filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" ")
}

pub fn detect_title(text: &str) -> Option<String> {
    // The first short, non-contact line is usually the title.
    let lines: Vec<String> = text.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
    let role = Regex::new(ROLE_RE).unwrap();
    let email = Regex::new(EMAIL_RE).unwrap();
    let linkedin = Regex::new(LINKEDIN_RE).unwrap();
    let phone = Regex::new(PHONE_RE).unwrap();
    let section = Regex::new(r"(?i)^(summary|profile|experience|education|skills)").unwrap();
    for line in lines.iter().take(6) {
        if email.is_match(line) || linkedin.is_match(line) || phone.is_match(line) {
            continue;
        }
        if section.is_match(line) {
            continue;
        }
        // the length guard applies to the readable line, so a letter-spaced title
        // (« D É V E L O P P E U R   F U L L   S T A C K ») is not skipped
        let cleaned = if is_kerned(line) { unkern(line) } else { line.clone() };
        if cleaned.chars().count() > 40 {
            continue;
        }
        if role.is_match(&cleaned) {
            // “Name — Title” is the usual CV header: keep only the title.
            if let (_, Some(title)) = split_header(&cleaned) {
                return Some(title);
            }
            return Some(cleaned);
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

    /// A French CV header « Axelle Pierre — Développeuse Front End » gives the name
    /// and the title; the city on the next line stays the location, not the title.
    #[test]
    fn a_french_header_line_gives_the_name_and_the_title() {
        let cv = "Axelle Pierre — Développeuse Front End\nParis, France\naxelle@exemple.fr\n+33 6 12 34 56 78\n\nExpérience\n5 ans d'expérience en React et TypeScript.\n";
        let parsed = parse_cv_text(cv, "cv.txt").unwrap();
        assert_eq!(parsed.title.as_deref(), Some("Développeuse Front End"));
        assert_eq!(parsed.contact.name.as_deref(), Some("Axelle Pierre"));
        assert_eq!(parsed.contact.location.as_deref(), Some("Paris, France"));
    }

    /// A CV that states no name keeps the field absent; nothing is invented.
    #[test]
    fn a_cv_without_a_name_line_keeps_the_name_absent() {
        let parsed = parse_cv_text("Frontend Developer\nsalarie@exemple.fr\nParis, France", "cv.txt").unwrap();
        assert_eq!(parsed.contact.name, None);
        assert_eq!(parsed.title.as_deref(), Some("Frontend Developer"));
    }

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

#[cfg(test)]
mod real_french_cv {
    use super::*;

    // A CV as a designed PDF comes out of the text layer: the name is split across
    // lines, section titles are kerned, and the headings are French.
    const CV: &str = "AXEL\nPIERRE| DÉVELOPPEUR FULL STACK\nDEVSECOPS • 4 ANS D'E XPÉRIENCE\naxel.pierre.dev@outlook.fr\n07.88.29.54.00\n\nEXPÉRIENCES PROFESSIONNELLES\n\nDév eloppeur Full Stack (Freelance) Sept. 2024 - Pr ésent\nDéploy er des architectures avec Next.js et Node.js.\n\nDév eloppeur Full Stack (Mac2 WebIntelligence) Août 2022 - Sept. 2023\nDév elopper des modules PHP/Laravel.\n\nFORMATION & DIPLÔMES\nMaster Informatique, 2020.\n\nCOMPÉTENCES\nReact, TypeScript, Docker, Kubernetes, PHP\n";

    /// The name is read even when the PDF splits it across lines.
    #[test]
    fn a_name_split_across_lines_is_recovered() {
        let cv = parse_cv_text(CV, "cv.pdf").unwrap();
        assert_eq!(cv.contact.name.as_deref(), Some("AXEL PIERRE"));
        assert_eq!(cv.title.as_deref(), Some("DÉVELOPPEUR FULL STACK"));
    }

    /// French section headings are recognised, so the experience section is a real
    /// section and not one merged block.
    #[test]
    fn french_section_headings_are_recognised() {
        let cv = parse_cv_text(CV, "cv.pdf").unwrap();
        let sections = split_sections(&cv.raw_text);
        assert!(sections.contains_key("experience"), "expérience section missing");
        assert!(sections.contains_key("education"), "formation section missing");
        assert!(sections.contains_key("skills"), "compétences section missing");
        assert!(sections["experience"].contains("Next.js"));
    }

    /// A title written with letter spacing (« D É V E L O P P E UR » in a designed PDF)
    /// is read as the words, not as a row of letters.
    #[test]
    fn a_letter_spaced_title_is_read_as_words() {
        let cv = parse_cv_text(
            "AXEL PIERRE\nD É V E L O P P E U R   F U L L   S T A C K\nTél : 07.88.29.54.00 Email : axel@exemple.fr\nPROFIL\nDéveloppeur avec 5 ans d'expérience.",
            "cv.pdf",
        )
        .unwrap();
        assert_eq!(cv.contact.name.as_deref(), Some("AXEL PIERRE"));
        assert_eq!(cv.title.as_deref(), Some("DÉVELOPPEUR FULL STACK"));
    }

    /// A city and a country are not a person: with a contact present, place names in
    /// the header are not read as a name.
    #[test]
    fn a_city_and_a_country_are_not_a_name() {
        let cv = parse_cv_text("PARIS\nFRANCE\naxel@exemple.fr\nQuelques lignes de texte pour passer la garde du document court.", "cv.txt").unwrap();
        assert_eq!(cv.contact.name, None);
    }
}

#[cfg(test)]
mod kern_probe {
    #[test]
    fn probe() {
        let line = "D É V E L O P P E U R   F U L L   S T A C K";
        println!("is_kerned={} cleaned={:?}", super::is_kerned(line), super::unkern(line));
    }
}
