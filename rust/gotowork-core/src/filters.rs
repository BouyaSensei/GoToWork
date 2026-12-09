/// Couche de filtrage des offres : mêmes règles que la campagne LinkedIn
/// (télétravail total ou hybride, pas de titre senior, salaire minimum si
/// annoncé). Appliquée après le filtre géographique et avant la notation,
/// pour que le mode auto ne cible jamais une offre hors critères.
use regex::Regex;

use crate::types::{ApplyFilters, JobPosting};

/// Un titre « senior » n'est pas pour nous : ni le mot, ni ses variantes.
fn senior_title_re() -> &'static Regex {
    static RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)\b(senior|sénior|lead|principal|staff|architecte|architect|expert|manager|chef de projet|director|head of|cto|vp)\b").unwrap()
    })
}

/// Le premier salaire « en milliers » annoncé dans le texte (34K€, 40 k€ par an, 45 000 €).
fn salary_k(text: &str) -> Option<u32> {
    let re = Regex::new(r"(?i)(\d{2,3})\s*k(?:€|eur|\s*p?a?r?\s*a?n)").ok()?;
    if let Some(c) = re.captures(text) {
        return c.get(1).and_then(|m| m.as_str().parse().ok());
    }
    // forme longue : 45000 € / 45 000 EUR
    let re2 = Regex::new(r"(?i)(\d{2})[ .]?(\d{3})\s*(?:€|eur)").ok()?;
    if let Some(c) = re2.captures(text) {
        let full: String = format!("{}{}", &c[1], &c[2]);
        if let Ok(v) = full.parse::<u32>() {
            return Some(v / 1000);
        }
    }
    None
}

/// L'offre est-elle télétravail total ou hybride ? Le champ `remote` du flux
/// suffit pour le total ; l'hybride se lit dans le texte. « Sur site » sans
/// aucune mention de télétravail ni d'hybride écarte l'offre.
fn remote_or_hybrid(job: &JobPosting) -> bool {
    if job.remote {
        return true;
    }
    let hay = format!("{}\n{}", job.location, job.description).to_lowercase();
    hay.contains("télétravail") || hay.contains("teletravail") || hay.contains("hybride") || hay.contains("hybrid")
}

/// Garde les offres conformes aux critères. Une valeur absente du filtre est
/// un non-filtre : la liste ne perd rien par défaut.
pub fn apply_filters(jobs: Vec<JobPosting>, f: &ApplyFilters) -> Vec<JobPosting> {
    jobs.into_iter()
        .filter(|j| {
            if f.remote_or_hybrid && !remote_or_hybrid(j) {
                return false;
            }
            if f.no_senior_title && senior_title_re().is_match(&j.title) {
                return false;
            }
            if let Some(min) = f.min_salary_k {
                if let Some(k) = salary_k(&format!("{}\n{}", j.title, j.description)) {
                    if k < min {
                        return false;
                    }
                }
            }
            true
        })
        .collect()
}

/// La ligne de journal que l'interface affiche : ce qui a été filtré, combien.
pub fn filters_log_line(f: &ApplyFilters, kept: usize, before: usize) -> String {
    let mut parts: Vec<String> = Vec::new();
    if f.remote_or_hybrid {
        parts.push("télétravail/hybride".into());
    }
    if f.no_senior_title {
        parts.push("sans titre senior".into());
    }
    if let Some(min) = f.min_salary_k {
        parts.push(format!("salaire ≥ {}K€", min));
    }
    if parts.is_empty() {
        return String::new();
    }
    format!(
        "Filtres candidature ({}): {}/{} offre(s) conservée(s).",
        parts.join(", "),
        kept,
        before
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::SeniorityBand;

    fn job(title: &str, remote: bool, description: &str) -> JobPosting {
        JobPosting {
            id: title.into(),
            title: title.into(),
            company: "Acme".into(),
            location: "Paris".into(),
            remote,
            required_seniority: SeniorityBand::Mid,
            salary: None,
            url: "https://x".into(),
            source: "test".into(),
            description: description.into(),
            posted_at: None,
        }
    }

    #[test]
    fn remote_or_hybrid_keeps_remote_and_hybrid_and_drops_onsite() {
        let jobs = vec![
            job("Dev A", true, ""),
            job("Dev B", false, "Poste hybride 2j/semaine"),
            job("Dev C", false, "Sur site full time à Paris"),
        ];
        let f = ApplyFilters { remote_or_hybrid: true, ..Default::default() };
        let kept = apply_filters(jobs, &f);
        assert_eq!(kept.len(), 2);
        assert!(kept.iter().all(|j| j.title != "Dev C"));
    }

    #[test]
    fn no_senior_title_drops_senior_variants() {
        let jobs = vec![
            job("Développeur Full Stack (H/F)", false, "React"),
            job("Développeur Senior React", false, "React"),
            job("Lead Engineer", false, "Go"),
            job("Ingénieur confirmé", false, "Node"),
        ];
        let f = ApplyFilters { no_senior_title: true, ..Default::default() };
        let kept = apply_filters(jobs, &f);
        assert_eq!(kept.len(), 2);
    }

    #[test]
    fn min_salary_drops_only_announced_low_salaries() {
        let jobs = vec![
            job("Dev 30K€", false, "Contrat 30K€ par an"),
            job("Dev 50K€", false, "Contrat 50K€ par an"),
            job("Dev sans salaire", false, "React Node"),
        ];
        let f = ApplyFilters { min_salary_k: Some(34), ..Default::default() };
        let kept = apply_filters(jobs, &f);
        // 30K écarté, 50K gardé, sans-salaire gardé (jamais écarté sans annonce)
        assert_eq!(kept.len(), 2);
        assert!(kept.iter().any(|j| j.title == "Dev 50K€"));
        assert!(kept.iter().any(|j| j.title == "Dev sans salaire"));
    }

    #[test]
    fn empty_filters_keep_everything() {
        let jobs = vec![job("Senior Dev", false, "x"), job("Dev", true, "y")];
        let kept = apply_filters(jobs, &ApplyFilters::default());
        assert_eq!(kept.len(), 2);
    }

    #[test]
    fn journal_line_names_the_criteria_and_counts() {
        let f = ApplyFilters { remote_or_hybrid: true, no_senior_title: true, min_salary_k: None };
        let line = filters_log_line(&f, 4, 9);
        assert_eq!(line, "Filtres candidature (télétravail/hybride, sans titre senior): 4/9 offre(s) conservée(s).");
    }
}