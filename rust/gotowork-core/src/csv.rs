//! Les tableaux que l'application exporte : les resultats d'une recherche,
//! l'historique des recherches, le suivi des candidatures.
//!
//! Un CSV est la preuve lisible d'une campagne : il se classe dans un tableur,
//! se compare d'une campagne a l'autre, et se lit sans l'application.
//! Les entetes sont en francais, les lignes sont triees par note.

use crate::types::{Application, ApplicationStatus, MatchScore, SearchMode, SearchRun};

/// Un champ CSV : protege les virgules, les guillemets et les sauts de ligne.
fn cell(value: &str) -> String {
    if value.is_empty() {
        return String::new();
    }
    if value.contains('"') {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else if value.contains(',') || value.contains('\n') || value.contains('\r') {
        format!("\"{}\"", value)
    } else {
        value.to_string()
    }
}

fn row(fields: &[String]) -> String {
    fields.join(",")
}

fn note_of(score: f64) -> String {
    format!("{:.0}", score * 100.0)
}

fn time(epoch: u64) -> String {
    // une date lisible dans un tableur, sans dependance a un fuseau
    let secs = epoch / 1000;
    let days = epoch_days(secs);
    let (y, m, d) = civil_from_days(days as i64);
    let hh = (secs % 86400) / 3600;
    let mm = (secs % 3600) / 60;
    format!("{y:04}-{m:02}-{d:02} {hh:02}:{mm:02}")
}

fn epoch_days(secs: u64) -> u64 {
    secs / 86_400
}

use crate::manual::civil_from_days;
/// Les resultats d'une recherche, de la meilleure note a la moins bonne.
pub fn results_csv(run: &SearchRun) -> String {
    let header = row(&[
        "note".into(),
        "intitule".into(),
        "societe".into(),
        "lieu".into(),
        "source".into(),
        "url".into(),
        "envoi".into(),
        "raison".into(),
        "manques".into(),
    ]);
    let mut lines = vec![header];
    let mut scored: Vec<(&MatchScore, Option<&crate::types::JobPosting>)> = run
        .results
        .iter()
        .map(|s| {
            let job = run.jobs.iter().find(|j| j.id == s.job_id);
            (s, job)
        })
        .collect();
    scored.sort_by(|a, b| b.0.score.partial_cmp(&a.0.score).unwrap_or(std::cmp::Ordering::Equal));
    for (score, job) in scored {
        let posted = run.applied_job_ids.contains(&score.job_id);
        let envoi = if posted {
            "envoyee".to_string()
        } else if score.eligible_for_auto_apply {
            "candidate".to_string()
        } else {
            "recommandee".to_string()
        };
        lines.push(row(&[
            note_of(score.score),
            cell(&job.map(|j| j.title.clone()).unwrap_or_default()),
            cell(&job.map(|j| j.company.clone()).unwrap_or_default()),
            cell(&job.map(|j| j.location.clone()).unwrap_or_default()),
            cell(&job.map(|j| j.source.clone()).unwrap_or_default()),
            cell(&job.map(|j| j.url.clone()).unwrap_or_default()),
            envoi,
            cell(&score.reasons.join(" ; ")),
            cell(&score.skill_gaps.join(" ; ")),
        ]));
    }
    lines.join("\n") + "\n"
}

/// L'historique des recherches : une ligne par campagne, avec ce qu'elle a donne.
pub fn history_csv(runs: &[SearchRun]) -> String {
    let header = row(&[
        "date".into(),
        "mode".into(),
        "recherche".into(),
        "statut".into(),
        "offres_trouvees".into(),
        "offres_envoyees".into(),
        "meilleure_note".into(),
    ]);
    let mut lines = vec![header];
    for run in runs {
        let best = run
            .results
            .iter()
            .map(|s| s.score)
            .fold(0f64, f64::max);
        lines.push(row(&[
            time(run.created_at),
            run.mode.mode_words().to_string(),
            cell(&run.query),
            run.status.label_fr().to_string(),
            run.jobs.len().to_string(),
            run.applied_job_ids.len().to_string(),
            note_of(best),
        ]));
    }
    lines.join("\n") + "\n"
}

/// Le suivi des candidatures : l'etat de chaque poste, dans l'ordre de depose.
pub fn applications_csv(applications: &[Application]) -> String {
    let header = row(&[
        "depose_le".into(),
        "intitule".into(),
        "societe".into(),
        "url".into(),
        "etat".into(),
        "note".into(),
        "email".into(),
    ]);
    let mut lines = vec![header];
    for app in applications {
        lines.push(row(&[
            app.submitted_at.map(time).unwrap_or_default(),
            cell(&app.job_title),
            cell(&app.company),
            cell(&app.url),
            app.status.label_fr().to_string(),
            cell(&app.note.clone().unwrap_or_default()),
            cell(&app.email.clone().unwrap_or_default()),
        ]));
    }
    lines.join("\n") + "\n"
}

impl SearchMode {
    /// Le mot que l'interface employe pour ce mode : ce qu'il fait, pas son nom interne.
    pub fn mode_words(self) -> &'static str {
        match self {
            SearchMode::Basic => "recommandations seules",
            SearchMode::Hybrid => "envoi apres votre accord",
            SearchMode::Total => "envoi automatique",
        }
    }
}

impl ApplicationStatus {
    /// L'etat d'une candidature, tel qu'il est montre a l'ecran.
    pub fn label_fr(self) -> &'static str {
        match self {
            ApplicationStatus::Draft => "brouillon",
            ApplicationStatus::Submitted => "envoyee",
            ApplicationStatus::Interview => "entretien",
            ApplicationStatus::Offer => "offre",
            ApplicationStatus::Rejected => "refusee",
            ApplicationStatus::Withdrawn => "retiree",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{JobPosting, RunStatus, SeniorityBand};

    fn job(id: &str, title: &str, company: &str) -> JobPosting {
        JobPosting {
            id: id.into(),
            title: title.into(),
            company: company.into(),
            location: "Paris".into(),
            remote: false,
            required_seniority: SeniorityBand::Mid,
            salary: None,
            url: "https://acme.studio/offre/1".into(),
            source: "fichier d'offres".into(),
            description: "React, TypeScript".into(),
            posted_at: None,
        }
    }

    fn score(id: &str, value: f64, reasons: &[&str], gaps: &[&str]) -> MatchScore {
        MatchScore {
            job_id: id.into(),
            score: value,
            seniority_fit: SeniorityBand::Mid,
            skill_matches: vec![],
            skill_gaps: gaps.iter().map(|s| s.to_string()).collect(),
            reasons: reasons.iter().map(|s| s.to_string()).collect(),
            eligible_for_auto_apply: value >= 0.65,
        }
    }

    #[test]
    fn un_tableau_de_resultats_se_trie_par_note_et_protege_le_texte() {
        let run = SearchRun {
            id: "run1".into(),
            mode: SearchMode::Hybrid,
            query: "developpeur front end".into(),
            created_at: 1_764_547_200_000,
            status: RunStatus::Done,
            jobs: vec![
                job("a", "Developpeur React", "Acme, Studio"),
                job("b", "\"Ingenieure\" Front", "Helios Lab"),
            ],
            results: vec![
                score("b", 0.53, &["seniorite trop haute"], &["Rust"]),
                score("a", 0.85, &["competences qui collent"], &[]),
            ],
            applied_job_ids: vec!["a".into()],
            log: vec![],
            pending_approval: None,
        };
        let csv = results_csv(&run);
        let rows: Vec<&str> = csv.lines().collect();
        assert_eq!(
            rows[0],
            "note,intitule,societe,lieu,source,url,envoi,raison,manques"
        );
        // la meilleure note est la premiere ligne
        assert!(rows[1].starts_with("85,Developpeur React,\"Acme, Studio\",Paris"));
        assert!(rows[1].contains("envoyee"));
        // un guillemet dans un champ est double, comme le demande le CSV
        // un guillemet dans un champ est double'e, et le champ est protege
        assert!(rows[2].starts_with("53,\"\"\"Ingenieure\"\" Front\""));
        assert!(rows[2].contains("recommandee"));
        assert_eq!(rows.len(), 3);
    }

    #[test]
    fn l_historique_ecrit_une_ligne_par_campagne() {
        let runs = vec![
            SearchRun {
                id: "r1".into(),
                mode: SearchMode::Basic,
                query: "developpeur front end".into(),
                created_at: 1_764_547_200_000,
                status: RunStatus::Done,
                jobs: vec![job("a", "Developpeur React", "Acme")],
                results: vec![score("a", 0.85, &[], &[])],
                applied_job_ids: vec![],
                log: vec![],
                pending_approval: None,
            },
            SearchRun {
                id: "r2".into(),
                mode: SearchMode::Total,
                query: "ingenieur".into(),
                created_at: 1_764_550_800_000,
                status: RunStatus::Error,
                jobs: vec![],
                results: vec![],
                applied_job_ids: vec![],
                log: vec![],
                pending_approval: None,
            },
        ];
        let csv = history_csv(&runs);
        let rows: Vec<&str> = csv.lines().collect();
        assert_eq!(
            rows[0],
            "date,mode,recherche,statut,offres_trouvees,offres_envoyees,meilleure_note"
        );
        assert_eq!(rows[1], "2025-12-01 00:00,recommandations seules,developpeur front end,terminé,1,0,85");
        assert_eq!(rows[2], "2025-12-01 01:00,envoi automatique,ingenieur,erreur,0,0,0");
    }

    #[test]
    fn le_suivi_des_candidatures_ecrit_leur_etat() {
        let apps = vec![Application {
            id: "app1".into(),
            job_id: "a".into(),
            job_title: "Developpeur React".into(),
            company: "Acme".into(),
            url: "https://acme.studio/offre/1".into(),
            status: ApplicationStatus::Interview,
            submitted_at: Some(1_764_547_200_000),
            note: Some("relance prevue".into()),
            email: None,
        }];
        let csv = applications_csv(&apps);
        let rows: Vec<&str> = csv.lines().collect();
        assert_eq!(rows[0], "depose_le,intitule,societe,url,etat,note,email");
        assert_eq!(
            rows[1],
            "2025-12-01 00:00,Developpeur React,Acme,https://acme.studio/offre/1,entretien,relance prevue,"
        );
    }
}
