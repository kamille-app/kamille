-- Accounts for tasks_answers.rs: one with many lists, a friend of it with a few tasks of
-- their own, one whose rows are alike, one with repeating tasks, and ten that never opened the tasks. No other test
-- uses or changes them,
-- and none of them has Todoist (that is in todoist_answers.sql).
-- Every row has its own distance to the newest task, so that an answer shows which row
-- it came from. Completions have fixed times, because statistics count them by day.
-- Due dates are counted from today in the zone of the account. Its day differs from the
-- one in UTC, and does not change for the next two hours or more.
SET timezone='UTC';
INSERT INTO public."user"(id,name,username,email,email_verified,created_at,updated_at)
SELECT id,'Name of '||id,id,id||'@example.test',true,now(),now()
FROM (SELECT unnest(ARRAY['tasks-full','tasks-other','tasks-alike','tasks-repeat','tasks-none']) UNION ALL SELECT 'tasks-new-'||generate_series(1,9)) people(id);
INSERT INTO public.account(id,user_id,account_id,provider_id,password,created_at,updated_at)
SELECT u.id,u.id,u.id,'credential',a.password,now(),now()
FROM public."user" u CROSS JOIN public.account a WHERE a.id='auth-parity' AND u.id LIKE 'tasks-%';
INSERT INTO public.follows(follower_id,followed_id,created_at,updated_at)
VALUES ('tasks-full','tasks-other',now(),now()),('tasks-other','tasks-full',now(),now());

CREATE TEMP TABLE clock AS
SELECT zone,(now() AT TIME ZONE zone)::date AS today,
       date_trunc('milliseconds',now() AT TIME ZONE 'UTC')-interval '1 day' AS newest
FROM (SELECT CASE WHEN extract(hour FROM now())<10 THEN 'Etc/GMT+12' ELSE 'Etc/GMT-14' END AS zone) z;
INSERT INTO public.user_preferences(user_id,preferences,created_at,updated_at)
SELECT id,jsonb_build_object('timezone',zone),now(),now() FROM clock,unnest(ARRAY['tasks-full','tasks-other','tasks-alike','tasks-repeat']) id;
-- A time so many minutes before the newest task.
CREATE FUNCTION pg_temp.ago(minutes int) RETURNS timestamp LANGUAGE sql AS 'SELECT newest-minutes*interval ''1 minute'' FROM clock';
CREATE FUNCTION pg_temp.ref(kind text,n int) RETURNS uuid LANGUAGE sql IMMUTABLE AS
 $$SELECT (kind||'000000-0000-4000-8000-'||lpad(n::text,12,'0'))::uuid$$;

-- Errands and House have the same place, and so do Kitchen and Bath.
INSERT INTO public.task_projects(id,user_id,parent_project_id,name,description,color,view_style,child_order,default_order,
 is_inbox,is_favorite,is_collapsed,archived_at,deleted_at,created_at,updated_at,version)
SELECT pg_temp.ref('71',n),owner,pg_temp.ref('71',parent),name,description,color,style,place,n,inbox,favorite,collapsed,
       pg_temp.ago(archived),pg_temp.ago(deleted),pg_temp.ago(6000+made),pg_temp.ago(5000+made),version
FROM (VALUES
 (1,'tasks-full',NULL::int,'Inbox','','charcoal','list',0,true,false,false,NULL::int,NULL::int,1,1),
 (2,'tasks-full',NULL,'House','What the house needs','red','board',2,false,true,false,NULL,NULL,2,3),
 (3,'tasks-full',2,'Garden','','green','list',0,false,false,true,NULL,NULL,3,2),
 (4,'tasks-full',NULL,'Work','','blue','calendar',1,false,false,false,NULL,NULL,4,5),
 (5,'tasks-full',NULL,'Old flat','','grey','list',3,false,false,false,4005,NULL,5,7),
 (6,'tasks-full',NULL,'Gone project','','grey','list',4,false,false,false,NULL,4006,6,2),
 (7,'tasks-full',NULL,'Errands','','yellow','list',2,false,false,false,NULL,NULL,7,1),
 (21,'tasks-other',NULL,'Inbox','','charcoal','list',0,true,false,false,NULL,NULL,8,1),
 (22,'tasks-other',NULL,'House','','teal','list',1,false,false,false,NULL,NULL,9,4)
) p(n,owner,parent,name,description,color,style,place,inbox,favorite,collapsed,archived,deleted,made,version);
INSERT INTO public.task_sections(id,user_id,project_id,name,description,section_order,is_collapsed,archived_at,deleted_at,created_at,updated_at,version)
SELECT pg_temp.ref('72',n),owner,pg_temp.ref('71',project),name,description,place,collapsed,
       pg_temp.ago(archived),pg_temp.ago(deleted),pg_temp.ago(3900+n),pg_temp.ago(3800+n),n
FROM (VALUES
 (1,'tasks-full',2,'Kitchen','Sink and stove',1,false,NULL::int,NULL::int),
 (2,'tasks-full',2,'Bath','',1,true,NULL,NULL),
 (3,'tasks-full',2,'Cellar','',0,false,3703,NULL),
 (4,'tasks-full',2,'Gone section','',0,false,NULL,3704),
 (5,'tasks-full',4,'This week','',0,false,NULL,NULL),
 (21,'tasks-other',22,'Kitchen','',0,false,NULL,NULL)
) s(n,owner,project,name,description,place,collapsed,archived,deleted);
INSERT INTO public.task_labels(id,user_id,name,color,item_order,is_favorite,deleted_at,created_at,updated_at,version)
SELECT pg_temp.ref('74',n),owner,name,color,place,favorite,pg_temp.ago(deleted),pg_temp.ago(3600+n),pg_temp.ago(3500+n),n
FROM (VALUES
 (1,'tasks-full','quick','orange',1,true,NULL::int),
 (2,'tasks-full','deep','blue',0,false,NULL),
 (3,'tasks-full','café','red',1,false,NULL),
 (4,'tasks-full','never-return','red',1,false,3404),
 (21,'tasks-other','quick','green',0,false,NULL)
) l(n,owner,name,color,place,favorite,deleted);
INSERT INTO public.task_filters(id,user_id,name,query,color,item_order,is_favorite,deleted_at,created_at,updated_at,version)
SELECT pg_temp.ref('75',n),owner,name,query,color,place,favorite,pg_temp.ago(deleted),pg_temp.ago(3300+n),pg_temp.ago(3200+n),n
FROM (VALUES
 (1,'tasks-full','Soon','overdue | today','red',1,true,NULL::int),
 (2,'tasks-full','Lists','p1, @quick & !#Work, ##House, /Kitchen','blue',0,false,NULL),
 (3,'tasks-full','Unreadable','today & & p1','grey',1,false,NULL),
 (4,'tasks-full','never-return','today','grey',0,false,3104),
 (5,'tasks-full','Words','search: paint, no date & !subtask, 7 days, deadline before: 2091-01-01, recurring','lime',2,false,NULL),
 (21,'tasks-other','Soon','today','red',0,false,NULL)
) f(n,owner,name,query,color,place,favorite,deleted);

-- Of the tasks that are due today, 2, 3 and 26 differ only in the order of the day and
-- the order in their list. Task 11 is in an archived project.
INSERT INTO public.tasks(id,user_id,project_id,section_id,parent_task_id,content,description,priority,labels,
 due_date,due_time,due_timezone,due_string,due_is_recurring,due_repeat,deadline_date,duration_amount,duration_unit,child_order,day_order,
 is_collapsed,is_uncompletable,checked,completed_at,deleted_at,created_at,updated_at,version)
SELECT pg_temp.ref('73',n),owner,pg_temp.ref('71',project),pg_temp.ref('72',section),pg_temp.ref('73',parent),content,description,priority,labels::text[],
 today+due,at::time,zone_of,string,repeat IS NOT NULL,repeat::jsonb,today+deadline,long,unit,place,day_place,
 collapsed,heading,done IS NOT NULL,done::timestamp,pg_temp.ago(deleted),pg_temp.ago(40-n),pg_temp.ago(20-n/2),version
FROM clock,(VALUES
 (1,'tasks-full',1,NULL::int,NULL::int,'Water the plants','Back garden first',4,'{quick,café}',0,'09:00',NULL,'today 9am',NULL,NULL::int,15,'minute',3,-1,false,false,NULL,NULL::int,4),
 (2,'tasks-full',2,1,NULL,'Call the plumber','',3,'{quick}',0,NULL,NULL,'today',NULL,NULL,NULL,NULL,2,1,true,false,NULL,NULL,2),
 (3,'tasks-full',2,2,NULL,'Buy paint','White, for the door',3,'{}',0,NULL,NULL,'today',NULL,2,NULL,NULL,1,2,false,false,NULL,NULL,1),
 (4,'tasks-full',3,NULL,NULL,'Paint the fence','',1,'{deep}',-1,'18:30','Europe/Oslo','yesterday 18:30',NULL,NULL,2,'day',0,-1,false,false,NULL,NULL,1),
 (5,'tasks-full',4,5,NULL,'Send the report','',4,'{deep,quick}',-10,NULL,NULL,'10 days ago',NULL,-2,NULL,NULL,0,-1,false,false,NULL,NULL,6),
 (6,'tasks-full',4,NULL,NULL,'Clear the desk','',2,'{}',1,'17:00',NULL,'every day at 5pm','{"until":null,"anchorDay":null}',NULL,NULL,NULL,1,-1,false,false,NULL,NULL,3),
 (7,'tasks-full',1,NULL,NULL,'Renew the passport','',1,'{}',NULL,NULL,NULL,NULL,NULL,30,NULL,NULL,1,-1,false,false,NULL,NULL,1),
 (8,'tasks-full',2,1,2,'Find the number','',1,'{}',NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,1,-1,false,false,NULL,NULL,1),
 (9,'tasks-full',2,1,2,'Check the boiler','',1,'{}',NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,0,-1,false,false,'2026-03-04 08:00:00',NULL,2),
 (10,'tasks-full',2,1,8,'Look in the drawer','',1,'{}',3,NULL,NULL,'in 3 days',NULL,NULL,NULL,NULL,0,-1,false,false,NULL,NULL,1),
 (11,'tasks-full',5,NULL,NULL,'Hand over the keys','',4,'{quick}',0,NULL,NULL,'today',NULL,NULL,NULL,NULL,0,-1,false,false,NULL,NULL,1),
 (12,'tasks-full',1,NULL,NULL,'Forget the paint','',4,'{quick}',0,NULL,NULL,'today',NULL,NULL,NULL,NULL,0,-1,false,false,NULL,3012,1),
 (13,'tasks-full',7,NULL,NULL,'Order frames','To paint at home',1,'{}',NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,0,-1,false,false,NULL,NULL,1),
 (14,'tasks-full',1,NULL,NULL,'Learn to paint','',2,'{}',NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,1,-1,false,true,NULL,NULL,1),
 (15,'tasks-full',1,NULL,NULL,'Book the train','',1,'{quick}',NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,0,-1,false,false,'2026-03-02 23:30:00',NULL,2),
 (16,'tasks-full',2,NULL,NULL,'Sweep the stairs','',1,'{}',NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,0,-1,false,false,'2026-03-04 08:09:10.123456',NULL,2),
 (17,'tasks-full',4,5,NULL,'Read the contract','',1,'{deep}',-30,NULL,NULL,NULL,NULL,NULL,NULL,NULL,0,-1,false,false,'2026-03-04 08:09:10.123456',NULL,2),
 (18,'tasks-full',2,3,NULL,'Count the jars','',2,'{}',2,'08:15',NULL,NULL,NULL,NULL,NULL,NULL,0,-1,false,false,NULL,NULL,1),
 (19,'tasks-full',7,NULL,NULL,'Return the book','',1,'{}',-3,NULL,NULL,NULL,NULL,NULL,NULL,NULL,1,-1,false,false,NULL,NULL,1),
 (20,'tasks-full',7,NULL,NULL,'Pick up the parcel','',3,'{}',-3,NULL,NULL,NULL,NULL,NULL,NULL,NULL,2,-1,false,false,NULL,NULL,1),
 (21,'tasks-full',7,NULL,NULL,'Fix the bike','',3,'{}',-3,'07:00',NULL,NULL,NULL,NULL,NULL,NULL,3,-1,false,false,NULL,NULL,1),
 (22,'tasks-full',1,NULL,NULL,'Pay the bill','',1,'{}',-2,NULL,NULL,NULL,NULL,NULL,NULL,NULL,4,-1,false,false,NULL,NULL,1),
 (23,'tasks-full',1,NULL,NULL,'Water the plants again','',1,'{}',14,NULL,NULL,NULL,NULL,NULL,NULL,NULL,5,-1,false,false,NULL,NULL,1),
 (24,'tasks-full',1,NULL,NULL,'Plan the holiday','',1,'{}',75,NULL,NULL,NULL,NULL,NULL,NULL,NULL,6,-1,false,false,NULL,NULL,1),
 (25,'tasks-full',4,NULL,NULL,'Write the review','',1,'{}',-40,NULL,NULL,'every moon','{"until":null,"anchorDay":null}',NULL,NULL,NULL,2,-1,false,false,NULL,NULL,1),
 (26,'tasks-full',4,NULL,NULL,'Tidy the shelf','',3,'{}',0,NULL,NULL,NULL,NULL,NULL,NULL,NULL,0,2,false,false,NULL,NULL,1),
 (27,'tasks-full',4,NULL,6,'Wipe the lamp','',1,'{}',NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,0,-1,false,false,'2026-03-01 09:00:00',NULL,2),
 (28,'tasks-full',4,NULL,6,'Wipe the screen','',1,'{}',NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,1,-1,false,false,NULL,3011,1),
 (31,'tasks-other',21,NULL,NULL,'Water the plants','Front garden',2,'{quick}',0,NULL,NULL,'today',NULL,NULL,NULL,NULL,0,-1,false,false,NULL,NULL,1),
 (32,'tasks-other',22,21,NULL,'Paint the gate','',1,'{}',-1,NULL,NULL,'yesterday',NULL,NULL,NULL,NULL,0,-1,false,false,NULL,NULL,1),
 (33,'tasks-other',22,21,NULL,'Oil the hinge','',1,'{}',NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,1,-1,false,false,'2026-03-03 10:00:00',NULL,2)
) t(n,owner,project,section,parent,content,description,priority,labels,due,at,zone_of,string,repeat,deadline,long,unit,place,day_place,
    collapsed,heading,done,deleted,version);
-- One that is far away, whatever day it is.
INSERT INTO public.tasks(id,user_id,project_id,content,due_date,deadline_date,child_order,created_at,updated_at)
VALUES (pg_temp.ref('73',40),'tasks-full',pg_temp.ref('71',1),'Open the time capsule','2090-05-06','2090-05-07',7,pg_temp.ago(0),pg_temp.ago(0));

-- Completion 2 was undone, 3 is part of 4, and 4 and 5 have the same time. That of 7 is
-- on another day in the zone of the account than in UTC, in both of its possible zones.
INSERT INTO public.task_completions(id,user_id,task_id,content,completed_at,due_date,due_time,due_string,due_repeat,next_due_date,next_due_time,closed,
 parent_completion_id,reset_subtask_ids,source,undone_at,created_at)
SELECT pg_temp.ref('76',n),owner,pg_temp.ref('73',task),content,done::timestamp,due::date,at::time,string,repeat::jsonb,next::date,next_at::time,next IS NULL,
 pg_temp.ref('76',parent),CASE WHEN n=1 THEN ARRAY[pg_temp.ref('73',10)] ELSE '{}' END,source,undone::timestamp,pg_temp.ago(2900-n)
FROM (VALUES
 (1,'tasks-full',6,'Clear the desk','2026-03-02 16:00:00','2026-03-02','17:00','every day at 5pm','{"until":null,"anchorDay":null}','2026-03-03','17:00',NULL::int,'app',NULL),
 (2,'tasks-full',6,'Clear the desk','2026-03-03 16:10:00','2026-03-03','17:00','every day at 5pm','{"until":null,"anchorDay":null}','2026-03-04','17:00',NULL,'app','2026-03-03 16:20:00'),
 (3,'tasks-full',9,'Check the old boiler','2026-03-04 08:09:10.123456',NULL,NULL,NULL,NULL,NULL,NULL,4,'app',NULL),
 (4,'tasks-full',16,'Sweep the stairs','2026-03-04 08:09:10.123456','2026-03-04',NULL,'today',NULL,NULL,NULL,NULL,'auto',NULL),
 (5,'tasks-full',6,'Clear the desk','2026-03-04 08:09:10.123456','2026-03-05','17:00','every day at 5pm','{"until":null,"anchorDay":null}','2026-03-05','17:00',NULL,'todoist',NULL),
 (6,'tasks-full',17,'Read the contract','2026-01-15 12:00:00',NULL,NULL,NULL,NULL,NULL,NULL,NULL,'todoist',NULL),
 (7,'tasks-full',15,'Book the train','2026-03-02 23:30:00',NULL,NULL,NULL,NULL,NULL,NULL,NULL,'app',NULL),
 (8,'tasks-full',12,'Forget the paint','2026-02-01 12:00:00',NULL,NULL,NULL,NULL,NULL,NULL,NULL,'app',NULL),
 (21,'tasks-other',33,'Oil the hinge','2026-03-03 10:00:00',NULL,NULL,NULL,NULL,NULL,NULL,NULL,'app',NULL)
) c(n,owner,task,content,done,due,at,string,repeat,next,next_at,parent,source,undone);

-- Enough of a deleted task that the history has a second page. No other list has them.
INSERT INTO public.task_completions(id,user_id,task_id,content,completed_at,closed,source,created_at)
SELECT pg_temp.ref('76',50+n),'tasks-full',pg_temp.ref('73',12),'Forget it '||n,timestamp '2026-01-10'+n*interval '1 hour',true,'app',pg_temp.ago(3100-n)
FROM generate_series(1,15) n;

-- The last three are about a list that is gone, one of somebody else, and none.
INSERT INTO public.task_view_options(user_id,view_key,grouped_by,sorted_by,sort_order,show_completed,priority_filter,label_filter,created_at,updated_at,version)
SELECT owner,key,grouped,sorted,direction,completed,priority,label,pg_temp.ago(2800),pg_temp.ago(2700),n
FROM (VALUES
 (1,'tasks-full','inbox',NULL,'alphabetically','desc',true,NULL::int,NULL),
 (2,'tasks-full','today','project',NULL,NULL,false,4,'quick'),
 (3,'tasks-full','project:71000000-0000-4000-8000-000000000002','priority','due_date','asc',false,1,NULL),
 (4,'tasks-full','label:quick','label',NULL,NULL,true,NULL,NULL),
 (5,'tasks-full','filter:75000000-0000-4000-8000-000000000001',NULL,'deadline','asc',false,NULL,'deep'),
 (6,'tasks-full','project:71000000-0000-4000-8000-000000000006','priority',NULL,NULL,false,NULL,NULL),
 (7,'tasks-full','project:71000000-0000-4000-8000-000000000022','priority',NULL,NULL,false,NULL,NULL),
 (8,'tasks-full','label:unknown','priority',NULL,NULL,false,NULL,NULL),
 (1,'tasks-other','upcoming','priority',NULL,NULL,false,NULL,NULL)
) v(n,owner,key,grouped,sorted,direction,completed,priority,label);
-- Rows that differ in nothing but their id and their name. They are written in the order that
-- a list does not have, so that one without a last key shows it. Of the due dates only the
-- day is known, and not how somebody wrote it.
INSERT INTO public.task_projects(id,user_id,name,color,view_style,child_order,default_order,is_inbox,created_at,updated_at)
VALUES (pg_temp.ref('71',51),'tasks-alike','Inbox','charcoal','list',0,0,true,pg_temp.ago(2600),pg_temp.ago(2600));
INSERT INTO public.task_filters(id,user_id,name,query,color,item_order,created_at,updated_at)
SELECT pg_temp.ref('75',n),'tasks-alike','Same','today',CASE n WHEN 51 THEN 'red' ELSE 'blue' END,0,pg_temp.ago(2600),pg_temp.ago(2600)
FROM unnest(ARRAY[52,51]) WITH ORDINALITY f(n,place) ORDER BY place;
INSERT INTO public.tasks(id,user_id,project_id,content,due_date,child_order,checked,completed_at,created_at,updated_at)
SELECT pg_temp.ref('73',n),'tasks-alike',pg_temp.ref('71',51),'Alike '||n,today+due,0,done IS NOT NULL,done::timestamp,pg_temp.ago(2600),pg_temp.ago(2600)
FROM clock,(VALUES (1,53,0,NULL),(2,52,0,NULL),(3,51,0,NULL),(4,56,-1,NULL),(5,55,-1,NULL),(6,54,-1,NULL),
 (7,57,NULL::int,'2026-03-04 08:00:00'),(8,58,NULL,'2026-03-04 08:00:00'),(9,59,NULL,'2026-03-04 08:00:00')) t(place,n,due,done) ORDER BY place;
INSERT INTO public.task_completions(id,user_id,task_id,content,completed_at,closed,source,created_at)
SELECT pg_temp.ref('76',n+20),'tasks-alike',pg_temp.ref('73',n),'Alike '||n,'2026-03-04 08:00:00',true,'app',pg_temp.ago(2600)
FROM unnest(ARRAY[58,59,57]) WITH ORDINALITY c(n,place) ORDER BY place;
INSERT INTO public.task_view_options(user_id,view_key,show_completed,created_at,updated_at)
SELECT 'tasks-alike',key,false,pg_temp.ago(2600),pg_temp.ago(2600)
FROM unnest(ARRAY['upcoming','today','inbox']) WITH ORDINALITY v(key,place) ORDER BY place;
-- With this the database reads the few rows in the order they were written, and not by an index.
ANALYZE public.task_view_options;

-- Tasks that repeat, and of which nobody knows how: the text with the rule is missing. Todoist
-- has every second one. It knows the rule, so the next date comes from there.
INSERT INTO public.task_projects(id,user_id,name,color,view_style,child_order,default_order,is_inbox,created_at,updated_at)
VALUES (pg_temp.ref('71',61),'tasks-repeat','Inbox','charcoal','list',0,0,true,pg_temp.ago(2600),pg_temp.ago(2600));
INSERT INTO public.tasks(id,user_id,project_id,content,due_date,due_time,due_is_recurring,child_order,created_at,updated_at)
SELECT pg_temp.ref('73',n),'tasks-repeat',pg_temp.ref('71',61),'Repeat '||n,date '2090-01-01'+n-60,CASE WHEN n>62 THEN time '09:00' END,true,n,pg_temp.ago(2600),pg_temp.ago(2600)
FROM generate_series(61,64) n;
INSERT INTO public.todoist_links(user_id,kind,local_id,remote_id,local_version,synced_at,created_at)
SELECT 'tasks-repeat','task',pg_temp.ref('73',n),'repeat-'||n,1,now(),now() FROM unnest(ARRAY[62,64]) n;
INSERT INTO public.task_changes(user_id,revision) VALUES ('tasks-full',41),('tasks-other',7),('tasks-alike',1),('tasks-repeat',1)
ON CONFLICT (user_id) DO UPDATE SET revision=excluded.revision;
DROP TABLE clock;
