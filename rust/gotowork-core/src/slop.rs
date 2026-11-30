/// AI-slop detector.
///
/// Scores how "AI-generated" a CV reads, by hunting the tell-tale markers of LLM
/// prose: buzzword stacks, hollow adjectives, over-claims, vague verbs, and the
/// em-dash formatting tic. A high score here is BAD — a human-written CV should
/// land in the clean band. The lexicon covers English and French, because the
/// user's CVs are in French, and every finding carries a rewrite suggestion,
/// not a warning.
use crate::types::{ParsedCV, SlopCategory, SlopFinding, SlopReport, SlopSeverity, SlopVerdict};

struct LexEntry {
    term: &'static str,
    category: SlopCategory,
    severity: SlopSeverity,
    suggestion: &'static str,
}

/// The curated lexicon, ordered by how damning each marker is.
fn lexicon() -> Vec<LexEntry> {
    use SlopCategory::*;
    use SlopSeverity::*;
    vec![
        // Overclaims / hollow superlatives.
        LexEntry { term: "results-driven", category: Overclaim, severity: High, suggestion: "Remplacez par un résultat concret (« réduit le temps de build de 40 % »)." },
        LexEntry { term: "results driven", category: Overclaim, severity: High, suggestion: "Remplacez par un résultat mesurable." },
        LexEntry { term: "passionate about", category: Cliche, severity: Medium, suggestion: "Montrez-le par un exemple plutôt que par le sentiment." },
        LexEntry { term: "team player", category: Cliche, severity: Medium, suggestion: "Décrivez une collaboration précise, pas le trait." },
        LexEntry { term: "hard worker", category: Cliche, severity: Medium, suggestion: "Un livrable vaut mieux qu'un adjectif." },
        LexEntry { term: "go-getter", category: Cliche, severity: High, suggestion: "Supprimez ; c'est du remplissage." },
        LexEntry { term: "self-starter", category: Cliche, severity: Medium, suggestion: "Montrez l'initiative par un exemple." },
        LexEntry { term: "fast learner", category: Cliche, severity: Medium, suggestion: "Nommez une chose difficile apprise, et en combien de temps." },
        LexEntry { term: "detail-oriented", category: Vague, severity: Low, suggestion: "Gardez-le seulement si un exemple le soutient." },
        LexEntry { term: "proven track record", category: Overclaim, severity: High, suggestion: "Citez le parcours avec des chiffres." },
        LexEntry { term: "track record of success", category: Overclaim, severity: High, suggestion: "Remplacez par une réalisation précise." },
        // Buzzword stacks.
        LexEntry { term: "synergy", category: Buzzword, severity: High, suggestion: "Supprimez ; remplissage corporatif." },
        LexEntry { term: "leverage", category: Buzzword, severity: Medium, suggestion: "Écrivez « utiliser », sauf en sens financier." },
        LexEntry { term: "streamline", category: Buzzword, severity: Low, suggestion: "Dites ce que vous avez simplifié." },
        LexEntry { term: "seamless", category: Buzzword, severity: Medium, suggestion: "Décrivez l'intégration concrètement." },
        LexEntry { term: "robust", category: Buzzword, severity: Low, suggestion: "Expliquez ce qui le rend robuste (tests, échelle)." },
        LexEntry { term: "scalable", category: Buzzword, severity: Low, suggestion: "Dites l'échelle supportée." },
        LexEntry { term: "cutting-edge", category: Buzzword, severity: Medium, suggestion: "Nommez la technologie précise." },
        LexEntry { term: "state-of-the-art", category: Buzzword, severity: Medium, suggestion: "Soyez précis sur la technologie." },
        LexEntry { term: "best-in-class", category: Overclaim, severity: High, suggestion: "Supprimez ; superlatif invérifiable." },
        LexEntry { term: "world-class", category: Overclaim, severity: High, suggestion: "Supprimez ; superlatif invérifiable." },
        LexEntry { term: "game-changer", category: Cliche, severity: High, suggestion: "Supprimez ; du souffle sans substance." },
        LexEntry { term: "one-stop-shop", category: Cliche, severity: Medium, suggestion: "Décrivez la capacité simplement." },
        // Vague verbs / filler.
        LexEntry { term: "in order to", category: Vague, severity: Low, suggestion: "Écrivez « pour » — c'est plus court." },
        LexEntry { term: "utilize", category: Vague, severity: Low, suggestion: "Préférez « utiliser »." },
        LexEntry { term: "facilitate", category: Vague, severity: Low, suggestion: "Dites ce que vous avez permis, concrètement." },
        LexEntry { term: "implement", category: Vague, severity: Low, suggestion: "Gardez-le, mais nommez le système où il a été fait." },
        LexEntry { term: "responsible for", category: Vague, severity: Low, suggestion: "Commencez par l'action (« Construit… », « Mené… »)." },
        LexEntry { term: "helped to", category: Vague, severity: Medium, suggestion: "Assumez le résultat ; retirez « aidé à »." },
        // French AI tells.
        LexEntry { term: "passionné par", category: Cliche, severity: Medium, suggestion: "Montrez-le par un exemple concret." },
        LexEntry { term: "sens de l'équipe", category: Cliche, severity: Medium, suggestion: "Décrivez une collaboration précise." },
        LexEntry { term: "orienté résultats", category: Overclaim, severity: High, suggestion: "Remplacez par un résultat chiffré." },
        LexEntry { term: "gourmand de challenge", category: Cliche, severity: Medium, suggestion: "Montrez un défi relevé, pas le trait." },
        LexEntry { term: "polyvalent", category: Vague, severity: Low, suggestion: "Listez les compétences réelles à la place." },
        LexEntry { term: "maîtrise des outils", category: Vague, severity: Low, suggestion: "Nommez les outils précis avec un niveau." },
        LexEntry { term: "esprit d'équipe", category: Cliche, severity: Medium, suggestion: "Un exemple de collaboration vaut mieux que le trait." },
    ]
}

pub fn detect_slop(cv: &ParsedCV) -> SlopReport {
    let text = cv.raw_text.to_lowercase();
    let mut findings: Vec<SlopFinding> = Vec::new();

    for entry in lexicon() {
        let count = count_occurrences(&text, entry.term);
        if count > 0 {
            findings.push(SlopFinding {
                id: entry.term.split_whitespace().collect::<Vec<_>>().join("-"),
                category: entry.category,
                term: entry.term.to_string(),
                count: count as u32,
                severity: entry.severity,
                suggestion: entry.suggestion.to_string(),
            });
        }
    }

    // Formatting tic: a stack of em-dashes.
    let em_dash = cv.raw_text.chars().filter(|c| *c == '—').count();
    if em_dash >= 4 {
        findings.push(SlopFinding {
            id: "em-dash-stack".to_string(),
            category: SlopCategory::Formatting,
            term: format!("— (×{em_dash})"),
            count: em_dash as u32,
            severity: SlopSeverity::Low,
            suggestion: "Réduisez l'accumulation de tirets longs et de puces ; variez la structure des phrases.".to_string(),
        });
    }

    // Severity weights: high=3, medium=2, low=1. ~8 weighted points ≈ fully sloppy.
    let weight = |s: SlopSeverity| -> f64 {
        match s {
            SlopSeverity::High => 3.0,
            SlopSeverity::Medium => 2.0,
            SlopSeverity::Low => 1.0,
        }
    };
    let weighted: f64 = findings.iter().map(|f| weight(f.severity) * f.count.min(3) as f64).sum();
    let slop_score = (weighted / 8.0 * 100.0).round() / 100.0;
    let verdict = if slop_score < 0.25 {
        SlopVerdict::Clean
    } else if slop_score < 0.6 {
        SlopVerdict::Mild
    } else {
        SlopVerdict::Sloppy
    };
    let summary = summarize(&verdict, &findings);
    SlopReport {
        cv_file: cv.source_file.clone(),
        slop_score,
        findings,
        verdict,
        summary,
    }
}

fn count_occurrences(haystack: &str, needle: &str) -> usize {
    if needle.is_empty() {
        return 0;
    }
    haystack.match_indices(needle).count()
}

fn summarize(verdict: &SlopVerdict, findings: &[SlopFinding]) -> String {
    if findings.is_empty() {
        return "Aucun marqueur d'IA détecté. Le CV se lit comme écrit par un humain, avec des faits.".to_string();
    }
    let high = findings.iter().filter(|f| f.severity == SlopSeverity::High).count();
    match verdict {
        SlopVerdict::Clean => format!(
            "Marqueurs mineurs seulement ({}). Largement propre — resserrez {}.",
            findings.len(),
            if high > 0 { format!("{high} sur-déclaration(s)") } else { "quelques formulations".to_string() }
        ),
        SlopVerdict::Mild => format!(
            "Marqueurs d'IA présents : {} marqueur(s), {} de sévérité haute. Réécrivez les lignes signalées avec des résultats concrets.",
            findings.len(),
            high
        ),
        SlopVerdict::Sloppy => format!(
            "Forte empreinte d'IA : {} marqueur(s) dont {} sur-déclarations. Ce texte se lit comme généré par un modèle — faites une passe humaine avec des chiffres et des faits.",
            findings.len(),
            high
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::SeniorityBand;

    fn cv_with(text: &str) -> ParsedCV {
        ParsedCV {
            source_file: "cv.txt".into(),
            raw_text: text.into(),
            contact: Default::default(),
            sections: Default::default(),
            seniority: SeniorityBand::Mid,
            estimated_years_of_experience: 5,
            skills: vec!["react".into()],
            title: None,
        }
    }

    /// Ported from `test/slop.test.ts:1` — a clean, specific CV is rated clean.
    #[test]
    fn a_clean_specific_cv_is_rated_clean() {
        let report = detect_slop(&cv_with("Axel Pierre\nFrontend Developer.\nBuilt a React dashboard that cut load time by 40%.\nShipped the billing service in TypeScript and Node.js."));
        assert_eq!(report.verdict, SlopVerdict::Clean);
        assert!(report.slop_score < 0.25, "expected <0.25, got {}", report.slop_score);
    }

    /// Ported from `test/slop.test.ts:2` — a buzzword stack is sloppy.
    #[test]
    fn a_buzzword_heavy_text_is_flagged_as_sloppy() {
        let report = detect_slop(&cv_with(
            "I am a results-driven team player and go-getter, passionate about synergy. Proven track record of success with cutting-edge, world-class solutions. Best-in-class fast learner who leverages robust, scalable systems.",
        ));
        assert_eq!(report.verdict, SlopVerdict::Sloppy);
        assert!(report.findings.len() >= 4, "findings: {}", report.findings.len());
        let terms: Vec<String> = report.findings.iter().map(|f| f.term.to_lowercase()).collect();
        assert!(terms.contains(&"results-driven".to_string()));
        assert!(terms.contains(&"synergy".to_string()));
    }

    /// Ported from `test/slop.test.ts:3` — French AI tells are caught.
    #[test]
    fn french_ai_tells_are_caught() {
        let report = detect_slop(&cv_with("Développeur passionné par le code, orienté résultats, avec un fort esprit d'équipe."));
        assert!(report.findings.len() >= 2, "findings: {}", report.findings.len());
        let terms: Vec<String> = report.findings.iter().map(|f| f.term.to_lowercase()).collect();
        assert!(terms.iter().any(|t| t.contains("passionné")), "{:?}", terms);
    }

    /// Ported from `test/slop.test.ts:4` — every finding carries an actionable suggestion.
    #[test]
    fn each_findings_carries_an_actionable_suggestion() {
        let report = detect_slop(&cv_with("results-driven team player leveraging synergy"));
        for f in &report.findings {
            assert!(f.suggestion.chars().count() > 5, "suggestion should not be empty: {:?}", f);
        }
    }

    /// The em-dash tic is a formatting marker, counted not weighted as a word.
    #[test]
    fn an_em_dash_stack_is_flagged_as_formatting() {
        let report = detect_slop(&cv_with("Construit — livré — testé — déployé — mesuré — documenté"));
        assert!(report.findings.iter().any(|f| f.category == SlopCategory::Formatting), "{:?}", report.findings);
    }
}
