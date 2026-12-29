use super::*;
fn link(l: &Link) -> String {
    format!("{}: {}", l.label, l.href)
}
fn note(s: &str) -> String {
    if s.is_empty() {
        String::new()
    } else {
        format!(" ({s})")
    }
}
impl Message<'_> {
    pub(super) fn plain(&self) -> String {
        let mut lines = vec![self.kicker.clone()];
        if !self.recovery.daily || self.today.is_some() {
            lines.push(self.title.clone());
        }
        lines.push(String::new());
        if let Some(t) = &self.today {
            if t.has_details() || !t.note.is_empty() {
                lines.push("Today".into());
                if let Some(m) = &t.morning {
                    let mut bits = vec![];
                    if let Some(score) = m.score {
                        bits.push(format!("Recovery {score}"));
                    }
                    if !m.detail.is_empty() {
                        bits.push(m.detail.clone());
                    }
                    lines.push(bits.join(" · "));
                }
                if let Some(w) = &t.weather {
                    lines.push(w.text.clone());
                }
                if let Some(tasks) = &t.tasks {
                    lines.push(tasks.title.clone());
                    for task in &tasks.items {
                        lines.push(format!("- {}{}", task.title, note(&task.note)));
                    }
                    lines.push(link(&tasks.more));
                }
                if !t.note.is_empty() {
                    lines.push(t.note.clone());
                }
                lines.push(String::new());
            }
            lines.extend([t.yesterday.clone(), String::new()]);
        }
        if !self.tiles.is_empty() {
            for tile in &self.tiles {
                let unit = if tile.unit.is_empty() {
                    String::new()
                } else {
                    format!(" {}", tile.unit)
                };
                lines.push(format!(
                    "{}: {}{unit}{}",
                    tile.label,
                    tile.value,
                    note(&tile.change.note)
                ));
            }
            lines.push(String::new());
        }
        if !self.highlights.is_empty() {
            lines.push("Highlights".into());
            for h in &self.highlights {
                lines.push(format!("- {}{}{}", h.prefix, h.title, h.suffix));
            }
            lines.push(String::new());
        }
        if !self.workouts.groups.is_empty() || !self.workouts.total.is_empty() {
            lines.push("Workouts".into());
            if !self.workouts.total.is_empty() {
                lines.push(self.workouts.total.clone());
            }
            for group in &self.workouts.groups {
                let prefix = if group.label.is_empty() {
                    String::new()
                } else {
                    format!("{}: ", group.label)
                };
                for item in &group.items {
                    let mut line = format!("- {prefix}{}", item.title);
                    if !item.detail.is_empty() {
                        line += &format!(" · {}", item.detail);
                    }
                    lines.push(line);
                }
            }
            lines.push(String::new());
        }
        if !self.recovery.rows.is_empty() {
            lines.push("Recovery".into());
            for row in &self.recovery.rows {
                let mut bits = vec![];
                if let Some(score) = row.score {
                    bits.push(format!("recovery {score}"));
                }
                bits.extend(row.details.iter().cloned());
                lines.push(format!("- {}: {}", row.label, bits.join(", ")));
            }
            lines.push(String::new());
        }
        let n = &self.nutrition;
        if !n.bars.is_empty() || !n.coverage.is_empty() {
            lines.push("Nutrition".into());
            if !n.coverage.is_empty() {
                lines.push(n.coverage.clone());
            }
            for bar in &n.bars {
                let mut line = format!("- {}: {}", bar.label, bar.actual);
                if let Some(pct) = bar.pct {
                    line += &format!(" of {} ({pct}%)", bar.target);
                }
                lines.push(line);
            }
            if !n.note.is_empty() {
                lines.push(n.note.clone());
            }
            lines.push(String::new());
        }
        if let Some(weight) = &self.weight {
            lines.push("Weight".into());
            let mut bits = vec![weight.value.as_str()];
            if let Some(change) = &weight.change {
                bits.push(&change.note);
            }
            if !weight.note.is_empty() {
                bits.push(&weight.note);
            }
            lines.extend([bits.join(" · "), String::new()]);
        }
        for (label, items) in [("Also", &self.also), ("Check-ins", &self.check_ins)] {
            if !items.is_empty() {
                lines.push(label.into());
                lines.extend(items.iter().map(|v| format!("- {v}")));
                lines.push(String::new());
            }
        }
        lines.push(link(&self.primary));
        if let Some(second) = &self.secondary {
            lines.push(link(second));
        }
        lines.join("\n")
    }
}
