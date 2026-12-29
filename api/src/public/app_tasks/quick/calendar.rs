use chrono::{Datelike, Days, Months, NaiveDate as Day};
use regex::Regex;
use std::sync::LazyLock;

pub(super) fn weekday(word: &str) -> Option<u32> {
    Some(match word {
        "mon" | "monday" => 0,
        "tue" | "tues" | "tuesday" => 1,
        "wed" | "wednesday" => 2,
        "thu" | "thur" | "thurs" | "thursday" => 3,
        "fri" | "friday" => 4,
        "sat" | "saturday" => 5,
        "sun" | "sunday" => 6,
        _ => return None,
    })
}
pub(super) fn month(word: &str) -> Option<u32> {
    Some(match word {
        "jan" | "january" => 1,
        "feb" | "february" => 2,
        "mar" | "march" => 3,
        "apr" | "april" => 4,
        "may" => 5,
        "jun" | "june" => 6,
        "jul" | "july" => 7,
        "aug" | "august" => 8,
        "sep" | "sept" | "september" => 9,
        "oct" | "october" => 10,
        "nov" | "november" => 11,
        "dec" | "december" => 12,
        _ => return None,
    })
}
pub(super) fn ordinal(s: &str) -> Option<u32> {
    let n = ["st", "nd", "rd", "th"]
        .iter()
        .find_map(|e| s.strip_suffix(e))
        .unwrap_or(s);
    (n.len() <= 2 && n.bytes().all(|b| b.is_ascii_digit())).then(|| n.parse().ok())?
}
pub(super) fn spec(s: &str) -> Option<(Option<i32>, u32, u32)> {
    let s = s.strip_prefix("on ").unwrap_or(s);
    if let Ok(day) = s.parse::<Day>()
        && day.to_string() == s
    {
        return Some((Some(day.year()), day.month(), day.day()));
    }
    let (mut y, mut m, mut d) = (None, None, None);
    for part in s.split([' ', ',']).filter(|s| !s.is_empty()) {
        if m.is_none()
            && let Some(n) = month(part)
        {
            m = Some(n);
        } else if y.is_none() && part.len() == 4 && part.bytes().all(|b| b.is_ascii_digit()) {
            y = Some(part.parse().ok()?);
        } else if d.is_none() {
            d = Some(ordinal(part)?);
        } else {
            return None;
        }
    }
    Day::from_ymd_opt(y.unwrap_or(2000), m?, d?)?;
    Some((y, m?, d?))
}

fn date(phrase: &str, today: Day) -> Option<Day> {
    static REL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^in ([0-9]{1,3}) ?(days?|d|weeks?|wks?|w|months?|mos?)$").unwrap()
    });
    static US: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^([0-9]{1,2})/([0-9]{1,2})(?:/([0-9]{2}|[0-9]{4}))?$").unwrap()
    });
    let raw = ["by ", "due ", "on "]
        .iter()
        .find_map(|p| phrase.strip_prefix(p))
        .unwrap_or(phrase);
    if matches!(
        raw,
        "tod" | "tom" | "sun" | "sat" | "wed" | "mar" | "may" | "weekend"
    ) {
        return None;
    }
    let text = raw
        .replace([',', '.'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let day = today.weekday().num_days_from_monday();
    let next = |n: u32| today.checked_add_days(Days::new(n.into()));
    match text.as_str() {
        "today" | "tod" | "on today" => return Some(today),
        "tomorrow" | "tom" | "tmr" | "on tomorrow" => return next(1),
        "next week" => return next(7 - day),
        "weekend" | "this weekend" => return next(1 + (11 - day) % 7),
        "next weekend" => return next(1 + (11 - day) % 7 + if day == 5 { 0 } else { 7 }),
        "next month" => return today.checked_add_months(Months::new(1)),
        _ => {}
    }
    if let Some(c) = REL.captures(&text) {
        let n = c[1].parse::<u32>().ok()?;
        return match c[2].as_bytes()[0] {
            b'd' => next(n),
            b'w' => next(n * 7),
            _ => today.checked_add_months(Months::new(n)),
        };
    }
    if let Some(d) = text.strip_prefix("next ").and_then(weekday) {
        return next(7 - day + d);
    }
    if let Some(d) = text.strip_prefix("this ").and_then(weekday) {
        return next(1 + (d + 6 - day) % 7);
    }
    if let Some(d) = weekday(&text) {
        return next((d + 7 - day) % 7);
    }
    let (y, m, d) = if let Some(c) = US.captures(&text) {
        let y = match c.get(3).map(|v| v.as_str()) {
            Some(v) => Some(v.parse::<i32>().ok()? + if v.len() == 2 { 2000 } else { 0 }),
            None => None,
        };
        (y, c[1].parse().ok()?, c[2].parse().ok()?)
    } else {
        spec(&text)?
    };
    if let Some(y) = y {
        return Day::from_ymd_opt(y, m, d).filter(|v| *v >= today);
    }
    (today.year()..=today.year() + 1)
        .filter_map(|y| Day::from_ymd_opt(y, m, d))
        .find(|v| *v >= today)
}

pub(super) fn clock(phrase: &str) -> Option<String> {
    static CLOCK: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^([0-9]{1,2})(?::([0-9]{2}))? ?(am|pm)?$").unwrap());
    let text = phrase.strip_prefix("at ").unwrap_or(phrase);
    match text {
        "noon" | "midday" => return Some("12:00".into()),
        "midnight" => return Some("00:00".into()),
        _ => {}
    }
    let text = text.replace("a.m.", "am").replace("p.m.", "pm");
    let c = CLOCK.captures(&text)?;
    let mut h = c[1].parse::<u8>().ok()?;
    let m = c.get(2).map_or("0", |v| v.as_str()).parse::<u8>().ok()?;
    if let Some(suffix) = c.get(3) {
        if !(1..=12).contains(&h) {
            return None;
        }
        h = h % 12 + if suffix.as_str() == "pm" { 12 } else { 0 };
    } else if c.get(2).is_none() && !phrase.starts_with("at ") {
        return None;
    }
    (h < 24 && m < 60).then(|| format!("{h:02}:{m:02}"))
}

pub(super) type When = (Option<Day>, Option<String>);
pub(super) fn when(s: &str, today: Day) -> Option<When> {
    if let Some(day) = date(s, today) {
        return Some((Some(day), None));
    }
    if let Some(time) = clock(s) {
        return Some((None, Some(time)));
    }
    for (i, _) in s.match_indices(' ') {
        let (a, b) = (&s[..i], &s[i + 1..]);
        for (d, t) in [(a, b), (b, a)] {
            if let Some(t) = clock(t)
                && let Some(d) = date(d, today)
            {
                return Some((Some(d), Some(t)));
            }
        }
    }
    None
}
