//! What goes to Todoist.
use super::todoist::{news, quiet};
use super::*;

const PUSH: Job = Job::TodoistQueued(r#"{"userId":"me"}"#);
const SCHEDULED: Job = Job::TodoistQueued(r#"{"userId":"me","trigger":"scheduled"}"#);

/// One of each kind that Todoist does not have yet.
const MADE: &str = "
    INSERT INTO task_projects(id,user_id,name,parent_project_id,color,view_style,is_favorite,is_collapsed,child_order,archived_at,created_at,updated_at) VALUES
     ('#b11','me','Flat',NULL,'red','board',true,true,4,NULL,'@now-10m','@now-10m'),
     ('#b10','me','Attic','#b11','charcoal','list',false,false,1,'@now-5m','@now-10m','@now-5m');
    INSERT INTO task_sections(id,user_id,project_id,name,created_at,updated_at) VALUES('#c10','me','#b11','Kitchen','@now-10m','@now-10m');
    INSERT INTO task_labels(id,user_id,name,color,created_at,updated_at) VALUES('#e10','me','far','blue','@now-10m','@now-10m');
    INSERT INTO task_filters(id,user_id,name,query,item_order,created_at,updated_at) VALUES('#f10','me','Soon','today | overdue',3,'@now-10m','@now-10m');
    INSERT INTO tasks(id,user_id,project_id,section_id,parent_task_id,content,description,priority,labels,due_date,due_time,due_timezone,
      due_string,due_is_recurring,due_lang,deadline_date,deadline_lang,duration_amount,duration_unit,child_order,checked,completed_at,deleted_at,created_at,updated_at) VALUES
     ('#d11','me','#b11','#c10',NULL,'Buy a lamp','For the desk',4,'{far,Home}','2050-02-01','18:30','Europe/Paris','1 Feb 18:30',false,'en','2050-02-03',NULL,45,'minute',1,false,NULL,NULL,'@now-10m','@now-10m'),
     ('#d10','me','#b11','#c10','#d11','Measure the desk','',1,'{}','2050-02-02',NULL,NULL,'2 Feb',false,'en',NULL,NULL,NULL,NULL,2,false,NULL,NULL,'@now-10m','@now-10m'),
     ('#d12','me','#b1',NULL,NULL,'Every week','',1,'{}','2050-02-04','07:00',NULL,'every friday 7:00',true,'de',NULL,NULL,NULL,NULL,6,false,NULL,NULL,'@now-10m','@now-10m'),
     ('#d13','me','#b1',NULL,NULL,'Finished before the sync','',1,'{}',NULL,NULL,NULL,NULL,false,'en',NULL,NULL,NULL,NULL,7,true,'@now-5m',NULL,'@now-10m','@now-5m'),
     ('#d14','me','#b1',NULL,NULL,'Deleted before the sync','',1,'{}',NULL,NULL,NULL,NULL,false,'en',NULL,NULL,NULL,NULL,8,false,NULL,'@now-5m','@now-10m','@now-5m')";
const TWO_NEW: &str = "INSERT INTO tasks(id,user_id,project_id,content,child_order,created_at,updated_at) VALUES
     ('#d20','me','#b1','Good','6','@now-10m','@now-10m'),('#d21','me','#b1','Bad','7','@now-10m','@now-10m')";
/// Only a request that changes something.
const REPORT: &str =
    "UPDATE tasks SET content='Write a short report',version=2,updated_at='@now-5m' WHERE id='#d1'";

pub(super) const SITUATIONS: &[Situation] = &[
    Situation {
        name: "one new thing of every kind",
        setup: MADE,
        jobs: &[(PUSH, ""), (PUSH, "")],
        answer: quiet,
    },
    Situation {
        name: "a changed project, section, label and filter",
        setup: "UPDATE task_projects SET name='Plot',parent_project_id=NULL,color='green',view_style='board',is_favorite=true,is_collapsed=true,version=2 WHERE id='#b3';
            UPDATE task_projects SET archived_at='@now-5m',version=2 WHERE id='#b2';
            UPDATE task_projects SET name='In',color='red',version=2 WHERE id='#b1';
            UPDATE task_sections SET name='At once',project_id='#b3',version=2 WHERE id='#c1';
            UPDATE task_sections SET archived_at='@now-5m',version=2 WHERE id='#c2';
            UPDATE task_labels SET color='red',is_favorite=true,version=2 WHERE id='#e1';
            UPDATE task_filters SET query='p1 & today',version=2 WHERE id='#f1'",
        jobs: &[
            (PUSH, ""),
            (PUSH, "UPDATE task_projects SET archived_at=NULL,version=3 WHERE id='#b2'; UPDATE task_sections SET archived_at=NULL,version=3 WHERE id='#c2'"),
        ],
        answer: quiet,
    },
    Situation {
        name: "changed tasks",
        setup: "UPDATE tasks SET content='Write it',description='Short',priority=4,labels='{}',due_date='2050-01-09',due_time=NULL,due_string='9 Jan',
             deadline_date='2050-01-10',deadline_lang='de',duration_amount=2,duration_unit='day',version=2 WHERE id='#d1';
            UPDATE tasks SET parent_task_id=NULL,version=2 WHERE id='#d2';
            UPDATE tasks SET due_string='every 2 days',version=2 WHERE id='#d3';
            UPDATE tasks SET checked=false,completed_at=NULL,version=2 WHERE id='#d4';
            UPDATE tasks SET checked=true,completed_at='@now-5m',version=2 WHERE id='#d5'",
        jobs: &[
            (PUSH, ""),
            (PUSH, "UPDATE tasks SET due_date=NULL,due_string=NULL,deadline_date=NULL,duration_amount=NULL,duration_unit=NULL,version=3 WHERE id='#d1';
                UPDATE tasks SET parent_task_id='#d1',version=3 WHERE id='#d2';
                UPDATE tasks SET project_id='#b3',version=3 WHERE id='#d3';
                UPDATE tasks SET project_id='#b2',section_id='#c2',version=3 WHERE id='#d4'"),
        ],
        answer: quiet,
    },
    Situation {
        name: "a new order of tasks",
        setup: "UPDATE tasks SET child_order=1,version=2 WHERE id='#d5'; UPDATE tasks SET child_order=5,version=2 WHERE id='#d3'",
        jobs: &[(PUSH, "")],
        answer: quiet,
    },
    Situation {
        name: "a repeating task that was completed",
        setup: "INSERT INTO task_completions(id,user_id,task_id,content,completed_at,due_date,due_string,next_due_date,closed,created_at)
             VALUES('#13','me','#d3','Water the plants','@now-60m','2050-01-04','every day','2050-01-05',false,'@now-60m');
            UPDATE tasks SET due_date='2050-01-05',version=2,updated_at='@now-60m' WHERE id='#d3'",
        jobs: &[
            (PUSH, ""),
            // The same rule on another day is no completion.
            (PUSH, "UPDATE tasks SET due_date='2050-01-08',due_time='10:00',version=3 WHERE id='#d3'"),
        ],
        answer: quiet,
    },
    Situation {
        // Todoist knows the rule, so the next date comes from there.
        name: "a repeating task without the text of its rule that was completed",
        setup: "INSERT INTO task_completions(id,user_id,task_id,content,completed_at,due_date,next_due_date,closed,created_at)
             VALUES('#13','me','#d3','Water the plants','@now-60m','2050-01-04','2050-01-04',false,'@now-60m');
            UPDATE tasks SET due_string=NULL,version=2,updated_at='@now-60m' WHERE id='#d3'",
        jobs: &[(PUSH, ""), (PUSH, "")],
        answer: quiet,
    },
    Situation {
        name: "deleted things, children first",
        setup: "UPDATE tasks SET deleted_at='@now-5m',version=2 WHERE id IN ('#d1','#d2','#d5');
            UPDATE task_sections SET deleted_at='@now-5m',version=2 WHERE id='#c1';
            UPDATE task_labels SET deleted_at='@now-5m',version=2 WHERE id='#e1'; UPDATE task_filters SET deleted_at='@now-5m',version=2 WHERE id='#f1';
            UPDATE task_projects SET deleted_at='@now-5m',version=2 WHERE id IN ('#b2','#b3')",
        jobs: &[(PUSH, "")],
        answer: quiet,
    },
    Situation {
        name: "views, by the names that Todoist has for them",
        setup: "UPDATE task_view_options SET grouped_by='project',sorted_by=NULL,sort_order=NULL,version=2 WHERE id='#21';
            INSERT INTO task_view_options(id,user_id,view_key,grouped_by,sorted_by,sort_order,show_completed,todoist_state,todoist_version,created_at,updated_at) VALUES
             ('#22','me','project:#b2','label','due_date','asc',true,NULL,NULL,'@now-5m','@now-5m'),
             ('#23','me','inbox',NULL,'priority',NULL,false,NULL,NULL,'@now-5m','@now-5m'),
             ('#24','me','label:Home',NULL,NULL,NULL,true,NULL,NULL,'@now-5m','@now-5m'),
             ('#25','me','filter:#f1','due_date',NULL,NULL,false,NULL,NULL,'@now-5m','@now-5m'),
             ('#26','me','upcoming',NULL,NULL,NULL,false,NULL,NULL,'@now-5m','@now-5m'),
             ('#27','me','project:#b9','label',NULL,NULL,false,NULL,NULL,'@now-5m','@now-5m')",
        jobs: &[(PUSH, "")],
        answer: quiet,
    },
    Situation {
        name: "a view that Todoist refuses",
        setup: "UPDATE task_view_options SET sorted_by='due_date',version=2 WHERE id='#21';
            INSERT INTO task_view_options(id,user_id,view_key,show_completed,created_at,updated_at) VALUES('#22','me','inbox',true,'@now-5m','@now-5m')",
        jobs: &[(PUSH, ""), (PUSH, "")],
        answer: |ask| match ask.what() {
            "commands" => Some(Data(statuses(ask, |command| {
                if command["args"]["view_type"] == "today" { json!({"error_code":20}) } else { json!("ok") }
            }))),
            _ => quiet(ask),
        },
    },
    Situation {
        name: "a task that Todoist refuses each time, until the person asks for a sync",
        setup: TWO_NEW,
        jobs: &[
            (PUSH, ""),
            (PUSH, ""),
            (PUSH, ""),
            (PUSH, ""),
            (Job::TodoistManual, "INSERT INTO kamille_api_sync_jobs(account_id,generation,reason) VALUES('#a1',gen_random_uuid(),'manual')"),
            (PUSH, "UPDATE tasks SET content='Better',version=2 WHERE id='#d21'"),
        ],
        answer: |ask| match ask.what() {
            "commands" => Some(Data(statuses(ask, |command| match command["args"]["content"].as_str() {
                Some("Bad") => json!({"http_code":([400, 413, 422][ask.job % 3]),"error_code":19}),
                _ => json!("ok"),
            }))),
            _ => quiet(ask),
        },
    },
    Situation {
        name: "a new project that Todoist creates and does not archive",
        setup: "INSERT INTO task_projects(id,user_id,name,archived_at,created_at,updated_at) VALUES('#b10','me','Attic','@now-5m','@now-10m','@now-5m')",
        jobs: &[(PUSH, "")],
        answer: |ask| match ask.what() {
            "commands" => Some(Data(statuses(ask, |command| {
                if command["type"] == "project_archive" { json!({"error_code":20}) } else { json!("ok") }
            }))),
            _ => quiet(ask),
        },
    },
    Situation {
        name: "a hundred and one new tasks",
        setup: "INSERT INTO tasks(id,user_id,project_id,content,child_order,created_at,updated_at)
            SELECT ('d0000000-0000-4000-8000-'||lpad((1000+n)::text,12,'0'))::uuid,'me','#b1','Task '||n,10+n,'@now-10m','@now-10m' FROM generate_series(1,101) n",
        jobs: &[(PUSH, "")],
        answer: quiet,
    },
    Situation {
        name: "no clear answer, so the same commands go out again",
        setup: TWO_NEW,
        jobs: &[(PUSH, ""), (SCHEDULED, "UPDATE tasks SET content='Changed meanwhile',version=2 WHERE id='#d21'")],
        answer: |ask| match (ask.what(), ask.job) {
            ("commands", 0) => Some(Status(502)),
            _ => quiet(ask),
        },
    },
    Situation {
        name: "one command without an answer, so the same commands go out again",
        setup: TWO_NEW,
        jobs: &[(PUSH, ""), (PUSH, "")],
        answer: |ask| match (ask.what(), ask.job) {
            ("commands", 0) => Some(Data(statuses(ask, |command| match command["args"]["content"].as_str() {
                Some("Bad") => json!({"error_code":34,"http_code":503}),
                _ => json!("ok"),
            }))),
            _ => quiet(ask),
        },
    },
    Situation {
        name: "a created task without an id in the answer",
        setup: TWO_NEW,
        jobs: &[(PUSH, "")],
        answer: |ask| match ask.what() {
            "commands" => {
                let mut answer = accepted(ask);
                answer["temp_id_mapping"] = json!({});
                Some(Data(answer))
            }
            _ => quiet(ask),
        },
    },
    Situation {
        name: "a waiting batch of another Todoist account",
        setup: "UPDATE integration_sync_state SET cursor=cursor||'{\"pendingPush\":{\"todoistId\":\"299\",\"plannedAt\":\"@now-10m\",\"commands\":[],\"writes\":[]}}' WHERE account_id='#a1'",
        jobs: &[(PUSH, "")],
        answer: quiet,
    },
    Situation {
        name: "a task that changes while Todoist gets it",
        setup: REPORT,
        jobs: &[(PUSH, "")],
        answer: |ask| match (ask.what(), ask.before) {
            ("commands", 0) => Some(Meanwhile(
                "UPDATE tasks SET content='Write a long report',version=3 WHERE content='Write a short report' AND user_id='me'".into(),
                accepted(ask),
            )),
            _ => quiet(ask),
        },
    },
    Situation {
        name: "a busy database, which the job waits for",
        setup: REPORT,
        jobs: &[(PUSH, "")],
        answer: |ask| match ask.what() {
            "commands" => Some(Beside("#a1", Until::Seconds(3), "", Box::new(Data(accepted(ask))))),
            _ => quiet(ask),
        },
    },
    Situation {
        name: "an account that is disconnected while Todoist gets a change",
        setup: REPORT,
        jobs: &[(PUSH, ""), (PUSH, "")],
        answer: |ask| match ask.what() {
            "commands" => Some(Meanwhile(
                "UPDATE integration_accounts SET status='revoked' WHERE user_id='me' AND provider_slug='todoist';
                 UPDATE integration_sync_runs SET status='error',error='Disconnected',finished_at=now() WHERE status='running';
                 UPDATE integration_sync_state SET cursor='{}' WHERE cursor ? 'pendingPush'".into(),
                accepted(ask),
            )),
            _ => quiet(ask),
        },
    },
    Situation {
        name: "an account that is connected anew while Todoist gets a change",
        setup: REPORT,
        jobs: &[(PUSH, ""), (PUSH, "")],
        answer: |ask| match (ask.what(), ask.job) {
            ("commands", 0) => Some(Meanwhile(
                "UPDATE integration_credentials c SET id=gen_random_uuid() FROM integration_accounts a
                  WHERE a.id=c.account_id AND a.user_id='me' AND a.provider_slug='todoist';
                 UPDATE integration_sync_runs SET status='error',error='Reconnected',finished_at=now() WHERE status='running'".into(),
                accepted(ask),
            )),
            _ => quiet(ask),
        },
    },
    Situation {
        name: "the changes of both sides in one sync",
        setup: REPORT,
        jobs: &[(SCHEDULED, "")],
        answer: |ask| match ask.what() {
            "read" => news(ask, json!({"items":[{"id":"plumber","content":"From there","project_id":"inbox","child_order":5}]})),
            _ => quiet(ask),
        },
    },
];
