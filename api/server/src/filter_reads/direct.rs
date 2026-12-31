//! The public API has to report syntax errors even for filters imported from
//! Todoist. Keep the old adapter's explicit declines out of this path.
use super::*;
use chrono::Datelike;
use regex::Regex;
use std::sync::LazyLock;

pub(super) type Groups = Vec<(String, Predicate)>;

// The same numbers as in web/src/lib/tasks/filter-query.ts.
const LISTS: usize = 32;
const TERMS: usize = 100;

pub(super) fn compile(query: &str, today: NaiveDate, names: &Names) -> Result<Groups, String> {
    if js_trim(query).is_empty() {
        return Err("Write a query, like today | overdue.".into());
    }
    if query.encode_utf16().count() > 1024 {
        return Err("A query can have at most 1024 characters.".into());
    }
    let mut groups = vec![];
    let mut depth = 0usize;
    let mut chars = query.char_indices();
    let mut start = 0;
    let mut terms = 0;
    loop {
        let end = match chars.next() {
            Some((_, '\\')) => {
                chars.next();
                continue;
            }
            Some((_, '(')) => {
                depth += 1;
                continue;
            }
            Some((_, ')')) => {
                depth = depth.saturating_sub(1);
                continue;
            }
            Some((i, ',')) if depth == 0 => i,
            Some(_) => continue,
            None => query.len(),
        };
        let raw = &query[start..end];
        if js_trim(raw).is_empty() {
            return Err("A comma has no list after it.".into());
        }
        if groups.len() == LISTS {
            return Err(format!("A query can have at most {LISTS} lists."));
        }
        let mut title = String::new();
        let mut iter = js_trim(raw).chars();
        while let Some(c) = iter.next() {
            title.push(if c == '\\' {
                iter.next().unwrap_or(c)
            } else {
                c
            });
        }
        let mut parser = Parser {
            tokens: tokenize(raw).into_iter().peekable(),
            today,
            names,
            terms,
        };
        let predicate = parser.list(0)?;
        if let Some(token) = parser.tokens.next() {
            return Err(if token == ")" {
                "There's a closing parenthesis without an opening one.".into()
            } else {
                misplaced(&token)
            });
        }
        terms = parser.terms;
        groups.push((title, predicate));
        if end == query.len() {
            return Ok(groups);
        }
        start = end + 1;
    }
}

fn tokenize(raw: &str) -> Vec<String> {
    let mut tokens = vec![];
    let mut text = String::new();
    let mut chars = raw.chars();
    let flush = |s: &mut String, out: &mut Vec<String>| {
        if !js_trim(s).is_empty() {
            out.push(js_trim(s).to_owned());
        }
        s.clear();
    };
    while let Some(c) = chars.next() {
        if c == '\\' {
            if let Some(next) = chars.next() {
                text.push(next);
            }
        } else if matches!(c, '|' | '&' | '(' | ')') || (c == '!' && js_trim(&text).is_empty()) {
            flush(&mut text, &mut tokens);
            tokens.push(c.to_string());
        } else {
            text.push(c);
        }
    }
    flush(&mut text, &mut tokens);
    tokens
}

fn misplaced(token: &str) -> String {
    format!("\"{token}\" is in the wrong place.")
}

struct Parser<'a> {
    tokens: std::iter::Peekable<std::vec::IntoIter<String>>,
    today: NaiveDate,
    names: &'a Names,
    terms: usize,
}

impl Parser<'_> {
    // Flat AND and OR runs and repeated negations don't consume stack frames.
    fn list(&mut self, depth: usize) -> Result<Predicate, String> {
        if depth > 64 {
            return Err("Too many nested parentheses.".into());
        }
        let mut alternatives = vec![];
        loop {
            let mut all = vec![];
            loop {
                let mut negate = false;
                while self.tokens.next_if_eq("!").is_some() {
                    negate = !negate;
                }
                let token = self
                    .tokens
                    .next()
                    .ok_or("The query ends where a term was expected.")?;
                let p = match token.as_str() {
                    "(" => {
                        let nested = self.list(depth + 1)?;
                        self.tokens
                            .next_if_eq(")")
                            .ok_or("A parenthesis isn't closed.")?;
                        nested
                    }
                    ")" | "&" | "|" => return Err(misplaced(&token)),
                    _ => self.predicate(&token)?,
                };
                all.push((negate, p));
                if self.tokens.next_if_eq("&").is_none() {
                    break;
                }
            }
            alternatives.push(all);
            if self.tokens.next_if_eq("|").is_none() {
                break;
            }
        }
        Ok(Box::new(move |task| {
            alternatives
                .iter()
                .any(|all| all.iter().all(|(negate, p)| p(task) != *negate))
        }))
    }
    fn predicate(&mut self, text: &str) -> Result<Predicate, String> {
        self.terms += 1;
        if self.terms > TERMS {
            return Err(format!("A query can have at most {TERMS} terms."));
        }
        let lower = normal(text);
        if ["assigned to:", "assigned by:", "added by:"]
            .iter()
            .any(|k| lower.starts_with(k))
        {
            let mine = matches!(lower.as_str(), "added by:me" | "added by: me");
            return Ok(Box::new(move |_| mine));
        }
        if lower == "search:" {
            return Err(format!("\"{text}\" needs words to look for."));
        }
        term::<true>(text, self.today, self.names).ok_or_else(|| {
            if let Some((key, val)) = lower.split_once(':')
                && !js_trim(val).is_empty()
                && matches!(
                    key.split(' ').next(),
                    Some("date" | "deadline" | "due" | "created")
                )
            {
                format!("Kamille can't read the date in \"{text}\".")
            } else {
                format!("Kamille doesn't understand \"{text}\" yet.")
            }
        })
    }
}

fn index(words: &[&str], value: &str) -> Option<u32> {
    let prefix = value.get(..3)?;
    words
        .iter()
        .position(|word| *word == prefix)
        .map(|i| i as u32)
}

// Month-first and day-first English dates allow ordinals. Only the month-first
// spelling accepts an escaped comma immediately after the day.
pub(super) fn date(raw: &str, today: NaiveDate) -> Option<NaiveDate> {
    static ISO: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^([0-9]{4})-([0-9]{1,2})-([0-9]{1,2})$").unwrap());
    static US: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^([0-9]{1,2})/([0-9]{1,2})(?:/([0-9]{2,4}))?$").unwrap());
    static MONTH: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^([a-z]+)\.? ([0-9]{1,2})(?:st|nd|rd|th)?,?(?: ([0-9]{4}))?$").unwrap()
    });
    static DAY: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^([0-9]{1,2})(?:st|nd|rd|th)? ([a-z]+)\.?(?: ([0-9]{4}))?$").unwrap()
    });
    let weekday = raw.strip_prefix("next ").unwrap_or(raw);
    if weekday.bytes().all(|c| c.is_ascii_lowercase())
        && let Some(day) = index(&["sun", "mon", "tue", "wed", "thu", "fri", "sat"], weekday)
    {
        let ahead = (day + 7 - today.weekday().num_days_from_sunday()) % 7;
        return today.checked_add_days(Days::new(if ahead == 0 && weekday != raw {
            7
        } else {
            ahead as u64
        }));
    }
    let month = |s: &str| {
        index(
            &[
                "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
            ],
            s,
        )
        .map(|i| i + 1)
    };
    let (m, d, y) = if let Some(c) = ISO.captures(raw) {
        (c[2].parse().ok()?, c[3].parse().ok()?, c.get(1))
    } else if let Some(c) = US.captures(raw) {
        (c[1].parse().ok()?, c[2].parse().ok()?, c.get(3))
    } else if let Some(c) = MONTH.captures(raw) {
        (month(&c[1])?, c[2].parse().ok()?, c.get(3))
    } else {
        let c = DAY.captures(raw)?;
        (month(&c[2])?, c[1].parse().ok()?, c.get(3))
    };
    let valid = |year| NaiveDate::from_ymd_opt(year, m, d).filter(|v| v.year() >= 100);
    if let Some(y) = y {
        let year = y.as_str().parse::<i32>().ok()?;
        return valid(if y.len() == 2 { 2000 + year } else { year });
    }
    let this = valid(today.year());
    if this.is_some_and(|v| v >= today) {
        this
    } else {
        valid(today.year() + 1).or(this)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_use_the_viewers_day() {
        let today = calendar_date("2026-12-29").unwrap();
        for (raw, expected) in [
            ("tue", "2026-12-29"),
            ("next tuesday", "2027-01-05"),
            ("friday", "2027-01-01"),
            ("12/28", "2027-12-28"),
            ("12/29", "2026-12-29"),
            ("1/3/29", "2029-01-03"),
            ("jan. 2nd, 2030", "2030-01-02"),
            ("1st sept. 2026", "2026-09-01"),
            ("2024-2-29", "2024-02-29"),
        ] {
            assert_eq!(date(raw, today), calendar_date(expected), "{raw}");
        }
        for bad in [
            "2026-2-29",
            "13/1",
            "2/31",
            "jan 32",
            "0099-01-01",
            "sun2",
            "фев",
        ] {
            assert!(date(bad, today).is_none(), "{bad}");
        }
    }

    #[test]
    fn imported_queries_have_titles_and_actionable_errors() {
        let names = Names::default();
        let parse = |q: &str| compile(q, calendar_date("2026-01-01").unwrap(), &names);
        let groups=parse(r"#Rock \& Roll, (assigned to: me | added by:me) & !shared, deadline: Jan 2nd\, 2028, search: hi!").unwrap();
        assert_eq!(groups[0].0, "#Rock & Roll");
        assert_eq!(groups[2].0, "deadline: Jan 2nd, 2028");
        for (q, detail) in [
            ("all,", "comma"),
            ("p1 |", "expected"),
            ("workspace: Acme", "workspace: Acme"),
            ("due: someday", "date"),
            ("(today", "closed"),
            ("today)", "closing"),
            ("p1(p2)", "wrong place"),
            ("search:", "words"),
        ] {
            assert!(parse(q).err().unwrap().contains(detail), "{q}");
        }
        assert!(parse(&format!("{}all{}", "(".repeat(80), ")".repeat(80))).is_err());
        assert!(parse(&"!".repeat(1025)).is_err());
    }
    #[test]
    fn queries_take_at_most_32_lists_and_100_terms() {
        let error = |q: &str| crate::filter_reads::validate(q).err().unwrap_or_default();
        let lists = |n: usize| vec!["p4"; n].join(",");
        let terms = |n: usize| vec!["p4"; n].join("|");
        assert_eq!(error(&lists(32)), "");
        assert_eq!(error(&lists(33)), "A query can have at most 32 lists.");
        // Neither an escaped comma nor one in parentheses starts a list.
        assert_eq!(error(&format!("{}, @a\\,b", lists(31))), "");
        assert!(!error(&format!("{}, (p4, p4)", lists(31))).contains("32"));
        assert_eq!(error(&terms(100)), "");
        assert_eq!(error(&terms(101)), "A query can have at most 100 terms.");
        assert_eq!(
            error(&format!("{}, {}", terms(50), terms(51))),
            "A query can have at most 100 terms."
        );
    }
}
