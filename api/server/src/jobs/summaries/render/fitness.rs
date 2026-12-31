use super::*;

#[derive(Default)]
pub(super) struct Stats {
    pub count: usize,
    pub seconds: f64,
    pub volume: f64,
    pub distance: f64,
    pub recovery: Option<f64>,
    pub hrv: Option<f64>,
    pub steps: Option<f64>,
}
impl Stats {
    pub fn from(data: &Value) -> Self {
        let avg = |key: &str| mean(rows(data, "cycles").iter().filter_map(|v| num(&v[key])));
        Self {
            recovery: avg("recovery_score"),
            hrv: avg("hrv_rmssd"),
            steps: avg("step_count"),
            ..Self::totals(rows(data, "activities").iter())
        }
    }
    fn totals<'a>(activities: impl Iterator<Item = &'a Value>) -> Self {
        let mut s = Self::default();
        for a in activities {
            s.count += 1;
            s.seconds += positive(&a["duration"]);
            s.volume += positive(&a["volume"]);
            s.distance += positive(&a["distance"]);
        }
        s
    }
    fn details(&self, u: &Units) -> Vec<String> {
        let mut bits = vec![];
        if self.seconds > 0. {
            bits.push(duration(self.seconds));
        }
        if self.volume > 0. {
            bits.push(format!("{} lifted", u.volume(self.volume)));
        }
        if self.distance > 0. {
            bits.push(u.length(self.distance));
        }
        bits
    }
}

fn sport(a: &Value) -> String {
    let name = capitalize(clean(&a["sport"]));
    if name.is_empty() {
        "Workout".into()
    } else {
        name
    }
}
pub(super) fn title(a: &Value) -> String {
    let name = clean(&a["title"]);
    if name.is_empty() { sport(a) } else { name }
}
pub(super) fn href(a: &Value, home: &str) -> Option<String> {
    let id = text(&a["id"])?.trim();
    (!id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')))
    .then(|| format!("{home}/dashboard/fitness/workouts/{id}"))
}

pub(super) struct Workout {
    pub title: String,
    pub href: Option<String>,
    pub detail: String,
}
pub(super) struct Group {
    pub label: String,
    pub items: Vec<Workout>,
}
pub(super) struct Workouts {
    pub total: String,
    pub groups: Vec<Group>,
    pub labelled: bool,
}
fn item(a: &Value, u: &Units, home: &str) -> Workout {
    let (title, sport) = (title(a), sport(a));
    let mut bits = vec![];
    if title.to_lowercase() != sport.to_lowercase() {
        bits.push(sport);
    }
    let sec = positive(&a["duration"]);
    if sec > 0. {
        bits.push(duration(sec));
    }
    let m = positive(&a["distance"]);
    if m > 0. {
        bits.push(u.length(m));
        if sec > 0. {
            let pace = round(sec / u.distance(m));
            bits.push(format!("{}:{:02}/{}", pace / 60, pace % 60, u.distance));
        }
    }
    let climb = positive(&a["elevation"]);
    if climb > 0. {
        bits.push(if u.feet {
            format!("+{} ft", round(climb * 3.280839895))
        } else {
            format!("+{} m", round(climb))
        });
    }
    let volume = positive(&a["volume"]);
    if volume > 0. {
        bits.push(u.volume(volume));
    }
    Workout {
        title,
        href: href(a, home),
        detail: bits.join(" · "),
    }
}
pub(super) fn workouts(
    w: Period<'_>,
    data: &Value,
    stats: &Stats,
    u: &Units,
    home: &str,
) -> Workouts {
    let mut groups: Vec<Group> = vec![];
    let xs = rows(data, "activities");
    let total = if xs.is_empty() || (w.name == "daily" && xs.len() == 1) {
        String::new()
    } else {
        let mut bits = vec![plural(xs.len(), "workout")];
        bits.extend(stats.details(u));
        bits.join(" · ")
    };
    if w.name == "monthly" {
        for (start, end) in w.chunks() {
            let week = Stats::totals(
                xs.iter()
                    .filter(|a| date(&a["date"]).is_some_and(|d| (start..=end).contains(&d))),
            );
            if week.count > 0 {
                groups.push(Group {
                    label: range(start, end),
                    items: vec![Workout {
                        title: plural(week.count, "workout"),
                        href: None,
                        detail: week.details(u).join(" · "),
                    }],
                });
            }
        }
    } else {
        for a in xs {
            let label = if w.name == "weekly" {
                when(&a["date"], true)
            } else {
                String::new()
            };
            let workout = item(a, u, home);
            if let Some(last) = groups.last_mut()
                && last.label == label
            {
                last.items.push(workout);
            } else {
                groups.push(Group {
                    label,
                    items: vec![workout],
                });
            }
        }
    }
    Workouts {
        total,
        labelled: groups.iter().any(|g| !g.label.is_empty()),
        groups,
    }
}

pub(super) struct RecoveryRow {
    pub label: String,
    pub score: Option<i64>,
    pub values: [String; 5],
    pub details: Vec<String>,
    pub average: bool,
}
impl RecoveryRow {
    pub fn fill(&self) -> &'static str {
        Tone::score(self.score).fill()
    }
    fn new(label: String, cycles: &[Value], average: bool) -> Self {
        let avg = |key: &str| mean(cycles.iter().filter_map(|v| num(&v[key])));
        let integer = |key| avg(key).map(|n| round(n).to_string()).unwrap_or_default();
        let score = avg("recovery_score").map(round);
        let strain = avg("strain").map(tenth).unwrap_or_default();
        let hrv = integer("hrv_rmssd");
        let resting = integer("resting_hr");
        let performance = avg("performance")
            .map(|v| format!("{}%", round(v)))
            .unwrap_or_default();
        let hours = mean(cycles.iter().filter_map(sleep))
            .filter(|v| *v > 0.)
            .map(|m| duration(m * 60.))
            .unwrap_or_else(|| performance.clone());
        let steps = avg("step_count")
            .filter(|v| *v >= 0.)
            .map(whole)
            .unwrap_or_default();
        let mut details = vec![];
        if !strain.is_empty() {
            details.push(format!("strain {strain}"));
        }
        if !hrv.is_empty() {
            details.push(format!("HRV {hrv} ms"));
        }
        if !resting.is_empty() {
            details.push(format!("resting HR {resting}"));
        }
        if !hours.is_empty() {
            let extra = if hours != performance && !performance.is_empty() {
                format!(" ({performance})")
            } else {
                String::new()
            };
            details.push(format!("sleep {hours}{extra}"));
        }
        if !steps.is_empty() {
            details.push(format!("{steps} steps"));
        }
        Self {
            label,
            score,
            values: [strain, hrv, resting, hours, steps],
            details,
            average,
        }
    }
}
pub(super) struct Recovery {
    pub rows: Vec<RecoveryRow>,
    pub columns: Vec<(usize, &'static str)>,
    pub daily: bool,
    pub monthly: bool,
}
pub(super) fn recovery(w: Period<'_>, cycles: &[Value]) -> Recovery {
    let mut rows = vec![];
    let daily = w.name == "daily";
    let monthly = w.name == "monthly";
    if !monthly {
        for cycle in cycles {
            rows.push(RecoveryRow::new(
                when(&cycle["local_date"], !daily),
                std::slice::from_ref(cycle),
                false,
            ));
        }
    }
    if !daily && !cycles.is_empty() && (monthly || cycles.len() > 1) {
        rows.push(RecoveryRow::new("Avg".into(), cycles, true));
    }
    let columns = ["Strain", "HRV", "RHR", "Sleep", "Steps"]
        .into_iter()
        .enumerate()
        .filter(|(i, _)| rows.iter().any(|r| !r.values[*i].is_empty()))
        .collect();
    Recovery {
        rows,
        columns,
        daily,
        monthly,
    }
}
