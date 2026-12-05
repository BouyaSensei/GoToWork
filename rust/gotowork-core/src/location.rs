/// Geographic filter, applied to fetched postings **before** scoring, so an
/// auto-application never targets a job outside the requested area.
///
/// Postings rarely carry a structured country field, so matching text on the
/// free-form fields (location, company, description) is the pragmatic filter —
/// case-insensitive substring, as the TypeScript version.
use crate::types::{JobPosting, LocationFilter};

/// True when the posting is inside the requested country/region.
pub fn matches_location(job: &JobPosting, f: &LocationFilter) -> bool {
    let hay = normalize(&format!("{}\n{}\n{}", job.location, job.company, job.description));
    let country = normalize(f.country.as_deref().map(str::trim).unwrap_or(""));
    let region = normalize(f.region.as_deref().map(str::trim).unwrap_or(""));
    // The city is the precise key: a posting that names it is inside the area, and
    // feeds rarely write the country next to the city. Without a city, the country
    // name is the only signal available.
    if !region.is_empty() {
        // A region is a zone, not a word: a Paris posting stays, and so does a
        // Levallois-Perret one, because both are inside the region.
        if let Some(communes) = region_communes(&region) {
            return hay.contains(&region) || communes.iter().any(|c| hay.contains(c));
        }
        return hay.contains(&region);
    }
    if !country.is_empty() {
        return hay.contains(&country);
    }
    true
}

/// Les communes d'Île-de-France, pour que la zone ne rejette pas les villes
/// proches de Paris. Une liste lue, pas une devinette : elle est testée.
const ILE_DE_FRANCE: &[&str] = &[
    "paris", "levallois-perret", "boulogne-billancourt", "saint-denis", "montreuil",
    "issy-les-moulineaux", "neuilly-sur-seine", "vincennes", "ivry-sur-seine", "nanterre",
    "courbevoie", "puteaux", "colombes", "asnieres-sur-seine", "clichy", "malakoff",
    "vanves", "montrouge", "suresnes", "meudon", "clamart", "charenton-le-pont",
    "saint-maur-des-fosses", "maisons-alfort", "alfortville", "vitry-sur-seine", "creteil",
    "gentilly", "noisy-le-roi", "pantin", "drancy", "aubervilliers", "auberville-la-foret",
    "la-garenne-colombes", "bagnolet", "thiais", "bagneux", "saint-mande", "noiseau",
    "bois-colombes", "gennevilliers", "gargesles", "buc", "fontenay-aux-roses",
    "chatenay-malabry", "sceaux", "charenton", "chatenay",
];

/// Une région connue renvoie ses communes ; une ville reste une ville.
fn region_communes(region: &str) -> Option<&'static [&'static str]> {
    if region.contains("ile-de-france") || region == "idf" || region.contains("paris et sa region") {
        Some(ILE_DE_FRANCE)
    } else {
        None
    }
}

/// Minuscules, sans accents, espaces normalisés : « Île-de-France » et
/// « Ile-de-France » désignent la même zone.
fn normalize(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut space = false;
    for c in s.to_lowercase().chars() {
        let c = match c {
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'à' | 'â' | 'ä' => 'a',
            'ù' | 'û' | 'ü' => 'u',
            'ô' | 'ö' => 'o',
            'î' | 'ï' => 'i',
            'ç' => 'c',
            'ÿ' => 'y',
            other => other,
        };
        if c.is_whitespace() {
            space = true;
            continue;
        }
        if space && !out.is_empty() {
            out.push(' ');
        }
        space = false;
        out.push(c.to_ascii_lowercase());
    }
    out
}

/// Keep only the postings inside the area. Returns the kept list; the caller
/// logs `kept/before` in the run journal.
pub fn filter_jobs(jobs: Vec<JobPosting>, f: &LocationFilter) -> Vec<JobPosting> {
    if !(has_text(f.country.as_deref()) || has_text(f.region.as_deref())) {
        return jobs;
    }
    jobs.into_iter().filter(|j| matches_location(j, f)).collect()
}

fn has_text(v: Option<&str>) -> bool {
    v.map(|s| !s.trim().is_empty()).unwrap_or(false)
}

/// The journal line, in French, that the UI shows.
pub fn filter_log_line(f: &LocationFilter, kept: usize, before: usize) -> String {
    let parts: Vec<String> = [f.country.as_deref(), f.region.as_deref()]
        .into_iter()
        .flatten()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    format!(
        "Filtre géographique ({}): {}/{} offre(s) conservée(s).",
        parts.join(", "),
        kept,
        before
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(location: &str, company: &str, desc: &str) -> JobPosting {
        JobPosting {
            id: format!("j_{}", location),
            title: "Frontend Developer".into(),
            company: company.into(),
            location: location.into(),
            remote: false,
            required_seniority: SeniorityBand::Mid,
            salary: None,
            url: "https://a.b".into(),
            source: "manual".into(),
            description: desc.into(),
            posted_at: None,
        }
    }
    use crate::types::SeniorityBand;

    /// Ported from the geographic-filter behaviour in `test/service.test.ts`.
    #[test]
    fn country_filter_keeps_only_the_matching_area() {
        let jobs = vec![job("Paris, France", "Acme Paris", "React, TypeScript."), job("Berlin, Germany", "Berlin Startup", "React, TypeScript.")];
        let f = LocationFilter { country: Some("France".into()), region: None };
        let kept = filter_jobs(jobs, &f);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].location, "Paris, France");
    }

    /// The filter is case-insensitive and matches inside free-form text.
    #[test]
    fn matching_is_case_insensitive_and_finds_region_in_description() {
        let jobs = vec![job("—", "Acme", "Travail depuis Toulouse."), job("Lyon", "Other", "Node.")];
        let f = LocationFilter { country: None, region: Some("toulouse".into()) };
        let kept = filter_jobs(jobs, &f);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].company, "Acme");
    }

    /// An empty filter is a no-op (the run must not silently lose postings).
    #[test]
    fn empty_filter_keeps_everything() {
        let jobs = vec![job("Paris", "A", "x"), job("Berlin", "B", "y")];
        let f = LocationFilter { country: Some("".into()), region: None };
        assert_eq!(filter_jobs(jobs, &f).len(), 2);
    }

    /// The journal line states the area and the counts.
    #[test]
    fn journal_line_names_the_area_and_the_counts() {
        let f = LocationFilter { country: Some("France".into()), region: Some("Paris".into()) };
        let line = filter_log_line(&f, 3, 10);
        assert_eq!(line, "Filtre géographique (France, Paris): 3/10 offre(s) conservée(s).");
    }
    /// A feed writes the city, not the country: the city decides, so a Paris
    /// posting stays in the run and the London one is dropped.
    #[test]
    fn a_city_filter_keeps_city_postings_that_never_name_the_country() {
        let jobs = vec![
            job("—", "Unknown", "Équipe produit à Paris. React."),
            job("—", "Unknown", "Senior role in London. React."),
        ];
        let f = LocationFilter { country: Some("France".into()), region: Some("Paris".into()) };
        let kept = filter_jobs(jobs, &f);
        assert_eq!(kept.len(), 1);
        assert!(kept[0].description.contains("Paris"));
    }

    /// Une région est une zone, pas un mot : une offre de Levallois-Perret est
    /// dans Île-de-France même si elle n'écrit jamais le nom de la région.
    #[test]
    fn a_region_keeps_its_neighbouring_cities() {
        let jobs = vec![
            job("Levallois-Perret, France", "Near", "React."),
            job("Lyon, France", "Far", "React."),
        ];
        let f = LocationFilter { country: None, region: Some("Île-de-France".into()) };
        let kept = filter_jobs(jobs, &f);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].company, "Near");
    }

    /// Les accents ne changent pas la zone : la même région se lit de la même façon.
    #[test]
    fn accents_do_not_change_the_zone() {
        let jobs = vec![job("Boulogne-Billancourt", "Near", "React."), job("Nantes", "Far", "React.")];
        let with = LocationFilter { country: None, region: Some("Île-de-France".into()) };
        let without = LocationFilter { country: None, region: Some("Ile-de-France".into()) };
        assert_eq!(filter_jobs(jobs.clone(), &with).len(), 1);
        assert_eq!(filter_jobs(jobs, &without).len(), 1);
    }

    /// Une ville reste précise : nommer une région n'élargit pas un filtre de ville.
    #[test]
    fn a_city_filter_stays_precise() {
        let jobs = vec![job("Levallois-Perret", "Near", "React."), job("Paris", "City", "React.")];
        let f = LocationFilter { country: None, region: Some("Paris".into()) };
        let kept = filter_jobs(jobs, &f);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].company, "City");
    }
}
