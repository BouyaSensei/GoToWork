//! Ce que l'historique du projet dit de la recherche : les compétences qui
//! reviennent le plus dans les manques, et les candidatures qui n'ont pas eu
//! de réponse. Tout est calculé à partir de ce qui est déjà écrit dans le
//! projet — aucune nouvelle collecte, aucune décision prise à la place de
//! l'utilisateur.

use crate::types::{Application, ApplicationStatus, SearchRun};
use std::collections::BTreeMap;

/// Une candidature envoyée et sans réponse depuis ce nombre de jours est
/// signalée pour une relance. Le programme ne fait que le dire.
pub const FOLLOWUP_DAYS: u64 = 10;

const DAY: u64 = 86_400;

/// Les compétences manquantes les plus fréquentes, toutes recherches confondues.
/// Le tri est stable : même compte, ordre alphabétique.
pub fn gap_counts(runs: &[SearchRun], limit: usize) -> Vec<(String, usize)> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for run in runs {
        for score in &run.results {
            for gap in &score.skill_gaps {
                let key = gap.trim().to_lowercase();
                if key.is_empty() {
                    continue;
                }
                *counts.entry(key).or_default() += 1;
            }
        }
    }
    let mut list: Vec<(String, usize)> = counts.into_iter().collect();
    list.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    list.truncate(limit);
    list
}

/// Les identifiants des candidatures envoyées depuis assez longtemps pour être
/// relancées. Une candidature en entretien, refusée ou retirée n'est pas
/// relancée : le suivi a déjà donné suite.
pub fn silent_applications(apps: &[Application], now: u64) -> Vec<String> {
    apps.iter()
        .filter(|a| a.status == ApplicationStatus::Submitted)
        .filter(|a| {
            a.submitted_at
                .map(|t| now.saturating_sub(t) >= FOLLOWUP_DAYS * DAY)
                .unwrap_or(false)
        })
        .map(|a| a.id.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{MatchScore, SearchMode};

    fn score(gaps: &[&str]) -> MatchScore {
        MatchScore {
            job_id: "j".into(),
            score: 0.5,
            seniority_fit: crate::types::SeniorityBand::Mid,
            skill_matches: vec![],
            skill_gaps: gaps.iter().map(|g| g.to_string()).collect(),
            reasons: vec![],
            eligible_for_auto_apply: false,
        }
    }

    fn run(results: Vec<MatchScore>) -> SearchRun {
        SearchRun {
            id: "r".into(),
            mode: SearchMode::Hybrid,
            query: "dev".into(),
            created_at: 0,
            status: crate::types::RunStatus::Done,
            jobs: vec![],
            results,
            applied_job_ids: vec![],
            log: vec![],
            pending_approval: None,
        }
    }

    /// L'horizon des tests : une date assez éloignée pour que les âges soient lisibles.
    const NOW: u64 = 100_000_000;

    fn app(id: &str, status: ApplicationStatus, age_days: u64) -> Application {
        Application {
            id: id.into(),
            job_id: id.into(),
            job_title: "Développeur full stack".into(),
            company: "Acme".into(),
            url: "https://a.b".into(),
            status,
            submitted_at: Some(NOW - age_days * DAY),
            note: None,
            email: None,
        }
    }

    /// Les manques se comptent toutes recherches confondues, et le plus fréquent
    /// arrive d'abord.
    #[test]
    fn gaps_are_counted_across_runs_and_the_most_common_come_first() {
        let runs = vec![
            run(vec![score(&["docker", "kubernetes"]), score(&["docker"])]),
            run(vec![score(&["docker"])]),
        ];
        let gaps = gap_counts(&runs, 5);
        assert_eq!(gaps[0], ("docker".to_string(), 3));
        assert_eq!(gaps[1], ("kubernetes".to_string(), 1));
    }

    /// Les manques vides sont ignorés, et la limite est respectée.
    #[test]
    fn empty_gaps_are_ignored_and_the_limit_is_kept() {
        let runs = vec![run(vec![score(&["", "  ", "rust"])])];
        let gaps = gap_counts(&runs, 5);
        assert_eq!(gaps.len(), 1);
        assert_eq!(gaps[0].0, "rust");
    }

    /// Une candidature envoyée depuis dix jours est signalée ; neuf jours ne
    /// l'est pas ; une candidature en entretien ne l'est pas.
    #[test]
    fn only_sent_applications_older_than_the_delay_are_followed_up() {
        let now = NOW;
        let apps = vec![
            app("ancienne", ApplicationStatus::Submitted, FOLLOWUP_DAYS),
            app("jeune", ApplicationStatus::Submitted, FOLLOWUP_DAYS - 1),
            app("entretien", ApplicationStatus::Interview, 40),
            app("refus", ApplicationStatus::Rejected, 40),
        ];
        assert_eq!(silent_applications(&apps, now), vec!["ancienne".to_string()]);
    }

    /// Sans date d'envoi, on ne propose pas de relance : mieux vaut se taire.
    #[test]
    fn an_application_without_a_date_is_not_followed_up() {
        let mut a = app("sans-date", ApplicationStatus::Submitted, 99);
        a.submitted_at = None;
        assert!(silent_applications(&[a], NOW).is_empty());
    }
}