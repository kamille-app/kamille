//! What a test found, beside what is stored in the repository.

/// So many lines are enough to see what it is about, and the log stays readable.
const MOST: usize = 60;
/// So far apart the two texts may be until they have a line in common again.
const APART: usize = 400;

/// The lines that differ, for the message of a test that fails. In CI the log is all there is.
pub fn difference(stored: &str, found: &str) -> String {
    let (old, new): (Vec<_>, Vec<_>) = (stored.lines().collect(), found.lines().collect());
    let (mut a, mut b, mut lines) = (0, 0, vec![]);
    while a < old.len() || b < new.len() {
        if a < old.len() && old.get(a) == new.get(b) {
            (a, b) = (a + 1, b + 1);
            continue;
        }
        // The nearest place where both go on with the same line.
        let (gone, more) = (1..=APART)
            .flat_map(|both| (0..=both).map(move |gone| (gone, both - gone)))
            .find(|(gone, more)| {
                let next = old.get(a + gone);
                next.is_some() && next == new.get(b + more)
            })
            .unwrap_or((old.len() - a, new.len() - b));
        lines.push(format!("line {}:", a + 1));
        lines.extend(old[a..a + gone].iter().map(|line| format!("- {line}")));
        lines.extend(new[b..b + more].iter().map(|line| format!("+ {line}")));
        (a, b) = (a + gone, b + more);
    }
    if lines.len() > MOST {
        let more = lines.len() - MOST;
        lines.truncate(MOST);
        lines.push(format!("and {more} more lines"));
    }
    if lines.is_empty() {
        lines.push("Only the ends of the lines differ.".into());
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_difference_shows_its_lines_only() {
        let shown = |stored: &str, found: &str| difference(stored, found);
        assert_eq!(shown("a\nb\nc\n", "a\nx\nc\n"), "line 2:\n- b\n+ x");
        assert_eq!(
            shown("a\nc\n", "a\nb\nc\nd\n"),
            "line 2:\n+ b\nline 3:\n+ d"
        );
        assert_eq!(
            shown("a\nb\nc\nd\n", "b\nd\n"),
            "line 1:\n- a\nline 3:\n- c"
        );
        assert_eq!(shown("", "a"), "line 1:\n+ a");
        assert_eq!(shown("a\n", "a"), "Only the ends of the lines differ.");
    }
    #[test]
    fn a_long_difference_is_cut() {
        let found: String = (0..1000).map(|n| format!("{n}\n")).collect();
        let shown = difference("other\n", &found);
        assert_eq!(shown.lines().count(), MOST + 1);
        assert!(shown.starts_with("line 1:\n- other\n+ 0\n"), "{shown}");
        assert!(shown.ends_with("\nand 942 more lines"), "{shown}");
    }
}
