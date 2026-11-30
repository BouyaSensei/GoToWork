/// AI review — a recruiter's read of the CV, produced by the local model.
///
/// The deterministic parts live here and are unit-tested: the prompt, the
/// parsing and the validation of the answer. The model call goes through the
/// provider. Any failure surfaces as a typed error so the service can return
/// nothing for this section, instead of showing template text.
///
/// Local models are verbose and get cut off by the token limit. Two things are
/// done about that: the answer is repaired (`extract_json` closes truncated
/// structures), and when the first answer is unusable we show the model its own
/// cut-off output and ask for a shorter one.
use std::sync::Arc;

use serde_json::Value;

use crate::json_repair::extract_json;
use crate::provider::{LocalAiProvider, ProviderError, Log};
use crate::types::{CvAiReport, CvSkillGroup, ParsedCV};

const MAX_ITEMS: usize = 6;
const MAX_ITEM_LEN: usize = 200;
const MAX_VERDICT_LEN: usize = 400;
const MAX_COMMENT_LEN: usize = 300;
const MAX_SKILLS: usize = 8;

/// The prompt for the AI review: the CV, the exact JSON shape, the rules.
pub fn build_cv_ai_prompt(cv: &ParsedCV) -> String {
    let skills = if cv.skills.is_empty() { "aucune détectée".to_string() } else { cv.skills.join(", ") };
    [
        "Tu es un recruteur expérimenté. Analyse le CV ci-dessous et réponds UNIQUEMENT avec un objet JSON valide de cette forme exacte, sans aucun texte avant ou après, sans balises markdown :",
        r#"{"verdict": "<appréciation globale en 1-2 phrases>", "atsScore": <note de lisibilité ATS, nombre entier entre 0 et 100>, "atsComment": "<commentaire sur la lisibilité ATS en 1 phrase>", "role": "<poste visé tel que lu dans le CV>", "seniority": "<junior, mid ou senior, avec nuance courte>", "skillGroups": [{"cat": "<catégorie>", "items": ["<compétences>"]}], "strengths": ["..."], "weaknesses": ["..."], "recommendations": ["..."]}"#,
        "Règles :",
        "- Réponds en français, de façon concrète et factuelle (aucun buzzword, aucune formule creuse).",
        "- atsScore est un nombre entier entre 0 et 100, sans texte autour.",
        &format!("- Regroupe les compétences clés du CV en {} éléments au total, répartis en 2 à 5 catégories qui reflètent ce qu'elles sont (ex. Frontend, Backend, IA, Outils, Soft skills).", MAX_SKILLS + 2),
        "- Si le CV comporte une section centres d'intérêt ou loisirs, ajoute une catégorie « Intérêts » avec ces éléments.",
        &format!("- Chaque liste contient 3 à {} éléments courts (moins de {} caractères chacun).", MAX_ITEMS, MAX_ITEM_LEN),
        "- Ne jamais inventer d'information qui ne figure pas dans le CV.",
        "- Échappe correctement les guillemets doubles à l'intérieur des chaînes JSON.",
        "",
        &format!("Poste détecté : {}", cv.title.as_deref().unwrap_or("inconnu")),
        &format!("Seniorité : {} (~{} ans)", cv.seniority.label_fr(), cv.estimated_years_of_experience),
        &format!("Compétences détectées : {skills}"),
        "---",
        &cv.raw_text,
    ]
    .join("\n")
}

/// Parse and validate the model's raw output. A failure includes a snippet of
/// the raw answer, so the user sees what the model actually said.
pub fn parse_cv_ai_report(raw: &str) -> Result<CvAiReport, ProviderError> {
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
    let verdict = clean_text(obj.get("verdict"), MAX_VERDICT_LEN);
    if verdict.is_empty() {
        return Err(ProviderError {
            message: "Réponse IA incomplète (verdict manquant)".to_string(),
            provider_id: String::new(),
        });
    }
    let mut skill_groups = clean_skill_groups(obj.get("skillGroups"));
    if skill_groups.is_empty() {
        // Older/shorter answers carry a flat skills list — keep it as one group.
        let flat = clean_list(obj.get("skills"), MAX_SKILLS);
        if !flat.is_empty() {
            skill_groups = vec![CvSkillGroup { cat: "Compétences".to_string(), items: flat }];
        }
    }
    // Local models rename the list keys (French variants observed) — tolerate
    // them, or the columns silently come back empty.
    Ok(CvAiReport {
        verdict,
        ats_score: clean_score(obj.get("atsScore")),
        ats_comment: clean_text(obj.get("atsComment"), MAX_COMMENT_LEN),
        role: clean_text(obj.get("role"), 120),
        seniority: clean_text(obj.get("seniority"), 120),
        skill_groups,
        strengths: first_list(&obj, &["strengths", "pointsForts", "points_forts", "forces"]),
        weaknesses: first_list(&obj, &["weaknesses", "aAmeliorer", "a_ameliorer", "ameliorations", "toImprove"]),
        recommendations: first_list(&obj, &["recommendations", "recommandations"]),
    })
}

fn first_list(obj: &Value, keys: &[&str]) -> Vec<String> {
    for k in keys {
        if let Some(v) = obj.get(*k) {
            let list = clean_list(Some(v), MAX_ITEMS);
            if !list.is_empty() {
                return list;
            }
        }
    }
    Vec::new()
}

/// Run the AI review against a provider. When the first answer cannot be parsed,
/// the model is shown its own cut-off output and asked for a shorter one.
pub async fn analyze_cv_with_ai(
    provider: &LocalAiProvider,
    cv: &ParsedCV,
    log: &dyn Log,
) -> Result<CvAiReport, ProviderError> {
    let prompt = build_cv_ai_prompt(cv);
    let messages = [crate::provider::user(&prompt)];
    let first_raw = provider.complete(&messages, Some(0.3), Some(4096), log).await?;
    match parse_cv_ai_report(&first_raw) {
        Ok(report) => Ok(report),
        Err(first_err) => {
            let second_messages = [
                crate::provider::user(&prompt),
                crate::types::ChatMessage { role: crate::types::ChatRole::Assistant, content: first_raw.clone() },
                crate::provider::user(
                    "Ta réponse précédente est coupée au milieu du JSON. Réponds à nouveau avec le JSON COMPLET et beaucoup plus concis : verdict en 1 phrase, atsComment en 1 phrase, 3 éléments max par liste, notes d'une ligne. UNIQUEMENT le JSON, sans texte autour.",
                ),
            ];
            let raw = provider.complete(&second_messages, Some(0.3), Some(4096), log).await?;
            match parse_cv_ai_report(&raw) {
                Ok(report) => Ok(report),
                Err(_) => Err(first_err),
            }
        }
    }
}

fn clean_text(value: Option<&Value>, max_len: usize) -> String {
    match value {
        Some(v) if v.is_string() => {
            let s = v.as_str().unwrap().trim();
            s.chars().take(max_len).collect()
        }
        _ => String::new(),
    }
}

/// Clamp an ATS score to 0–100; anything non-numeric becomes 0.
fn clean_score(value: Option<&Value>) -> u32 {
    let n: f64 = match value {
        Some(v) if v.is_number() => v.as_f64().unwrap_or(f64::NAN),
        Some(v) if v.is_string() => v.as_str().unwrap().parse::<f64>().unwrap_or(f64::NAN),
        _ => f64::NAN,
    };
    if !n.is_finite() {
        return 0;
    }
    n.round().clamp(0.0, 100.0) as u32
}

/// Clean skill groups: tolerate key variants (`cat`/`category`/`name`,
/// `items`/`skills`/`list`), drop empty groups, cap at 6 groups × 8 items.
fn clean_skill_groups(value: Option<&Value>) -> Vec<CvSkillGroup> {
    let mut groups: Vec<CvSkillGroup> = Vec::new();
    let arr = match value {
        Some(v) if v.is_array() => v.as_array().unwrap().clone(),
        _ => return groups,
    };
    for g in arr {
        if !g.is_object() {
            continue;
        }
        let cat = first_text(&g, &["cat", "category", "name"], 60);
        let items = first_list_capped(&g, &["items", "skills", "list"], MAX_SKILLS);
        if !cat.is_empty() && !items.is_empty() {
            groups.push(CvSkillGroup { cat, items });
        }
        if groups.len() >= 6 {
            break;
        }
    }
    groups
}

fn first_text(obj: &Value, keys: &[&str], max_len: usize) -> String {
    for k in keys {
        let t = clean_text(obj.get(*k), max_len);
        if !t.is_empty() {
            return t;
        }
    }
    String::new()
}

fn first_list_capped(obj: &Value, keys: &[&str], max_items: usize) -> Vec<String> {
    for k in keys {
        if let Some(v) = obj.get(*k) {
            let list = clean_list(Some(v), max_items);
            if !list.is_empty() {
                return list;
            }
        }
    }
    Vec::new()
}

fn clean_list(value: Option<&Value>, max_items: usize) -> Vec<String> {
    match value {
        Some(v) if v.is_array() => v
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|x| x.as_str())
            .map(|x| x.trim().chars().take(MAX_ITEM_LEN).collect::<String>())
            .filter(|x| !x.is_empty())
            .take(max_items)
            .collect(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::{StubFetch, VecLog, cfg};
    use crate::types::ProviderKind;
    use serde_json::Value;

    fn cv_with(text: &str) -> ParsedCV {
        ParsedCV {
            source_file: "cv.txt".into(),
            raw_text: text.into(),
            contact: Default::default(),
            sections: Default::default(),
            seniority: crate::types::SeniorityBand::Mid,
            estimated_years_of_experience: 5,
            skills: vec!["react".into(), "typescript".into()],
            title: Some("Développeur Frontend".into()),
        }
    }

    /// Ported from `test/aiReview.test.ts` #1 — the prompt embeds the CV and demands strict JSON.
    #[test]
    fn the_prompt_embeds_the_cv_and_demands_strict_json() {
        let prompt = build_cv_ai_prompt(&cv_with("Axel Pierre\nFrontend Developer."));
        assert!(prompt.contains("Axel Pierre"));
        assert!(prompt.contains("Développeur Frontend"));
        assert!(prompt.contains("\"verdict\""));
        assert!(prompt.contains("JSON"));
    }

    /// Ported from `test/aiReview.test.ts` #2 — clean JSON parses.
    #[test]
    fn parses_clean_json() {
        let r = parse_cv_ai_report(r#"{"verdict":"CV solide.","strengths":["a"],"weaknesses":["b"],"recommendations":["c"]}"#).unwrap();
        assert_eq!(r.verdict, "CV solide.");
        assert_eq!(r.strengths, vec!["a"]);
        assert_eq!(r.recommendations, vec!["c"]);
    }

    /// Ported from `test/aiReview.test.ts` #3 — fenced + prose output is recovered.
    #[test]
    fn recovers_json_from_fenced_and_prose_output() {
        let raw = "Voici l'analyse :\n```json\n{\"verdict\":\"OK\",\"strengths\":[\"x\"],\"weaknesses\":[],\"recommendations\":[]}\n```\nBonne chance !";
        let r = parse_cv_ai_report(raw).unwrap();
        assert_eq!(r.verdict, "OK");
        assert_eq!(r.strengths, vec!["x"]);
    }

    /// Ported from `test/aiReview.test.ts` #4 — garbage is refused.
    #[test]
    fn throws_on_garbage() {
        assert!(parse_cv_ai_report("aucun json ici").is_err());
    }

    /// Ported from `test/aiReview.test.ts` #5 — a missing verdict is refused.
    #[test]
    fn throws_when_the_verdict_is_missing() {
        assert!(parse_cv_ai_report(r#"{"strengths":["a"]}"#).is_err());
    }

    /// Ported from `test/aiReview.test.ts` #6 — non-string items are dropped, lists capped.
    #[test]
    fn drops_non_string_items_and_caps_list_length() {
        let items: Vec<String> = (0..10).map(|i| format!("\"item {i}\"")).collect();
        let json = format!(
            r#"{{"verdict":"OK","strengths":[{},42,null],"weaknesses":[],"recommendations":[]}}"#,
            items.join(",")
        );
        let r = parse_cv_ai_report(&json).unwrap();
        assert_eq!(r.strengths.len(), MAX_ITEMS);
    }

    /// Ported from `test/aiReview.test.ts` #7 — unescaped inner quotes are repaired.
    #[test]
    fn repairs_unescaped_inner_quotes() {
        let r = parse_cv_ai_report(r#"{"verdict": "Un CV avec une "bonne" structure", "strengths": ["a"], "weaknesses": [], "recommendations": []}"#).unwrap();
        assert_eq!(r.verdict, "Un CV avec une \"bonne\" structure");
        assert_eq!(r.strengths, vec!["a"]);
    }

    /// Ported from `test/aiReview.test.ts` #8 — trailing commas are repaired.
    #[test]
    fn repairs_trailing_commas() {
        let r = parse_cv_ai_report(r#"{"verdict": "OK", "strengths": ["a", "b",], "weaknesses": [], "recommendations": [],}"#).unwrap();
        assert_eq!(r.verdict, "OK");
        assert_eq!(r.strengths, vec!["a", "b"]);
    }

    /// Ported from `test/aiReview.test.ts` #9 — a truncated report is closed.
    #[test]
    fn recovers_a_truncated_report_by_closing_open_structures() {
        let r = parse_cv_ai_report(r#"{"verdict": "CV partiel", "strengths": ["a", "b""#).unwrap();
        assert_eq!(r.verdict, "CV partiel");
        assert_eq!(r.strengths, vec!["a", "b"]);
    }

    /// Ported from `test/aiReview.test.ts` #10 — a dangling partial key is dropped.
    #[test]
    fn drops_a_partial_key_left_dangling_by_truncation() {
        let r = parse_cv_ai_report(r#"{"verdict": "CV partiel", "strengths": ["a"], "weakne"#).unwrap();
        assert_eq!(r.verdict, "CV partiel");
        assert_eq!(r.strengths, vec!["a"]);
    }

    /// Ported from `test/aiReview.test.ts` #11 — the error includes a snippet of the raw output.
    #[test]
    fn the_error_includes_a_snippet_of_the_raw_output() {
        let err = parse_cv_ai_report("totalement illisible sans aucune accolade").unwrap_err();
        assert!(err.message.contains("illisible"), "{}", err.message);
        assert!(err.message.contains("totalement illisible"), "{}", err.message);
    }

    /// Ported from `test/aiReview.test.ts` #12 — the extended sections are read.
    #[test]
    fn reads_the_extended_sections() {
        let raw = r#"{"verdict":"CV solide.","atsScore":72,"atsComment":"Structure lisible, section compétences claire.","role":"Développeur Full Stack","seniority":"mid (4 ans)","skillGroups":[{"cat":"Frontend","items":["React","TypeScript"]},{"cat":"Backend","items":["Node.js"]}],"strengths":["a"],"weaknesses":["b"],"recommendations":["c"]}"#;
        let r = parse_cv_ai_report(raw).unwrap();
        assert_eq!(r.ats_score, 72);
        assert_eq!(r.role, "Développeur Full Stack");
        assert_eq!(r.seniority, "mid (4 ans)");
        assert_eq!(r.skill_groups.len(), 2);
        assert_eq!(r.skill_groups[0].cat, "Frontend");
        assert_eq!(r.skill_groups[0].items, vec!["React", "TypeScript"]);
    }

    /// Ported from `test/aiReview.test.ts` #13 — atsScore is clamped, missing fields are empty.
    #[test]
    fn clamps_ats_score_and_tolerates_missing_fields() {
        let r = parse_cv_ai_report(r#"{"verdict":"OK","atsScore":140,"strengths":["a"],"weaknesses":[],"recommendations":[]}"#).unwrap();
        assert_eq!(r.ats_score, 100);
        assert_eq!(r.role, "");
        assert!(r.skill_groups.is_empty());

        let r2 = parse_cv_ai_report(r#"{"verdict":"OK","atsScore":"non-numérique","strengths":[],"weaknesses":[],"recommendations":[]}"#).unwrap();
        assert_eq!(r2.ats_score, 0);
    }

    /// Ported from `test/aiReview.test.ts` #14 — a flat skills list becomes one group.
    #[test]
    fn falls_back_to_a_flat_skills_list_as_one_group() {
        let r = parse_cv_ai_report(r#"{"verdict":"OK","skills":["React","SQL"],"strengths":[],"weaknesses":[],"recommendations":[]}"#).unwrap();
        assert_eq!(r.skill_groups.len(), 1);
        assert_eq!(r.skill_groups[0].cat, "Compétences");
        assert_eq!(r.skill_groups[0].items, vec!["React", "SQL"]);
    }

    /// Ported from `test/aiReview.test.ts` #15 — key variants are tolerated, empty groups dropped.
    #[test]
    fn tolerates_skill_group_key_variants_and_drops_empty_groups() {
        let r = parse_cv_ai_report(r#"{"verdict":"OK","skillGroups":[{"category":"IA","skills":["LLM locaux"]},{"cat":"Vide","items":[]},"pas un objet"],"strengths":[],"weaknesses":[],"recommendations":[]}"#).unwrap();
        assert_eq!(r.skill_groups.len(), 1);
        assert_eq!(r.skill_groups[0].cat, "IA");
    }

    /// Ported from `test/aiReview.test.ts` #16 — French list key variants are tolerated.
    #[test]
    fn tolerates_french_list_key_variants() {
        let r = parse_cv_ai_report(r#"{"verdict":"OK","pointsForts":["Expérience solide"],"aAmeliorer":["Manque de chiffres"],"recommandations":["Ajouter des métriques"]}"#).unwrap();
        assert_eq!(r.strengths, vec!["Expérience solide"]);
        assert_eq!(r.weaknesses, vec!["Manque de chiffres"]);
        assert_eq!(r.recommendations, vec!["Ajouter des métriques"]);
    }

    /// Ported from `test/aiReview.test.ts` #17 — a truncation inside the first string keeps the partial verdict.
    #[test]
    fn recovers_a_truncation_inside_the_first_string_value() {
        let r = parse_cv_ai_report(r#"{"verdict": "CV bien structuré et détaillé présentant un profil full stack solide avec 4 ans d'expérience, mais la senio"#).unwrap();
        assert!(r.verdict.starts_with("CV bien structuré"), "{}", r.verdict);
    }

    // A provider answering from a script of canned answers, as the TS tests do.
    fn scripted(responses: Vec<String>) -> (LocalAiProvider, std::sync::Arc<StubFetch>) {
        let stub = StubFetch::new(responses.into_iter().map(|b| (200u16, b)).collect());
        let cfg = cfg("t", ProviderKind::Ollama, "T", "http://127.0.0.1:11434/v1", "m");
        (LocalAiProvider::new(cfg, stub.clone()), stub)
    }

    fn canned(content: &str) -> String {
        let escaped = content.replace('\\', "\\\\").replace('"', "\\\"");
        format!(r#"{{"choices":[{{"message":{{"content":"{escaped}"}}}}]}}"#)
    }

    /// Ported from `test/aiReview.test.ts` #18 — the first unusable answer is retried
    /// with the model's own output shown back to it and a conciseness nudge.
    #[tokio::test]
    async fn retries_with_a_conciseness_nudge_when_the_first_answer_is_unusable() {
        let good = r#"{"verdict":"CV concis.","strengths":["a"],"weaknesses":[],"recommendations":[]}"#;
        let (provider, stub) = scripted(vec![canned("totalement illisible sans json"), canned(good)]);
        let r = analyze_cv_with_ai(&provider, &cv_with("Axel"), &VecLog::new()).await.unwrap();
        assert_eq!(r.verdict, "CV concis.");
        assert_eq!(stub.calls(), 2);
        let second: Value = serde_json::from_str(&stub.body_at(1)).unwrap();
        let msgs = second["messages"].as_array().unwrap().clone();
        assert_eq!(msgs.len(), 3);
        assert_eq!(msgs[1]["role"].as_str(), Some("assistant"));
        assert!(msgs[2]["content"].as_str().unwrap().contains("concis"), "{:?}", msgs[2]);
    }

    /// Ported from `test/aiReview.test.ts` #19 — two unusable answers are an error.
    #[tokio::test]
    async fn throws_when_both_attempts_are_unusable() {
        let (provider, _stub) = scripted(vec![canned("rien du tout"), canned("toujours rien")]);
        let err = analyze_cv_with_ai(&provider, &cv_with("Axel"), &VecLog::new()).await.unwrap_err();
        assert!(err.message.contains("illisible"), "{}", err.message);
    }
}
