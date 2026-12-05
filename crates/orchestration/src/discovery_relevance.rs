// Rank metadata only; all input candidates must remain available for review.
use std::{cmp::Reverse, collections::BTreeSet};

fn terms(text: &str) -> BTreeSet<String> {
    text.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|s| (3..=64).contains(&s.len()))
        .map(str::to_ascii_lowercase)
        .filter(|s| {
            !matches!(
                s.as_str(),
                "the"
                    | "and"
                    | "for"
                    | "with"
                    | "into"
                    | "from"
                    | "using"
                    | "create"
                    | "build"
                    | "return"
                    | "convert"
                    | "check"
                    | "compute"
                    | "function"
                    | "library"
                    | "utility"
                    | "python"
                    | "javascript"
                    | "module"
            )
        })
        .collect()
}

/// Exact metadata term overlap is a review-order heuristic, not capability proof.
pub(crate) fn match_score(purpose: &str, candidate: (&str, &str, &str)) -> usize {
    let query = terms(purpose);
    let (repository, entrypoint, description) = candidate;
    let name = repository
        .rsplit('/')
        .next()
        .unwrap_or(repository)
        .trim_end_matches(".git");
    let name_terms = terms(name);
    let entry_terms = terms(entrypoint);
    let desc_terms = terms(description);
    query
        .iter()
        .map(|t| {
            usize::from(name_terms.contains(t)) * 3
                + usize::from(entry_terms.contains(t)) * 3
                + usize::from(desc_terms.contains(t)) * 2
        })
        .sum()
}

pub(crate) fn ranked_indices(purpose: &str, candidates: &[(&str, &str, &str)]) -> Vec<usize> {
    let mut indices: Vec<_> = (0..candidates.len()).collect();
    indices.sort_by_key(|&i| (Reverse(match_score(purpose, candidates[i])), i));
    indices
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn metadata_ranking_preserves_every_alternative_and_prefers_direct_evidence() {
        let candidates = [
            (
                "https://example.test/a/chat",
                "index.js",
                "Chat messaging utility",
            ),
            (
                "https://example.test/b/plant-care",
                "pruning.py",
                "Pruning calendar",
            ),
            (
                "https://example.test/c/soil",
                "soil.py",
                "Soil moisture report",
            ),
            (
                "https://example.test/d/calendar",
                "index.js",
                "Generic calendar",
            ),
            (
                "https://example.test/b/plant-care",
                "schedule.py",
                "Pruning schedule",
            ),
        ];
        let order = ranked_indices("Create a pruning calendar", &candidates);
        assert_eq!(order.len(), candidates.len());
        assert_eq!(
            order
                .iter()
                .copied()
                .collect::<std::collections::BTreeSet<_>>(),
            (0..candidates.len()).collect()
        );
        assert_eq!(order.first(), Some(&1));
        assert!(
            order.iter().position(|i| *i == 4).unwrap()
                < order.iter().position(|i| *i == 0).unwrap()
        );
        assert_eq!(
            ranked_indices("Create a pruning calendar", &candidates),
            order
        );
    }
}

// Static observations never establish runtime compatibility.
pub(crate) fn unary_type_evidence(
    input: &str,
    output: &str,
    observed_in: &str,
    observed_out: &str,
) -> &'static str {
    if (observed_in != "unknown" && observed_in != input)
        || (observed_out != "unknown" && observed_out != output)
    {
        "contradictory_type"
    } else if observed_in == "unknown" || observed_out == "unknown" {
        "unknown_type"
    } else {
        "declared_compatible"
    }
}
#[cfg(test)]
mod callable_type_tests {
    use super::*;
    #[test]
    fn separates_matching_annotations_unknowns_and_contradictions() {
        assert_eq!(
            unary_type_evidence("text", "integer", "text", "integer"),
            "declared_compatible"
        );
        assert_eq!(
            unary_type_evidence("integer", "boolean", "unknown", "boolean"),
            "unknown_type"
        );
        assert_eq!(
            unary_type_evidence("text", "integer", "unknown", "boolean"),
            "contradictory_type"
        );
        assert_eq!(
            unary_type_evidence("integer", "text", "text", "text"),
            "contradictory_type"
        );
    }
}
