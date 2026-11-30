/// Job matching engine.
///
/// Scores a parsed CV against each posting and decides, per posting, whether it
/// is eligible for auto-application under the active mode. The key safeguard is
/// the seniority gate: a junior CV is never eligible for a senior/lead role, in
/// any mode — that is the failure the tool exists to prevent.
///
/// Scoring blends three signals, with the same weights as the TypeScript engine:
///   1. skill overlap (coverage of the posting's required skills),
///   2. seniority fit (a band-distance penalty),
///   3. title/role affinity (keyword overlap between the CV title and the posting title).
///
/// The `reasons` strings are French, produced here (not in the UI) so they are
/// identical in the results list, the run journal and the chatbot, and they are
/// covered by `tests/explain.rs`.
use std::collections::HashSet;

use regex::Regex;

use crate::explain::explain_gate;
use crate::types::{JobPosting, MatchScore, ParsedCV, SearchMode, SeniorityBand};

/// Maximum band gap we will still auto-apply across. junior→senior (gap 2)
/// appears in the results but is never eligible.
pub const AUTO_APPLY_MAX_GAP: i32 = 1;

pub fn match_jobs(cv: &ParsedCV, jobs: &[JobPosting], mode: SearchMode) -> Vec<MatchScore> {
    jobs.iter().map(|job| score_one(cv, job, mode)).collect()
}

fn score_one(cv: &ParsedCV, job: &JobPosting, mode: SearchMode) -> MatchScore {
    let cv_skills: HashSet<String> = cv.skills.iter().map(|s| s.to_lowercase()).collect();
    let job_skills = extract_job_skills(job);

    let matched: Vec<String> = job_skills.iter().filter(|s| cv_skills.contains(*s)).cloned().collect();
    let gaps: Vec<String> = job_skills.iter().filter(|s| !cv_skills.contains(*s)).cloned().collect();

    // 1. Skill overlap (0..1), weighted by coverage of the posting's required skills.
    let skill_score = if job_skills.is_empty() { 0.5 } else { matched.len() as f64 / job_skills.len() as f64 };

    // 2. Seniority fit.
    let cv_band = cv.seniority.rank();
    let req_band = job.required_seniority.rank();
    let band_gap = (cv_band - req_band).abs();
    let seniority_score = if band_gap == 0 { 1.0 } else if band_gap == 1 { 0.6 } else { 0.25 };

    // 3. Title affinity.
    let title_score = title_affinity(cv.title.as_deref().unwrap_or(""), &job.title);

    // Blend: skills 55 %, seniority 30 %, title 15 %.
    let score = round3(0.55 * skill_score + 0.3 * seniority_score + 0.15 * title_score);

    let eligible_for_auto_apply = is_eligible(score, band_gap, mode);

    let mut reasons: Vec<String> = Vec::new();
    if band_gap > AUTO_APPLY_MAX_GAP {
        reasons.push(explain_gate(cv.seniority, job.required_seniority, band_gap));
    } else if band_gap == 0 {
        reasons.push(format!(
            "Séniorité en alignement direct ({}).",
            cv.seniority.label_fr()
        ));
    }
    if !matched.is_empty() {
        let shown: Vec<&str> = matched.iter().take(6).map(|s| s.as_str()).collect();
        reasons.push(format!("Compétences couvertes : {}.", shown.join(", ")));
    }
    if !gaps.is_empty() && gaps.len() <= 4 {
        reasons.push(format!("Compétences manquantes : {}.", gaps.join(", ")));
    }
    if score >= 0.75 {
        reasons.push("Affinité forte.".into());
    } else if score < 0.4 {
        reasons.push("Affinité faible — l'offre ne mérite probablement pas une candidature.".into());
    }

    MatchScore {
        job_id: job.id.clone(),
        score,
        seniority_fit: effective_band(cv.seniority, job.required_seniority),
        skill_matches: matched,
        skill_gaps: gaps,
        reasons,
        eligible_for_auto_apply,
    }
}

/// Eligibility for auto-apply depends on the mode, the seniority gap, and the fit.
pub fn is_eligible(score: f64, band_gap: i32, mode: SearchMode) -> bool {
    // Hard gate: never auto-apply across a big seniority gap in ANY mode.
    if band_gap > AUTO_APPLY_MAX_GAP {
        return false;
    }
    match mode {
        // Basic mode only surfaces recommendations; it never auto-applies.
        SearchMode::Basic => false,
        // Hybrid reaches the apply link but requires confirmation: "eligible"
        // means "worth presenting for approval".
        SearchMode::Hybrid => score >= 0.5 && band_gap <= AUTO_APPLY_MAX_GAP,
        // Total mode auto-applies only to strong, seniority-matched fits.
        SearchMode::Total => score >= 0.65 && band_gap == 0,
    }
}

/// The band we would be applying under — the lower of the two is the honest one.
fn effective_band(cv: SeniorityBand, req: SeniorityBand) -> SeniorityBand {
    if cv.rank() <= req.rank() { cv } else { req }
}

fn title_affinity(cv_title: &str, job_title: &str) -> f64 {
    if cv_title.is_empty() {
        return 0.3;
    }
    let a = tokenize(cv_title);
    let b = tokenize(job_title);
    if a.is_empty() || b.is_empty() {
        return 0.3;
    }
    let overlap = a.iter().filter(|t| b.contains(*t)).count();
    overlap as f64 / a.len().max(b.len()) as f64
}

fn tokenize(s: &str) -> Vec<String> {
    const STOPWORDS: [&str; 9] = ["and", "the", "for", "with", "senior", "junior", "lead", "staff", "principal"];
    s.to_lowercase()
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '+' || c == '#'))
        .filter(|t| t.len() > 2 && !STOPWORDS.contains(t))
        .map(|t| t.to_string())
        .collect()
}

/// A compact, high-signal skill vocabulary for postings (the same idea as the
/// CV parser, narrowed to what a posting text actually carries).
fn job_vocab() -> &'static [&'static str] {
    &[
        "typescript", "javascript", "python", "go", "rust", "java", "c++", "c#", "php",
        "react", "next.js", "vue", "angular", "svelte", "node.js", "electron", "express",
        "docker", "kubernetes", "aws", "azure", "gcp", "terraform", "git", "ci/cd",
        "postgresql", "mysql", "mongodb", "redis", "graphql", "rest", "grpc", "sql",
        "linux", "bash", "kafka", "elasticsearch", "machine learning", "pytorch", "tensorflow",
        "ui/ux", "html", "css", "tailwind", "vite", "jest", "cypress", "microservices",
    ]
}

fn extract_job_skills(job: &JobPosting) -> Vec<String> {
    let text = format!("{}\n{}", job.title, job.description).to_lowercase();
    job_vocab()
        .iter()
        .filter(|s| word_match(s, &text))
        .map(|s| (*s).to_string())
        .collect()
}

/// Word-boundary match so "go" does not match inside "google". The escaping is
/// identical to the TS engine, including the trailing `\b` (which is why `c++`
/// only matches when a word character follows — the TS behaviour, kept).
fn word_match(skill: &str, text: &str) -> bool {
    let escaped = regex::escape(skill);
    let re = Regex::new(&format!(r"\b{}\b", escaped)).expect("valid pattern");
    re.is_match(text)
}

fn round3(n: f64) -> f64 {
    (n * 1000.0).round() / 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::ParsedCV;
    use std::collections::HashMap;

    fn junior_cv() -> ParsedCV {
        ParsedCV {
            source_file: "cv.txt".into(),
            raw_text: "Junior developer, 1 year of experience.".into(),
            contact: Default::default(),
            sections: HashMap::new(),
            seniority: SeniorityBand::Junior,
            estimated_years_of_experience: 1,
            skills: ["react", "typescript", "html", "css"].map(String::from).to_vec(),
            title: None,
        }
    }

    fn posting(title: &str, desc: &str, req: SeniorityBand) -> JobPosting {
        JobPosting {
            id: format!("j_{}", title),
            title: title.into(),
            company: "Acme".into(),
            location: "Paris".into(),
            remote: false,
            required_seniority: req,
            salary: None,
            url: "https://x".into(),
            source: "test".into(),
            description: desc.into(),
            posted_at: None,
        }
    }

    /// Ported from `test/matcher.test.ts:1`.
    #[test]
    fn a_junior_cv_is_never_eligible_for_a_senior_role_in_any_mode() {
        let job = posting(
            "Senior Frontend Engineer",
            "Senior React TypeScript engineer, 5+ years. Docker, AWS.",
            SeniorityBand::Senior,
        );
        for mode in [SearchMode::Basic, SearchMode::Hybrid, SearchMode::Total] {
            let m = match_jobs(&junior_cv(), &[job.clone()], mode).remove(0);
            assert!(!m.eligible_for_auto_apply, "mode={:?} must not auto-apply junior→senior", mode);
        }
    }

    /// Ported from `test/matcher.test.ts:2`.
    #[test]
    fn a_junior_cv_can_be_eligible_for_a_junior_role_in_total_mode() {
        let job = posting("Junior Frontend Developer", "Junior React TypeScript developer. HTML, CSS.", SeniorityBand::Junior);
        let m = match_jobs(&junior_cv(), &[job], SearchMode::Total).remove(0);
        assert!(m.eligible_for_auto_apply);
    }

    /// Ported from `test/matcher.test.ts:3`.
    #[test]
    fn basic_mode_never_marks_anything_eligible() {
        let job = posting("Junior Frontend Developer", "React TypeScript. HTML, CSS.", SeniorityBand::Junior);
        let m = match_jobs(&junior_cv(), &[job], SearchMode::Basic).remove(0);
        assert!(!m.eligible_for_auto_apply);
    }

    /// Ported from `test/matcher.test.ts:4`.
    #[test]
    fn skill_matches_and_gaps_are_computed() {
        let job = posting("Frontend Dev", "React TypeScript CSS. Also wants Docker.", SeniorityBand::Junior);
        let m = match_jobs(&junior_cv(), &[job], SearchMode::Hybrid).remove(0);
        assert!(m.skill_matches.iter().any(|s| s == "react"), "matched: {:?}", m.skill_matches);
        assert!(m.skill_gaps.iter().any(|s| s == "docker"), "gaps: {:?}", m.skill_gaps);
    }

    /// Ported from `test/matcher.test.ts:5`.
    #[test]
    fn a_bigger_seniority_gap_lowers_the_score() {
        let junior = posting("Junior Dev", "React TypeScript.", SeniorityBand::Junior);
        let lead = posting("Lead Engineer", "React TypeScript, architecture, team leadership.", SeniorityBand::Lead);
        let mj = match_jobs(&junior_cv(), &[junior], SearchMode::Basic).remove(0);
        let ml = match_jobs(&junior_cv(), &[lead], SearchMode::Basic).remove(0);
        assert!(mj.score > ml.score, "match {} should beat the lead gap {}", mj.score, ml.score);
    }
}
