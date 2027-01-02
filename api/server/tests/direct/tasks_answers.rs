//! Every answer of the task routes, whole, for an account with many lists, a friend of
//! it with a few tasks, one whose rows are alike, one with repeating tasks, and one that never opened the tasks. None has Todoist here.
use super::{
    Answers, Setup,
    productivity::{Day, Step, prepare, send},
};
use crate::direct_sharing::{Person, Way, body};
use chrono::{DateTime, Utc};
use reqwest::Method;
use serde_json::{Value, json};

const FIXTURE: &str = include_str!("tasks_answers.sql");

/// What the website reads. The words in capitals are explained at `Day::fill`.
const WEB: [&str; 62] = [
    "tasks",
    "tasks?view=inbox",
    "tasks?view=inbox&completed=true",
    "tasks?view=inbox&completed=maybe",
    "tasks?view=project&projectId=PROJECT2",
    "tasks?view=project&projectId=PROJECT2&completed=true",
    "tasks?view=project&projectId=PROJECT5",
    "tasks?view=project&projectId=PROJECT6",
    "tasks?view=project&projectId=PROJECT22",
    "tasks?view=project",
    "tasks?view=label&label=quick",
    "tasks?view=label&label=quick&completed=true",
    "tasks?view=label&label=two%20words",
    "tasks?view=subtasks&parentTaskId=TASK2",
    "tasks?view=subtasks&parentTaskId=TASK31",
    "tasks?view=today&today=TODAY",
    "tasks?view=today",
    "tasks?view=upcoming&today=TODAY",
    "tasks/TASK1",
    "tasks/TASK2",
    "tasks/TASK9",
    "tasks/TASK12",
    "tasks/TASK31",
    "tasks/unknown",
    "tasks/TASK1/comments",
    "tasks/TASK31/comments",
    "tasks/changes",
    "tasks/completions",
    "tasks/completions?limit=2",
    "tasks/completions?taskId=TASK6",
    "tasks/completions?projectId=PROJECT2",
    "tasks/completions?projectId=PROJECT22",
    "tasks/completions?since=2026-03-02T23:30:00.000Z&until=2026-03-04T08:09:10.123Z",
    "tasks/completions?since=yesterday",
    "tasks/filters",
    "tasks/filters/FILTER1/tasks",
    "tasks/filters/FILTER1/tasks?today=TODAY",
    "tasks/filters/FILTER2/tasks?today=TODAY",
    "tasks/filters/FILTER3/tasks?today=TODAY",
    "tasks/filters/FILTER4/tasks?today=TODAY",
    "tasks/filters/FILTER5/tasks?today=TODAY",
    "tasks/filters/FILTER21/tasks?today=TODAY",
    "tasks/history",
    "tasks/history?projectId=PROJECT2",
    "tasks/history?events=task:completed,task:deleted",
    "tasks/history?events=task:moved",
    "tasks/history?events=nothing",
    "tasks/history?since=2026-03-02T23:30:00.000Z&until=2026-03-04T08:09:10.123Z",
    "tasks/history?cursor=WEBPAGE",
    "tasks/history?cursor=k:broken",
    "tasks/karma",
    "tasks/labels",
    "tasks/projects",
    "tasks/search",
    "tasks/search?q=paint",
    "tasks/search?q=Water%20the%20plants",
    "tasks/search?q=garden%20water",
    "tasks/search?q=plumbr",
    "tasks/sections",
    "tasks/sections?projectId=PROJECT2",
    "tasks/sections?projectId=two",
    "tasks/view-options",
];

/// What the app reads.
const APP: [&str; 60] = [
    "tasks/today",
    "tasks/today?timeZone=Europe/Nowhere",
    "tasks/upcoming",
    "tasks/upcoming?days=61&from=soon",
    "tasks/inbox",
    "tasks/overview",
    "tasks/TASK1",
    "tasks/TASK2",
    "tasks/TASK9",
    "tasks/TASK12",
    "tasks/TASK31",
    "tasks/TASK1/comments",
    "tasks/TASK31/comments",
    "tasks/projects/PROJECT2",
    "tasks/projects/PROJECT3",
    "tasks/projects/PROJECT5",
    "tasks/projects/PROJECT6",
    "tasks/projects/PROJECT22",
    "tasks/labels/LABEL1",
    "tasks/labels/LABEL4",
    "tasks/labels/LABEL21",
    "tasks/filters/FILTER1",
    "tasks/filters/FILTER2",
    "tasks/filters/FILTER3",
    "tasks/filters/FILTER4",
    "tasks/filters/FILTER5",
    "tasks/filters/FILTER21",
    "tasks/changes",
    "tasks/changes?cursor=broken",
    "tasks/completions",
    "tasks/completions?limit=2",
    "tasks/completions?cursor=DONEPAGE",
    "tasks/completions?taskId=TASK6",
    "tasks/completions?projectId=PROJECT2",
    "tasks/completions?projectId=PROJECT22",
    "tasks/completions?since=2026-03-02T23:30:00.000Z&until=2026-03-04T08:09:10.123Z",
    "tasks/completions?since=yesterday&limit=0",
    "tasks/completed",
    "tasks/completed?limit=2",
    "tasks/completed?cursor=CHECKEDPAGE",
    "tasks/completed?projectId=PROJECT2",
    "tasks/completed?labelId=LABEL1",
    "tasks/completed?labelId=LABEL21",
    "tasks/completed?limit=x&cursor=y",
    "tasks/history",
    "tasks/history?projectId=PROJECT2",
    "tasks/history?cursor=APPPAGE",
    "tasks/history?events=nothing&cursor=broken&since=yesterday",
    "tasks/search?q=paint&limit=3",
    "tasks/search?q=Garden",
    "tasks/search?limit=0",
    "tasks/statistics?from=2026-03-01T00:00:00.000Z&to=2026-03-05T00:00:00.000Z&timeZone=Asia/Tokyo&interval=day",
    "tasks/statistics?from=2026-02-14T00:00:00.000Z&to=2026-03-08T00:00:00.000Z&timeZone=UTC",
    "tasks/statistics?to=2026-03-31T00:00:00.000Z&timeZone=UTC&interval=month",
    "tasks/statistics?interval=year&from=x",
    "tasks/statistics?from=2026-03-05T00:00:00.000Z&to=2026-03-01T00:00:00.000Z&timeZone=UTC",
    "tasks/productivity",
    "tasks/view-options",
    "tasks/quick-add?text=Stretch%20every%20day%20at%207am%20%23nowhere%20@new&ignore=recurrence:every%20day%20at%207am",
    "tasks/quick-add",
];

/// The cursors of a page in the middle. Each names a row whose time another row has too.
fn page(path: &str) -> String {
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    let encoded = |value: Value| URL_SAFE_NO_PAD.encode(value.to_string());
    let at = "2026-03-04 08:09:10.123456";
    let id = |kind: u8, n: u8| format!("{kind}000000-0000-4000-8000-{n:012}");
    let local = json!({"at":"2026-03-04T08:09:10.123Z","id":format!("c:{}", id(76, 4))});
    let local = format!("k:{}", encoded(local));
    path.replace("WEBPAGE", &local)
        .replace("APPPAGE", &encoded(json!(["task-history", local])))
        .replace(
            "DONEPAGE",
            &encoded(json!(["task-completions", at, id(76, 4)])),
        )
        .replace(
            "CHECKEDPAGE",
            &encoded(json!(["completed-tasks", at, id(73, 17)])),
        )
}

/// The changes of the website. Each comes after the ones before it, so that the same
/// one can meet a task in another state.
fn web_steps() -> Vec<Step> {
    let of = |method: Method, path, sent| (Way::Web, method, path, None, sent);
    let post = |path, sent| of(Method::POST, path, sent);
    let patch = |path, sent| of(Method::PATCH, path, sent);
    let delete = |path| of(Method::DELETE, path, Value::Null);
    vec![
        // Tasks
        post("tasks", json!({})),
        post("tasks", json!({"content":"  Short  "})),
        post(
            "tasks",
            json!({"content":"Everything","description":"All of it","projectId":"PROJECT2",
                "sectionId":"SECTION1","priority":3,"labels":["quick","new"],"childOrder":9,
                "dayOrder":4,"due":{"date":"TODAY+1","time":"08:30","timezone":"Europe/Oslo"},
                "deadline":{"date":"TODAY+9"},"duration":{"amount":45,"unit":"minute"},
                "isCollapsed":true,"clientRequestId":"web-1"}),
        ),
        post(
            "tasks",
            json!({"content":"Everything again","projectId":"PROJECT2","clientRequestId":"web-1"}),
        ),
        post(
            "tasks",
            json!({"content":"Below","parentTaskId":"TASK8","projectId":"PROJECT2"}),
        ),
        post(
            "tasks",
            json!({"content":"Elsewhere","parentTaskId":"TASK8","projectId":"PROJECT4"}),
        ),
        post(
            "tasks",
            json!({"content":"Wrong section","projectId":"PROJECT4","sectionId":"SECTION1"}),
        ),
        post(
            "tasks",
            json!({"content":"Too late","projectId":"PROJECT5"}),
        ),
        post(
            "tasks",
            json!({"content":"Every second week","today":"2090-01-02",
                "due":{"string":"every 2 weeks until march 1"}}),
        ),
        post(
            "tasks",
            json!({"content":"No rule","due":{"string":"every blue moon"}}),
        ),
        post("tasks", json!({"content":"Urgent","priority":5})),
        post("tasks", json!({"content":"Label","labels":["two words"]})),
        patch("tasks/TASK2", json!({})),
        patch(
            "tasks/TASK2",
            json!({"content":"Call the plumber today","priority":4,"labels":["deep"],
                "expectedVersion":3}),
        ),
        patch(
            "tasks/TASK2",
            json!({"content":"From an old page","expectedVersion":3}),
        ),
        patch("tasks/TASK2", json!({"projectId":"PROJECT4"})),
        patch("tasks/TASK2", json!({"parentTaskId":"TASK10"})),
        patch("tasks/TASK2", json!({"parentTaskId":"TASK2"})),
        patch("tasks/TASK2", json!({"sectionId":"SECTION2"})),
        patch("tasks/TASK2", json!({"due":null,"duration":null})),
        patch(
            "tasks/TASK3",
            json!({"due":{"date":"2090-01-31","string":"every month"},"deadline":null}),
        ),
        patch("tasks/TASK3", json!({"checked":true,"today":"2090-02-05"})),
        patch("tasks/TASK31", json!({"content":"Somebody else's"})),
        patch("tasks/unknown", json!({"content":"Nothing"})),
        // Done, and not done after all
        post(
            "tasks/TASK6/close",
            json!({"today":"TODAY","now":"16:00","resetSubtasks":true}),
        ),
        post(
            "tasks/TASK6/close",
            json!({"forever":true,"today":"TODAY","now":"16:00"}),
        ),
        post("tasks/TASK6/close", json!({"now":"soon"})),
        post("tasks/TASK6/reopen", Value::Null),
        post("tasks/TASK25/close", json!({"today":"TODAY","now":"16:00"})),
        post("tasks/TASK8/close", Value::Null),
        post("tasks/TASK10/reopen", Value::Null),
        post("tasks/TASK14/close", Value::Null),
        post("tasks/TASK31/close", Value::Null),
        post("tasks/completions/DONE7/undo", Value::Null),
        post("tasks/completions/DONE7/undo", Value::Null),
        post("tasks/completions/DONE1/undo", Value::Null),
        post("tasks/completions/DONE21/undo", Value::Null),
        // Copies
        post("tasks/TASK4/duplicate", Value::Null),
        post(
            "tasks/TASK2/duplicate",
            json!({"clientRequestId":"web-copy"}),
        ),
        post(
            "tasks/TASK2/duplicate",
            json!({"clientRequestId":"web-copy"}),
        ),
        // Several at once. Task 31 belongs to the friend.
        post(
            "tasks/reorder",
            json!({"taskIds":["TASK22","TASK1","TASK7"]}),
        ),
        post("tasks/reorder", json!({"taskIds":["TASK1","TASK5"]})),
        post(
            "tasks/reschedule",
            json!({"taskIds":["TASK19","TASK26","TASK20","TASK31"],"date":"TODAY+1","today":"TODAY"}),
        ),
        post("tasks/reschedule", json!({"taskIds":["TASK19"]})),
        post(
            "tasks/bulk",
            json!({"action":"date","taskIds":["TASK21","TASK31"],"date":"TODAY+2","today":"TODAY"}),
        ),
        post(
            "tasks/bulk",
            json!({"action":"deadline","taskIds":["TASK21"],"date":"TODAY+5","today":"TODAY"}),
        ),
        post(
            "tasks/bulk",
            json!({"action":"priority","taskIds":["TASK21","TASK22"],"priority":2}),
        ),
        post(
            "tasks/bulk",
            json!({"action":"move","taskIds":["TASK21"],"projectId":"PROJECT2","sectionId":"SECTION1"}),
        ),
        post(
            "tasks/bulk",
            json!({"action":"labels","taskIds":["TASK21","TASK5"],"addLabels":["fast"],"removeLabels":["DEEP"]}),
        ),
        post(
            "tasks/bulk",
            json!({"action":"complete","taskIds":["TASK21","TASK25"],"today":"TODAY","now":"16:00"}),
        ),
        post(
            "tasks/bulk",
            json!({"action":"duplicate","taskIds":["TASK13"],"clientRequestId":"web-bulk"}),
        ),
        post(
            "tasks/bulk",
            json!({"action":"delete","taskIds":["TASK23","TASK32"]}),
        ),
        post("tasks/bulk", json!({"action":"fold","taskIds":["TASK23"]})),
        delete("tasks/TASK4"),
        delete("tasks/TASK4"),
        delete("tasks/TASK31"),
        // Needs Todoist
        post("tasks/TASK1/comments", json!({"content":"Nobody reads it"})),
        patch("tasks/karma", json!({"dailyGoal":3})),
    ]
}

/// The lists that tasks are in, on the website.
fn web_lists() -> Vec<Step> {
    let of = |method: Method, path, sent| (Way::Web, method, path, None, sent);
    let post = |path, sent| of(Method::POST, path, sent);
    let patch = |path, sent| of(Method::PATCH, path, sent);
    let delete = |path| of(Method::DELETE, path, Value::Null);
    let view = |sent| of(Method::PUT, "tasks/view-options", sent);
    vec![
        post("tasks/projects", json!({})),
        post(
            "tasks/projects",
            json!({"name":" Boat ","description":"Blue","color":"teal","viewStyle":"board",
                "parentProjectId":"PROJECT2","isFavorite":true}),
        ),
        post("tasks/projects", json!({"name":"Car","color":"plaid"})),
        patch(
            "tasks/projects/PROJECT4",
            json!({"name":"Office","expectedVersion":5}),
        ),
        patch(
            "tasks/projects/PROJECT4",
            json!({"name":"Old","expectedVersion":5}),
        ),
        patch(
            "tasks/projects/PROJECT2",
            json!({"parentProjectId":"PROJECT3"}),
        ),
        patch("tasks/projects/PROJECT1", json!({"name":"Outbox"})),
        patch("tasks/projects/PROJECT1", json!({"isArchived":true})),
        patch("tasks/projects/PROJECT2", json!({"isArchived":true})),
        patch("tasks/projects/PROJECT2", json!({"isArchived":false})),
        patch("tasks/projects/PROJECT3", json!({"isArchived":false})),
        patch(
            "tasks/projects/PROJECT5",
            json!({"isArchived":false,"defaultOrder":4,"isCollapsed":true}),
        ),
        patch(
            "tasks/projects/PROJECT22",
            json!({"name":"Somebody else's"}),
        ),
        delete("tasks/projects/PROJECT1"),
        delete("tasks/projects/PROJECT7"),
        delete("tasks/projects/PROJECT7"),
        post("tasks/sections", json!({"name":"Later"})),
        post(
            "tasks/sections",
            json!({"name":"Later","projectId":"PROJECT4","sectionOrder":3}),
        ),
        post(
            "tasks/sections",
            json!({"name":"Later","projectId":"PROJECT22"}),
        ),
        patch(
            "tasks/sections/SECTION5",
            json!({"name":"Next week","description":"Soon"}),
        ),
        patch(
            "tasks/sections/SECTION5",
            json!({"name":"Old","expectedVersion":5}),
        ),
        patch("tasks/sections/SECTION5", json!({"isArchived":true})),
        delete("tasks/sections/SECTION5"),
        delete("tasks/sections/SECTION21"),
        post(
            "tasks/labels",
            json!({"name":"new_one","color":"red","itemOrder":4}),
        ),
        post("tasks/labels", json!({"name":"QUICK"})),
        post("tasks/labels", json!({"name":"two words"})),
        patch(
            "tasks/labels/LABEL1",
            json!({"name":"swift","isFavorite":false}),
        ),
        patch("tasks/labels/LABEL1", json!({"name":"deep"})),
        delete("tasks/labels/LABEL2"),
        delete("tasks/labels/LABEL21"),
        post(
            "tasks/filters",
            json!({"name":"Mine","query":"today & @swift"}),
        ),
        post("tasks/filters", json!({"name":"Mine","query":"today &"})),
        patch(
            "tasks/filters/FILTER1",
            json!({"query":"no date","itemOrder":7}),
        ),
        patch("tasks/filters/FILTER1", json!({"query":"(today"})),
        delete("tasks/filters/FILTER2"),
        delete("tasks/filters/FILTER21"),
        view(
            json!({"viewKey":"today","groupedBy":"priority","sortedBy":"alphabetically",
            "sortOrder":"desc","showCompleted":true,"priority":1,"label":"swift"}),
        ),
        view(
            json!({"viewKey":"upcoming","groupedBy":null,"sortedBy":null,"sortOrder":"asc",
            "showCompleted":false,"priority":null,"label":null}),
        ),
        view(
            json!({"viewKey":"tomorrow","groupedBy":null,"sortedBy":null,"sortOrder":null,
            "showCompleted":false,"priority":null,"label":null}),
        ),
        view(json!({"viewKey":"today"})),
    ]
}

/// The changes of the app, each with a key. The same key again answers with what is
/// stored by then, and with another body it is refused.
fn app_steps() -> Vec<Step> {
    let of = |method: Method, path, key, sent| (Way::App, method, path, Some(key), sent);
    let post = |path, key, sent| of(Method::POST, path, key, sent);
    let patch = |path, key, sent| of(Method::PATCH, path, key, sent);
    let delete = |path, key| of(Method::DELETE, path, key, Value::Null);
    vec![
        (
            Way::App,
            Method::POST,
            "tasks",
            None,
            json!({"title":"No key","id":"OWN1"}),
        ),
        post("tasks", 1, json!({"title":"  Short  ","id":"OWN1"})),
        post("tasks", 1, json!({"title":"  Short  ","id":"OWN1"})),
        post("tasks", 1, json!({"title":"Another","id":"OWN1"})),
        post("tasks", 2, json!({"title":"Same id","id":"OWN1"})),
        post("tasks", 3, json!({"title":"Nothing else"})),
        post(
            "tasks",
            4,
            json!({"id":"OWN2","title":"Everything","description":"All of it","projectId":"PROJECT2",
                "sectionId":"SECTION1","priority":1,"labels":["quick","new"],"order":9,
                "due":{"date":"TODAY+1","time":"08:30","timeZone":"Europe/Oslo"},
                "deadline":"TODAY+9","duration":{"amount":45,"unit":"minute"}}),
        ),
        post(
            "tasks",
            5,
            json!({"id":"OWN3","quickAdd":"Call Ann tomorrow 6pm #Inbox @quick p2"}),
        ),
        post(
            "tasks",
            6,
            json!({"id":"OWN4","quickAdd":"Below","parentId":"OWN3","priority":4}),
        ),
        post("tasks", 7, json!({"id":"OWN5","quickAdd":"tomorrow"})),
        post(
            "tasks",
            8,
            json!({"id":"OWN5","title":"Two","quickAdd":"ways"}),
        ),
        post(
            "tasks",
            9,
            json!({"id":"OWN6","title":"Repeats","due":{"recurrence":"every day at 7am"}}),
        ),
        post(
            "tasks",
            10,
            json!({"id":"OWN7","title":"No rule","due":{"recurrence":"sometimes"}}),
        ),
        patch("tasks/OWN1", 11, json!({"title":"Longer","version":1})),
        patch("tasks/OWN1", 11, json!({"title":"Longer","version":1})),
        patch("tasks/OWN1", 12, json!({"title":"Old","version":1})),
        patch("tasks/OWN1", 13, json!({"version":2})),
        patch(
            "tasks/OWN1",
            14,
            json!({"priority":2,"due":{"date":"2090-02-03"},"labels":[],"version":2}),
        ),
        patch("tasks/OWN1", 15, json!({"parentId":"OWN3","version":3})),
        patch("tasks/OWN3", 16, json!({"parentId":"OWN1","version":1})),
        patch(
            "tasks/TASK31",
            17,
            json!({"title":"Somebody else's","version":1}),
        ),
        post(
            "tasks/OWN6/complete",
            18,
            json!({"version":1,"completedAt":"2020-01-01T00:00:00Z"}),
        ),
        post("tasks/OWN6/complete", 19, json!({"version":1})),
        post("tasks/OWN6/complete", 19, json!({"version":1})),
        post(
            "tasks/OWN6/complete",
            20,
            json!({"version":2,"endRecurrence":true}),
        ),
        post("tasks/OWN6/reopen", 21, json!({"version":3})),
        post("tasks/OWN3/complete", 22, json!({"version":1})),
        post("tasks/OWN1/reopen", 23, json!({"version":5})),
        post("tasks/TASK14/complete", 24, json!({"version":2})),
        post("tasks/completions/DONE4/undo", 25, Value::Null),
        post("tasks/completions/DONE4/undo", 25, Value::Null),
        post("tasks/completions/DONE1/undo", 26, Value::Null),
        post("tasks/completions/DONE21/undo", 27, Value::Null),
        post(
            "tasks/OWN1/reschedule",
            28,
            json!({"version":6,"date":"TODAY+4"}),
        ),
        post("tasks/OWN1/reschedule", 29, json!({"version":4})),
        post("tasks/OWN1/duplicate", 30, json!({"id":"OWN8"})),
        post("tasks/OWN1/duplicate", 31, json!({"id":"OWN8"})),
        post(
            "tasks/reorder",
            32,
            json!({"taskIds":["TASK7","TASK22","TASK1"]}),
        ),
        post("tasks/reorder", 33, json!({"taskIds":["TASK1","TASK26"]})),
        post(
            "tasks/reorder-day",
            34,
            json!({"taskIds":["TASK26","TASK1"]}),
        ),
        post(
            "tasks/reorder-day",
            35,
            json!({"taskIds":["TASK26","TASK24"]}),
        ),
        post(
            "tasks/reschedule-overdue",
            36,
            json!({"taskIds":["TASK22","TASK25","TASK24","TASK31"],"date":"TODAY+1"}),
        ),
        post(
            "tasks/bulk",
            37,
            json!({"action":"priority","taskIds":["TASK22","TASK31"],"priority":1}),
        ),
        post(
            "tasks/bulk",
            38,
            json!({"action":"complete","taskIds":["TASK22","TASK14"]}),
        ),
        post(
            "tasks/bulk",
            39,
            json!({"action":"move","taskIds":["TASK7"],"projectId":"PROJECT3"}),
        ),
        post(
            "tasks/bulk",
            40,
            json!({"action":"delete","taskIds":["TASK7","TASK7"]}),
        ),
        post(
            "tasks/bulk",
            41,
            json!({"action":"labels","taskIds":["TASK1"]}),
        ),
        delete("tasks/OWN3", 42),
        delete("tasks/OWN3", 42),
        delete("tasks/OWN3", 43),
        delete("tasks/TASK31", 44),
        post(
            "tasks/TASK1/comments",
            45,
            json!({"content":"Nobody reads it"}),
        ),
        patch("tasks/productivity/goals", 46, json!({"daily":3})),
    ]
}

fn app_lists() -> Vec<Step> {
    let of = |method: Method, path, key, sent| (Way::App, method, path, Some(key), sent);
    let post = |path, key, sent| of(Method::POST, path, key, sent);
    let patch = |path, key, sent| of(Method::PATCH, path, key, sent);
    let delete = |path, key| of(Method::DELETE, path, key, Value::Null);
    let view = |key, sent| of(Method::PUT, "tasks/view-options", key, sent);
    vec![
        post(
            "tasks/projects",
            101,
            json!({"id":"OWN21","name":" Boat ","description":"Blue","color":"teal",
            "viewStyle":"board","isFavorite":true,"order":5}),
        ),
        post(
            "tasks/projects",
            101,
            json!({"id":"OWN21","name":" Boat ","description":"Blue","color":"teal",
            "viewStyle":"board","isFavorite":true,"order":5}),
        ),
        post(
            "tasks/projects",
            102,
            json!({"id":"OWN22","name":"Sail","parentId":"OWN21"}),
        ),
        post(
            "tasks/projects",
            103,
            json!({"id":"OWN23","name":"Sail","parentId":"PROJECT22"}),
        ),
        patch(
            "tasks/projects/OWN21",
            104,
            json!({"name":"Ship","isCollapsed":true,"version":1}),
        ),
        patch(
            "tasks/projects/OWN21",
            105,
            json!({"name":"Old","version":1}),
        ),
        patch(
            "tasks/projects/OWN21",
            106,
            json!({"parentId":"OWN22","version":2}),
        ),
        patch(
            "tasks/projects/PROJECT1",
            107,
            json!({"isArchived":true,"version":1}),
        ),
        post(
            "tasks/sections",
            108,
            json!({"id":"OWN24","name":"Deck","projectId":"OWN21","order":2}),
        ),
        patch(
            "tasks/sections/OWN24",
            109,
            json!({"name":"Hull","description":"Wood","version":1}),
        ),
        patch(
            "tasks/sections/OWN24",
            110,
            json!({"isArchived":true,"version":2}),
        ),
        delete("tasks/sections/OWN24", 111),
        delete("tasks/sections/SECTION21", 112),
        delete("tasks/projects/OWN21", 113),
        delete("tasks/projects/PROJECT1", 114),
        post(
            "tasks/labels",
            115,
            json!({"id":"OWN25","name":"wet","color":"blue"}),
        ),
        post("tasks/labels", 116, json!({"id":"OWN26","name":"WET"})),
        patch(
            "tasks/labels/OWN25",
            117,
            json!({"name":"dry","order":3,"version":1}),
        ),
        patch(
            "tasks/labels/LABEL21",
            118,
            json!({"name":"dry","version":1}),
        ),
        delete("tasks/labels/OWN25", 119),
        post(
            "tasks/filters",
            120,
            json!({"id":"OWN27","name":"Mine","query":"today & @quick"}),
        ),
        post(
            "tasks/filters",
            121,
            json!({"id":"OWN28","name":"Mine","query":"today &"}),
        ),
        patch(
            "tasks/filters/OWN27",
            122,
            json!({"query":"no date","isFavorite":true,"version":1}),
        ),
        delete("tasks/filters/OWN27", 123),
        delete("tasks/filters/FILTER21", 124),
        view(
            125,
            json!({"view":"today","viewId":null,"groupBy":"priority","sortBy":"alphabetically",
            "sortOrder":"desc","showCompleted":true,"priority":1,"label":"quick"}),
        ),
        view(
            126,
            json!({"view":"project","viewId":"PROJECT3","groupBy":null,"sortBy":null,"sortOrder":null,
            "showCompleted":true,"priority":null,"label":null}),
        ),
        view(
            127,
            json!({"view":"project","viewId":null,"groupBy":null,"sortBy":null,"sortOrder":null,
            "showCompleted":true,"priority":null,"label":null}),
        ),
    ]
}

/// The first request of an account that never opened the tasks, which then has an Inbox.
fn firsts() -> [(&'static str, Step); 9] {
    let get = |way, path| (way, Method::GET, path, None, Value::Null);
    let text = "tasks/quick-add?text=Call%20Ann";
    let (web, app) = (
        json!({"content":"First"}),
        json!({"id":"OWN99","title":"First"}),
    );
    [
        ("tasks-new-1", get(Way::Web, "tasks?view=inbox")),
        ("tasks-new-2", get(Way::Web, "tasks/projects")),
        ("tasks-new-3", get(Way::App, "tasks/inbox")),
        ("tasks-new-4", get(Way::App, "tasks/overview")),
        ("tasks-new-5", get(Way::App, "tasks/view-options")),
        ("tasks-new-6", get(Way::App, text)),
        ("tasks-new-7", get(Way::App, "tasks/sync")),
        ("tasks-new-8", (Way::Web, Method::POST, "tasks", None, web)),
        (
            "tasks-new-9",
            (Way::App, Method::POST, "tasks", Some(1), app),
        ),
    ]
}

/// An account with rows that only their ids tell apart, which the lists put in the order of
/// the ids. Nobody wrote a text for the due dates, and the tasks can be completed anyway.
fn alike() -> Vec<Step> {
    let get = |way, path| (way, Method::GET, path, None, Value::Null);
    let close = |path, sent| (Way::Web, Method::POST, path, None, sent);
    let complete = json!({"version":1});
    vec![
        get(Way::Web, "tasks/view-options"),
        get(Way::App, "tasks/view-options"),
        get(Way::Web, "tasks/filters"),
        get(Way::Web, "tasks?view=today&today=TODAY"),
        get(Way::Web, "tasks?view=upcoming&today=TODAY"),
        get(Way::Web, "tasks?view=inbox&completed=true"),
        get(Way::Web, "tasks/completions"),
        get(Way::App, "tasks/overview"),
        get(Way::App, "tasks/today"),
        get(Way::App, "tasks/upcoming?from=TODAY"),
        close("tasks/TASK51/close", Value::Null),
        close("tasks/TASK52/close", json!({"forever":true})),
        close("tasks/TASK51/reopen", Value::Null),
        (
            Way::App,
            Method::POST,
            "tasks/TASK53/complete",
            Some(1),
            complete,
        ),
        get(Way::Web, "tasks/completions?limit=2"),
    ]
}

/// Repeating tasks without the text that has their rule.
fn repeating() -> Vec<Step> {
    let web = |path, sent| (Way::Web, Method::POST, path, None, sent);
    let app = |path, key| {
        (
            Way::App,
            Method::POST,
            path,
            Some(key),
            json!({"version":1}),
        )
    };
    let get = |way, path| (way, Method::GET, path, None, Value::Null);
    vec![
        get(Way::Web, "tasks?view=inbox"),
        web("tasks/TASK61/close", Value::Null),
        web("tasks/TASK62/close", Value::Null),
        app("tasks/TASK63/complete", 1),
        app("tasks/TASK64/complete", 2),
        web("tasks/TASK61/close", json!({"forever":true})),
        get(Way::Web, "tasks?view=inbox"),
        get(Way::Web, "tasks/completions"),
        get(Way::App, "tasks/completions"),
    ]
}

/// What there is after the changes.
const AFTER: [(Way, &str); 5] = [
    (Way::App, "tasks/overview"),
    (Way::App, "tasks/view-options"),
    (Way::App, "tasks/completions?limit=5"),
    (Way::Web, "tasks?view=inbox"),
    (Way::Web, "tasks/changes"),
];

async fn newest(person: &Person<'_>, day: &Day) -> DateTime<Utc> {
    let path = day.fill(0, "tasks/TASK40");
    let task = body(person.get(Way::App, &path), 200).await;
    task["task"]["createdAt"].as_str().unwrap().parse().unwrap()
}

/// The pages of the sync from the start, with what changed since `cursor`.
async fn sync(answers: &mut Answers<'_>, people: &[&Person<'_>], cursors: &mut [String]) {
    for (person, cursor) in people.iter().zip(cursors) {
        for page in 1.. {
            let path = format!("tasks/sync?limit=60&cursor={cursor}");
            let name = format!("{} GET /api/v1/tasks/sync (page {page})", person.id);
            answers.add(name, person.get(Way::App, &path)).await;
            let page = body(person.get(Way::App, &path), 200).await;
            *cursor = page["cursor"].as_str().unwrap().to_owned();
            if page["hasMore"] == false {
                break;
            }
        }
    }
}

#[tokio::test]
#[ignore = "requires the isolated PostgreSQL fixture in api/parity/ci.sh"]
async fn answers_stay_the_same() {
    let mut setup = Setup::new().await;
    let client = setup.client.clone();
    let full = Person::sign_in(&client, &setup.auth, "tasks-full", 1).await;
    let other = Person::sign_in(&client, &setup.auth, "tasks-other", 2).await;
    let none = Person::sign_in(&client, &setup.auth, "tasks-none", 3).await;
    let people = [&full, &other, &none];
    let day = Day::of(&full).await;
    let newest = newest(&full, &day).await;
    let mut answers = Answers::new(&client, &people, newest, FIXTURE, prepare);

    let fill = |path: &str| page(&day.fill(0, path));
    let all = |way: Way, paths: &[&'static str]| -> Vec<(Way, &'static str)> {
        paths.iter().map(|path| (way, *path)).collect()
    };
    answers.reads(&all(Way::Web, &WEB), fill).await;
    answers.reads(&all(Way::App, &APP), fill).await;
    // Not for an account without a zone, which has another day than the fixture.
    let from = |path| (Way::App, Method::GET, path, None, Value::Null);
    let dated = [
        "tasks/upcoming?days=2&from=TODAY+2",
        "tasks/upcoming?from=TODAY-1",
        "tasks/quick-add?text=Call%20Ann%20tomorrow%206pm%20%23House%20@quick%20p2",
        "tasks/quick-add?text=Stretch%20every%20day%20at%207am",
    ];
    send(&mut answers, &people[..2], &day, dated.map(from).to_vec()).await;
    let mut cursors = ["", "", ""].map(str::to_owned);
    sync(&mut answers, &people, &mut cursors).await;

    for (number, (id, step)) in firsts().into_iter().enumerate() {
        let person = Person::sign_in(&client, &setup.auth, id, 10 + number as u8).await;
        send(&mut answers, &[&person], &day, vec![step]).await;
        let name = format!("{id} GET /api/tasks/projects (afterwards)");
        answers
            .add(name, person.get(Way::Web, "tasks/projects"))
            .await;
    }

    for steps in [web_steps(), web_lists(), app_steps(), app_lists()] {
        // A server counts the requests of an account in a minute, and a new one starts at 0.
        drop(setup);
        setup = Setup::new().await;
        send(&mut answers, &people[..2], &day, steps).await;
        for person in &people[..2] {
            for (way, path) in AFTER {
                let name = format!("{} GET {} (afterwards)", person.id, Answers::url(way, path));
                answers.add(name, person.get(way, path)).await;
            }
        }
        sync(&mut answers, &people[..2], &mut cursors).await;
    }
    let person = Person::sign_in(&client, &setup.auth, "tasks-alike", 20).await;
    send(&mut answers, &[&person], &day, alike()).await;
    let person = Person::sign_in(&client, &setup.auth, "tasks-repeat", 21).await;
    send(&mut answers, &[&person], &day, repeating()).await;
    answers.compare("tasks", include_str!("tasks_answers.json"));
}
