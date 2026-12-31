-- A separate account with one open task more than a filter looks through, and
-- long descriptions in archived projects, which filters leave out.
INSERT INTO public."user"(id,name,email,email_verified,created_at,updated_at)
VALUES ('auth-filters','Filters','auth-filters@example.test',true,now(),now());
INSERT INTO public.account(id,user_id,account_id,provider_id,password,created_at,updated_at)
SELECT 'auth-filters','auth-filters','auth-filters','credential',password,now(),now()
FROM public.account WHERE id='auth-parity';
INSERT INTO public.task_projects(id,user_id,name,is_inbox,archived_at,created_at,updated_at) VALUES
 ('10000000-0000-4000-8000-000000000061','auth-filters','Inbox',true,NULL,now(),now()),
 ('10000000-0000-4000-8000-000000000062','auth-filters','Many',false,NULL,now(),now()),
 ('10000000-0000-4000-8000-000000000063','auth-filters','Long',false,now(),now(),now()),
 ('10000000-0000-4000-8000-000000000064','auth-filters','Escaped',false,now(),now(),now());
INSERT INTO public.tasks(id,user_id,project_id,content,priority,child_order,created_at,updated_at)
SELECT ('60000000-0000-4000-8000-'||lpad(i::text,12,'0'))::uuid,'auth-filters',
       '10000000-0000-4000-8000-000000000062','Task '||i,CASE WHEN i<=3 THEN 4 ELSE 1 END,i,now(),now()
FROM generate_series(1,5001) i;
INSERT INTO public.tasks(user_id,project_id,content,description,child_order,created_at,updated_at)
SELECT 'auth-filters','10000000-0000-4000-8000-000000000063','Long '||i,repeat('語',16000),i,now(),now()
FROM generate_series(1,175) i;
INSERT INTO public.tasks(user_id,project_id,content,description,child_order,created_at,updated_at)
SELECT 'auth-filters','10000000-0000-4000-8000-000000000064','Escaped '||i,repeat(chr(1),16000),i,now(),now()
FROM generate_series(1,100) i;
