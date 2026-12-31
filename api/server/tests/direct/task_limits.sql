-- An account with room for three more tasks and for about 120 KB of text. Most of
-- it is completed or deleted. Written without triggers, because no device
-- syncs these rows.
INSERT INTO public."user"(id,name,email,email_verified,created_at,updated_at)
VALUES ('auth-room','Room','auth-room@example.test',true,now(),now());
INSERT INTO public.account(id,user_id,account_id,provider_id,password,created_at,updated_at)
SELECT 'auth-room','auth-room','auth-room','credential',password,now(),now()
FROM public.account WHERE id='auth-parity';
INSERT INTO public.task_projects(id,user_id,name,is_inbox,created_at,updated_at)
VALUES ('10000000-0000-4000-8000-000000000071','auth-room','Inbox',true,now(),now());
INSERT INTO public.integration_accounts(user_id,provider_slug,status,created_at,updated_at)
VALUES ('auth-room','hevy','connected',now(),now());
BEGIN;
SET LOCAL session_replication_role=replica;
INSERT INTO public.tasks(user_id,project_id,content,description,child_order,checked,completed_at,deleted_at,created_at,updated_at)
SELECT 'auth-room','10000000-0000-4000-8000-000000000071','T',
       CASE WHEN i<=2180 THEN repeat('語',16000) ELSE '' END,i,i>50000,
       CASE WHEN i>50000 THEN now() END,CASE WHEN i<=50000 THEN now() END,now(),now()
FROM generate_series(1,99992) i;
INSERT INTO public.tasks(id,user_id,project_id,parent_task_id,content,child_order,created_at,updated_at)
SELECT ('70000000-0000-4000-8000-00000000000'||i)::uuid,'auth-room','10000000-0000-4000-8000-000000000071',
       CASE WHEN i IN (2,3,5) THEN '70000000-0000-4000-8000-000000000001'::uuid END,'Open '||i,100000+i,now(),now()
FROM generate_series(1,5) i;
COMMIT;
