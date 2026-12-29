BEGIN;
INSERT INTO public."user"(id,name,email,email_verified,created_at,updated_at) VALUES('digest','Test','digest@example.invalid',true,now(),now());
INSERT INTO public.user_preferences(user_id,preferences,created_at,updated_at)
 VALUES('digest','{"timezone":"America/New_York","notifications":{"summary":"weekly","summarySentThrough":"2026-01-01","summaries":{"daily":true,"weekly":true}}}',now(),now());
-- Two cycles on the 11th and the 12th. The last one that has a value is the
-- day, so a finished day does not lose its values to a cycle without any.
INSERT INTO public.whoop_cycles(user_id,external_id,start_time,timezone_offset,local_date,strain_state,recovery_score,step_count,created_at,updated_at)
 VALUES('digest','a','2026-05-11 03:00','-04:00','2026-05-11','SCORED',40,1000,now(),now()),
 ('digest','b','2026-05-11 18:00','-04:00','2026-05-11','SCORED',71,2000,now(),now()),
 ('digest','c','2026-05-12 03:00','-04:00','2026-05-12','SCORED',56,6000,now(),now()),
 ('digest','d','2026-05-12 18:00','-04:00','2026-05-12','PENDING_SCORE',NULL,NULL,now(),now());
SET LOCAL ROLE km_test_worker;
DO $summary$
DECLARE c jsonb; w jsonb; d jsonb:='{"period":"daily","end":"2026-05-11","email":"digest@example.invalid"}';
BEGIN
 SELECT v INTO c FROM public.kamille_worker_summary_candidates(NULL) v WHERE v->>'id'='digest';
 ASSERT c->>'zone'='America/New_York';
 w:=public.kamille_worker_summary_window('digest','2026-05-11','2026-05-11',c->>'zone','2026-05-12',NULL);
 ASSERT w->>'activities' IS NULL AND w->>'connected'='false';
 ASSERT jsonb_array_length(w->'cycles')=1 AND w#>>'{cycles,0,recovery_score}'='71' AND w#>>'{cycles,0,step_count}'='2000',w->>'cycles';
 w:=public.kamille_worker_summary_window('digest','2026-05-11','2026-05-12',c->>'zone',NULL,NULL);
 ASSERT jsonb_array_length(w->'cycles')=2 AND w#>>'{cycles,0,recovery_score}'='71',w->>'cycles';
 ASSERT w#>>'{cycles,1,recovery_score}'='56' AND w#>>'{cycles,1,step_count}'='6000',w->>'cycles';
 w:=public.kamille_worker_summary_window('digest','2026-05-12','2026-05-12',c->>'zone','2026-05-13',NULL);
 ASSERT jsonb_array_length(w->'cycles')=1 AND w#>>'{cycles,0,recovery_score}'='56',w->>'cycles';
 ASSERT public.kamille_worker_summary_state('digest','claim',d||'{"email":"other@example.invalid"}') IS NULL;
 ASSERT public.kamille_worker_summary_state('digest','claim',d||'{"period":"monthly"}') IS NULL;
 ASSERT public.kamille_worker_summary_state('digest','claim',d)='{"previous":null}';
 ASSERT public.kamille_worker_summary_state('digest','claim',d) IS NULL;
 ASSERT public.kamille_worker_summary_state('digest','release',d) IS NOT NULL;
 ASSERT public.kamille_worker_summary_state('digest','claim',d) IS NOT NULL;
 ASSERT public.kamille_worker_summary_state('digest','claim',d||'{"end":"2026-05-12"}') IS NOT NULL;
 ASSERT public.kamille_worker_summary_state('digest','release',d) IS NULL;
 ASSERT public.kamille_worker_summary_state('digest','claim',d||'{"period":"weekly"}')->>'previous'='2026-01-01';
END $summary$;
RESET ROLE;
-- The renderer needs a safe workout link and three ranked tasks, together
-- with the count of all open top-level tasks through the local day.
INSERT INTO public.activities(id,user_id,source,sport,visibility,created_at,updated_at,start_time,title)
 VALUES('17230000-0000-4000-a000-000000000001','digest','manual','run','private',now(),now(),'2026-05-12 03:55','Late run');
INSERT INTO public.task_projects(id,user_id,name,created_at,updated_at)
 VALUES('17230000-0000-4000-a000-000000000002','digest','Brief',now(),now());
INSERT INTO public.tasks(user_id,project_id,content,priority,due_date,due_time,checked,completed_at,created_at,updated_at)
 SELECT 'digest','17230000-0000-4000-a000-000000000002',title,priority,day::date,clock::time,done,CASE WHEN done THEN now() END,now(),now()
 FROM (VALUES
   ('Early',3,'2026-05-12','08:30',false),('Later',3,'2026-05-12','11:45',false),
   ('Yesterday',4,'2026-05-11',NULL,false),('Older',2,'2026-05-10',NULL,false),
   ('Done',4,'2026-05-10',NULL,true),('Future',4,'2026-05-13',NULL,false)
 ) tasks(title,priority,day,clock,done);
SET LOCAL ROLE km_test_worker;
DO $summary$
DECLARE w jsonb;
BEGIN
 ASSERT NOT has_table_privilege(current_user,'public.tasks','SELECT');
 w:=public.kamille_worker_summary_window('digest','2026-05-11','2026-05-11','America/New_York','2026-05-12',NULL);
 ASSERT w#>>'{activities,0,id}'='17230000-0000-4000-a000-000000000001';
 ASSERT w#>>'{activities,0,date}'='2026-05-11';
 ASSERT jsonb_array_length(w->'tasks')=3;
 ASSERT w#>'{tasks,0}' @> '{"title":"Yesterday","priority":4,"due_date":"2026-05-11","total":4,"carried":2}';
 ASSERT w#>>'{tasks,1,title}'='Early' AND w#>>'{tasks,2,title}'='Later';
 ASSERT w#>>'{tasks,1,due_time}'='08:30:00';
 ASSERT NOT (public.kamille_worker_summary_window('digest','2026-05-05','2026-05-11','America/New_York',NULL,NULL) ? 'tasks');
END $summary$;
RESET ROLE;
INSERT INTO public.kamille_api_mail_jobs(id,user_id,cadence) VALUES(gen_random_uuid(),'digest','monthly');
UPDATE public.user_preferences SET preferences='{"notifications":{"summary":"weekly","summaries":{}}}' WHERE user_id='digest';
SET LOCAL ROLE km_test_worker;
DO $summary$
DECLARE j jsonb;
BEGIN
 ASSERT public.kamille_worker_summary_window('digest','2026-05-11','2026-05-11','UTC','2026-05-12',NULL) IS NULL;
 j:=public.kamille_worker_summary_request(NULL,NULL);
 ASSERT j->>'user'='digest';
 ASSERT public.kamille_worker_summary_request(NULL,NULL) IS NULL;
 ASSERT NOT EXISTS(SELECT FROM public.kamille_worker_summary_candidates(NULL) v WHERE v->>'id'='digest');
 ASSERT EXISTS(SELECT FROM public.kamille_worker_summary_candidates((j->>'ticket')::uuid) v WHERE v->>'id'='digest');
 ASSERT public.kamille_worker_summary_request((j->>'ticket')::uuid,'{"sent":false}')='true';
 ASSERT public.kamille_worker_summary_request((j->>'ticket')::uuid,'{"sent":true}')='false';
END $summary$;
ROLLBACK;
