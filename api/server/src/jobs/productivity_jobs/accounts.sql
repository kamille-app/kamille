-- Two people who have the same things, in Kamille and at Todoist. Every situation starts
-- with the first one connected and everything in step. `#b2` is the id of a row and
-- `@now-1d` a time, see names.rs. The second person's ids are 100 higher.
INSERT INTO integration_providers(slug,display_name,category,auth_type,created_at,updated_at)
 VALUES('todoist','Todoist','productivity','oauth',now(),now()),('github','GitHub','productivity','oauth',now(),now())
 ON CONFLICT DO NOTHING;
INSERT INTO public."user"(id,name,email,created_at,updated_at)
 VALUES('me','Me','me@example.test','@now-30d','@now-30d'),('other','Other','other@example.test','@now-30d','@now-30d');
INSERT INTO integration_accounts(id,user_id,provider_slug,external_account_id,status,created_at,updated_at) VALUES
 ('#a1','me','todoist','300','connected','@now-20d','@now-1d'),
 ('#a2','me','github','500','connected','@now-20d','@now-1d'),
 ('#a101','other','todoist','400','error','@now-20d','@now-1d'),
 ('#a102','other','github','600','error','@now-20d','@now-1d');
-- The test fills in the tokens.
INSERT INTO integration_credentials(account_id,kind,expires_at,created_at,updated_at)
 SELECT id,'oauth','@now+1d','@now-20d','@now-1d' FROM integration_accounts WHERE user_id IN ('me','other');
INSERT INTO integration_sync_state(account_id,cursor,last_status,created_at,updated_at)
 SELECT id,CASE provider_slug WHEN 'todoist' THEN
   '{"syncToken":"before","notesSynced":true,"filtersSynced":true,"viewOptionsSynced":true}'::jsonb END,
  'ok','@now-20d','@now-1d' FROM integration_accounts WHERE user_id IN ('me','other');
INSERT INTO todoist_productivity(user_id,stats,fetched_at) VALUES('me','{"karma":1}','@now-60m');

CREATE TEMP TABLE people AS SELECT * FROM (VALUES('me',0),('other',100)) p(who,more);
CREATE OR REPLACE FUNCTION pg_temp.ref(kind text,number int) RETURNS uuid LANGUAGE sql AS
 $$ SELECT (kind||'0000000-0000-4000-8000-'||lpad(number::text,12,'0'))::uuid $$;
INSERT INTO task_projects(id,user_id,name,parent_project_id,is_inbox,child_order,created_at,updated_at)
 SELECT pg_temp.ref('b',n+more),who,name,CASE WHEN above IS NOT NULL THEN pg_temp.ref('b',above+more) END,n=1,n,'@now-20d','@now-2d'
 FROM people,(VALUES(1,'Inbox',NULL::int),(2,'Work',NULL),(3,'Garden',2)) v(n,name,above) ORDER BY more,n;
INSERT INTO task_sections(id,user_id,project_id,name,section_order,created_at,updated_at)
 SELECT pg_temp.ref('c',n+more),who,pg_temp.ref('b',2+more),name,n,'@now-20d','@now-2d'
 FROM people,(VALUES(1,'Now'),(2,'Later')) v(n,name) ORDER BY more,n;
INSERT INTO task_labels(id,user_id,name,created_at,updated_at)
 SELECT pg_temp.ref('e',1+more),who,'Home','@now-20d','@now-2d' FROM people;
INSERT INTO task_filters(id,user_id,name,query,created_at,updated_at)
 SELECT pg_temp.ref('f',1+more),who,'Urgent','p1','@now-20d','@now-2d' FROM people;
INSERT INTO tasks(id,user_id,project_id,section_id,parent_task_id,content,priority,labels,due_date,due_time,due_string,
  due_is_recurring,child_order,checked,completed_at,created_at,updated_at)
 SELECT pg_temp.ref('d',n+more),who,pg_temp.ref('b',project+more),CASE WHEN section IS NOT NULL THEN pg_temp.ref('c',section+more) END,
  CASE WHEN above IS NOT NULL THEN pg_temp.ref('d',above+more) END,content,priority,labels,due,at,string,coalesce(string LIKE 'every%',false),
  n,done,CASE WHEN done THEN '@now-3d'::timestamp END,'@now-20d','@now-2d'
 FROM people,(VALUES
  (1,2,1,NULL::int,'Write the report',2,'{Home}'::text[],'2050-01-03'::date,'09:00'::time,'2050-01-03 09:00',false),
  (2,2,1,1,'Collect the numbers',1,'{}',NULL,NULL,NULL,false),
  (3,1,NULL,NULL,'Water the plants',1,'{}','2050-01-04',NULL,'every day',false),
  (4,1,NULL,NULL,'Pay the rent',1,'{}',NULL,NULL,NULL,true),
  (5,1,NULL,NULL,'Call the plumber',1,'{}',NULL,NULL,NULL,false)
 ) v(n,project,section,above,content,priority,labels,due,at,string,done) ORDER BY more,n;
INSERT INTO task_completions(id,user_id,task_id,content,completed_at,closed,source,created_at)
 SELECT pg_temp.ref('1',4+more),who,pg_temp.ref('d',4+more),'Pay the rent','@now-3d',true,'app','@now-3d' FROM people;
INSERT INTO task_view_options(id,user_id,view_key,sorted_by,sort_order,todoist_state,todoist_version,created_at,updated_at)
 SELECT pg_temp.ref('2',1+more),who,'today','priority','desc',
  '{"groupedBy":null,"sortedBy":"priority","sortOrder":"desc","showCompleted":false}',1,'@now-20d','@now-2d' FROM people;
-- What Todoist last said about each of them.
CREATE TEMP TABLE remotes AS
 SELECT * FROM (VALUES('project','b',1,'inbox'),('project','b',2,'work'),('project','b',3,'garden'),('section','c',1,'now'),
  ('section','c',2,'later'),('label','e',1,'home'),('filter','f',1,'urgent'),('task','d',1,'report'),('task','d',2,'numbers'),
  ('task','d',3,'plants'),('task','d',4,'rent'),('task','d',5,'plumber')) v(kind,letter,n,remote);
CREATE OR REPLACE FUNCTION pg_temp.remote(ref uuid) RETURNS text LANGUAGE sql AS
 $$ SELECT remote FROM remotes r WHERE r.letter=left(ref::text,1) AND r.n=right(ref::text,2)::int $$;
INSERT INTO todoist_links(user_id,kind,local_id,remote_id,local_version,remote_updated_at,synced_at,created_at,remote_state)
 SELECT who,kind,pg_temp.ref(letter,n+more),remote,1,'@now-2d','@now-2d','@now-20d',CASE kind
  WHEN 'project' THEN (SELECT jsonb_build_object('name',name,'parentId',pg_temp.remote(parent_project_id),'color',color,
    'viewStyle',view_style,'isFavorite',false,'isCollapsed',false,'archived',false) FROM task_projects x WHERE x.id=pg_temp.ref(letter,n+more))
  WHEN 'section' THEN (SELECT jsonb_build_object('name',name,'projectId','work','archived',false)
    FROM task_sections x WHERE x.id=pg_temp.ref(letter,n+more))
  WHEN 'label' THEN '{"name":"Home","color":"charcoal","isFavorite":false}'
  WHEN 'filter' THEN '{"name":"Urgent","query":"p1","color":"charcoal","isFavorite":false}'
  ELSE (SELECT jsonb_build_object('content',content,'description','','projectId',pg_temp.remote(project_id),
    'sectionId',pg_temp.remote(section_id),'parentId',pg_temp.remote(parent_task_id),'priority',priority,'labels',labels,
    'due',CASE WHEN due_is_recurring THEN jsonb_build_object('date',due_date,'time',NULL,'repeat',due_string)
     WHEN due_date IS NOT NULL THEN jsonb_build_object('date',due_date,'time',due_time,'timezone',NULL) END,
    'deadline',NULL,'duration',NULL,'checked',checked,'childOrder',child_order) FROM tasks x WHERE x.id=pg_temp.ref(letter,n+more))
  END FROM people,remotes ORDER BY more,kind,n;
INSERT INTO todoist_comments(user_id,remote_id,remote_task_id,content,posted_uid,posted_at,synced_at)
 SELECT who,remote,task,content,author,'@now-5d','@now-2d'
 FROM people,(VALUES('first-note','report','Two pages are enough','300'),('second-note','report','Send it on Monday','301')) v(remote,task,content,author);
INSERT INTO task_changes(user_id,revision) VALUES('me',5),('other',5) ON CONFLICT(user_id) DO UPDATE SET revision=5;
-- What the second person did at GitHub, under the same ids that the first one meets.
INSERT INTO github_repositories(user_id,repo_id,name_with_owner,is_private,created_at,updated_at)
 VALUES('other','private','them/private',true,'@now-20d','@now-2d'),('other','open','them/open',false,'@now-20d','@now-2d');
INSERT INTO github_activity(user_id,kind,external_id,repo_id,day,occurred_at,count,window_key,created_at,updated_at) VALUES
 ('other','commit','private:%previous:private:'||'@previous+6d'::date,'private','@previous+6d','@previous+6d10:00',3,'private:%previous','@now-20d','@now-2d'),
 ('other','commit','%previous:open:'||'@previous+5d'::date,'open','@previous+5d','@previous+5d10:00',3,'%previous','@now-20d','@now-2d'),
 ('other','pr_merged','pull-1','open','@previous+5d','@previous+5d10:00',1,NULL,'@now-20d','@now-2d');
DROP TABLE people,remotes;
