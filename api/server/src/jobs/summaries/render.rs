//! A single presentation model for the HTML email and the plain-text part.
//! Input is the worker's owner-scoped, chronologically ordered window. The
//! database already picks the latest scored cycle and one weight per local day.
use super::{Period, Value, text};
use askama::Template;
use chrono::{Datelike, NaiveDate};

mod brief;
mod fitness;
mod nutrition;
mod plain;
mod recap;
#[cfg(test)]
mod tests;
use brief::Today;
use fitness::{Recovery, Stats, Workouts};
use nutrition::{Nutrition, Weight};
use recap::{Highlight, Strip, Tile};

#[derive(Template)]
#[template(path = "summary/message.html")]
struct Message<'a> {
    home: &'a str,
    preview: String,
    kicker: String,
    title: String,
    today: Option<Today>,
    tiles: Vec<Tile>,
    strip: Option<Strip>,
    highlights: Vec<Highlight>,
    workouts: Workouts,
    recovery: Recovery,
    nutrition: Nutrition,
    weight: Option<Weight>,
    also: Vec<String>,
    check_ins: Vec<String>,
    primary: Link,
    secondary: Option<Link>,
}

struct Link {
    label: String,
    href: String,
}

pub(super) fn message(
    meta: &Value,
    w: Period<'_>,
    data: &Value,
    previous: &Value,
) -> Result<(String, String, String), ()> {
    let (subject, view) = build(crate::origin::public(), meta, w, data, previous);
    Ok((subject, view.render().map_err(|_| ())?, view.plain()))
}

fn build<'a>(
    home: &'a str,
    meta: &Value,
    w: Period<'_>,
    data: &Value,
    previous: &Value,
) -> (String, Message<'a>) {
    let units = Units::new(meta);
    let daily = w.name == "daily";
    let period = match w.name {
        "daily" => "day",
        "weekly" => "week",
        _ => "month",
    };
    let intro = format!("Your Kamille {period}");
    let stats = Stats::from(data);
    let prev = (!daily && !previous.is_null()).then(|| Stats::from(previous));
    let today = if daily {
        date(&meta["date"]).map(|day| brief::today(meta, data, day, w.end, home))
    } else {
        None
    };
    let kicker = match w.name {
        "daily" => long_day(date(&meta["date"]).unwrap_or(w.end)),
        "weekly" => format!("{intro} · {}", range(w.start, w.end)),
        _ => format!("{intro} · {}", w.start.format("%B %Y")),
    };
    let headline = prev
        .as_ref()
        .and_then(|p| recap::headline(&stats, p, period));
    let title = if today.is_some() {
        let first = clean(&meta["first"]);
        if first.is_empty() {
            "Good morning".to_owned()
        } else {
            format!("Good morning, {first}")
        }
    } else if daily {
        intro.clone()
    } else {
        headline.clone().unwrap_or_else(|| format!("Your {period}"))
    };
    let nutrition = nutrition::nutrition(data, w, &units);
    let weight = nutrition::weight(data, daily, &units);
    let mut facts = vec![];
    if let Some(t) = &today {
        if let Some(score) = t.morning.as_ref().and_then(|m| m.score) {
            facts.push(format!("recovery {score}"));
        }
        if let Some(tasks) = &t.tasks {
            facts.push(plural(tasks.total, "task"));
        }
    }
    if daily && stats.count == 1 {
        facts.push(fitness::title(&rows(data, "activities")[0]));
    } else if stats.count > 0 {
        let suffix = if today.is_some() { " yesterday" } else { "" };
        facts.push(format!("{}{suffix}", plural(stats.count, "workout")));
    }
    if today.is_none()
        && let Some(score) = stats.recovery
    {
        facts.push(format!("recovery {}", round(score)));
    }
    if let Some(change) = weight.as_ref().and_then(|v| v.change.as_ref()) {
        facts.push(format!("{} {}", change.note, units.mass));
    }
    if let Some(kcal) = nutrition.calories {
        let suffix = if today.is_some() {
            " yesterday"
        } else if daily {
            ""
        } else {
            "/day"
        };
        facts.push(format!("{} kcal{suffix}", whole(kcal)));
    }
    let subject = if facts.is_empty() {
        intro
    } else {
        format!("{intro}: {}", facts[..facts.len().min(3)].join(" · "))
    };
    let preview = format!("{} {}", headline.unwrap_or_default(), facts.join(" · "))
        .trim()
        .to_owned();
    let (tiles, strip, highlights) = if daily {
        (vec![], None, vec![])
    } else {
        (
            recap::tiles(
                &stats,
                prev.as_ref(),
                &nutrition,
                weight.as_ref(),
                &units,
                period,
            ),
            recap::strip(w, data),
            recap::highlights(w, data, &units, home, period),
        )
    };
    let has_morning = today.as_ref().is_some_and(|v| v.morning.is_some());
    let open = Link {
        label: "Open Kamille".into(),
        href: home.into(),
    };
    let (primary, secondary) = if daily {
        (
            open,
            today.as_ref().map(|_| Link {
                label: "Log food".into(),
                href: format!("{home}/dashboard/nutrition"),
            }),
        )
    } else {
        (
            Link {
                label: format!("See your {period} in Analytics"),
                href: format!("{home}/dashboard/analytics"),
            },
            Some(open),
        )
    };
    (
        subject,
        Message {
            home,
            preview: if preview.is_empty() {
                kicker.clone()
            } else {
                preview
            },
            kicker,
            title,
            today,
            tiles,
            strip,
            highlights,
            workouts: fitness::workouts(w, data, &stats, &units, home),
            recovery: fitness::recovery(
                w,
                if has_morning {
                    &[]
                } else {
                    rows(data, "cycles")
                },
            ),
            nutrition,
            weight,
            also: if daily {
                brief::also(data, has_morning)
            } else {
                vec![]
            },
            check_ins: nutrition::check_ins(data, &units),
            primary,
            secondary,
        },
    )
}

fn rows<'a>(v: &'a Value, k: &str) -> &'a [Value] {
    v[k].as_array().map_or(&[], Vec::as_slice)
}
fn num(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str()?.parse().ok())
        .filter(|x| x.is_finite())
}
fn positive(v: &Value) -> f64 {
    num(v).unwrap_or_default().max(0.)
}
fn mean(xs: impl Iterator<Item = f64>) -> Option<f64> {
    let (sum, n) = xs.fold((0., 0), |(sum, n), v| (sum + v, n + 1));
    (n > 0).then(|| sum / f64::from(n))
}
fn sleep(v: &Value) -> Option<f64> {
    let ms = num(&v["in_bed_milli"])? - num(&v["awake_milli"])?;
    Some((ms / 60000.).round().max(0.))
}
fn duration(sec: f64) -> String {
    let m = sec.round() as u64 / 60;
    if m >= 60 {
        format!("{}h {}m", m / 60, m % 60)
    } else {
        format!("{m}m")
    }
}
fn clean(v: &Value) -> String {
    text(v)
        .unwrap_or_default()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .filter(|c| !c.is_control())
        .collect()
}
fn capitalize(s: String) -> String {
    let mut chars = s.chars();
    chars
        .next()
        .map(|c| format!("{}{}", c.to_uppercase(), chars.as_str()))
        .unwrap_or_default()
}
// As in Math.round, a tie goes towards positive infinity.
fn round(x: f64) -> i64 {
    let lower = x.floor();
    (if x - lower >= 0.5 { lower + 1. } else { lower }) as i64
}
// Number.toFixed(1) rounds exact ties away from zero. Only quarter and
// three-quarter fractions can be exact decimal half-tenths in binary.
fn tenth(x: f64) -> String {
    if matches!(x.fract().abs(), 0.25 | 0.75) {
        format!("{:.1}", (x * 10.).round() / 10.)
    } else {
        format!("{x:.1}")
    }
}
fn whole(x: f64) -> String {
    let mut s = round(x).to_string();
    let mut end = s.len();
    while end > 3 + usize::from(s.starts_with('-')) {
        end -= 3;
        s.insert(end, ',');
    }
    s
}
fn plural(n: usize, label: &str) -> String {
    format!(
        "{} {label}{}",
        whole(n as f64),
        if n == 1 { "" } else { "s" }
    )
}
fn date(v: &Value) -> Option<NaiveDate> {
    text(v)?.parse().ok()
}
fn short(d: NaiveDate) -> String {
    d.format("%b %-d").to_string()
}
fn long_day(d: NaiveDate) -> String {
    d.format("%A, %b %-d, %Y").to_string()
}
fn when(v: &Value, weekly: bool) -> String {
    date(v)
        .map(|d| {
            if weekly {
                d.format("%a").to_string()
            } else {
                short(d)
            }
        })
        .unwrap_or_default()
}
fn range(a: NaiveDate, b: NaiveDate) -> String {
    if a.year() != b.year() {
        format!("{}, {} – {}, {}", short(a), a.year(), short(b), b.year())
    } else if a.month() != b.month() {
        format!("{} – {}", short(a), short(b))
    } else if a == b {
        short(a)
    } else {
        format!("{}–{}", short(a), b.day())
    }
}
impl Period<'_> {
    fn days(self) -> usize {
        (self.end - self.start).num_days() as usize + 1
    }
    fn chunks(self) -> impl Iterator<Item = (NaiveDate, NaiveDate)> {
        let size = if self.name == "monthly" { 7 } else { 1 };
        (0..self.days()).step_by(size).map(move |i| {
            let start = self.start + chrono::Days::new(i as u64);
            let end = start + chrono::Days::new((self.days() - i).min(size) as u64 - 1);
            (start, end)
        })
    }
}
struct Units {
    mass: &'static str,
    distance: &'static str,
    feet: bool,
}
impl Units {
    fn new(meta: &Value) -> Self {
        Self {
            mass: if meta["weight"] == "lbs" { "lbs" } else { "kg" },
            distance: if meta["distance"] == "mi" { "mi" } else { "km" },
            feet: meta["elevation"] == "ft",
        }
    }
    fn mass(&self, kg: f64) -> f64 {
        if self.mass == "lbs" { kg * 2.20462 } else { kg }
    }
    fn weight(&self, kg: f64) -> String {
        format!("{} {}", tenth(self.mass(kg)), self.mass)
    }
    fn volume(&self, kg: f64) -> String {
        format!("{} {}", whole(self.mass(kg)), self.mass)
    }
    fn distance(&self, m: f64) -> f64 {
        m / if self.distance == "mi" {
            1609.344
        } else {
            1000.
        }
    }
    fn length(&self, m: f64) -> String {
        format!("{} {}", tenth(self.distance(m)), self.distance)
    }
}
#[derive(Default, Clone, Copy, PartialEq)]
enum Tone {
    Good,
    Warn,
    Bad,
    #[default]
    Neutral,
}
impl Tone {
    fn score(score: Option<i64>) -> Self {
        match score {
            Some(67..) => Self::Good,
            Some(34..) => Self::Warn,
            Some(_) => Self::Bad,
            None => Self::Neutral,
        }
    }
    fn color(self) -> &'static str {
        match self {
            Self::Good => "#15803d",
            Self::Bad => "#dc2626",
            Self::Warn => "#b45309",
            Self::Neutral => "#4b5666",
        }
    }
    fn fill(self) -> &'static str {
        match self {
            Self::Good => "#16a34a",
            Self::Bad => "#dc2626",
            Self::Warn => "#eab308",
            Self::Neutral => "#c9d2dd",
        }
    }
}
#[derive(Default)]
struct Change {
    note: String,
    tone: Tone,
}

impl Message<'_> {
    // Keep inboxes from appending the first few lines of private body text.
    fn preview_padding(&self) -> String {
        "\u{a0}\u{200c}\u{200b}\u{200d}\u{feff}"
            .repeat(200usize.saturating_sub(self.preview.encode_utf16().count()))
    }
}
