//! Google Calendar: the poll, a sync by hand or after a change of the selection, and
//! connecting.
use super::*;
use Job::{CalendarLink as Link, CalendarPoll as Poll, CalendarRequest as Asked};

const TABLES: &[&str] = &[
    "integration_accounts",
    "integration_credentials",
    "integration_sync_state",
    "integration_sync_runs",
    "kamille_api_sync_jobs",
    "calendar_sources",
    "calendar_events",
    "notifications",
    "app_problems",
];
/// An event with the calendar that it is from.
pub(super) const EVENTS: &str =
    "SELECT to_jsonb(e)||jsonb_build_object('source_id',s.google_calendar_id)
    FROM public.calendar_events e JOIN public.calendar_sources s ON s.id=e.source_id";
pub(super) const GROUP: Group = Group {
    name: "calendar",
    stored: include_str!("calendar.txt"),
    service: Some("google-calendar"),
    tables: TABLES,
    scenarios: SCENARIOS,
};
pub(super) const NOT_SET_UP: Group = Group {
    name: "calendar-not-set-up",
    stored: include_str!("calendar-not-set-up.txt"),
    service: Some("google-calendar"),
    tables: TABLES,
    scenarios: &[Scenario {
        name: "no credentials of the service",
        setup: "",
        jobs: &[
            (Poll, ""),
            (Asked, ASKED),
            (Asked, "calendar"),
            (Asked, ""),
            (Link, "code"),
            (Link, "unlink"),
        ],
        answer: |_| None,
    }],
};

fn items(items: Vec<Value>) -> Option<Reply> {
    Some(Data(json!({"kind":"calendar#events","items":items})))
}
fn refused(status: u16, reason: &str) -> Option<Reply> {
    let error = json!({"error":{"errors":[{"reason":reason}]}});
    Some(Refused(status, error))
}
fn primary() -> Value {
    json!({"id":"me@example.test","summary":"Mine","primary":true,"accessRole":"owner","timeZone":"Europe/Oslo","backgroundColor":"#AABBCC"})
}
fn work() -> Value {
    json!({"id":"work/a?#","summary":"Work","accessRole":"reader"})
}
fn meeting(ask: &Ask, id: &str) -> Value {
    json!({"id":id,"summary":format!("Meeting {id}"),"start":{"dateTime":ask.at(1, "09:00")},"end":{"dateTime":ask.at(1, "10:00")}})
}
/// Two calendars with one meeting each.
fn small(ask: &Ask) -> Option<Reply> {
    const SCOPES: &str = "https://www.googleapis.com/auth/calendar.calendarlist.readonly https://www.googleapis.com/auth/calendar.events.readonly";
    match ask.path {
        "users/me/calendarList" => items(vec![primary(), work()]),
        "calendars/me@example.test/events" => items(vec![meeting(ask, "one")]),
        "calendars/work%2Fa%3F%23/events" => items(vec![meeting(ask, "two")]),
        "token" => Some(Data(
            json!({"access_token":"renewed","refresh_token":"rotated","expires_in":3600,"scope":SCOPES}),
        )),
        _ => None,
    }
}

/// Pages of calendars and events, and every kind of an event, which then change.
fn everything(ask: &Ask) -> Option<Reply> {
    let changed = ask.job >= 2;
    match ask.path {
        "users/me/calendarList" => match ask.query("pageToken") {
            "" => Some(Data(json!({"nextPageToken":"two","items":[
                work(),
                {"id":"","summary":"No id"},
                {"id":"gone","summary":"Gone","accessRole":"reader","deleted":true},
                {"id":"nobody","summary":"Without a role"},
            ]}))),
            _ => {
                let mut renamed = work();
                renamed["summaryOverride"] = json!("My work");
                renamed["backgroundColor"] = json!("red");
                let new = json!({"id":"new","accessRole":"writer"});
                let all = vec![primary(), renamed, new];
                items(all.into_iter().take(if changed { 2 } else { 3 }).collect())
            }
        },
        "calendars/me@example.test/events" if changed => {
            let mut moved = meeting(ask, "one");
            moved["start"] = json!({"dateTime":ask.at(2, "09:00")});
            items(vec![moved, meeting(ask, "zero")])
        }
        "calendars/me@example.test/events" => match ask.query("pageToken") {
            "" => Some(Data(
                json!({"kind":"calendar#events","nextPageToken":"two"}),
            )),
            "two" => {
                let (at, day) = (|day, time| ask.at(day, time), |day| ask.day(day));
                let all = json!([
                    meeting(ask, "one"),
                    {"id":"day","summary":" A day ","start":{"date":day(3)},"end":{"date":day(5)},"location":"Here, https://example.test/private ",
                        "htmlLink":"https://calendar.google.com/event","transparency":"transparent","description":"never-return",
                        "attendees":[{"self":true,"responseStatus":"tentative","email":"never-return"}]},
                    {"id":"no end","start":{"date":day(4)},"htmlLink":"https://example.test/event"},
                    {"id":"backwards","start":{"dateTime":at(4, "12:00")},"end":{"dateTime":at(4, "11:00")},"status":"tentative"},
                    {"id":"cancelled","status":"cancelled","start":{"date":day(4)}},
                    {"id":"declined","start":{"date":day(4)},"attendees":[{"self":true,"responseStatus":"declined"}]},
                    {"id":"place","eventType":"workingLocation","start":{"date":day(4)}},
                    {"id":"never","summary":"No start"},
                ]);
                let Value::Array(all) = all else {
                    return None;
                };
                Some(Data(json!({"items":all,"nextPageToken":""})))
            }
            _ => None,
        },
        _ => small(ask),
    }
}

/// What is read: the first calendar, and one that the service no longer has.
const SELECTED: &str = "INSERT INTO calendar_sources(account_id,user_id,google_calendar_id,name,is_primary,access_role,selected,created_at,updated_at)
      SELECT id,'me',google,name,google LIKE 'me%','owner',true,current_date-9,current_date-9 FROM integration_accounts,
        (VALUES('me@example.test','Old name'),('closed','Closed')) v(google,name);
    INSERT INTO calendar_events(source_id,user_id,google_event_id,title,all_day,start_date,end_date,busy,status,created_at,updated_at)
      SELECT id,'me','over','Over',true,current_date-8,current_date-7,true,'confirmed',current_date-9,current_date-9 FROM calendar_sources";
/// Both calendars of the small account.
const BOTH: &str = "INSERT INTO calendar_sources(account_id,user_id,google_calendar_id,name,color,is_primary,access_role,time_zone,selected,created_at,updated_at)
      SELECT id,'me',google,name,color,google LIKE 'me%',role,zone,true,current_date-9,current_date-9 FROM integration_accounts,
        (VALUES('me@example.test','Mine','#aabbcc','owner','Europe/Oslo'),('work/a?#','Work',NULL,'reader',NULL)) v(google,name,color,role,zone)";
const SELECT_WORK: &str =
    "UPDATE calendar_sources SET selected=true WHERE google_calendar_id LIKE 'work%'";
const UNSELECT_MINE: &str = "UPDATE calendar_sources SET selected=false WHERE is_primary";
const LEFT: &str = "UPDATE integration_accounts SET status='revoked'";
const FAILED_BEFORE: &str = "UPDATE integration_accounts SET status='connected'";
const RUNNING: &str = "INSERT INTO integration_sync_runs(account_id,status,trigger,started_at,created_at,updated_at)
    SELECT id,'running','scheduled',(now() AT TIME ZONE 'UTC')-interval '1 minute',current_date,current_date FROM integration_accounts";
const STUCK: &str = "UPDATE integration_sync_runs SET started_at=current_date-1";

const SCENARIOS: &[Scenario] = &[
    Scenario {
        name: "everything, nothing new, changes by hand, and a new selection",
        setup: SELECTED,
        jobs: &[
            (Poll, ""),
            (Poll, ""),
            (Asked, ASKED),
            (Asked, "calendar"),
            (Asked, ""),
        ],
        answer: everything,
    },
    Scenario {
        name: "access that ended before the sync and again during it",
        setup: BOTH,
        jobs: &[(Poll, EXPIRED)],
        answer: |ask| match ask.path {
            "token" if ask.before == 0 => Some(Data(
                json!({"access_token":"second","expires_in":1800.5,"token_type":"Other"}),
            )),
            "calendars/me@example.test/events" if ask.token == "Bearer second" => Some(Status(401)),
            _ => small(ask),
        },
    },
    Scenario {
        name: "access that stays refused",
        setup: "",
        jobs: &[(Poll, ""), (Poll, "")],
        answer: |ask| match ask.path {
            "users/me/calendarList" => Some(Status(401)),
            _ => small(ask),
        },
    },
    Scenario {
        name: "access that cannot be renewed: an error of ours, odd answers, and then no more",
        setup: EXPIRED,
        jobs: &[(Poll, ""), (Poll, ""), (Poll, ""), (Poll, "")],
        answer: |ask| match (ask.path, ask.job) {
            ("token", 0) => Some(Refused(400, json!({"error":"invalid_client"}))),
            ("token", 1) => Some(Data(json!({"access_token":"","expires_in":3600}))),
            ("token", 2) => Some(Data(json!({"access_token":"endless","expires_in":86401}))),
            ("token", _) => Some(Refused(400, json!({"error":"invalid_grant"}))),
            _ => small(ask),
        },
    },
    Scenario {
        name: "an account without a token to renew its access",
        setup: "UPDATE integration_credentials SET refresh_token_enc=NULL",
        jobs: &[(Poll, "")],
        answer: |_| None,
    },
    Scenario {
        name: "too many requests, and a quota, with a long time to wait",
        setup: "",
        jobs: &[(Poll, ""), (Asked, ASKED)],
        answer: |ask| match ask.job {
            0 => Some(Wait(429, "11", json!({}))),
            _ => Some(Wait(
                403,
                "3600",
                json!({"error":{"status":"RESOURCE_EXHAUSTED"}}),
            )),
        },
    },
    Scenario {
        name: "too many requests and an error, each of which is over soon",
        setup: BOTH,
        jobs: &[(Poll, "")],
        answer: |ask| match ask.path {
            "users/me/calendarList" if ask.before == 0 => Some(Wait(429, "1", json!({}))),
            "calendars/me@example.test/events" if ask.before == 0 => Some(Status(503)),
            _ => small(ask),
        },
    },
    Scenario {
        name: "no answer in time, and then one",
        setup: "",
        jobs: &[(Poll, "")],
        answer: |ask| match ask.path {
            "users/me/calendarList" if ask.before == 0 => Some(Slow),
            _ => small(ask),
        },
    },
    Scenario {
        name: "an interface that is switched off",
        setup: "",
        jobs: &[(Poll, ""), (Poll, "")],
        answer: |_| refused(403, "accessNotConfigured"),
    },
    Scenario {
        name: "access without the right to read",
        setup: "",
        jobs: &[(Poll, "")],
        answer: |_| refused(403, "insufficientPermissions"),
    },
    Scenario {
        name: "one calendar that is refused, beside one that works",
        setup: BOTH,
        jobs: &[(Poll, "")],
        answer: |ask| match ask.path {
            "calendars/me@example.test/events" => Some(Status(404)),
            _ => small(ask),
        },
    },
    Scenario {
        name: "answers that are wrong: no first calendar, no list, no page, no JSON, and somewhere else",
        setup: BOTH,
        jobs: &[(Poll, ""), (Poll, ""), (Poll, ""), (Poll, ""), (Poll, "")],
        answer: |ask| match (ask.path, ask.job) {
            ("users/me/calendarList", 0) => items(vec![work()]),
            ("users/me/calendarList", 1) => Some(Data(json!({"items":{}}))),
            ("users/me/calendarList", 2) => Some(Data(json!({"items":[],"nextPageToken":2}))),
            ("calendars/me@example.test/events", 3) => Some(Broken),
            ("calendars/me@example.test/events", 4) => Some(Moved(
                "/www.googleapis.com/calendar/v3/users/me/calendarList",
            )),
            _ => small(ask),
        },
    },
    Scenario {
        name: "events that are no answer, and pages without an end",
        setup: BOTH,
        jobs: &[(Poll, ""), (Poll, "")],
        answer: |ask| match (ask.path, ask.job) {
            ("calendars/me@example.test/events", 0) => Some(Data(json!({"kind":"other"}))),
            ("calendars/me@example.test/events", _) => {
                Some(Data(json!({"items":[],"nextPageToken":"again"})))
            }
            _ => small(ask),
        },
    },
    Scenario {
        name: "two accounts, of which the first fails twice and then works",
        setup: TWIN,
        jobs: &[(Poll, ""), (Poll, SEEN), (Poll, "")],
        answer: |ask| match ask.path {
            "users/me/calendarList" if ask.before == 0 && ask.job < 2 => Some(Status(400)),
            _ => small(ask),
        },
    },
    Scenario {
        name: "a selection that changes during the sync",
        setup: BOTH,
        jobs: &[(Poll, UNSELECT_MINE)],
        answer: |ask| match ask.path {
            "calendars/work%2Fa%3F%23/events" => Some(Meanwhile(
                "UPDATE calendar_sources SET selected=NOT selected",
                json!({"items":[meeting(ask, "two")]}),
            )),
            _ => small(ask),
        },
    },
    Scenario {
        name: "a calendar that is added to the selection during the sync",
        setup: SELECTED,
        jobs: &[(Poll, "")],
        answer: |ask| match ask.path {
            "calendars/me@example.test/events" => Some(Meanwhile(
                SELECT_WORK,
                json!({"items":[meeting(ask, "one")]}),
            )),
            _ => small(ask),
        },
    },
    Scenario {
        name: "a person who connects again during the sync",
        setup: BOTH,
        jobs: &[(Poll, "")],
        answer: |ask| match ask.path {
            "calendars/me@example.test/events" => Some(Meanwhile(CONNECTED, json!({"items":[]}))),
            _ => small(ask),
        },
    },
    Scenario {
        name: "a person who disconnects during the sync that a selection asked for",
        setup: BOTH,
        jobs: &[(Asked, "calendar")],
        answer: |ask| match ask.path {
            "calendars/me@example.test/events" => Some(Meanwhile(LEFT, json!({"items":[]}))),
            _ => small(ask),
        },
    },
    Scenario {
        name: "a selection whose sync fails",
        setup: BOTH,
        jobs: &[(Asked, "calendar"), (Asked, "calendar")],
        answer: |ask| match (ask.path, ask.job) {
            ("calendars/me@example.test/events", 0) => Some(Status(400)),
            _ => small(ask),
        },
    },
    Scenario {
        name: "another run of the same account, until it is stuck",
        setup: RUNNING,
        jobs: &[(Poll, ""), (Asked, "calendar"), (Poll, STUCK)],
        answer: small,
    },
    Scenario {
        name: "accounts that are not read: without the switch, or after the access ended",
        setup: "DELETE FROM account_feature_flags",
        jobs: &[
            (Poll, ""),
            (Asked, ASKED),
            (Link, "code"),
            (
                Poll,
                "INSERT INTO account_feature_flags(user_id,flag,enabled_at) VALUES('me','google_calendar',now()); UPDATE integration_accounts SET status='error'",
            ),
            (Poll, FAILED_BEFORE),
        ],
        answer: small,
    },
    Scenario {
        name: "connecting, and again with the same account",
        setup: "DELETE FROM integration_accounts",
        jobs: &[(Link, ""), (Link, "code"), (Link, "code")],
        answer: small,
    },
    Scenario {
        name: "connecting another account, which has other calendars",
        setup: SELECTED,
        jobs: &[(Link, "code")],
        answer: small,
    },
    Scenario {
        name: "connecting, and a first sync that fails",
        setup: "DELETE FROM integration_accounts",
        jobs: &[(Link, "code")],
        answer: |ask| match ask.path {
            "calendars/me@example.test/events" => Some(Status(400)),
            _ => small(ask),
        },
    },
    Scenario {
        name: "disconnecting twice, and connecting again",
        setup: SELECTED,
        jobs: &[(Link, "unlink"), (Link, "unlink"), (Link, "code")],
        answer: small,
    },
    Scenario {
        name: "connections that fail",
        setup: "",
        jobs: &[
            (Link, "code"),
            (Link, "code"),
            (Link, "code"),
            (Link, "code"),
            (Link, "code"),
            (Link, "code"),
            (Link, "someone else"),
            (Link, "short"),
            (Link, "x\u{1}"),
        ],
        answer: |ask| {
            let scopes = |mut reply: Value| {
                if let Some(Data(whole)) = small(ask) {
                    reply["scope"] = whole["scope"].clone();
                }
                Some(Data(reply))
            };
            match (ask.path, ask.job) {
                ("token", 0) => Some(Refused(400, json!({"error":"invalid_grant"}))),
                ("token", 1) => Some(Data(
                    json!({"access_token":"a","refresh_token":"b","expires_in":3600,
                    "scope":"https://www.googleapis.com/auth/calendar.events.readonly"}),
                )),
                ("token", 2) => scopes(json!({"access_token":"a","expires_in":3600})),
                ("token", 3) => {
                    scopes(json!({"access_token":"a","refresh_token":"b","expires_in":0}))
                }
                ("users/me/calendarList", 4) => refused(403, "SERVICE_DISABLED"),
                ("users/me/calendarList", 5) => {
                    let mut second = primary();
                    second["id"] = json!("second");
                    items(vec![primary(), second])
                }
                _ => small(ask),
            }
        },
    },
];
