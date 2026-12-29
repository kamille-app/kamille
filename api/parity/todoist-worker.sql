BEGIN;
SET LOCAL timezone='UTC';
INSERT INTO public."user"(id,name,email,created_at,updated_at) VALUES('td-sync','Fixture','td-sync@example.invalid',now(),now());
INSERT INTO public.integration_providers(slug,display_name,category,auth_type,created_at,updated_at)
 VALUES('todoist','Todoist','tasks','oauth',now(),now()) ON CONFLICT DO NOTHING;
WITH a AS (INSERT INTO public.integration_accounts(user_id,provider_slug,external_account_id,status,created_at,updated_at)
 VALUES('td-sync','todoist','300','connected',now(),now()) RETURNING id),
s AS (INSERT INTO public.kamille_api_sync_jobs(account_id,generation,reason) SELECT id,gen_random_uuid(),'manual' FROM a)
INSERT INTO public.integration_credentials(account_id,kind,access_token_enc,access_token_iv,created_at,updated_at)
 SELECT id,'oauth','fake','one',now(),now() FROM a;
SET LOCAL ROLE km_test_worker;
DO $test$
DECLARE g jsonb:=public.kamille_worker_todoist_request()->'grant'; p jsonb:='{"commands":[{"uuid":"stable"}],"writes":[]}';
BEGIN
 ASSERT g->>'profile'='300';
 ASSERT public.kamille_worker_todoist('td-sync','start','{"trigger":"open"}')='{"busy":true}';
 ASSERT public.kamille_worker_todoist('td-sync','access',g||'{"profile":"changed"}') IS NULL;
 ASSERT public.kamille_worker_todoist('td-sync','access',g||jsonb_build_object('credential',gen_random_uuid())) IS NULL;
 ASSERT public.kamille_worker_todoist('td-sync','access',g)->>'iv'='one';
 ASSERT public.kamille_worker_todoist('td-sync','pending',g||jsonb_build_object('pending',p))='{}';
 ASSERT public.kamille_worker_todoist('td-sync','checkpoint',g||'{"cursor":{}}') IS NULL;
 ASSERT public.kamille_worker_todoist('td-sync','error',g)='{}';
 ASSERT public.kamille_worker_todoist('td-sync','access',g) IS NULL;
 g:=public.kamille_worker_todoist('td-sync','start','{"trigger":"push"}');
 ASSERT g#>'{cursor,pendingPush}'=p;
 ASSERT public.kamille_worker_todoist('td-sync','checkpoint',g||jsonb_build_object('previous',p,'cursor','{"syncToken":"next"}'::jsonb,'full',true))='{}';
 ASSERT public.kamille_worker_todoist('td-sync','finish',g||'{"count":2,"failed":0}')='{}';
 g:=public.kamille_worker_todoist('td-sync','start','{"trigger":"open"}');
 ASSERT g->'cursor'='{"syncToken":"next"}';
 ASSERT public.kamille_worker_todoist('td-sync','lost',g||'{"old":"stale"}') IS NULL;
 ASSERT public.kamille_worker_todoist('td-sync','finish',g||'{"count":0,"failed":0}')='{}';
END $test$;
DO $test$
DECLARE g jsonb:=public.kamille_worker_todoist('td-sync','start','{"trigger":"scheduled"}');
 p uuid:=gen_random_uuid(); sec uuid:=gen_random_uuid(); task uuid:=gen_random_uuid();
 t jsonb; changes jsonb; state0 jsonb; bad boolean:=false;
BEGIN
 ASSERT NOT has_function_privilege('public.kamille_todoist_snapshot(text)','EXECUTE');
 ASSERT NOT has_function_privilege('public.kamille_todoist_change(text,jsonb)','EXECUTE');
 ASSERT public.kamille_worker_todoist('other','snapshot',g) IS NULL;
 ASSERT public.kamille_worker_todoist('td-sync','snapshot',g)='[]';
 t:='{"kind":"task","action":"save","remote":"tt","raw":{},"state":{"projectId":"p","sectionId":"s","content":"Fixture","description":"","priority":2,"labels":["Home"],"checked":true,"childOrder":1,"due":{"date":"2026-12-20","time":"12:00:00"}}}'::jsonb||
   jsonb_build_object('id',task,'project',p,'section',sec);
 changes:=jsonb_build_array(
  '{"kind":"project","action":"save","remote":"p","raw":{},"state":{"name":"A","isFavorite":false,"color":"red","isCollapsed":false,"viewStyle":"list"}}'::jsonb||jsonb_build_object('id',p),
  '{"kind":"label","action":"save","remote":"l","raw":{},"state":{"name":"Home","isFavorite":false,"color":"blue"}}'::jsonb||jsonb_build_object('id',gen_random_uuid()),
  '{"kind":"filter","action":"save","remote":"f","raw":{},"state":{"name":"F","query":"today","isFavorite":false,"color":"red"}}'::jsonb||jsonb_build_object('id',gen_random_uuid()),
  '{"kind":"section","action":"save","remote":"s","raw":{},"state":{"name":"S","projectId":"p"}}'::jsonb||jsonb_build_object('id',sec,'project',p),t);
 ASSERT public.kamille_worker_todoist('td-sync','apply',g||jsonb_build_object('changes',changes,'bump',true))='{}';
 state0:=public.kamille_worker_todoist('td-sync','snapshot',g);
 ASSERT jsonb_array_length(state0)=5;
 ASSERT state0#>>'{4,content}'='Fixture';
 BEGIN
   PERFORM public.kamille_worker_todoist('td-sync','apply',g||jsonb_build_object('changes',jsonb_build_array(t||'{"version":4}')));
 EXCEPTION WHEN raise_exception THEN bad:=SQLERRM='Task version changed'; END;
 ASSERT bad;
 bad:=false;
 BEGIN
   PERFORM public.kamille_worker_todoist('td-sync','apply',g||jsonb_build_object('changes',jsonb_build_array(t||jsonb_build_object('version',1,'project',gen_random_uuid()))));
 EXCEPTION WHEN raise_exception THEN bad:=SQLERRM='Invalid project'; END;
 ASSERT bad;
 ASSERT public.kamille_worker_todoist('td-sync','snapshot',g)=state0;
 t:=jsonb_set(t,'{state,checked}','false')||'{"version":1}';
 ASSERT public.kamille_worker_todoist('td-sync','apply',g||jsonb_build_object('changes',jsonb_build_array(t)))='{}';
END $test$;
RESET ROLE;
DO $verify$
DECLARE task uuid; stamp timestamptz:=clock_timestamp(); fence jsonb;
BEGIN
 UPDATE public.tasks SET due_is_recurring=true,due_string='every day',version=version+1 WHERE user_id='td-sync' RETURNING id INTO STRICT task;
 INSERT INTO public.task_completions(user_id,task_id,content,completed_at,closed,source,created_at,next_due_date)
 VALUES('td-sync',task,'Fixture',stamp,false,'app',stamp,current_date+1);
 fence:=public.kamille_todoist_snapshot('td-sync')#>'{4,waiting}';
 ASSERT fence IS NOT NULL AND fence<>'null'::jsonb;
 PERFORM public.kamille_todoist_change('td-sync',jsonb_build_object('kind','task','id',task,'remote','tt','action','ack','state','{}'::jsonb,'syncedAt',fence,'version',3));
 ASSERT public.kamille_todoist_snapshot('td-sync')#>'{4,waiting}'='null'::jsonb;
 INSERT INTO public.task_completions(user_id,task_id,content,completed_at,closed,source,created_at,next_due_date)
 VALUES('td-sync',task,'Fixture',stamp+interval '1 second',false,'app',stamp+interval '1 second',current_date+2);
 ASSERT public.kamille_todoist_snapshot('td-sync')#>>'{4,waiting}' IS NOT NULL;
 ASSERT (SELECT count(*)=1 FROM public.task_completions WHERE user_id='td-sync' AND source='todoist' AND undone_at IS NOT NULL);
END $verify$;
ROLLBACK;
