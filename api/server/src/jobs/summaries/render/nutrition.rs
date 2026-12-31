use super::*;

#[derive(Default)]
pub(super) struct Nutrition {
    pub coverage: String,
    pub bars: Vec<Bar>,
    pub note: String,
    pub calories: Option<f64>,
    pub target: f64,
}
pub(super) struct Bar {
    pub label: &'static str,
    pub actual: String,
    pub target: String,
    pub pct: Option<i64>,
    pub tone: Tone,
}
impl Bar {
    pub fn fill(&self) -> &'static str {
        if self.tone == Tone::Neutral {
            "#005dcc"
        } else {
            self.tone.fill()
        }
    }
    pub fn color(&self) -> &'static str {
        if self.tone == Tone::Neutral {
            "#131b29"
        } else {
            self.tone.color()
        }
    }
    pub fn width(&self) -> i64 {
        self.pct.unwrap_or_default().clamp(0, 100)
    }
}
pub(super) fn nutrition(data: &Value, w: Period<'_>, u: &Units) -> Nutrition {
    let days = rows(data, "meals");
    if days.is_empty() {
        return Nutrition::default();
    }
    let intake: Vec<_> = days.iter().filter(|v| v["fasting"] != true).collect();
    let fasting = days.len() - intake.len();
    let coverage = if w.name == "daily" {
        if fasting > 0 {
            "Fasting day".into()
        } else {
            String::new()
        }
    } else {
        let mut line = format!(
            "Logged {} of {}",
            days.len(),
            plural(w.days().max(days.len()), "day")
        );
        if fasting > 0 {
            line += &format!(" · {}", plural(fasting, "fasting day"));
        }
        line
    };
    let mut n = Nutrition {
        coverage,
        target: positive(&data["targets"]["calories"]),
        ..Default::default()
    };
    let goal = positive(&data["goal"]["weight"]);
    if goal > 0. {
        n.note = format!("Goal weight {}", u.weight(goal));
    }
    if intake.is_empty() {
        return n;
    }
    for key in ["calories", "protein", "carbs", "fat", "fiber"] {
        let total: f64 = intake
            .iter()
            .map(|v| num(&v[key]).unwrap_or_default())
            .sum();
        let actual = total / intake.len() as f64;
        let target = if n.target > 0. {
            positive(&data["targets"][key])
        } else {
            0.
        };
        if key == "fiber" && round(total) <= 0 && target == 0. {
            continue;
        }
        let pct = (target > 0.).then(|| round(actual / target * 100.));
        let tone = match (key, pct) {
            ("calories", Some(p)) if !(90..=110).contains(&p) => Tone::Warn,
            ("protein" | "fiber", Some(..=89)) => Tone::Bad,
            ("carbs" | "fat", Some(111..)) => Tone::Warn,
            _ => Tone::Neutral,
        };
        let label = match key {
            "calories" => {
                n.calories = Some(actual);
                "Calories"
            }
            "protein" => "Protein",
            "carbs" => "Carbs",
            "fat" => "Fat",
            _ => "Fiber",
        };
        let amount = |v| {
            if key == "calories" {
                whole(v)
            } else {
                format!("{}g", round(v))
            }
        };
        n.bars.push(Bar {
            label,
            actual: amount(actual),
            target: if target > 0. {
                amount(target)
            } else {
                String::new()
            },
            pct,
            tone,
        });
    }
    n
}

pub(super) struct Weight {
    pub latest: String,
    pub value: String,
    pub change: Option<Change>,
    pub note: String,
}
pub(super) fn weight(data: &Value, daily: bool, u: &Units) -> Option<Weight> {
    let values: Vec<_> = rows(data, "weight")
        .iter()
        .filter_map(|v| num(&v["value"]).filter(|kg| *kg > 0.))
        .collect();
    let last = *values.last()?;
    let latest = tenth(u.mass(last));
    let mut value = u.weight(last);
    let mut note = String::new();
    let mut change = None;
    if !daily && values.len() > 1 {
        let first = values[0];
        value = format!("{} → {value}", tenth(u.mass(first)));
        note = plural(values.len(), "weigh-in");
        let delta = round(u.mass(last - first) * 10.);
        let mut c = Change {
            note: "no change".into(),
            ..Default::default()
        };
        if delta != 0 {
            c.note = format!(
                "{}{:.1}",
                if delta > 0 { "+" } else { "−" },
                delta.unsigned_abs() as f64 / 10.
            );
            if !rows(data, "meals").is_empty() {
                c.tone = match text(&data["goal"]["type"]) {
                    Some("gain") if delta > 0 => Tone::Good,
                    Some("lose") if delta < 0 => Tone::Good,
                    Some("gain" | "lose") => Tone::Bad,
                    _ => Tone::Neutral,
                };
            }
        }
        change = Some(c);
    }
    Some(Weight {
        latest,
        value,
        change,
        note,
    })
}

pub(super) fn check_ins(data: &Value, u: &Units) -> Vec<String> {
    rows(data, "checkins")
        .iter()
        .filter_map(|v| {
            let day = date(&v["day"])?;
            let status = capitalize(clean(&v["status"]));
            let mut bits = vec![if status.is_empty() {
                "Check-in".to_string()
            } else {
                status
            }];
            let trend = positive(&v["trend"]);
            if trend > 0. {
                bits.push(format!("trend {}", u.weight(trend)));
            }
            for (k, label) in [("logged", "logged day"), ("weighed", "weigh-in")] {
                if let Some(n) = v[k].as_u64() {
                    bits.push(plural(n as usize, label));
                }
            }
            Some(format!("{}: {}", short(day), bits.join(" · ")))
        })
        .collect()
}
