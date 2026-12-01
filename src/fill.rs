//! References: `{{id}}` and `{{asked}}`, filled with the texts they name.

use std::collections::HashMap;
use std::hash::BuildHasher;

/// The text with each reference it holds to a known name filled. Others stay as they are.
pub fn fill<S: BuildHasher>(text: &str, answers: &HashMap<String, String, S>) -> String {
    let mut filled = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find("{{") {
        filled.push_str(&rest[..open]);
        let after = &rest[open + 2..];
        let known = after.find("}}").and_then(|close| {
            let name = after[..close].trim();
            answers.get(name).map(|answer| (answer, close))
        });
        if let Some((answer, close)) = known {
            filled.push_str(answer);
            rest = &after[close + 2..];
        } else {
            filled.push_str("{{");
            rest = after;
        }
    }
    filled.push_str(rest);
    filled
}

/// Whether the text names `asked`.
pub fn names_asked(text: &str) -> bool {
    let mut rest = text;
    while let Some(open) = rest.find("{{") {
        let after = &rest[open + 2..];
        if after
            .find("}}")
            .is_some_and(|close| after[..close].trim() == "asked")
        {
            return true;
        }
        rest = after;
    }
    false
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::{fill, names_asked};

    #[test]
    fn references_are_filled() {
        let answers = HashMap::from([
            ("asked".to_owned(), "March".to_owned()),
            ("numbers".to_owned(), "sales.csv".to_owned()),
        ]);
        assert_eq!(
            fill("Report {{asked}} from {{ numbers }}.", &answers),
            "Report March from sales.csv."
        );
        assert_eq!(fill("{{later}} and {{", &answers), "{{later}} and {{");
        assert_eq!(fill("{{{{asked}}}}", &answers), "{{March}}");
    }

    #[test]
    fn asked_is_found() {
        assert!(names_asked("Do {{ asked }}."));
        assert!(!names_asked("Do {{task}}."));
    }
}
