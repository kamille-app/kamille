//! Changes that waited long, commands for things that Todoist no longer has or does not
//! give, and things below what was deleted there.
use super::todoist::{news, quiet};
use super::*;

const PUSH: Job = Job::TodoistQueued(r#"{"userId":"me"}"#);

/// A change of one task and a new one, sent on a day before today.
macro_rules! waiting {
    ($since:literal) => {
        concat!(
            "INSERT INTO tasks(id,user_id,project_id,content,child_order,created_at,updated_at) VALUES('#d20','me','#b1','Good',6,'",
            $since, "','", $since, "');
            UPDATE tasks SET content='Write a short report',version=2 WHERE id='#d1';
            UPDATE integration_sync_state SET cursor=cursor||jsonb_build_object('pendingPush',jsonb_build_object('todoistId','300','plannedAt','",
            $since, "','commands','[
              {\"uuid\":\"#01\",\"type\":\"item_update\",\"args\":{\"id\":\"report\",\"content\":\"Write a short report\"}},
              {\"uuid\":\"#02\",\"type\":\"item_add\",\"temp_id\":\"#03\",\"args\":{\"content\":\"Good\",\"project_id\":\"inbox\",\"child_order\":6}}]'::jsonb,
             'writes',jsonb_build_array(
              jsonb_build_object('kind','task','localId','#d1','remoteRef','report','localVersion',2,'version',2,'drop',false,'requires','[\"#01\"]'::jsonb,
               'syncedAt','", $since, "','remoteState',(SELECT remote_state||'{\"content\":\"Write a short report\"}' FROM todoist_links WHERE local_id='#d1')),
              jsonb_build_object('kind','task','localId','#d20','remoteRef','#03','localVersion',1,'version',1,'drop',false,'requires','[\"#02\"]'::jsonb,
               'syncedAt','", $since, "','remoteState','{\"content\":\"Good\",\"description\":\"\",\"projectId\":\"inbox\",\"sectionId\":null,\"parentId\":null,
                \"priority\":1,\"labels\":[],\"due\":null,\"deadline\":null,\"duration\":null,\"checked\":false,\"childOrder\":6}'::jsonb))))
             WHERE account_id='#a1'"
        )
    };
}

/// A single command that Todoist answers with this status.
fn refused(ask: &Ask, code: u16) -> Option<Reply> {
    match ask.what() {
        "commands" if ask.job == 0 => Some(Data(statuses(
            ask,
            |_| json!({"http_code":code,"error_code":22}),
        ))),
        _ => quiet(ask),
    }
}
/// Something that was deleted there, with a task that still names it.
fn below(ask: &Ask, kind: &str, deleted: &str, task: Value) -> Option<Reply> {
    match ask.what() {
        "read" if ask.before == 0 && ask.job == 0 => news(
            ask,
            json!({kind:[{"id":deleted,"is_deleted":true}],"items":[task]}),
        ),
        "read" if ask.job == 0 => Some(Data(json!({
            "sync_token":"whole","full_sync":true,"user":{"id":300},"sections":[],"labels":[],
            "projects":[{"id":"inbox","name":"Inbox","inbox_project":true}],"items":[]
        }))),
        _ => quiet(ask),
    }
}

pub(super) const SITUATIONS: &[Situation] = &[
    Situation {
        name: "changes that waited for twelve days",
        setup: waiting!("@now-17280m"),
        jobs: &[(PUSH, "")],
        answer: quiet,
    },
    Situation {
        name: "changes that waited for fourteen days",
        setup: waiting!("@now-20160m"),
        jobs: &[(PUSH, ""), (Job::TodoistPoll, "")],
        answer: quiet,
    },
    Situation {
        name: "a task that is deleted here and that Todoist does not find",
        setup: "UPDATE tasks SET deleted_at='@now-5m',version=2 WHERE id='#d5'",
        jobs: &[(PUSH, ""), (PUSH, "")],
        answer: |ask| refused(ask, 404),
    },
    Situation {
        name: "a changed task that Todoist does not find",
        setup: "UPDATE tasks SET content='Call again',version=2 WHERE id='#d5'",
        jobs: &[(PUSH, ""), (PUSH, "")],
        answer: |ask| refused(ask, 404),
    },
    Situation {
        name: "a changed task that Todoist does not let this account change",
        setup: "UPDATE tasks SET content='Call again',version=2 WHERE id='#d5'",
        jobs: &[(PUSH, ""), (PUSH, "")],
        answer: |ask| refused(ask, 403),
    },
    Situation {
        name: "a task in a project that is deleted there",
        setup: "",
        jobs: &[(Job::TodoistPoll, ""), (Job::TodoistPoll, "")],
        answer: |ask| {
            below(
                ask,
                "projects",
                "garden",
                json!({"id":"late","content":"Late","project_id":"garden"}),
            )
        },
    },
    Situation {
        name: "a task in a section that is deleted there",
        setup: "",
        jobs: &[(Job::TodoistPoll, ""), (Job::TodoistPoll, "")],
        answer: |ask| {
            below(
                ask,
                "sections",
                "later",
                json!({"id":"late","content":"Late","project_id":"work","section_id":"later"}),
            )
        },
    },
    Situation {
        name: "a task below a task that is deleted there",
        setup: "",
        jobs: &[(Job::TodoistPoll, ""), (Job::TodoistPoll, "")],
        answer: |ask| match ask.what() {
            "read" if ask.before == 0 && ask.job == 0 => news(
                ask,
                json!({"items":[{"id":"report","is_deleted":true},
                {"id":"late","content":"Late","project_id":"work","section_id":"now","parent_id":"report"}]}),
            ),
            _ => below(ask, "projects", "none", Value::Null),
        },
    },
    Situation {
        name: "a task that is new here, in a project that is deleted there",
        setup: "INSERT INTO tasks(id,user_id,project_id,content,created_at,updated_at) VALUES('#d20','me','#b2','Good','@now-10m','@now-10m')",
        jobs: &[(Job::TodoistPoll, "")],
        answer: |ask| match ask.what() {
            "read" => news(ask, json!({"projects":[{"id":"work","is_deleted":true}]})),
            _ => quiet(ask),
        },
    },
];
