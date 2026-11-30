/// French wording of the seniority gate.
///
/// The user asked for one thing the tool must make obvious: *why* an offer is
/// not a candidate. The text is produced in the core, not in the UI, so the
/// results list, the run journal and the chatbot all say the same sentence, and
/// the sentence is covered by tests here.
use crate::types::{SearchMode, SeniorityBand};

/// The sentence for a gap larger than the auto-apply limit.
pub fn explain_gate(cv: SeniorityBand, req: SeniorityBand, gap: i32) -> String {
    format!(
        "L'offre demande un profil {} ; votre CV est {} — écart de {} crans. Aucune candidature automatique.",
        req.label_fr(),
        cv.label_fr(),
        gap
    )
}

/// The sentence for a gap inside the limit, when the mode does not allow applying.
pub fn explain_gap_one(cv: SeniorityBand, req: SeniorityBand, mode: SearchMode) -> String {
    let up = req.rank() > cv.rank();
    let target = if up {
        format!("l'offre est au-dessus ({})", req.label_fr())
    } else {
        format!("l'offre est en dessous ({})", req.label_fr())
    };
    match mode {
        SearchMode::Basic => format!(
            "Écart de 1 cran (votre CV est {}, {}) — le mode Basique ne candidate jamais, l'offre reste une recommandation.",
            cv.label_fr(),
            target
        ),
        SearchMode::Hybrid => format!(
            "Écart de 1 cran (votre CV est {}, {}) — candidature possible uniquement après votre validation.",
            cv.label_fr(),
            target
        ),
        SearchMode::Total => format!(
            "Écart de 1 cran (votre CV est {}, {}) — le mode Total ne candidate qu'à égalité de séniorité, l'offre est présentée sans candidature.",
            cv.label_fr(),
            target
        ),
    }
}

/// The sentence for a direct seniority match, with the mode's outcome.
pub fn explain_direct_match(band: SeniorityBand, mode: SearchMode, eligible: bool) -> String {
    match (mode, eligible) {
        (SearchMode::Basic, _) => format!(
            "Séniorité en alignement direct ({}). Le mode Basique ne candidate pas : l'offre est une recommandation.",
            band.label_fr()
        ),
        (SearchMode::Hybrid, true) => format!(
            "Séniorité en alignement direct ({}) — la candidature vous sera présentée pour validation.",
            band.label_fr()
        ),
        (SearchMode::Total, true) => format!(
            "Séniorité en alignement direct ({}) — candidature automatique.",
            band.label_fr()
        ),
        (_, false) => format!("Séniorité en alignement direct ({}).", band.label_fr()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The wording the results list shows for a junior CV facing a senior offer.
    #[test]
    fn explains_a_two_band_gap_in_french() {
        let s = explain_gate(SeniorityBand::Junior, SeniorityBand::Senior, 2);
        assert_eq!(
            s,
            "L'offre demande un profil senior ; votre CV est junior — écart de 2 crans. Aucune candidature automatique."
        );
    }

    /// A junior CV against a lead offer names the exact gap.
    #[test]
    fn gap_of_three_is_named() {
        let s = explain_gate(SeniorityBand::Junior, SeniorityBand::Lead, 3);
        assert!(s.contains("écart de 3 crans"));
        assert!(s.contains("votre CV est junior"));
    }

    /// A one-band gap is not forbidden, it is gated: the sentence says validation.
    #[test]
    fn gap_one_points_at_the_validation_gate() {
        let s = explain_gap_one(SeniorityBand::Mid, SeniorityBand::Senior, SearchMode::Hybrid);
        assert!(s.to_lowercase().contains("écart de 1 cran"));
        assert!(s.contains("après votre validation"));
    }

    /// In total mode, a one-band gap is presented without applying.
    #[test]
    fn gap_one_in_total_mode_is_a_recommendation() {
        let s = explain_gap_one(SeniorityBand::Mid, SeniorityBand::Senior, SearchMode::Total);
        assert!(s.contains("l'offre est au-dessus (senior)"));
        assert!(s.contains("sans candidature"));
    }

    /// A direct match says what the mode will do with it.
    #[test]
    fn direct_match_names_the_mode_outcome() {
        let s = explain_direct_match(SeniorityBand::Mid, SearchMode::Total, true);
        assert!(s.contains("alignement direct (mid)"));
        assert!(s.contains("candidature automatique"));
    }
}
