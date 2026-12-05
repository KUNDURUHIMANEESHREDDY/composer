//! Bounded, requirement-grounded search recovery. No repository or oracle inputs.
use std::collections::BTreeSet;

const MAX_QUERIES: usize = 8;

fn key(query: &str) -> String {
    query
        .split(|c: char| c.is_ascii_whitespace() || c == '-' || c == '_')
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase)
        .collect::<Vec<_>>()
        .join(" ")
}

pub(crate) fn recovery_queries(purpose: &str, queries: Vec<String>) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut result = Vec::new();
    let mut append = |query: String| {
        let normalized = key(&query);
        if (2..=64).contains(&query.len())
            && query
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b' ' | b'-' | b'_'))
            && !normalized.is_empty()
            && result.len() < MAX_QUERIES
            && seen.insert(normalized)
        {
            result.push(query);
        }
    };
    let words: Vec<_> = purpose
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|s| (2..=32).contains(&s.len()))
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
                    | "to"
                    | "of"
                    | "an"
                    | "is"
                    | "in"
                    | "on"
                    | "by"
            )
        })
        .take(16)
        .collect();
    // Keep the highest-priority model hints and reserve three grounded slots.
    for query in queries.iter().take(5) {
        append(query.clone());
    }
    if words.len() >= 2 {
        append(format!("{} {}", words[0], words[1]));
        append(words[words.len() - 2..].join(" "));
        if words.len() >= 3 {
            append(format!("{} {}", words[0], words[words.len() - 2]));
        }
    }
    // Fill any unused budget with remaining model hints, then literal terms.
    for query in queries.into_iter().skip(5) {
        append(query);
    }
    for word in words.into_iter().rev() {
        append(word);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_grounded_multiword_recovery_under_full_model_budget() {
        let inputs = (0..7).map(|n| format!("generic{n}")).collect();
        let result = recovery_queries("Decode named character references", inputs);
        assert!(result.len() <= 8);
        assert!(
            result.iter().any(|q| q == "character references"),
            "{:?}",
            result
        );
        assert!(result.iter().any(|q| q == "decode named"), "{:?}", result);
    }
    #[test]
    fn keeps_model_names_and_deduplicates_recovery_queries() {
        let result = recovery_queries(
            "Measure soil moisture",
            vec!["soil-moisture".into(), "SOIL MOISTURE".into()],
        );
        assert_eq!(result[0], "soil-moisture");
        assert_eq!(
            result
                .iter()
                .filter(|q| q.replace('-', " ").eq_ignore_ascii_case("soil moisture"))
                .count(),
            1
        );
    }
}
