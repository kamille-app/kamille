//! The calculation as it was, which goes through every day and occurrence. The
//! one in use has to give the same dates.
use super::*;

fn matches(selector: &Selector, date: Day) -> bool {
    let day = date.day();
    let w = date.weekday().num_days_from_monday();
    match *selector {
        Selector::Weekly(n) => w == n,
        Selector::OnDay(n) => {
            day == n || (day < n && date.succ_opt().is_some_and(|d| d.day() == 1))
        }
        Selector::Annual(m, d) => date.month() == m && day == d,
        Selector::Nth {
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

fn selected(rule: &Repeat, d: Day) -> Option<Day> {
    let mut start = rule.period_start(d)?;
    let skip = rule.selectors.iter().all(|s| {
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
            while rule.period_start(date)? == start {
                if rule.selectors.iter().any(|s| matches(s, date)) {
                    return Some(date);
                }
                date = date.succ_opt()?;
            }
        }
        start = rule.shift(start, 1)?;
    }
    None
}

fn next(rule: &Repeat, due: &Value, today: Day, now: NaiveTime) -> Option<Value> {
    let mut date = read_day(due.get("date")?).ok()?;
    let state = &due["state"];
    let mut time = due["time"]
        .as_str()
        .map(|t| NaiveTime::parse_from_str(t, "%H:%M"))
        .transpose()
        .ok()?;
    let mut anchor = state["anchorDay"].as_u64().map_or(date.day(), |d| d as u32);
    if rule.completion {
        date = today;
        anchor = today.day();
        if rule.unit == "hour" {
            time = Some(now);
        }
    }
    for _ in 0..20000 {
        if !rule.selectors.is_empty() {
            date = selected(rule, date)?;
        } else if rule.unit == "hour" {
            let next = date
                .and_time(time.unwrap_or_default())
                .checked_add_signed(TimeDelta::hours(rule.step.into()))?;
            date = next.date();
            time = Some(next.time());
        } else {
            date = rule.shift(date, anchor)?;
        }
        if date > today || date == today && rule.unit == "hour" && time > Some(now) {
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

const WEEKLY: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];
const MONTHLY: [&str; 20] = [
    "1st",
    "2",
    "15th",
    "28",
    "29th",
    "30",
    "31st",
    "last day",
    "first monday",
    "2nd tue",
    "third wed",
    "4th sat",
    "5th friday",
    "last sunday",
    "last fri",
    "first workday",
    "last workday",
    "10 workday",
    "22nd workday",
    "23 workday",
];
const YEARLY: [&str; 10] = [
    "jan 1",
    "feb 28",
    "feb 29",
    "mar 31",
    "dec 31",
    "oct 9",
    "first mon feb",
    "5th fri jan",
    "last sunday oct",
    "fifth monday feb",
];

/// A fixed sequence, so that a failure can be repeated.
struct Sequence(u64);
impl Sequence {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
    fn pick<'a>(&mut self, list: &[&'a str]) -> &'a str {
        list[self.below(list.len())]
    }
    fn list(&mut self, from: &[&str]) -> String {
        let separator = [",", ", ", " and "][self.below(3)];
        let count = 1 + self.below(4);
        let items: Vec<_> = (0..count).map(|_| self.pick(from)).collect();
        items.join(separator)
    }
    fn rule(&mut self) -> String {
        let units = [
            "days", "weeks", "months", "years", "workdays", "hours", "quarters",
        ];
        let n = [1, 2, 3, 4, 5, 7, 11, 14, 26, 60][self.below(10)];
        match self.below(8) {
            0 => format!("every {n} {}", self.pick(&units)),
            1 => format!("every! {n} {}", self.pick(&units)),
            2 => format!("every other {}", self.pick(&WEEKLY)),
            3 => format!("every other {}", self.pick(&MONTHLY)),
            4 => format!("every other {}", self.pick(&YEARLY)),
            5 => format!("every {n} weeks on {}", self.list(&WEEKLY)),
            6 => format!("every {}", self.list(&MONTHLY)),
            _ => format!("every {}", self.list(&YEARLY)),
        }
    }
}

fn day(raw: &str) -> Day {
    raw.parse().unwrap()
}

#[test]
fn selectors_match_the_same_days() {
    for item in [&WEEKLY[..], &MONTHLY, &YEARLY].concat() {
        let selector = Selector::parse(item).unwrap();
        for date in day("2023-12-01").iter_days().take(5 * 366) {
            let expected = matches(&selector, date);
            assert_eq!(selector.matches(date), expected, "{item} {date}");
        }
    }
}

#[test]
fn rare_rules_wait_for_their_next_date() {
    // The rules that skip periods, with the months in one: from every year of a
    // calendar cycle, before and after the day of that year.
    let yearly = WEEKLY.map(|day| (format!("fifth {day} feb"), 12));
    let monthly = WEEKLY.map(|day| (format!("fifth {day}"), 1));
    let others = [("feb 29".to_owned(), 12), ("23rd workday".to_owned(), 1)];
    for (text, months) in yearly.into_iter().chain(monthly).chain(others) {
        let selector = Selector::parse(&text).unwrap();
        // A weekday of the month is looked for from the next period on.
        let first = u32::from(months == 1 && text.starts_with("fifth"));
        for (prefix, step) in [("every", 1), ("every other", 2)] {
            let rule = Repeat::saved(&format!("{prefix} {text}"), day("2000-01-01")).unwrap();
            for (year, (month, date)) in
                (2000..2400).flat_map(|year| [(1, 1), (3, 1), (12, 31)].map(|date| (year, date)))
            {
                let from = Day::from_ymd_opt(year, month, date).unwrap();
                let start =
                    Day::from_ymd_opt(year, if months == 1 { month } else { 1 }, 1).unwrap();
                let expected = (first..400)
                    .filter_map(|n| selector.around(start + Months::new(n * step * months)))
                    .find(|day| *day > from);
                assert_eq!(rule.selected(from), expected, "{prefix} {text} {from}");
            }
        }
    }
    // The longest wait is 40 years, across 2300, which has no leap day.
    let rule = Repeat::saved("every fifth sun feb", day("2280-02-29")).unwrap();
    assert_eq!(rule.selected(day("2280-03-01")), Some(day("2320-02-29")));
}

#[test]
fn overdue_rules_reach_the_same_next_date() {
    let mut random = Sequence(0x9E37_79B9_7F4A_7C15);
    let mut dates = 0;
    for _ in 0..4000 {
        let text = random.rule();
        let hourly = text.contains("hour");
        let from = day("2000-01-01") + TimeDelta::days(random.below(36_525) as i64);
        let rule = Repeat::saved(&text, from).unwrap();
        // Without selectors, also far enough to stop at the last occurrence.
        let far = if rule.selectors.is_empty() {
            60_000
        } else {
            6000
        };
        let span = [3, 40, 400, far][random.below(4)];
        let today = from + TimeDelta::days(random.below(span) as i64 - span as i64 / 10);
        let clock = |random: &mut Sequence| {
            NaiveTime::from_hms_opt(random.below(24) as u32, random.below(60) as u32, 0).unwrap()
        };
        let time = (hourly || random.below(3) == 0)
            .then(|| clock(&mut random).format("%H:%M").to_string());
        let until =
            (random.below(4) == 0).then(|| today + TimeDelta::days(random.below(80) as i64 - 20));
        let anchor = (random.below(2) == 0).then(|| 28 + random.below(4));
        let due = json!({"date":from,"time":time,"string":text,
            "state":{"until":until,"anchorDay":anchor}});
        let now = clock(&mut random);
        let expected = next(&rule, &due, today, now);
        assert_eq!(rule.next(&due, today, now), expected, "{due} {today} {now}");
        dates += usize::from(expected.is_some_and(|v| v.is_object()));
    }
    assert!(dates > 3000, "{dates}");
}

#[test]
fn a_long_overdue_batch_takes_little_time() {
    let copies = format!("every {}", ["23 workday"; 10].join(","));
    let now = NaiveTime::MIN;
    let started = std::time::Instant::now();
    for (text, time, next) in [
        (copies.as_str(), None, "2027-03-31"),
        ("every day", None, "0154-10-05"),
        ("every hour", Some("10:30"), "0102-04-14"),
        ("every workday", None, "0176-08-30"),
        ("every other friday", None, "2027-01-01"),
        ("every other feb 29", None, "2028-02-29"),
    ] {
        let due = json!({"date":"0100-01-01","time":time,"string":text,"state":{}});
        for _ in 0..500 {
            let found = advance(&due, day("2026-12-31"), now).unwrap();
            assert_eq!(found["date"], next, "{text}");
        }
    }
    // Far above what it needs, and far below going through each day.
    assert!(started.elapsed().as_secs() < 10);
    assert_eq!(
        Repeat::saved(&copies, day("2026-12-31"))
            .unwrap()
            .selectors
            .len(),
        1
    );
}

#[test]
fn a_date_past_tomorrow_counts_as_tomorrow() {
    let today = Utc::now().date_naive();
    let tomorrow = today + TimeDelta::days(1);
    for sent in [day("2026-01-12"), today, tomorrow] {
        assert_eq!(local_day(sent), sent);
    }
    assert!((tomorrow..=tomorrow + TimeDelta::days(1)).contains(&local_day(day("9999-12-31"))));
}
