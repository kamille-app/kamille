use super::*;

pub(super) fn headline(s: &Stats, p: &Stats, period: &str) -> Option<String> {
    let mut phrases = vec![];
    let direction = |n: i64| if n > 0 { "up" } else { "down" };
    if let Some((a, b)) = s.recovery.zip(p.recovery) {
        let d = round(a - b);
        if d.abs() >= 5 {
            phrases.push((
                d.abs() as f64 / 10.,
                format!("recovery {} {} on last {period}", direction(d), d.abs()),
            ));
        }
    }
    if s.volume > 0. && p.volume > 0. {
        let ratio = s.volume / p.volume;
        if ratio >= 1.8 {
            let n = ratio.round();
            let text = if (ratio - n).abs() <= 0.15 {
                format!("about {n}× the lifting")
            } else {
                format!("{}× the lifting", tenth(ratio))
            };
            phrases.push((ratio, text));
        } else if ratio <= 0.85 || ratio >= 1.15 {
            let pct = round((ratio - 1.) * 100.);
            phrases.push((
                pct.abs() as f64 / 25.,
                format!("lifting {} {}%", direction(pct), pct.abs()),
            ));
        }
    } else if p.count > 0 && s.count.abs_diff(p.count) >= 2 {
        let delta = s.count.abs_diff(p.count);
        phrases.push((
            delta as f64 / 2.,
            format!(
                "{delta} {} workouts",
                if s.count > p.count { "more" } else { "fewer" }
            ),
        ));
    }
    phrases.sort_by(|a, b| b.0.total_cmp(&a.0));
    let first = phrases.first()?;
    let mut text = capitalize(first.1.clone());
    if let Some(second) = phrases.get(1) {
        text += &format!(", and {}", second.1);
    }
    Some(format!("{text}."))
}

pub(super) struct Tile {
    pub label: &'static str,
    pub value: String,
    pub unit: &'static str,
    pub change: Change,
}
fn comparison(delta: Option<i64>, unit: &str, period: &str) -> Change {
    match delta {
        None => Change::default(),
        Some(0) => Change {
            note: format!("same as last {period}"),
            tone: Tone::Neutral,
        },
        Some(d) => Change {
            note: format!(
                "{} {}{unit} vs last {period}",
                if d > 0 { "▲" } else { "▼" },
                d.abs()
            ),
            tone: if d > 0 { Tone::Good } else { Tone::Bad },
        },
    }
}
pub(super) fn tiles(
    s: &Stats,
    p: Option<&Stats>,
    n: &Nutrition,
    weight: Option<&Weight>,
    u: &Units,
    period: &str,
) -> Vec<Tile> {
    let mut tiles = vec![];
    if s.count > 0 || p.is_some_and(|p| p.count > 0) {
        tiles.push(Tile {
            label: "Workouts",
            value: whole(s.count as f64),
            unit: "",
            change: comparison(p.map(|p| s.count as i64 - p.count as i64), "", period),
        });
    }
    if s.volume > 0. {
        let pct = p
            .filter(|p| p.volume > 0.)
            .map(|p| round((s.volume / p.volume - 1.) * 100.));
        tiles.push(Tile {
            label: "Lifted",
            value: whole(u.mass(s.volume)),
            unit: u.mass,
            change: comparison(pct, "%", period),
        });
    } else if s.seconds > 0. {
        tiles.push(Tile {
            label: "Active time",
            value: duration(s.seconds),
            unit: "",
            change: Change::default(),
        });
    }
    if let Some(score) = s.recovery.map(round) {
        let mut change = comparison(
            p.and_then(|p| p.recovery).map(|v| score - round(v)),
            "",
            period,
        );
        if let Some(hrv) = s.hrv {
            if !change.note.is_empty() {
                change.note += " · ";
            }
            change.note += &format!("HRV {} ms", round(hrv));
        }
        tiles.push(Tile {
            label: "Avg recovery",
            value: score.to_string(),
            unit: "",
            change,
        });
    }
    if let Some(w) = weight {
        let change = w
            .change
            .as_ref()
            .map(|c| Change {
                note: format!("{} this {period}", c.note),
                tone: c.tone,
            })
            .unwrap_or_default();
        tiles.push(Tile {
            label: "Weight",
            value: w.latest.clone(),
            unit: u.mass,
            change,
        });
    }
    if tiles.len() < 4
        && let Some(cal) = n.calories
    {
        let mut change = Change::default();
        if n.target > 0. {
            change.note = format!("{}% of target", round(cal / n.target * 100.));
        }
        tiles.push(Tile {
            label: "Calories",
            value: whole(cal),
            unit: "kcal/day",
            change,
        });
    }
    if tiles.len() < 4
        && let Some(v) = s.steps
    {
        tiles.push(Tile {
            label: "Steps",
            value: whole(v),
            unit: "a day",
            change: Change::default(),
        });
    }
    tiles
}

pub(super) struct Cell {
    pub label: String,
    pub dots: String,
    pub recovery: String,
    pub height: i64,
    pub color: &'static str,
    pub calories: String,
    pub off: bool,
}
pub(super) struct Strip {
    pub title: &'static str,
    pub cells: Vec<Cell>,
    pub width: String,
    pub has_recovery: bool,
    pub has_calories: bool,
}
pub(super) fn strip(w: Period<'_>, data: &Value) -> Option<Strip> {
    let weekly = w.name == "weekly";
    let mut cells = vec![];
    let target = positive(&data["targets"]["calories"]);
    let (mut has_recovery, mut has_calories, mut has_workouts) = (false, false, false);
    for (start, end) in w.chunks() {
        let within = |v: &Value| date(v).is_some_and(|d| (start..=end).contains(&d));
        let workouts = rows(data, "activities")
            .iter()
            .filter(|a| within(&a["date"]))
            .count();
        let recovery = mean(
            rows(data, "cycles")
                .iter()
                .filter(|a| within(&a["local_date"]))
                .filter_map(|c| num(&c["recovery_score"])),
        )
        .map(round);
        let pct = mean(
            rows(data, "meals")
                .iter()
                .filter(|a| within(&a["local_date"]) && a["fasting"] != true)
                .map(|v| num(&v["calories"]).unwrap_or_default()),
        )
        .filter(|_| target > 0.)
        .map(|v| round(v / target * 100.));
        has_recovery |= recovery.is_some();
        has_calories |= pct.is_some();
        has_workouts |= workouts > 0;
        cells.push(Cell {
            label: if weekly {
                start.format("%a").to_string()[..1].to_owned()
            } else {
                short(start)
            },
            dots: match workouts {
                0 => "·".into(),
                1..=3 => "●".repeat(workouts),
                _ => format!("{workouts}●"),
            },
            color: Tone::score(recovery).fill(),
            height: round(recovery.unwrap_or_default() as f64 / 100. * 48.).max(4),
            recovery: recovery.map_or("–".to_string(), |score| score.to_string()),
            calories: pct.map_or("–".to_string(), |p| format!("{p}%")),
            off: pct.is_some_and(|p| !(90..=110).contains(&p)),
        });
    }
    (has_recovery || has_calories || has_workouts).then(|| Strip {
        title: if weekly { "Day by day" } else { "Week by week" },
        width: format!("{:.2}%", 100. / cells.len() as f64),
        cells,
        has_recovery,
        has_calories,
    })
}

pub(super) struct Highlight {
    pub icon: &'static str,
    pub prefix: String,
    pub title: String,
    pub href: Option<String>,
    pub suffix: String,
}
impl Highlight {
    fn line(icon: &'static str, prefix: String) -> Self {
        Self {
            icon,
            prefix,
            title: String::new(),
            href: None,
            suffix: String::new(),
        }
    }
}
fn watched(data: &Value) -> Option<String> {
    let films = rows(data, "watched");
    let mut items: Vec<String> = if films.len() <= 2 {
        films
            .iter()
            .map(|v| clean(&v["title"]))
            .filter(|v| !v.is_empty())
            .collect()
    } else {
        vec![format!(
            "{} {}",
            films.len(),
            if films.iter().all(|v| v["kind"] == "movie") {
                "films"
            } else {
                "films and shows"
            }
        )]
    };
    let episodes = rows(data, "episodes");
    if !episodes.is_empty() {
        let total = episodes
            .iter()
            .filter_map(|v| v["count"].as_u64())
            .sum::<u64>() as usize;
        let count = plural(total, "episode");
        let shows = episodes
            .iter()
            .map(|v| clean(&v["show"]))
            .collect::<Vec<_>>();
        items.push(if shows.len() <= 2 {
            format!("{count} of {}", shows.join(" and "))
        } else {
            format!("{count} across {} shows", shows.len())
        });
    }
    let last = items.pop()?;
    Some(if items.is_empty() {
        last
    } else {
        format!("{} and {last}", items.join(", "))
    })
}
pub(super) fn highlights(
    w: Period<'_>,
    data: &Value,
    u: &Units,
    home: &str,
    period: &str,
) -> Vec<Highlight> {
    let weekly = w.name == "weekly";
    let mut lines = vec![];
    for (key, icon, min) in [("volume", "🏋️", 2), ("distance", "📍", 1)] {
        let xs: Vec<_> = rows(data, "activities")
            .iter()
            .filter(|a| positive(&a[key]) > 0.)
            .collect();
        if xs.len() < min {
            continue;
        }
        let best = xs
            .iter()
            .copied()
            .reduce(|a, b| {
                if positive(&b[key]) > positive(&a[key]) {
                    b
                } else {
                    a
                }
            })
            .unwrap();
        let (prefix, value) = if key == "volume" {
            ("Biggest session: ", u.volume(positive(&best[key])))
        } else {
            (
                if xs.len() > 1 {
                    "Farthest: "
                } else {
                    "Distance: "
                },
                u.length(positive(&best[key])),
            )
        };
        lines.push(Highlight {
            icon,
            prefix: prefix.into(),
            title: fitness::title(best),
            href: fitness::href(best, home),
            suffix: format!(", {value} on {}", when(&best["date"], weekly)),
        });
    }
    let cycles = rows(data, "cycles");
    let scored: Vec<_> = cycles
        .iter()
        .filter_map(|v| num(&v["recovery_score"]).map(|s| (s, v)))
        .collect();
    if scored.len() >= 3
        && let Some((score, best)) = scored
            .into_iter()
            .reduce(|a, b| if b.0 > a.0 { b } else { a })
    {
        let mut line = format!(
            "Recovery peaked at {} on {}",
            round(score),
            when(&best["local_date"], weekly)
        );
        if let Some(hrv) = num(&best["hrv_rmssd"]) {
            line += &format!(", with HRV {} ms", round(hrv));
        }
        lines.push(Highlight::line("💚", line));
    }
    let steps = cycles
        .iter()
        .filter_map(|c| num(&c["step_count"]))
        .collect::<Vec<_>>();
    let hit = steps.iter().filter(|&&n| n >= 10000.).count();
    if hit > 0 && steps.len() >= 3 {
        lines.push(Highlight::line(
            "👟",
            format!("10,000+ steps on {hit} of {} days", steps.len()),
        ));
    }
    if rows(data, "meals").len() >= w.days() {
        lines.push(Highlight::line(
            "🍽️",
            format!("Food logged every day this {period}"),
        ));
    }
    let books: Vec<_> = rows(data, "finished")
        .iter()
        .map(clean)
        .filter(|s| !s.is_empty())
        .collect();
    if !books.is_empty() {
        let list = if books.len() <= 2 {
            books.join(" and ")
        } else {
            format!("{} and {} more", books[..2].join(", "), books.len() - 2)
        };
        lines.push(Highlight::line("📚", format!("Finished {list}")));
    }
    if let Some(items) = watched(data) {
        lines.push(Highlight::line("🎬", format!("Watched {items}")));
    }
    lines
}
