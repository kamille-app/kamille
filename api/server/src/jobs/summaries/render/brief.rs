use super::*;
pub(super) struct Today {
    pub morning: Option<Morning>,
    pub weather: Option<Weather>,
    pub tasks: Option<Tasks>,
    pub note: String,
    pub yesterday: String,
}
impl Today {
    pub fn has_details(&self) -> bool {
        self.morning.is_some() || self.weather.is_some() || self.tasks.is_some()
    }
}
pub(super) struct Morning {
    pub score: Option<i64>,
    pub detail: String,
    pub background: &'static str,
    pub ink: &'static str,
}
pub(super) struct Weather {
    pub icon: &'static str,
    pub text: String,
}
pub(super) struct Tasks {
    pub total: usize,
    pub title: String,
    pub items: Vec<Task>,
    pub more: Link,
}
pub(super) struct Task {
    pub color: &'static str,
    pub title: String,
    pub note: String,
    pub late: bool,
}

fn morning(m: &Value) -> Option<Morning> {
    if !m.is_object() {
        return None;
    }
    let score = num(&m["recovery"]).map(round);
    let (background, ink) = match Tone::score(score) {
        Tone::Good => ("#dcfce7", "#14532d"),
        Tone::Warn => ("#fef3c7", "#713f12"),
        Tone::Bad => ("#fee2e2", "#7f1d1d"),
        Tone::Neutral => ("#e4eaf1", "#131b29"),
    };
    let mut bits = vec![];
    if let Some(minutes) = sleep(m).filter(|v| *v > 0.) {
        let pct = num(&m["performance"])
            .map(|v| format!(" ({}%)", round(v)))
            .unwrap_or_default();
        bits.push(format!("Slept {}{pct}", duration(minutes * 60.)));
    }
    if let Some(hrv) = num(&m["hrv"]) {
        bits.push(format!("HRV {} ms", round(hrv)));
    }
    if let Some(hr) = num(&m["resting"]) {
        bits.push(format!("RHR {}", round(hr)));
    }
    Some(Morning {
        score,
        detail: bits.join(" · "),
        background,
        ink,
    })
}

fn weather(w: &Value, meta: &Value) -> Option<Weather> {
    if !w.is_object()
        || ["high", "low", "code", "precipitation"]
            .iter()
            .all(|&k| w[k].is_null())
    {
        return None;
    }
    let code = w["code"].as_i64().unwrap_or(-1);
    let label = match code {
        0 => "Clear",
        1 => "Mostly clear",
        2 => "Partly cloudy",
        3 => "Overcast",
        45 => "Fog",
        48 => "Freezing fog",
        51 => "Light drizzle",
        53 => "Drizzle",
        55 => "Heavy drizzle",
        56 | 57 => "Freezing drizzle",
        61 => "Light rain",
        63 => "Rain",
        65 => "Heavy rain",
        66 | 67 => "Freezing rain",
        71 => "Light snow",
        73 => "Snow",
        75 => "Heavy snow",
        77 => "Snow grains",
        80 | 81 => "Rain showers",
        82 => "Heavy showers",
        85 => "Snow showers",
        86 => "Heavy snow showers",
        95 => "Thunderstorm",
        96 | 99 => "Thunderstorm with hail",
        97 => "Heavy thunderstorm",
        _ => "Weather",
    };
    let icon = match code {
        ..=1 => "☀️",
        2 => "⛅",
        45 | 48 => "🌫️",
        51..=57 => "🌦️",
        61..=67 | 80..=82 => "🌧️",
        71..=77 | 85 | 86 => "🌨️",
        95.. => "⛈️",
        _ => "☁️",
    };
    let f = match text(&meta["temperature"]) {
        Some("f") => true,
        Some("c") => false,
        _ => meta["distance"] == "mi",
    };
    let temp = |v| round(if f { v * 9. / 5. + 32. } else { v });
    let mut bits = vec![label.to_owned()];
    if let Some(hi) = num(&w["high"]).map(temp) {
        bits.push(if let Some(lo) = num(&w["low"]).map(temp) {
            format!("{hi}° / {lo}°")
        } else {
            format!("high {hi}°")
        });
    }
    if let Some(mm) = num(&w["precipitation"]).filter(|v| *v >= 1.) {
        bits.push(if f {
            format!("{} in of rain", tenth(mm / 25.4))
        } else {
            format!("{} mm of rain", round(mm))
        });
    }
    let place = clean(&w["place"]);
    if !place.is_empty() {
        bits.push(place);
    }
    Some(Weather {
        icon,
        text: bits.join(" · "),
    })
}
fn clock_time(time: &str) -> String {
    let mut fields = time.split(':');
    if let Some(hour) = fields.next().and_then(|x| x.parse::<u32>().ok())
        && hour <= 23
        && let Some(minutes) = fields.next().and_then(|x| x.parse::<u32>().ok())
        && minutes <= 59
    {
        return format!(
            "{}:{minutes:02} {}",
            (hour + 11) % 12 + 1,
            if hour >= 12 { "pm" } else { "am" }
        );
    }
    time.into()
}
fn tasks(list: &[Value], today: NaiveDate, home: &str) -> Option<Tasks> {
    let first = list.first()?;
    let total = first["total"].as_u64().map_or(list.len(), |n| n as usize);
    let carried = first["carried"].as_u64().unwrap_or_default();
    let mut title = format!("{} today", plural(total, "task"));
    if carried > 0 {
        title += &format!(", {carried} from earlier days");
    }
    let items: Vec<_> = list
        .iter()
        .take(3)
        .map(|v| {
            let color = match v["priority"].as_i64() {
                Some(4) => "#d1453b",
                Some(3) => "#eb8909",
                Some(2) => "#246fe0",
                _ => "#808080",
            };
            let late = date(&v["due_date"]).filter(|d| *d < today);
            let note = match late {
                Some(d) if Some(d) == today.pred_opt() => "from yesterday".into(),
                Some(d) => format!("since {}", short(d)),
                None => clock_time(&clean(&v["due_time"])),
            };
            Task {
                color,
                title: clean(&v["title"]),
                note,
                late: late.is_some(),
            }
        })
        .collect();
    let label = if total > items.len() {
        format!("+{} more in Tasks", total - items.len())
    } else {
        "Open Tasks".to_string()
    };
    Some(Tasks {
        total,
        title,
        items,
        more: Link {
            label,
            href: format!("{home}/dashboard/tasks"),
        },
    })
}
pub(super) fn today(
    meta: &Value,
    data: &Value,
    day: NaiveDate,
    end: NaiveDate,
    home: &str,
) -> Today {
    let weather = weather(&data["weather"], meta);
    let missing: Vec<_> = ["recovery", "weather", "tasks"]
        .into_iter()
        .filter(|&k| {
            rows(data, "failed").iter().any(|v| v == k)
                || (k == "weather" && data["weather"].is_object() && weather.is_none())
        })
        .collect();
    let note = match missing.as_slice() {
        [] => String::new(),
        [_, _, _] => "Today's details couldn't be loaded. Open Kamille to see them.".to_owned(),
        parts => format!(
            "Today's {} couldn't be loaded. Open Kamille to see {}.",
            parts.join(" and "),
            if matches!(parts, ["recovery" | "weather"]) {
                "it"
            } else {
                "them"
            }
        ),
    };
    Today {
        morning: morning(&data["morning"]),
        weather,
        tasks: tasks(rows(data, "tasks"), day, home),
        note,
        yesterday: format!("Yesterday · {}", long_day(end)),
    }
}
pub(super) fn also(data: &Value, has_morning: bool) -> Vec<String> {
    let mut lines = vec![];
    if has_morning && let Some(c) = rows(data, "cycles").last() {
        let mut bits = vec![];
        if let Some(s) = num(&c["strain"]).filter(|v| *v > 0.) {
            bits.push(format!("strain {}", tenth(s)));
        }
        if let Some(n) = c["step_count"].as_u64().filter(|n| *n > 0) {
            bits.push(plural(n as usize, "step"));
        }
        if !bits.is_empty() {
            lines.push(format!("Whoop: {}", bits.join(" · ")));
        }
    }
    for v in rows(data, "watched") {
        let mut line = format!("Watched {}", clean(&v["title"]));
        if let Some(r) = num(&v["rating"]).filter(|v| (0.0..=5.).contains(v)) {
            line += &format!(
                " · {}{}",
                "★".repeat(r as usize),
                if r.fract() >= 0.5 { "½" } else { "" }
            );
        }
        lines.push(line);
    }
    for v in rows(data, "episodes") {
        lines.push(format!(
            "Watched {} of {}",
            plural(v["count"].as_u64().unwrap_or_default() as usize, "episode"),
            clean(&v["show"])
        ));
    }
    for v in rows(data, "finished") {
        lines.push(format!("Finished {}", clean(v)));
    }
    lines
}
