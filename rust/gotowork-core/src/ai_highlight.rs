/// AI highlight — the detailed read of the CV, anchored in the text.
///
/// The model returns issues, each anchored by a verbatim substring (`match`)
/// plus a severity:
///   - `critical`    → blocks or degrades the recruitment,
///   - `improvement` → an optional axis of improvement.
///
/// Every anchor is resolved to exact offsets in `raw_text`, counted in UTF-16
/// code units — the same unit JavaScript slices with, so the renderer can keep
/// slicing by offset. Resolution order: verbatim, then whitespace-normalized
/// (local models routinely rewrite line breaks). Anchors that cannot be
/// resolved are dropped: a hallucinated highlight never renders.
use serde_json::Value;

use crate::json_repair::extract_json;
use crate::provider::{LocalAiProvider, ProviderError, Log};
use crate::types::{CvHighlight, CvSeverity, ParsedCV};

const MAX_HIGHLIGHTS: usize = 15;
const MAX_MATCH_LEN: usize = 300;
const MAX_NOTE_LEN: usize = 200;

/// Build the prompt for the highlight pass.
pub fn build_cv_highlight_prompt(cv: &ParsedCV) -> String {
    [
        "Tu es un recruteur expérimenté. Relis le CV ci-dessous et signale les passages à corriger ou améliorer, en répondant UNIQUEMENT avec un objet JSON valide de cette forme exacte, sans aucun texte avant ou après, sans balises markdown :",
        r#"{"highlights": [{"match": "<passage exact du CV>", "severity": "critical" ou "improvement", "note": "<explication courte>"}]}"#,
        "Règles :",
        "- `match` : citez un fragment court et distinctif du passage à signaler (5 à 15 mots), tel qu'il est écrit dans le CV — sans reformuler, sans ellipse « … ».",
        "- Choisis 3 à 8 passages distincts, chacun court (une phrase ou moins).",
        "- severity \"critical\" : un problème qui bloque ou dégrade sérieusement le recrutement (coordonnées manquantes ou illisibles, fautes d'orthographe, dates incohérentes, allégations vagues sans chiffre, section vide ou cassée).",
        "- severity \"improvement\" : un axe d'amélioration facultatif (formulation perfectible, ordre des sections, mot-clé manquant, mise en avant insuffisante).",
        "- `note` : une explication courte et actionnable, en français, moins de 160 caractères.",
        "- Ne jamais inventer de passage qui n'existe pas dans le CV.",
        "- N'utilise JAMAIS de guillemets doubles à l'intérieur des valeurs (utilise « » si besoin) — c'est la première cause de JSON invalide.",
        "- Échappe correctement les guillemets doubles à l'intérieur des chaînes JSON.",
        "",
        &format!("Poste détecté : {}", cv.title.as_deref().unwrap_or("inconnu")),
        "---",
        &cv.raw_text,
    ]
    .join("\n")
}

/// Parse and validate the answer. Each anchor is resolved to offsets in
/// `cv_text`; unresolvable anchors are dropped (the hallucination guard).
pub fn parse_cv_highlights(raw: &str, cv_text: &str) -> Result<Vec<CvHighlight>, ProviderError> {
    let obj = match extract_json(raw) {
        Some(v) if v.is_object() => v,
        _ => {
            let snippet: String = raw.trim().chars().take(120).collect();
            return Err(ProviderError {
                message: format!("Réponse IA illisible (JSON attendu) — début de la réponse : « {snippet} »"),
                provider_id: String::new(),
            });
        }
    };
    let list: Vec<Value> = obj
        .get("highlights")
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    let units = utf16_units(cv_text);
    let index = build_normalized_index(cv_text);
    let mut out: Vec<CvHighlight> = Vec::new();
    for item in list {
        if !item.is_object() {
            continue;
        }
        let match_text = item
            .get("match")
            .and_then(|v| v.as_str())
            .map(|m| {
                let t = m.trim();
                t.chars().take(MAX_MATCH_LEN).collect::<String>()
            })
            .unwrap_or_default();
        if match_text.is_empty() {
            continue;
        }
        // The anchor must exist in the CV.
        let Some((start, end)) = resolve_anchor(&units, &index, &match_text) else {
            continue;
        };
        out.push(CvHighlight {
            start,
            end,
            severity: normalize_severity(item.get("severity")),
            note: item
                .get("note")
                .and_then(|v| v.as_str())
                .map(|n| {
                    let t = n.trim();
                    t.chars().take(MAX_NOTE_LEN).collect::<String>()
                })
                .unwrap_or_default(),
        });
        if out.len() >= MAX_HIGHLIGHTS {
            break;
        }
    }
    Ok(out)
}

/// Run the highlight pass against a provider.
pub async fn highlight_cv_with_ai(
    provider: &LocalAiProvider,
    cv: &ParsedCV,
    log: &dyn Log,
) -> Result<Vec<CvHighlight>, ProviderError> {
    let messages = [crate::provider::user(&build_cv_highlight_prompt(cv))];
    let raw = provider.complete(&messages, Some(0.3), Some(2048), log).await?;
    parse_cv_highlights(&raw, &cv.raw_text)
}

/// Whitespace runs collapsed to a single space, plus a map from each normalized
/// position back to its original UTF-16 index — lets near-verbatim anchors resolve.
fn build_normalized_index(text: &str) -> (Vec<u16>, Vec<usize>) {
    let mut norm: Vec<u16> = Vec::new();
    let mut map: Vec<usize> = Vec::new();
    let units = utf16_units(text);
    for (i, unit) in units.iter().enumerate() {
        let ch = char_of(*unit);
        if ch.is_whitespace() {
            // One space per whitespace run, mapped to the run's first char.
            let last_space = norm.last().map(|u| char_of(*u).is_whitespace()).unwrap_or(false);
            if !norm.is_empty() && !last_space {
                norm.push(32u16);
                map.push(i);
            }
        } else {
            norm.push(*unit);
            map.push(i);
        }
    }
    (norm, map)
}

/// Resolve a model anchor to `[start, end)` in the original text, in UTF-16 units.
fn resolve_anchor(units: &[u16], index: &(Vec<u16>, Vec<usize>), match_text: &str) -> Option<(usize, usize)> {
    let needle = utf16_units(match_text);
    if let Some(start) = find_sub(units, &needle) {
        return Some((start, start + needle.len()));
    }
    // The model rewrote whitespace: retry on the collapsed form.
    let collapsed: Vec<u16> = utf16_units(&collapse_whitespace(match_text));
    if collapsed.is_empty() {
        return None;
    }
    let at = find_sub(&index.0, &collapsed)?;
    let last_norm = at + collapsed.len() - 1;
    Some((index.1[at], index.1[last_norm] + 1))
}

fn find_sub(hay: &[u16], needle: &[u16]) -> Option<usize> {
    if needle.is_empty() || needle.len() > hay.len() {
        return None;
    }
    hay.windows(needle.len()).position(|w| w == needle)
}

fn collapse_whitespace(s: &str) -> String {
    let mut out = String::new();
    let mut prev_space = false;
    for c in s.chars() {
        if c.is_whitespace() {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(c);
            prev_space = false;
        }
    }
    out.trim().to_string()
}

fn utf16_units(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn char_of(unit: u16) -> char {
    char::from_u32(unit as u32).unwrap_or('\u{fffd}')
}

/// Tolerate the variants small models emit; anything unknown is a soft issue.
fn normalize_severity(value: Option<&Value>) -> CvSeverity {
    let s = value.and_then(|v| v.as_str()).map(|s| s.trim().to_lowercase()).unwrap_or_default();
    match s.as_str() {
        "critical" | "critique" | "bloquant" | "grave" => CvSeverity::Critical,
        _ => CvSeverity::Improvement,
    }
}

#[allow(unused_imports)]

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::SeniorityBand;

    const CV_TEXT: &str = "Axel Pierre\nDéveloppeur Frontend\nTel : 06 12 34\nExpérience: développeur web depuis 2019, très bon en tout.\nCompétences: React, TypeScript";

    /// JS `.slice(start,end)` on UTF-16 units, to check the offsets exactly as
    /// the renderer would.
    fn slice_units(text: &str, start: usize, end: usize) -> String {
        let units: Vec<u16> = text.encode_utf16().collect();
        String::from_utf16(&units[start..end]).unwrap()
    }

    /// Ported from `test/aiHighlight.test.ts` #1 — the prompt asks for short
    /// distinctive fragments and bans inner double quotes.
    #[test]
    fn the_prompt_embeds_the_cv_and_demands_distinctive_fragments() {
        let cv = ParsedCV {
            source_file: "cv.txt".into(),
            raw_text: CV_TEXT.into(),
            contact: Default::default(),
            sections: Default::default(),
            seniority: SeniorityBand::Mid,
            estimated_years_of_experience: 5,
            skills: vec![],
            title: Some("Développeur Frontend".into()),
        };
        let prompt = build_cv_highlight_prompt(&cv);
        assert!(prompt.contains("Axel Pierre"));
        assert!(prompt.contains("\"highlights\""));
        assert!(prompt.contains("fragment court et distinctif"));
        assert!(prompt.contains("critical"));
        assert!(prompt.contains("N'utilise JAMAIS de guillemets doubles"));
    }

    /// Ported from `test/aiHighlight.test.ts` #2 — clean JSON anchored in the CV,
    /// offsets resolve to the exact span.
    #[test]
    fn parses_clean_json_anchored_in_the_cv() {
        let raw = r#"{"highlights":[{"match":"très bon en tout","severity":"critical","note":"Allégation vague sans chiffre"},{"match":"React, TypeScript","severity":"improvement","note":"Ajouter des niveaux"}]}"#;
        let r = parse_cv_highlights(raw, CV_TEXT).unwrap();
        assert_eq!(r.len(), 2);
        // Same index JS would give: position in UTF-16 code units (all BMP here).
        let needle = "très bon en tout";
        let expected = CV_TEXT[..CV_TEXT.find(needle).unwrap()].chars().count();
        assert_eq!((r[0].start, r[0].end), (expected, expected + needle.chars().count()));

        assert_eq!(r[0].severity, CvSeverity::Critical);
        assert_eq!(r[0].note, "Allégation vague sans chiffre");
        assert_eq!(r[1].severity, CvSeverity::Improvement);
        assert_eq!(slice_units(CV_TEXT, r[1].start, r[1].end), "React, TypeScript");
    }

    /// Ported from `test/aiHighlight.test.ts` #3 — an anchor whose whitespace the
    /// model rewrote still resolves to the original span.
    #[test]
    fn resolves_anchors_whose_whitespace_the_model_rewrote() {
        let raw = r#"{"highlights":[{"match":"Développeur Frontend Tel : 06 12 34","severity":"critical","note":"en-tête"}]}"#;
        let r = parse_cv_highlights(raw, CV_TEXT).unwrap();
        assert_eq!(r.len(), 1);
        assert_eq!(slice_units(CV_TEXT, r[0].start, r[0].end), "Développeur Frontend\nTel : 06 12 34");
    }

    /// Ported from `test/aiHighlight.test.ts` #4 — anchors not in the CV are dropped.
    #[test]
    fn drops_matches_not_found_in_the_cv() {
        let raw = r#"{"highlights":[{"match":"très bon en tout","severity":"critical","note":"vague"},{"match":"compétences en Ruby inexistantes","severity":"critical","note":"inventé"}]}"#;
        let r = parse_cv_highlights(raw, CV_TEXT).unwrap();
        assert_eq!(r.len(), 1);
        assert_eq!(slice_units(CV_TEXT, r[0].start, r[0].end), "très bon en tout");
    }

    /// Ported from `test/aiHighlight.test.ts` #5 — severity variants normalized,
    /// unknown becomes a soft issue.
    #[test]
    fn normalizes_severity_variants() {
        let raw = r#"{"highlights":[{"match":"Tel : 06 12 34","severity":"critique","note":"numéro incomplet"},{"match":"React, TypeScript","severity":"quelque chose","note":"?"}]}"#;
        let r = parse_cv_highlights(raw, CV_TEXT).unwrap();
        assert_eq!(r[0].severity, CvSeverity::Critical);
        assert_eq!(r[1].severity, CvSeverity::Improvement);
    }

    /// Ported from `test/aiHighlight.test.ts` #6 — items without a usable match are
    /// dropped and the list is capped.
    #[test]
    fn drops_items_without_a_usable_match_and_caps_the_list() {
        let mut items: Vec<String> = (0..20)
            .map(|i| {
                let m = if i % 2 == 0 { "React" } else { "TypeScript" };
                format!(r#"{{"match":"{m}","severity":"improvement","note":"n{i}"}}"#)
            })
            .collect();
        items.push(r#"{"severity":"critical","note":"sans match"}"#.to_string());
        items.push("null".to_string());
        let raw = format!(r#"{{"highlights":[{}]}}"#, items.join(","));
        let r = parse_cv_highlights(&raw, CV_TEXT).unwrap();
        assert!(r.len() <= MAX_HIGHLIGHTS, "{}", r.len());
    }

    /// Ported from `test/aiHighlight.test.ts` #7 — fenced JSON with a prose prefix.
    #[test]
    fn recovers_fenced_json_with_a_prose_prefix() {
        let raw = "Voici les points :\n```json\n{\"highlights\":[{\"match\":\"très bon en tout\",\"severity\":\"critical\",\"note\":\"vague\"}]}\n```";
        let r = parse_cv_highlights(raw, CV_TEXT).unwrap();
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].severity, CvSeverity::Critical);
    }

    /// Ported from `test/aiHighlight.test.ts` #8 — garbage is refused with a snippet.
    #[test]
    fn throws_on_garbage_with_a_snippet() {
        let err = parse_cv_highlights("aucun json ici du tout", CV_TEXT).unwrap_err();
        assert!(err.message.contains("illisible"), "{}", err.message);
        assert!(err.message.contains("aucun json ici"), "{}", err.message);
    }
}
