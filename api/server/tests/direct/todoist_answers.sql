-- Accounts for todoist_answers.rs, all with Todoist: one with comments and karma, another
-- one that asks for what the first has, one whose connection ended, one with a goal for
-- each week, and one with a small plan. No other test uses or changes them.
-- The ciphertext is AES-256-GCM with the disposable server key [1;32], and the comment
-- beside it is its text. Ids start at 101, because tasks_answers.sql has the others.
SET timezone='UTC';
CREATE TEMP TABLE people(n int,id text,status text,enc text,iv text);
INSERT INTO people VALUES
 (1,'todoist-linked','connected','4wTQ8OSm1Jt66qf8eYHAXRgCrVesIk7bEcvQcYFFbzAxELbGZLPG6w==','TT3R0Y0Hch3hF5tQ'), -- access of todoist-linked
 (2,'todoist-other','connected','mt5ttXgfxEl0OI6Dr/b9i0oueZeDiaLAi8RbSSNrQrDbyTCYyKRB','zShdEyvUtBvbLpyW'), -- access of todoist-other
 (3,'todoist-ended','error','7I1l14y+N79nRp1sRxWlPy9IKzDLZopJCC7YTNaTmbMq0x2Nr+Ha','1xqv/insXk0ku+cb'), -- access of todoist-ended
 (4,'todoist-goals','connected','5hYOS3oy9tjOM5Ot3qygssdbhZNDe2au/WI+rRENaqrHbgCGEYIj','vYH9p857UHEXUPr/'), -- access of todoist-goals
 (5,'todoist-small','connected','3gs9w0jZtB0liFlxeqlHPRVIoezrnm6N3B6M01ZxrIexSWjZ4sYJ','YwkN4ud6TqzmgFue'); -- access of todoist-small
INSERT INTO public."user"(id,name,username,email,email_verified,created_at,updated_at)
SELECT id,'Name of '||id,id,id||'@example.test',true,now(),now() FROM people;
INSERT INTO public.account(id,user_id,account_id,provider_id,password,created_at,updated_at)
SELECT p.id,p.id,p.id,'credential',a.password,now(),now() FROM people p CROSS JOIN public.account a WHERE a.id='auth-parity';

CREATE TEMP TABLE clock AS
SELECT zone,(now() AT TIME ZONE zone)::date AS today,date_trunc('week',now() AT TIME ZONE zone)::date AS monday,
       date_trunc('milliseconds',now() AT TIME ZONE 'UTC')-interval '1 day' AS newest
FROM (SELECT CASE WHEN extract(hour FROM now())<10 THEN 'Etc/GMT+12' ELSE 'Etc/GMT-14' END AS zone) z;
INSERT INTO public.user_preferences(user_id,preferences,created_at,updated_at)
SELECT id,jsonb_build_object('timezone',zone),now(),now() FROM clock,people;
CREATE FUNCTION pg_temp.ago(minutes int) RETURNS timestamp LANGUAGE sql AS 'SELECT newest-minutes*interval ''1 minute'' FROM clock';
CREATE FUNCTION pg_temp.ref(kind text,n int) RETURNS uuid LANGUAGE sql IMMUTABLE AS
 $$SELECT (kind||'000000-0000-4000-8000-'||lpad(n::text,12,'0'))::uuid$$;

INSERT INTO public.integration_providers(slug,display_name,category,auth_type,created_at,updated_at)
VALUES ('todoist','Todoist','tasks','oauth',now(),now()) ON CONFLICT (slug) DO NOTHING;
INSERT INTO public.integration_accounts(id,user_id,provider_slug,external_account_id,status,last_error,created_at,updated_at)
SELECT pg_temp.ref('78',n),id,'todoist','person-'||n,status,CASE status WHEN 'error' THEN 'Access ended.' END,now(),now() FROM people;
-- The account whose connection ended has no credential left.
INSERT INTO public.integration_credentials(account_id,kind,access_token_enc,access_token_iv,expires_at,deleted_at,raw,created_at,updated_at)
SELECT pg_temp.ref('78',n),'oauth',enc,iv,timezone('utc',now())+interval '1 day',CASE status WHEN 'error' THEN now() END,
       '{"scope":"never-return"}',now(),now() FROM people;
INSERT INTO public.integration_sync_state(account_id,cursor,created_at,updated_at)
SELECT pg_temp.ref('78',n),jsonb_build_object('syncToken','never-return','planLimits',
  CASE n WHEN 5 THEN '{"tasksPerProject":2,"labelsPerTask":1,"activeProjects":2,"sectionsPerProject":1,"activityLogDays":7}'::jsonb
   ELSE '{"tasksPerProject":300,"labelsPerTask":100,"activeProjects":300,"sectionsPerProject":20,"activityLogDays":36500}' END),now(),now()
FROM people;

INSERT INTO public.task_projects(id,user_id,name,color,child_order,is_inbox,created_at,updated_at)
SELECT pg_temp.ref('71',n),owner,name,color,n,name='Inbox',pg_temp.ago(900-n),pg_temp.ago(900-n) FROM (VALUES
 (101,'todoist-linked','Inbox','charcoal'),(102,'todoist-linked','Garden','green'),(103,'todoist-linked','Work','blue'),
 (121,'todoist-other','Inbox','charcoal'),(131,'todoist-ended','Inbox','charcoal'),(141,'todoist-goals','Inbox','charcoal'),
 (151,'todoist-small','Inbox','charcoal'),(152,'todoist-small','Full','red')) p(n,owner,name,color);
INSERT INTO public.task_sections(id,user_id,project_id,name,created_at,updated_at)
VALUES (pg_temp.ref('72',151),'todoist-small',pg_temp.ref('71',152),'Only',pg_temp.ago(800),pg_temp.ago(800));
-- Task 102 did not reach Todoist yet, and 104 is deleted.
INSERT INTO public.tasks(id,user_id,project_id,content,due_date,child_order,deleted_at,created_at,updated_at)
SELECT pg_temp.ref('73',n),owner,pg_temp.ref('71',project),content,today+due,n,pg_temp.ago(deleted),pg_temp.ago(n-101),pg_temp.ago(n-101)
FROM clock,(VALUES
 (101,'todoist-linked',102,'Plant the bulbs',0,NULL::int),(102,'todoist-linked',101,'Too new',0,NULL),
 (103,'todoist-linked',102,'Rake the leaves',NULL,NULL),(104,'todoist-linked',102,'Dig a pond',NULL,500),
 (121,'todoist-other',121,'Plant the bulbs',NULL,NULL),(131,'todoist-ended',131,'Sell the car',NULL,NULL),
 (151,'todoist-small',152,'One',NULL,NULL),(152,'todoist-small',152,'Two',NULL,NULL),(153,'todoist-small',151,'Three',NULL,NULL)
) t(n,owner,project,content,due,deleted);
INSERT INTO public.todoist_links(user_id,kind,local_id,remote_id,local_version,synced_at,created_at)
SELECT owner,kind,pg_temp.ref(CASE kind WHEN 'task' THEN '73' ELSE '71' END,n),remote,1,pg_temp.ago(300),pg_temp.ago(300) FROM (VALUES
 ('todoist-linked','task',101,'task-1'),('todoist-linked','task',103,'task-3'),('todoist-linked','task',104,'task-4'),
 ('todoist-linked','project',102,'project-2'),('todoist-linked','project',103,'project-3'),
 ('todoist-other','task',121,'task-1'),('todoist-ended','task',131,'task-1'),('todoist-small','task',151,'task-1')) l(owner,kind,n,remote);
-- Two comments have the same time. Only the first is by this person.
INSERT INTO public.todoist_comments(id,user_id,remote_id,remote_task_id,content,posted_uid,posted_at,attachment,synced_at)
SELECT pg_temp.ref('77',n),owner,remote,task,content,author,pg_temp.ago(ago),file::jsonb,pg_temp.ago(200) FROM (VALUES
 (101,'todoist-linked','note-1','task-1','Ask about the soil','person-1',250,NULL),
 (102,'todoist-linked','note-2','task-1','See this','person-9',240,'{"resourceType":"file","fileName":"plan.pdf","fileUrl":"https://files.example.test/plan.pdf"}'),
 (103,'todoist-linked','note-3','task-1','And this','person-9',240,'{"resourceType":"website","title":"Bulbs","url":"https://example.test/bulbs"}'),
 (104,'todoist-linked','note-4','task-3','Before the snow',NULL,230,'{"resourceType":"file","url":"javascript:never()"}'),
 (105,'todoist-linked','note-6','task-3','After the snow','person-1',225,NULL),
 (121,'todoist-other','note-1','task-1','Mine alone','person-2',220,NULL),
 (131,'todoist-ended','note-1','task-1','What did it cost?','person-3',210,NULL)) c(n,owner,remote,task,content,author,ago,file);

-- What Todoist said last. The account `small` never asked.
INSERT INTO public.todoist_productivity(user_id,stats,fetched_at)
SELECT p.id,jsonb_build_object('karma',2512,'karmaTrend','up','karmaLastUpdate',-5,'completedCount',310,
  'karmaGraph',jsonb_build_array(jsonb_build_object('date',today-9,'karma',2400),jsonb_build_object('date',today-3,'karma',2470)),
  'karmaUpdates','[{"at":"2026-03-04T10:00:00.000Z","newKarma":2512,"gained":7,"lost":12,"gainReasons":[1,7],"lossReasons":[50,99]}]'::jsonb,
  'days',jsonb_build_array(jsonb_build_object('date',today-1,'completed',4,'byProject',
     '[{"remoteProjectId":"project-3","completed":3},{"remoteProjectId":"project-2","completed":1}]'::jsonb),
     jsonb_build_object('date',today,'completed',2,'byProject','[{"remoteProjectId":"unknown","completed":2}]'::jsonb)),
  'weeks',jsonb_build_array(jsonb_build_object('from',CASE WHEN p.n=4 THEN monday ELSE today-6 END,'to',CASE WHEN p.n=4 THEN monday+6 ELSE today END,'completed',11,'byProject','[{"remoteProjectId":"project-2","completed":11}]'::jsonb)),
  'goals',jsonb_build_object('dailyGoal',5,'weeklyGoal',20,'daysOff','[6,7]'::jsonb,'vacationMode',false,'karmaDisabled',false,
     'currentDailyStreak',jsonb_build_object('count',3,'start',today-3,'end',today-1),
     'maxDailyStreak','{"count":12,"start":"2026-01-01","end":"2026-01-12"}'::jsonb,
     'currentWeeklyStreak',CASE WHEN p.n=4 THEN jsonb_build_object('count',2,'start',monday-28,'end',monday-15) ELSE '{"count":0,"start":null,"end":null}' END,
     'maxWeeklyStreak','{"count":4,"start":"2026-01-05","end":"2026-02-01"}'::jsonb),
  'weekLog',jsonb_build_object('filled',p.n<>4,'weeks',jsonb_build_array(
     jsonb_build_object('week',monday-21,'goal',20,'completed',4),jsonb_build_object('week',monday-14,'goal',20,'completed',20),
     jsonb_build_object('week',monday-7,'goal',20,'completed',19),jsonb_build_object('week',monday,'goal',20,'completed',8)))),
  timestamptz '2026-03-05T00:00:00Z' FROM people p,clock WHERE p.n<5;
-- The oldest day is older than a year, and the last one is also in the list of days.
INSERT INTO public.todoist_karma_days(user_id,day,karma,updated_at)
SELECT p.id,today-ago,karma,now() FROM people p,clock,(VALUES (400,100),(20,2300),(3,2480),(1,2490)) d(ago,karma) WHERE p.n IN (1,3);
-- Week 2 of the goals was paused.
UPDATE public.user_preferences SET preferences=preferences||jsonb_build_object('weeklyGoals',
  '{"food":{"off":false,"targets":[]},"workouts":{"off":false,"targets":[]},"tasks":{"off":false,"targets":[]}}'::jsonb
  ||jsonb_build_object('pausedWeeks',jsonb_build_array(monday-7))) FROM clock WHERE user_id='todoist-goals';
DROP TABLE clock,people;

-- What a request leaves in the database, for a test that only has the routes.
CREATE SCHEMA productivity_test;
GRANT USAGE ON SCHEMA productivity_test TO kamille_parity_auth;
CREATE FUNCTION productivity_test.left_by(person text) RETURNS jsonb LANGUAGE sql SECURITY DEFINER SET search_path=pg_catalog AS $$
 SELECT jsonb_build_object(
  'effects',(SELECT coalesce(jsonb_agg(action ORDER BY action),'[]') FROM public.kamille_api_effects WHERE user_id=person),
  'comments',(SELECT coalesce(jsonb_agg(jsonb_build_object('id',id,'remote',remote_id,'task',remote_task_id,'content',content,'author',posted_uid) ORDER BY remote_task_id,posted_at,remote_id),'[]')
    FROM public.todoist_comments WHERE user_id=person),
  'karma days',(SELECT coalesce(jsonb_agg(jsonb_build_array(day,karma) ORDER BY day),'[]') FROM public.todoist_karma_days WHERE user_id=person AND karma<>100),
  'week log',(SELECT stats->'weekLog' FROM public.todoist_productivity WHERE user_id=person))
$$;
-- What a change noted for the worker, which then starts from nothing again. That somebody
-- opened a page is noted after the answer, at no certain time, and stays for `left_by`.
CREATE FUNCTION productivity_test.noted(person text) RETURNS SETOF text LANGUAGE sql SECURITY DEFINER SET search_path=pg_catalog AS $$
 WITH gone AS (DELETE FROM public.kamille_api_effects WHERE user_id=person AND action<>'todoist-open' RETURNING action) SELECT action FROM gone ORDER BY action
$$;
-- A sync that saves a comment while a request waits for Todoist.
CREATE FUNCTION productivity_test.meanwhile(person text) RETURNS void LANGUAGE sql SECURITY DEFINER SET search_path=pg_catalog AS $$
 UPDATE public.todoist_comments SET content='Saved meanwhile' WHERE user_id=person AND remote_id='note-1'
$$;
REVOKE ALL ON FUNCTION productivity_test.left_by(text),productivity_test.noted(text),productivity_test.meanwhile(text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION productivity_test.left_by(text),productivity_test.noted(text),productivity_test.meanwhile(text) TO kamille_parity_auth;
