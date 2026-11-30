/// Geographic filter, applied to fetched postings **before** scoring, so an
/// auto-application never targets a job outside the requested area.
///
/// Postings rarely carry a structured country field, so matching text on the
/// free-form fields (location, company, description) is the pragmatic filter —
/// case-insensitive substring, as the TypeScript version.
use crate::types::{JobPosting, LocationFilter};

/// True when the posting is inside the requested country/region.
pub fn matches_location(job: &JobPosting, f: &LocationFilter) -> bool {
    let hay = format!("{}\n{}\n{}", job.location, job.company, job.description).to_lowercase();
    let country = f.country.as_deref().map(str::trim).unwrap_or("").to_lowercase();
    let region = f.region.as_deref().map(str::trim).unwrap_or("").to_lowercase();
    // The city is the precise key: a posting that names it is inside the area, and
    // feeds rarely write the country next to the city. Without a city, the country
    // name is the only signal available.
    if !region.is_empty() { return hay.contains(&region); }
    if !country.is_empty() { return hay.contains(&country); }
    true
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
}
