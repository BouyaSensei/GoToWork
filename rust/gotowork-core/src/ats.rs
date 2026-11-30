/// ATS analysis engine.
///
/// Scores a parsed CV against the parsing heuristics of eight Applicant Tracking
/// Systems — the popular ones (Workday, Greenhouse, Lever) and the
/// enterprise/niche ones (iCIMS, SAP SuccessFactors, SmartRecruiters, BambooHR,
/// Taleo). Deterministic and rule-based: each system applies a weighted set of
/// checks (contact completeness, section structure, keyword density, formatting
/// red flags, length). No AI is involved: the structural score is reproducible
/// offline, which is what makes it testable.
///
/// The UI shows the aggregate score and the weak points — not a table of eight
/// systems. This engine was removed from the app in the earlier cleanup; the
/// rules are restored here because "would an ATS parse this CV" is the question
/// the tool exists to answer.
use std::collections::BTreeMap;

use regex::Regex;

use crate::types::{AtsCheck, AtsReport, AtsSystemName, AtsSystemReport, ParsedCV};

struct CheckDef {
    id: &'static str,
    label: &'static str,
    evaluate: fn(&ParsedCV) -> (f64, String),
}

fn clamp01(x: f64) -> f64 {
    x.clamp(0.0, 1.0)
}

fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

fn contact_complete(cv: &ParsedCV) -> (f64, String) {
    let c = &cv.contact;
    let mut score = 0.0;
    let mut parts: Vec<String> = Vec::new();
    if c.email.as_deref().map(|s| !s.is_empty()).unwrap_or(false) {
        score += 0.4;
    } else {
        parts.push("missing email".into());
    }
    if c.phone.as_deref().map(|s| !s.is_empty()).unwrap_or(false) {
        score += 0.3;
    } else {
        parts.push("missing phone".into());
    }
    let has_profile = c.linkedin.as_deref().map(|s| !s.is_empty()).unwrap_or(false)
        || c.website.as_deref().map(|s| !s.is_empty()).unwrap_or(false);
    if has_profile {
        score += 0.3;
    } else {
        parts.push("missing LinkedIn/website".into());
    }
    let detail = if parts.is_empty() {
        "Email, phone and a profile URL all present.".to_string()
    } else {
        format!("Missing: {}", parts.join(", "))
    };
    (clamp01(score), detail)
}

fn section_structure(cv: &ParsedCV) -> (f64, String) {
    let wanted = ["experience", "education", "skills"];
    let present: Vec<&str> = wanted
        .iter()
        .filter(|s| cv.sections.iter().any(|(k, v)| k == *s && v.chars().count() > 10))
        .copied()
        .collect();
    let score = present.len() as f64 / wanted.len() as f64;
    let detail = if present.len() == wanted.len() {
        "Experience, Education and Skills sections detected.".to_string()
    } else {
        let missing: Vec<&str> = wanted.iter().filter(|s| !present.contains(s)).copied().collect();
        format!("Missing/short sections: {}", missing.join(", "))
    };
    (score, detail)
}

fn skills_density(cv: &ParsedCV) -> (f64, String) {
    let n = cv.skills.len();
    (clamp01(n as f64 / 12.0), format!("{} recognized skill{} found (target ≥ 12).", n, if n == 1 { "" } else { "s" }))
}

fn length_sanity(cv: &ParsedCV) -> (f64, String) {
    let words = cv.raw_text.split_whitespace().count();
    let score = if words < 300 {
        clamp01(words as f64 / 300.0)
    } else if words > 1200 {
        clamp01(1.0 - (words - 1200) as f64 / 1500.0)
    } else {
        1.0
    };
    (score, format!("{} words (ideal 300–1200).", words))
}

fn no_tables_graphics(cv: &ParsedCV) -> (f64, String) {
    // Heuristic red flags in the extracted text: layouts that break naive parsers.
    let flags = [
        Regex::new(r"\|\s*\|").unwrap(),
        Regex::new(r"[\u{2500}-\u{257F}]").unwrap(),
        Regex::new(r"[\u{2190}-\u{21FF}]").unwrap(),
    ];
    let hits = flags.iter().filter(|f| f.is_match(&cv.raw_text)).count();
    (clamp01(1.0 - hits as f64 * 0.34), if hits > 0 {
        format!("Detected {hits} layout red-flag(s) that can break parsers.")
    } else {
        "Clean linear text layout.".to_string()
    })
}

fn email_format(cv: &ParsedCV) -> (f64, String) {
    let e = cv.contact.email.as_deref().unwrap_or("");
    if e.is_empty() {
        return (0.0, "No email found.".to_string());
    }
    let clean = Regex::new(r"(?i)^[a-z0-9._%+-]+@[a-z0-9.-]+\.[a-z]{2,}$").unwrap().is_match(e);
    (if clean { 1.0 } else { 0.4 }, if clean { format!("Email \"{e}\" is standard.") } else { format!("Email \"{e}\" may not parse cleanly.") })
}

fn seniority_clarity(cv: &ParsedCV) -> (f64, String) {
    match cv.title.as_deref() {
        None => (0.3, "No clear professional title detected at the top.".to_string()),
        Some(t) => (1.0, format!("Title \"{t}\" present.")),
    }
}

fn all_checks() -> [CheckDef; 7] {
    [
        CheckDef { id: "contact", label: "Contact information parseable", evaluate: contact_complete },
        CheckDef { id: "sections", label: "Recognized section headers", evaluate: section_structure },
        CheckDef { id: "skills", label: "Skill keyword density", evaluate: skills_density },
        CheckDef { id: "length", label: "Document length in range", evaluate: length_sanity },
        CheckDef { id: "formatting", label: "No tables / graphics / special layout", evaluate: no_tables_graphics },
        CheckDef { id: "emailformat", label: "Standard email format (no fancy chars)", evaluate: email_format },
        CheckDef { id: "seniority", label: "Clear role title + seniority", evaluate: seniority_clarity },
    ]
}

/// Per-system weights for the seven checks, in the order the report emits them.
type SystemWeights = Vec<(AtsSystemName, &'static str, [(&'static str, f64); 7])>;

fn system_weights() -> SystemWeights {
    use AtsSystemName::*;
    vec![
        (Workday, "popular", [("contact", 1.2), ("sections", 1.0), ("skills", 0.9), ("length", 0.6), ("formatting", 0.8), ("emailformat", 0.5), ("seniority", 0.6)]),
        (Greenhouse, "popular", [("contact", 1.0), ("sections", 1.1), ("skills", 1.0), ("length", 0.7), ("formatting", 0.9), ("emailformat", 0.4), ("seniority", 0.5)]),
        (Lever, "popular", [("contact", 1.0), ("sections", 1.0), ("skills", 1.0), ("length", 0.6), ("formatting", 0.8), ("emailformat", 0.4), ("seniority", 0.6)]),
        (Icims, "niche", [("contact", 1.1), ("sections", 1.0), ("skills", 0.9), ("length", 0.8), ("formatting", 1.0), ("emailformat", 0.5), ("seniority", 0.5)]),
        (SuccessFactors, "niche", [("contact", 1.2), ("sections", 1.0), ("skills", 0.8), ("length", 0.9), ("formatting", 1.1), ("emailformat", 0.6), ("seniority", 0.5)]),
        (SmartRecruiters, "niche", [("contact", 1.0), ("sections", 0.9), ("skills", 1.0), ("length", 0.6), ("formatting", 0.7), ("emailformat", 0.4), ("seniority", 0.5)]),
        (BambooHr, "niche", [("contact", 1.0), ("sections", 0.8), ("skills", 0.9), ("length", 0.7), ("formatting", 0.6), ("emailformat", 0.5), ("seniority", 0.4)]),
        (Taleo, "niche", [("contact", 1.1), ("sections", 1.0), ("skills", 0.9), ("length", 0.8), ("formatting", 1.0), ("emailformat", 0.5), ("seniority", 0.5)]),
    ]
}

pub fn analyze_ats(cv: &ParsedCV) -> AtsReport {
    let mut per_system: Vec<AtsSystemReport> = Vec::new();
    for (system, popularity, weights) in system_weights() {
        let mut checks: Vec<AtsCheck> = Vec::new();
        let mut weighted_sum = 0.0;
        let mut weight_total = 0.0;
        for def in all_checks() {
            let weight = weights.iter().find(|(id, _)| *id == def.id).map(|(_, w)| *w).unwrap_or(0.0);
            if weight == 0.0 {
                continue;
            }
            let (score, detail) = (def.evaluate)(cv);
            checks.push(AtsCheck { id: def.id.to_string(), label: def.label.to_string(), score: round2(score), passed: score >= 0.7, detail });
            weighted_sum += score * weight;
            weight_total += weight;
        }
        let overall = if weight_total > 0.0 { round2(weighted_sum / weight_total) } else { 0.0 };
        per_system.push(AtsSystemReport { system, popularity: popularity.to_string(), overall_score: overall, checks });
    }
    let aggregate = round2(per_system.iter().map(|s| s.overall_score).sum::<f64>() / per_system.len().max(1) as f64);
    let (top_issues, recommendations) = build_recommendations(&per_system);
    AtsReport { cv_file: cv.source_file.clone(), aggregate_score: aggregate, per_system, top_issues, recommendations }
}

/// The weak points, collected across systems, in French: the UI shows this list
/// and the aggregate score, not a table of eight systems.
fn build_recommendations(per_system: &[AtsSystemReport]) -> (Vec<String>, Vec<String>) {
    let mut weak: BTreeMap<String, (String, f64)> = BTreeMap::new();
    for sys in per_system {
        for c in &sys.checks {
            if !c.passed {
                let e = weak.entry(c.id.clone()).or_insert((c.label.clone(), f64::MAX));
                if c.score < e.1 {
                    e.0 = c.label.clone();
                    e.1 = c.score;
                }
            }
        }
    }
    let mut entries: Vec<(String, (String, f64))> = weak.into_iter().collect();
    // Worst first.
    entries.sort_by(|a, b| a.1.1.partial_cmp(&b.1.1).unwrap_or(std::cmp::Ordering::Equal));
    let top_issues = entries.iter().map(|(_id, (label, score))| format!("{label} ({:.0}%)", score * 100.0)).collect::<Vec<_>>();
    let recommendations: Vec<String> = entries
        .iter()
        .map(|(id, _)| fix_advice(id))
        .collect();
    (top_issues, recommendations)
}

fn fix_advice(id: &str) -> String {
    match id {
        "contact" => "Ajoutez un e-mail, un téléphone et un lien profil en tête du CV : un ATS qui ne trouve pas vos coordonnées ne peut pas vous recontacter.".to_string(),
        "sections" => "Structurez le CV en sections nommées (Expérience, Formation, Compétences) : les parsers d'ATS cherchent ces titres.".to_string(),
        "skills" => "Listez au moins 12 compétences recognaisables, en texte simple (pas dans une image ou un tableau).".to_string(),
        "length" => "Visez 300–1200 mots : trop court, l'ATS n'a pas de matière ; trop long, il coupe.".to_string(),
        "formatting" => "Retirez tableaux, colonnes et caractères spéciaux : le texte linéaire est ce qu'un ATS lit le mieux.".to_string(),
        "emailformat" => "Écrivez l'e-mail en format standard (pas d'espaces, de points accolés ou de caractères accentués).".to_string(),
        "seniority" => "Indiquez votre intitulé de poste et votre séniorité en première ligne : c'est ce qu'un recruteur lit d'abord.".to_string(),
        _ => "Reprenez cette section avec des faits précis.".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{ContactInfo, SeniorityBand};

    fn good_cv() -> ParsedCV {
        ParsedCV {
            source_file: "cv.txt".into(),
            raw_text: "Axel Pierre\naxel@example.com\n+33 6 12 34 56 78\nhttps://linkedin.com/in/axel\nParis, France\n\nSummary\nFrontend developer with 5 years of experience.\n\nExperience\nSenior Frontend Developer at Acme, 2021-2024. Built React apps.\n\nEducation\nMaster in Computer Science, 2020.\n\nSkills\nTypeScript, React, Node.js, GraphQL, Docker, AWS, PostgreSQL, CSS, HTML, Vite, Jest, Tailwind".into(),
            contact: ContactInfo {
                name: None,
                email: Some("axel@example.com".into()),
                phone: Some("+33 6 12 34 56 78".into()),
                linkedin: Some("https://linkedin.com/in/axel".into()),
                location: Some("Paris, France".into()),
                website: None,
            },
            sections: [
                ("experience".to_string(), "...".to_string()),
                ("education".to_string(), "...".to_string()),
                ("skills".to_string(), "...".to_string()),
            ]
            .into_iter()
            .collect(),
            seniority: SeniorityBand::Mid,
            estimated_years_of_experience: 5,
            skills: ["typescript", "react", "node.js", "graphql", "docker", "aws", "postgresql", "css", "html", "vite", "jest", "tailwind"]
                .map(String::from)
                .to_vec(),
            title: Some("Frontend Developer".into()),
        }
    }

    /// Ported from `test/ats.test.ts:1` (the suite removed in the earlier cleanup).
    #[test]
    fn a_well_formed_cv_scores_high_across_all_systems() {
        let report = analyze_ats(&good_cv());
        assert!(report.aggregate_score >= 0.7, "expected >=0.7, got {}", report.aggregate_score);
        for sys in &report.per_system {
            assert!(sys.overall_score >= 0.6, "{} too low: {}", sys.system.label(), sys.overall_score);
        }
    }

    /// Ported from `test/ats.test.ts:2`.
    #[test]
    fn a_cv_missing_contact_info_scores_lower() {
        let poor = ParsedCV {
            contact: ContactInfo::default(),
            raw_text: "Just some text without proper structure and only a couple of words here and there to pad the length a bit.".into(),
            ..good_cv()
        };
        let report = analyze_ats(&poor);
        let good = analyze_ats(&good_cv());
        assert!(report.aggregate_score < good.aggregate_score, "poor CV should score lower");
    }

    /// Ported from `test/ats.test.ts:3`.
    #[test]
    fn the_report_covers_all_eight_ats_systems() {
        let report = analyze_ats(&good_cv());
        assert_eq!(report.per_system.len(), 8);
        let names: Vec<String> = report.per_system.iter().map(|s| s.system.label().to_string()).collect();
        assert!(names.contains(&"Workday".to_string()));
        assert!(names.contains(&"Greenhouse".to_string()));
        // The popular systems are marked as such; the enterprise ones as niche.
        assert_eq!(report.per_system.iter().filter(|s| s.popularity == "popular").count(), 3);
    }

    /// Ported from `test/ats.test.ts:4`.
    #[test]
    fn recommendations_are_produced_for_a_weak_cv() {
        let poor = ParsedCV { contact: ContactInfo::default(), skills: vec![], ..good_cv() };
        let report = analyze_ats(&poor);
        assert!(!report.recommendations.is_empty());
        assert!(!report.top_issues.is_empty());
        // The advice is actionable and in French — the UI shows this list.
        assert!(report.recommendations.iter().any(|r| r.contains("e-mail")), "{:?}", report.recommendations);
    }

    /// Layout red flags are detected: a pipe table is exactly what breaks an ATS.
    #[test]
    fn a_table_layout_is_flagged_as_a_parsing_risk() {
        let cv = ParsedCV { raw_text: "| Nom | Poste |\n| Axel | Dev |".to_string() + &good_cv().raw_text, ..good_cv() };
        let report = analyze_ats(&cv);
        let fmt = report.per_system[0].checks.iter().find(|c| c.id == "formatting").unwrap();
        assert!(!fmt.passed, "the pipe table must be flagged: {}", fmt.detail);
    }
}
