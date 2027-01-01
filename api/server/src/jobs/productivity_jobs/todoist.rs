//! What comes from Todoist.
use super::*;

/// What a read answers when only these things are new.
pub(super) fn news(ask: &Ask, things: Value) -> Option<Reply> {
    let mut answer = json!({"sync_token":format!("after-{}", ask.job),"full_sync":false});
    for (name, value) in things.as_object().unwrap() {
        answer[name] = value.clone();
    }
    Some(Data(answer))
}
/// A Todoist with nothing new, that takes every change.
pub(super) fn quiet(ask: &Ask) -> Option<Reply> {
    match ask.what() {
        "read" => news(ask, json!({})),
        "commands" => Some(Data(accepted(ask))),
        "stats" => Some(Data(karma())),
        _ => None,
    }
}
fn karma() -> Value {
    json!({
        "karma":1234.4,"karma_trend":"up","karma_last_update":12.6,"completed_count":77,
        "karma_graph_data":[{"date":"2020-02-02","karma_avg":1200},{"date":"2020-02-01","karma_avg":1100.5},{"date":"2020-02-03","karma_avg":1230},{"date":"2020-02-04"}],
        "karma_update_reasons":[{"time":"2020-02-03T09:00:00.000000Z","new_karma":1234.4,"positive_karma":5,"negative_karma":-1,
            "positive_karma_reasons":[1,2],"negative_karma_reasons":[50]}],
        "days_items":[{"date":"2020-02-03","total_completed":2,"items":[{"id":"work","completed":2},{"id":"none","completed":0}]}],
        "week_items":[{"from":"2020-02-03","to":"2020-02-09","total_completed":2,"items":[]},
            {"from":"2020-01-27","to":"2020-02-02","total_completed":9,"items":[{"id":"work","completed":9}]}],
        "goals":{"daily_goal":5,"weekly_goal":25,"ignore_days":[7,6,9],"vacation_mode":0,"karma_disabled":1,
            "current_daily_streak":{"count":3,"start":"2020-02-01","end":"2020-02-03"},
            "max_weekly_streak":{"count":4,"start":"2020-01-06","end":"2020-02-02"}}
    })
}

/// Everything that a person can have at Todoist, as the first read gives it.
fn everything() -> Value {
    json!({
        "sync_token":"first","full_sync":true,"user":{"id":300},
        "projects":[
            // The child comes first, and only the Inbox is here already.
            {"id":"child","name":"  Plants  ","parent_id":"parent","color":"lime_green","view_style":"board","child_order":2,
                "is_favorite":true,"is_collapsed":true,"is_archived":true,"description":"Indoors"},
            {"id":"inbox-there","name":"Inbox","inbox_project":true,"color":"grey","default_order":1},
            {"id":"parent","name":"Flat","color":"unknown","view_style":"gallery","child_order":1,"is_deleted":false},
            {"id":"gone","name":"Gone","is_deleted":true}],
        "sections":[
            {"id":"kitchen","name":"Kitchen","project_id":"parent","section_order":3,"is_collapsed":true,"description":"North side"},
            {"id":"attic","name":"","project_id":"parent","section_order":1,"is_archived":true}],
        "labels":[{"id":"home-there","name":"home","color":"red","item_order":4,"is_favorite":true},{"id":9,"name":"Far","item_order":1}],
        "filters":[{"id":"urgent-there","name":"URGENT","query":"p1 & today","color":"blue","item_order":2},{"id":"bare","name":"Bare"}],
        "items":[
            {"id":"leaf","content":"Count the pots","project_id":"parent","section_id":"kitchen","parent_id":"root","child_order":1},
            {"id":"root","content":" Order soil ","description":"Two bags","project_id":"parent","section_id":"kitchen","priority":4,
                "labels":["home","","Far"],"due":{"date":"2050-03-01","string":"1 Mar","lang":"en"},"deadline":{"date":"2050-03-05","lang":"de"},
                "duration":{"amount":30,"unit":"minute"},"child_order":2,"day_order":3,"updated_at":"2020-01-02T03:04:05.000000Z"},
            {"id":"local","content":"At noon here","project_id":"inbox-there","due":{"date":"2050-03-02T12:00:00","string":"2 Mar 12:00"}},
            {"id":"fixed","content":"At noon there","project_id":"inbox-there","priority":9,
                "due":{"date":"2050-07-02T16:00:00Z","timezone":"America/New_York","string":"2 Jul 12:00"}},
            {"id":"nowhere","content":"In no known zone","project_id":"inbox-there",
                "due":{"date":"2050-07-02T16:00:00Z","timezone":"Nowhere/Town","string":"2 Jul 16:00"},"wallZone":"Asia/Tokyo"},
            {"id":"again","content":"Every other day","project_id":"inbox-there","is_collapsed":true,
                "due":{"date":"2050-03-03","string":"Every 2 days ","is_recurring":true,"lang":"en"},"duration":{"amount":0,"unit":"day"}},
            {"id":"done","content":"Done before","project_id":"inbox-there","checked":true,"completed_at":"2020-01-01T10:00:00.000000Z",
                "due":{"date":"2020-01-01"}},
            {"id":"long","content":"x".repeat(501),"project_id":"inbox-there","labels":["y".repeat(61)]},
            {"id":"lasting","content":"","project_id":"inbox-there","is_uncompletable":true,"labels":null},
            {"id":"deleted","content":"Deleted there","project_id":"inbox-there","is_deleted":true}],
        "notes":[
            {"id":"n1","item_id":"root","content":"By the door","posted_uid":300,"posted_at":"2020-01-03T00:00:00.000000Z",
                "file_attachment":{"resource_type":"image","file_name":"door.png","file_type":"image/png","file_url":"https://example.test/door.png"}},
            {"id":"n2","item_id":"root","content":"Deleted there","is_deleted":true},
            {"id":"n3","content":"On no task"},
            {"id":"n4","task_id":"leaf","content":"From someone else","posted_uid":"301","posted_at":"never"}],
        "view_options":[
            {"view_type":"TODAY","sorted_by":"PRIORITY","sort_order":"DESC","show_completed_tasks":true},
            {"view_type":"project","object_id":"parent","grouped_by":"label","sorted_by":"unknown"},
            {"view_type":"project","object_id":"inbox-there","grouped_by":"priority"},
            {"view_type":"label","object_id":"home-there","sorted_by":"due_date","sort_order":"asc"},
            {"view_type":"filter","object_id":"urgent-there","grouped_by":"project"},
            {"view_type":"project","object_id":"unknown","grouped_by":"project"}],
        "user_plan_limits":{"current":{"active_projects":300,"sections_per_project":20,"tasks_per_project":300,
            "labels_per_task":0,"activity_log_limit":-1}}
    })
}

/// As after a new connection: an Inbox, and a label and a filter that Todoist has too.
const NEW: &str = "DELETE FROM todoist_links WHERE user_id='me'; DELETE FROM task_projects WHERE user_id='me' AND NOT is_inbox;
    DELETE FROM tasks WHERE user_id='me'; DELETE FROM task_view_options WHERE user_id='me';
    DELETE FROM todoist_comments WHERE user_id='me'; DELETE FROM todoist_productivity WHERE user_id='me';
    UPDATE integration_sync_state SET cursor=NULL WHERE account_id='#a1'";

pub(super) const SITUATIONS: &[Situation] = &[
    Situation {
        name: "a first sync, and one with nothing new",
        setup: NEW,
        jobs: &[(Job::TodoistPoll, ""), (Job::TodoistPoll, "")],
        answer: |ask| match (ask.what(), ask.job) {
            ("read", 0) => Some(Data(everything())),
            _ => quiet(ask),
        },
    },
    Situation {
        name: "changes of every kind",
        setup: "",
        jobs: &[(Job::TodoistPoll, "")],
        answer: |ask| match ask.what() {
            "read" => news(ask, json!({
                "projects":[
                    {"id":"inbox","name":"Renamed inbox","inbox_project":true,"is_archived":true,"color":"teal"},
                    {"id":"garden","name":"Allotment","parent_id":null,"child_order":7,"color":"green"}],
                "sections":[{"id":"later","name":"Much later","project_id":"garden","section_order":9}],
                "labels":[{"id":"home","name":"House","color":"red"}],
                "filters":[{"id":"urgent","name":"Urgent","query":"p1 | p2","item_order":3,"is_favorite":true}],
                "items":[
                    {"id":"plumber","content":"Call both plumbers","project_id":"garden","section_id":"later","child_order":4,"priority":3},
                    {"id":"rent","content":"Pay the rent","project_id":"inbox","checked":false,"child_order":4},
                    {"id":"numbers","content":"Collect the numbers","project_id":"work","section_id":"now","parent_id":"report",
                        "child_order":2,"checked":true,"completed_at":ask.clock.at("now-60m")}],
                "notes":[{"id":"first-note","item_id":"report","content":"Three pages","posted_uid":300,"posted_at":"2020-01-03T00:00:00Z"},
                    {"id":"second-note","item_id":"report","is_deleted":true}],
                "view_options":[{"view_type":"today","sorted_by":"due_date"},{"view_type":"label","object_id":"home","is_deleted":true,"grouped_by":"label"}],
                "user_plan_limits":{"current":{"tasks_per_project":5}}
            })),
            _ => quiet(ask),
        },
    },
    Situation {
        name: "a section, a label, a filter and a task that were deleted there",
        setup: "",
        jobs: &[(Job::TodoistPoll, "")],
        answer: |ask| match ask.what() {
            "read" => news(ask, json!({
                "sections":[{"id":"now","is_deleted":true}],"labels":[{"id":"home","is_deleted":true}],
                "filters":[{"id":"urgent","is_deleted":true}],"items":[{"id":"plumber","is_deleted":true}]
            })),
            _ => quiet(ask),
        },
    },
    Situation {
        name: "the Inbox cannot be deleted from there, a project can with all below it",
        setup: "",
        jobs: &[(Job::TodoistPoll, "")],
        answer: |ask| match ask.what() {
            "read" => news(ask, json!({"projects":[{"id":"work","is_deleted":true},{"id":"inbox","is_deleted":true}]})),
            _ => quiet(ask),
        },
    },
    Situation {
        name: "a whole read without a filter and comments that are still here",
        setup: "UPDATE integration_sync_state SET cursor=cursor-'filtersSynced' WHERE account_id='#a1'",
        jobs: &[(Job::TodoistPoll, "")],
        answer: |ask| match ask.what() {
            "read" => Some(Data(json!({
                "sync_token":"whole","full_sync":true,"user":{"id":"300"},"projects":[],"sections":[],"labels":[],
                "items":[{"id":"report","content":"Write the report","project_id":"work","section_id":"now","priority":2,"labels":["Home"],
                    "due":{"date":"2050-01-03T09:00:00","string":"2050-01-03 09:00"},"child_order":1}],
                "filters":[],"notes":[{"id":"second-note","item_id":"report","content":"Send it on Monday","posted_uid":"301","posted_at":"2020-01-04T00:00:00Z"}]
            }))),
            _ => quiet(ask),
        },
    },
    Situation {
        name: "both sides changed the same things",
        // The first was changed here after Todoist, the second before it, the third is an
        // echo of a change that this side already has.
        setup: "UPDATE tasks SET content='Changed here last',version=2,updated_at='@now-10m' WHERE id='#d5';
            UPDATE tasks SET content='Changed here first',version=2,updated_at='@now-90m' WHERE id='#d3';
            UPDATE tasks SET content='Changed here',version=2,updated_at='@now-90m' WHERE id='#d2';
            UPDATE todoist_links SET remote_updated_at='@now-30m' WHERE user_id='me' AND remote_id='numbers';
            UPDATE task_view_options SET grouped_by='project',version=2 WHERE id='#21'",
        jobs: &[(Job::TodoistPoll, "")],
        answer: |ask| match ask.what() {
            "read" => {
                let at = |text| ask.clock.at(text);
                news(ask, json!({"items":[
                    {"id":"plumber","content":"Changed there","project_id":"inbox","child_order":5,"updated_at":at("now-20m")},
                    {"id":"plants","content":"Changed there","project_id":"inbox","child_order":3,"updated_at":at("now-20m")},
                    {"id":"numbers","content":"Changed there","project_id":"work","section_id":"now","parent_id":"report","updated_at":at("now-30m")}
                ],"view_options":[{"view_type":"today","sorted_by":"due_date"}]}))
            }
            _ => quiet(ask),
        },
    },
    Situation {
        name: "a repeating task that was completed here, and moves on there",
        setup: "INSERT INTO task_completions(id,user_id,task_id,content,completed_at,due_date,due_string,next_due_date,closed,created_at)
             VALUES('#13','me','#d3','Water the plants','@now-60m','2050-01-04','every day','2050-01-05',false,'@now-60m');
            UPDATE tasks SET due_date='2050-01-05',version=2,updated_at='@now-60m' WHERE id='#d3'",
        jobs: &[(Job::TodoistPoll, ""), (Job::TodoistPoll, ""), (Job::TodoistPoll, "")],
        answer: |ask| match (ask.what(), ask.job) {
            ("read", 1) => news(ask, json!({"items":[{"id":"plants","content":"Water the plants","project_id":"inbox","child_order":3,
                "due":{"date":"2050-01-06","string":"every day","is_recurring":true}}]})),
            ("read", 2) => news(ask, json!({"items":[{"id":"plants","content":"Water the plants","project_id":"inbox","child_order":3,
                "checked":true,"completed_at":"2020-01-05T00:00:00Z","due":{"date":"2050-01-06","string":"every day","is_recurring":true}}]})),
            _ => quiet(ask),
        },
    },
    Situation {
        name: "a repeating task whose next day only Todoist knows",
        setup: "INSERT INTO task_completions(id,user_id,task_id,content,completed_at,due_date,due_string,next_due_date,closed,created_at)
             VALUES('#13','me','#d3','Water the plants','@now-60m','2050-01-04','every day','2050-01-04',false,'@now-60m');
            UPDATE tasks SET version=2,updated_at='@now-60m' WHERE id='#d3'",
        jobs: &[
            (Job::TodoistPoll, ""),
            (Job::TodoistPoll, ""),
            (Job::TodoistPoll, "INSERT INTO task_completions(id,user_id,task_id,content,completed_at,due_date,due_string,next_due_date,closed,created_at)
                 VALUES('#15','me','#d3','Water the plants','@now-5m','2050-01-06','every day','2050-01-06',false,'@now-5m');
                UPDATE tasks SET version=version+1,updated_at='@now-5m' WHERE id='#d3'"),
        ],
        answer: |ask| match (ask.what(), ask.job) {
            ("read", 1 | 2) => news(ask, json!({"items":[{"id":"plants","content":"Water the plants","project_id":"inbox","child_order":3,
                "checked":ask.job == 2,"completed_at":"2020-01-05T00:00:00Z","due":{"date":"2050-01-06","string":"every day","is_recurring":true}}]})),
            _ => quiet(ask),
        },
    },
    Situation {
        name: "an answer about a project that is unknown here, so everything is read",
        setup: "",
        jobs: &[(Job::TodoistPoll, "")],
        answer: |ask| match ask.what() {
            "read" if ask.before == 0 => news(ask, json!({"items":[{"id":"lost","content":"Lost","project_id":"unknown"}]})),
            "read" => Some(Data(json!({
                "sync_token":"whole","full_sync":true,"user":{"id":300},"sections":[],"labels":[],
                "projects":[{"id":"unknown","name":"Found"}],"items":[{"id":"lost","content":"Lost","project_id":"unknown"}]
            }))),
            _ => quiet(ask),
        },
    },
    Situation {
        name: "karma that is due, without a day in it",
        setup: "UPDATE todoist_productivity SET fetched_at='@now-361m',
             stats='{\"weekLog\":{\"filled\":true,\"weeks\":[{\"week\":\"2020-01-27\",\"goal\":7,\"completed\":1},{\"week\":\"2019-12-30\",\"goal\":8,\"completed\":2}]}}'
             WHERE user_id='me'",
        // Only a scheduled sync asks for it.
        jobs: &[
            (Job::TodoistQueued(r#"{"userId":"me"}"#), ""),
            (Job::TodoistPoll, ""),
        ],
        answer: |ask| match ask.what() {
            "stats" => {
                let mut stats = karma();
                stats["days_items"] = json!([]);
                Some(Data(stats))
            }
            _ => quiet(ask),
        },
    },
];
