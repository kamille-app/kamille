use super::*;
use serde_json::json;
use std::{fs, path::PathBuf};

const HOME: &str = "https://kamille.app";
// Subject and plain text captured from the React Email summary's original
// buildSummaryView and summaryViewText, using the synthetic window here.
const CASES: [(&str, &str); 3] = [
    ("daily", include_str!("fixtures/daily.txt")),
    ("weekly", include_str!("fixtures/weekly.txt")),
    ("monthly", include_str!("fixtures/monthly.txt")),
];

fn fixture(cadence: &str) -> (String, Message<'static>) {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/window.json")).unwrap();
    let meta = &fixture["meta"];
    let mut data = fixture["data"].clone();
    let period = Period::before(cadence, date(&meta["date"]).unwrap()).unwrap();
    for (key, day) in [
        ("activities", "date"),
        ("cycles", "local_date"),
        ("meals", "local_date"),
        ("weight", "day"),
        ("checkins", "day"),
    ] {
        data[key]
            .as_array_mut()
            .unwrap()
            .retain(|v| date(&v[day]).is_some_and(|d| (period.start..=period.end).contains(&d)));
    }
    build(HOME, meta, period, &data, &fixture["previous"])
}

#[test]
fn matches_original_subject_text_links_and_email_theme() {
    for (cadence, expected) in CASES {
        let (subject, view) = fixture(cadence);
        assert_eq!(format!("{subject}\n\n{}\n", view.plain()), expected);
        let html = view.render().unwrap();
        for fact in [
            "<meta content=\"light dark\" name=\"color-scheme\"",
            "@media (prefers-color-scheme: dark)",
            "[data-ogsc] .k-card",
            "[data-ogsb] .k-rule",
            ".k-body>table>tbody>tr>td{background-color:#090d16",
            "max-width:560px",
            "@media only screen and (max-width:600px)",
            "padding:24px 20px !important",
            "class=\"k-button\"",
            "mso-text-raise:9px",
            "Kamille · Life, in context.",
            "https://kamille.app/dashboard/settings/notifications",
            "Email settings",
            "background-color:#dc2626;border-radius:4px 0 0 4px",
            "background-color:#eab308;border-radius:4px;",
            "height:8px",
            r##"<span class="k-fg" style="color:#131b29;font-weight:600">"##,
            "https://kamille.app/dashboard/fitness/workouts/may-31",
        ] {
            assert!(html.contains(fact), "{cadence}: {fact}");
        }
        assert!(html.contains(&format!("<title>{}</title>", view.preview)));
        assert!(html.len() < 102_400);
        if cadence == "daily" {
            for fact in [
                "Good morning, Jamie",
                "background-color:#dcfce7",
                "RECOVERY",
                "🌧️ Light rain",
                "color:#d1453b",
                "from yesterday",
                "3:00 pm",
                "+2 more in Tasks →",
                "★★★★½",
                "/dashboard/nutrition",
                "/dashboard/tasks",
            ] {
                assert!(html.contains(fact), "{fact}");
            }
            assert!(!html.contains(">Recovery</h2>"));
        } else {
            for fact in [
                "Bars: recovery · dots: workouts · %: calories vs target",
                "background-color:#16a34a;border-radius:4px 4px 0 0",
                "See your",
                "/dashboard/analytics",
                "▲",
                "Biggest session: ",
                "HRV",
                "RHR",
                "Steps",
            ] {
                assert!(html.contains(fact), "{cadence}: {fact}");
            }
            assert!(!html.contains("library holds"));
            let weekly = cadence == "weekly";
            assert_eq!(
                html.matches("height:48px;").count(),
                if weekly { 7 } else { 5 }
            );
            assert!(html.contains(if weekly { "Day by day" } else { "Week by week" }));
            assert_eq!(html.contains("●●"), weekly);
            assert_eq!(html.contains("border-top:2px solid #e1e5ea"), weekly);
            assert_eq!(html.contains(">Day</td>"), weekly);
        }
    }
}

#[test]
fn escape_text_reject_unsafe_workout_links_and_preserve_metric_units() {
    let meta = json!({"date":"2026-03-01","first":"<script>","temperature":"c"});
    let w = Period::before("daily", date(&meta["date"]).unwrap()).unwrap();
    let data = json!({"activities":[{"id":"../unsafe","title":"Park\r\nloop","duration":3600,"distance":10000,"elevation":75,"volume":2000}],
        "tasks":[{"title":"A&B <test>","due_date":"2026-02-22"}],"weather":{"low":0,"high":10,"precipitation":3},
        "cycles":[{"local_date":"2026-02-28","step_count":12345,"in_bed_milli":28800000,"awake_milli":1800000,"performance":83}],
        "meals":[{"fasting":true}],"weight":[{"value":72}],"failed":["recovery"]});
    let (subject, view) = build("http://127.0.0.1:3000", &meta, w, &data, &Value::Null);
    assert_eq!(subject, "Your Kamille day: 1 task · Park loop");
    let html = view.render().unwrap();
    let plain = view.plain();
    for fact in [
        "7h 30m (83%)",
        "12,345 steps",
        "10.0 km · 6:00/km · +75 m · 2,000 kg",
        "10° / 0° · 3 mm of rain",
        "Fasting day",
        "72.0 kg",
        "since Feb 22",
        "http://127.0.0.1:3000/dashboard/tasks",
    ] {
        assert!(html.contains(fact) && plain.contains(fact), "{fact}");
    }
    assert!(plain.contains("A&B <test>") && plain.contains("Today's recovery couldn't be loaded."));
    assert!(!html.contains("<script>") && !html.contains("<test>") && !html.contains("../unsafe"));
    assert!(!html.contains("height:8px;"));
}

#[test]
fn missing_days_are_gaps_and_an_empty_prior_period_is_not_a_failed_load() {
    let w = Period::before("weekly", "2026-01-05".parse().unwrap()).unwrap();
    let data = json!({"cycles":[{"local_date":"2026-01-02","recovery_score":33}],"activities":[{"date":"2026-01-03","sport":"walk"}]});
    let (_, v) = build(HOME, &Value::Null, w, &data, &Value::Null);
    assert_eq!(v.kicker, "Your Kamille week · Dec 29, 2025 – Jan 4, 2026");
    assert!(!v.plain().contains("vs last week"));
    let html = v.render().unwrap();
    assert_eq!(html.matches("background-color:#c9d2dd").count(), 6);
    assert!(!html.contains("%: calories") && !html.contains("RHR"));
    assert!(html.contains("background-color:#dc2626;border-radius:4px 4px 0 0"));
    let (_, v) = build(HOME, &Value::Null, w, &data, &json!({}));
    assert!(v.plain().contains("▲ 1 vs last week"));
}

#[test]
fn daily_without_a_brief_and_partial_weather() {
    let w = Period::before("daily", "2026-01-05".parse().unwrap()).unwrap();
    let data = json!({"weather":{"place":"Brooklyn"},"cycles":[{"local_date":"2026-01-04","recovery_score":72}]});
    let (subject, v) = build(HOME, &Value::Null, w, &data, &Value::Null);
    assert_eq!(subject, "Your Kamille day: recovery 72");
    assert!(!v.plain().contains("Today"));
    assert_eq!(v.title, "Your Kamille day");
    let (_, v) = build(HOME, &json!({"date":"2026-01-05"}), w, &data, &Value::Null);
    assert!(
        v.plain()
            .contains("Today's weather couldn't be loaded. Open Kamille to see it.")
    );
}

/// From api/, run cargo test --features native-auth --lib summary_previews -- --ignored
/// to inspect all three multipart messages locally. This never queries user
/// data, claims a delivery, loads provider configuration or contacts a mailer.
#[test]
#[ignore = "writes synthetic HTML and plain-text previews to target/summary-previews"]
fn summary_previews() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/summary-previews");
    fs::create_dir_all(&dir).unwrap();
    for (cadence, _) in CASES {
        let (subject, v) = fixture(cadence);
        fs::write(dir.join(format!("{cadence}.html")), v.render().unwrap()).unwrap();
        fs::write(
            dir.join(format!("{cadence}.txt")),
            format!("{subject}\n\n{}\n", v.plain()),
        )
        .unwrap();
    }
}

#[test]
fn display_rounding_matches_the_original_on_ties() {
    assert_eq!(round(-1.5), -1);
    assert_eq!(round(0.49999999999999994), 0);
    assert_eq!(tenth(74.25), "74.3");
    assert_eq!(tenth(74.75), "74.8");
    assert_eq!(tenth(2.55), "2.5");
}
