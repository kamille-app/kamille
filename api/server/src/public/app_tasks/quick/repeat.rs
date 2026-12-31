//! Shared calendar rules for task preview, saving dates and completing occurrences.
use super::calendar::{When, clock, month, ordinal, spec, weekday};
use chrono::{Datelike, Days, NaiveDate as Day};
use regex::Regex;
use std::sync::LazyLock;

enum Selector {
    Weekly(u32),
    OnDay(u32),
    Annual(u32, u32),
    Nth {
        month: Option<u32>,
        n: u32,
        day: Option<u32>,
    },
}

impl Selector {
    fn parse(item: &str) -> Option<Self> {
        if let Some(w) = weekday(item) {
            return Some(Self::Weekly(w));
        }
        if item == "last day" {
            return Some(Self::OnDay(31));
        }
        let words = item.split_whitespace().collect::<Vec<_>>();
        let n = match *words.first()? {
            "first" => Some(1),
            "second" => Some(2),
            "third" => Some(3),
            "fourth" => Some(4),
            "fifth" => Some(5),
            "last" => Some(0),
            v => ordinal(v).filter(|n| *n > 0),
        };
        if let Some(n) = n {
            match words.as_slice() {
                [_] if (1..=31).contains(&n) => return Some(Self::OnDay(n)),
                [_, "workday" | "weekday"] if n <= 23 => {
                    return Some(Self::Nth {
                        month: None,
                        n,
                        day: None,
                    });
                }
                [_, w, m @ ..]
                    if n <= 5
                        && m.len() <= 1
                        && let Some(w) = weekday(w) =>
                {
                    return Some(Self::Nth {
                        month: if m.is_empty() {
                            None
                        } else {
                            Some(month(m[0])?)
                        },
                        n,
                        day: Some(w),
                    });
                }
                _ => {}
            }
        }
        let (None, m, d) = spec(item)? else {
            return None;
        };
        Some(Self::Annual(m, d))
    }
    fn period(&self) -> u8 {
        match self {
            Self::Weekly(_) => 0,
            Self::Annual(..) | Self::Nth { month: Some(_), .. } => 2,
            _ => 1,
        }
    }
    fn matches(&self, date: Day) -> bool {
        let day = date.day();
        let w = date.weekday().num_days_from_monday();
        match *self {
            Self::Weekly(n) => w == n,
            Self::OnDay(n) => {
                day == n || (day < n && date.succ_opt().is_some_and(|d| d.day() == 1))
            }
            Self::Annual(m, d) => date.month() == m && day == d,
            Self::Nth {
                month,
                n,
                day: target,
            } => {
                if month.is_some_and(|m| date.month() != m) {
                    return false;
                }
                let matches = |d: Day| {
                    let w = d.weekday().num_days_from_monday();
                    target.map_or(w < 5, |t| w == t)
                };
                if !matches(date) {
                    return false;
                }
                if n == 0 {
                    return !(day + 1..=31).filter_map(|d| date.with_day(d)).any(matches);
                }
                (1..=day)
                    .filter_map(|d| date.with_day(d))
                    .filter(|d| matches(*d))
                    .count()
                    == n as usize
            }
        }
    }
}

fn unit(name: &str) -> Option<&'static str> {
    Some(match name {
        "day" | "days" => "day",
        "hour" | "hours" | "hr" | "hrs" => "hour",
        "weekday" | "weekdays" | "workday" | "workdays" | "business day" | "business days" => {
            "workday"
        }
        "week" | "weeks" | "wk" | "wks" => "week",
        "month" | "months" | "quarter" | "quarters" => "month",
        "year" | "years" | "yr" | "yrs" => "year",
        _ => return None,
    })
}

fn start_day(s: &str, today: Day) -> Option<Day> {
    match s.strip_prefix("on ").unwrap_or(s) {
        "today" => Some(today),
        "tomorrow" => today.succ_opt(),
        v => {
            let (year, m, d) = spec(v)?;
            if let Some(y) = year {
                return Day::from_ymd_opt(y, m, d);
            }
            let at = |y| Day::from_ymd_opt(y, m, 1)?.checked_add_days(Days::new((d - 1).into()));
            let day = at(today.year())?;
            if day < today {
                at(today.year() + 1)
            } else {
                Some(day)
            }
        }
    }
}

use chrono::{Months, NaiveTime, TimeDelta};
use serde_json::{Value, json};
pub(in crate::public) struct Repeat {
    step: u32,
    unit: &'static str,
    completion: bool,
    until: Option<Day>,
    time: Option<String>,
    start: Option<Day>,
    workday: bool,
    selectors: Vec<Selector>,
}
impl Repeat {
    pub(super) fn parse(phrase: &str, today: Day) -> Option<Self> {
        static TIME: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"\b(?:at )?(?:noon|midday|midnight|[0-9]{1,2}(?::[0-9]{2})? ?(?:am|pm)|[0-9]{1,2}:[0-9]{2})\b").unwrap()
        });
        static SEG: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"\b(starting on|starting|from|until|ending on|ending|for)\b").unwrap()
        });
        let phrase = phrase.strip_suffix('.').unwrap_or(phrase);
        let (mut core, after) = if let Some(v) = phrase.strip_prefix("every!") {
            (v.trim(), false)
        } else if let Some(v) = phrase.strip_prefix("after ") {
            (v, true)
        } else if phrase == "everyday" {
            ("day", false)
        } else if phrase.starts_with("everyday ") {
            (&phrase[5..], false)
        } else {
            (
                phrase
                    .strip_prefix("every ")
                    .or_else(|| phrase.strip_prefix("ev "))
                    .or_else(|| phrase.strip_prefix("ev! "))?,
                false,
            )
        };
        let mut rule = Self {
            time: None,
            step: 1,
            unit: "day",
            until: None,
            completion: after || phrase.starts_with("every!") || phrase.starts_with("ev!"),
            start: None,
            workday: false,
            selectors: vec![],
        };
        let without_time;
        if let Some(t) = TIME.find(core) {
            rule.time = Some(clock(t.as_str())?);
            without_time = core
                .replacen(t.as_str(), " ", 1)
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            core = &without_time;
        }
        let mut segments = SEG.find_iter(core).peekable();
        let rest = core;
        if let Some(key) = segments.peek() {
            core = rest[..key.start()].trim();
        }
        while let Some(key) = segments.next() {
            let value = rest[key.end()..segments.peek().map_or(rest.len(), |v| v.start())].trim();
            if value.is_empty() {
                continue;
            }
            if key.as_str() == "for" {
                let (num, name) = value.split_once(' ')?;
                if !num.bytes().all(|b| b.is_ascii_digit()) {
                    return None;
                }
                let n = num.parse::<u32>().ok()?;
                rule.until = Some(
                    match unit(name)? {
                        "day" => today.checked_add_days(Days::new(n.into()))?,
                        "week" => today.checked_add_days(Days::new(u64::from(n) * 7))?,
                        "month" | "year" => today.checked_add_months(Months::new(
                            n.checked_mul(if name.starts_with("quarter") {
                                3
                            } else if unit(name)? == "year" {
                                12
                            } else {
                                1
                            })?,
                        ))?,
                        _ => return None,
                    }
                    .pred_opt()?,
                );
            } else {
                let d = start_day(value, today)?;
                if matches!(key.as_str(), "until" | "ending" | "ending on") {
                    rule.until = Some(d);
                } else {
                    rule.start = Some(d);
                }
            }
        }
        let mut weekly = false;
        if let Some((num, body)) = core.split_once(' ')
            && num.bytes().all(|b| b.is_ascii_digit())
        {
            if unit(body).is_some() {
                core = body;
            } else if let Some((weeks, list)) = body.split_once(" on ")
                && unit(weeks) == Some("week")
            {
                weekly = true;
                core = list;
            }
            if core == body || weekly {
                rule.step = num.parse().ok()?;
                if !(1..=1000).contains(&rule.step) {
                    return None;
                }
            }
        } else if after {
            return None;
        } else if let Some(body) = core.strip_prefix("other ") {
            core = body;
            rule.step = 2;
        }
        if let Some(u) = unit(core) {
            rule.unit = u;
            if core.starts_with("quarter") {
                rule.step *= 3;
            }
            rule.workday = u == "workday";
        } else {
            rule.selectors = core
                .replace(" and ", ",")
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(Selector::parse)
                .collect::<Option<_>>()?;
            let period = rule.selectors.first()?.period();
            rule.unit = ["week", "month", "year"][period as usize];
            rule.completion = false;
            if weekly && period != 0 || rule.selectors.iter().any(|s| s.period() != period) {
                return None;
            }
        }
        Some(rule)
    }

    pub(super) fn first(
        &self,
        today: Day,
        when: When,
        raw: &str,
    ) -> Option<(Day, Option<String>, String)> {
        let mut text = raw
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        if self.time.is_none()
            && let Some(time) = &when.1
        {
            let h = time[..2].parse::<u8>().ok()?;
            let m = if &time[3..] == "00" { "" } else { &time[2..] };
            text += &format!(
                " at {}{m}{}",
                (h + 11) % 12 + 1,
                if h >= 12 { "pm" } else { "am" }
            );
        }
        if let Some(day) = when.0
            && self.start.is_none()
            && day != today
        {
            text += &format!(
                " starting {} {}",
                day.format("%b").to_string().to_lowercase(),
                day.day()
            );
            if day.year()
                != today.year() + i32::from((day.month(), day.day()) < (today.month(), today.day()))
            {
                text += &format!(" {}", day.year());
            }
        }
        let mut date = self.start.or(when.0).unwrap_or(today);
        // A February 29 can be eight years away across a non-leap century.
        for _ in 0..=8 * 366 {
            if self.selectors.is_empty()
                && (!self.workday || date.weekday().num_days_from_monday() < 5)
                || self.selectors.iter().any(|s| s.matches(date))
            {
                return Some((date, self.time.clone().or(when.1), text));
            }
            date = date.succ_opt()?;
        }
        None
    }
}

type Result<T> = std::result::Result<T, String>;

fn read_day(value: &Value) -> Result<Day> {
    value
        .as_str()
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| "Invalid repeat date".into())
}

impl Repeat {
    fn saved(raw: &str, base: Day) -> Option<Self> {
        let text = raw
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        let text = text.strip_suffix('.').unwrap_or(&text);
        let (word, rest) = text.split_once(' ').unwrap_or((text, ""));
        let body = match word {
            "daily" => "day",
            "hourly" => "hour",
            "weekly" => "week",
            "biweekly" | "fortnightly" => "2 weeks",
            "monthly" => "month",
            "quarterly" => "quarter",
            "annually" | "yearly" => "year",
            _ => return Self::parse(text, base),
        };
        Self::parse(format!("every {body} {rest}").trim(), base)
    }

    fn state(&self, day: Day) -> Value {
        json!({"until":self.until,"anchorDay":(self.selectors.is_empty()&&matches!(self.unit,"year"|"month")).then_some(day.day())})
    }

    fn period_start(&self, d: Day) -> Option<Day> {
        match self.unit {
            "week" => d.checked_sub_days(Days::new(d.weekday().num_days_from_monday().into())),
            "month" => d.with_day(1),
            "year" => d.with_ordinal(1),
            _ => None,
        }
    }

    fn shift(&self, d: Day, anchor: u32) -> Option<Day> {
        let n = u64::from(self.step);
        match self.unit {
            "week" => d.checked_add_days(Days::new(n * 7)),
            "day" => d.checked_add_days(Days::new(n)),
            "workday" => {
                let mut day = d;
                let mut left = n;
                while left > 0 {
                    day = day.succ_opt()?;
                    if day.weekday().num_days_from_monday() < 5 {
                        left -= 1;
                        day = day.checked_add_days(Days::new(left / 5 * 7))?;
                        left %= 5;
                    }
                }
                Some(day)
            }
            "month" | "year" => {
                let month = d.with_day(1)?.checked_add_months(Months::new(
                    self.step * if self.unit == "year" { 12 } else { 1 },
                ))?;
                month
                    .with_day(anchor)
                    .or_else(|| month.checked_add_months(Months::new(1))?.pred_opt())
            }
            _ => None,
        }
    }

    fn selected(&self, d: Day) -> Option<Day> {
        let mut start = self.period_start(d)?;
        let skip = self.selectors.iter().all(|s| {
            matches!(
                s,
                Selector::Nth {
                    month: None,
                    day: Some(_),
                    ..
                }
            )
        });
        for i in 0..=400 {
            if i > 0 || !skip {
                let mut date = if i == 0 { d.succ_opt()? } else { start };
                while self.period_start(date)? == start {
                    if self.selectors.iter().any(|s| s.matches(date)) {
                        return Some(date);
                    }
                    date = date.succ_opt()?;
                }
            }
            start = self.shift(start, 1)?;
        }
        None
    }

    fn next(&self, due: &Value, today: Day, now: NaiveTime) -> Option<Value> {
        let mut date = read_day(due.get("date")?).ok()?;
        let state = &due["state"];
        let mut time = due["time"]
            .as_str()
            .map(|t| NaiveTime::parse_from_str(t, "%H:%M"))
            .transpose()
            .ok()?;
        let mut anchor = state["anchorDay"].as_u64().map_or(date.day(), |d| d as u32);
        if self.completion {
            date = today;
            anchor = today.day();
            if self.unit == "hour" {
                time = Some(now);
            }
        }
        for _ in 0..20000 {
            if !self.selectors.is_empty() {
                date = self.selected(date)?;
            } else if self.unit == "hour" {
                let next = date
                    .and_time(time.unwrap_or_default())
                    .checked_add_signed(TimeDelta::hours(self.step.into()))?;
                date = next.date();
                time = Some(next.time());
            } else {
                date = self.shift(date, anchor)?;
            }
            if date > today || date == today && self.unit == "hour" && time > Some(now) {
                break;
            }
        }
        if !state["until"].is_null() && date > read_day(&state["until"]).ok()? {
            return Some(Value::Null);
        }
        if !(1..=9999).contains(&date.year()) {
            return None;
        }
        Some(json!({"date":date,"time":time.map(|t|t.format("%H:%M").to_string())}))
    }
}

fn unreadable(raw: &str) -> String {
    format!("Kamille can't read the repeat rule \"{raw}\" yet")
}

pub(in crate::public) fn save(data: &mut Value, today: Day, explicit_time: bool) -> Result<()> {
    let raw = data["string"].as_str().unwrap_or_default().to_owned();
    if data["date"].is_null() {
        let rule = Repeat::saved(&raw, today).ok_or_else(|| unreadable(&raw))?;
        data["date"] = json!(
            rule.first(today, (None, None), &raw)
                .ok_or_else(|| unreadable(&raw))?
                .0
        );
    }
    let date = read_day(&data["date"])?;
    let rule = Repeat::saved(&raw, date).ok_or_else(|| unreadable(&raw))?;
    if !explicit_time {
        data["time"] = json!(rule.time);
    }
    if rule.unit == "hour" && data["time"].is_null() {
        return Err("An hourly repeat needs a time".into());
    }
    data["repeat"] = rule.state(date);
    Ok(())
}

pub(in crate::public) fn advance(due: &Value, today: Day, now: NaiveTime) -> Result<Value> {
    let raw = due["string"].as_str().unwrap_or_default();
    if let Some(rule) = Repeat::saved(raw, read_day(&due["date"])?) {
        rule.next(due, today, now).ok_or_else(|| unreadable(raw))
    } else if due["linked"] == true {
        Ok(json!({"date":due["date"],"time":due["time"],"pending":true}))
    } else {
        Err(unreadable(raw))
    }
}

#[test]
#[ignore = "runs the SPA rule engine with Bun in parity CI"]
fn recurrence_matches_spa() {
    let output = std::process::Command::new("bun")
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
        .args(["--no-env-file", "api/parity/repeat-examples.ts"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let mut count = 0;
    for line in String::from_utf8(output.stdout).unwrap().lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let mut first = json!({"string":case["text"]});
        save(&mut first, read_day(&case["start"]).unwrap(), false)
            .unwrap_or_else(|e| panic!("{e} {case}"));
        assert_eq!(first["date"], case["first"]["date"], "{case}");
        assert_eq!(first["time"], case["first"]["time"], "{case}");
        assert_eq!(first["repeat"], case["state"], "{case}");
        let mut due = case["due"].clone();
        due["state"] = first["repeat"].clone();
        due["string"] = case["text"].clone();
        let next = advance(
            &due,
            read_day(&case["today"]).unwrap(),
            NaiveTime::parse_from_str(case["now"].as_str().unwrap(), "%H:%M").unwrap(),
        )
        .unwrap();
        assert_eq!(next, case["next"], "{case}");
        count += 1;
    }
    assert!(count >= 300);
}

pub(in crate::public) fn rescheduled(due: &Value, date: Day) -> Value {
    let Some(rule) = Repeat::saved(due["string"].as_str().unwrap_or_default(), date) else {
        return due["state"].clone();
    };
    let mut state = rule.state(date);
    if let Some(until) = due["state"].get("until") {
        state["until"] = until.clone();
    }
    state
}
