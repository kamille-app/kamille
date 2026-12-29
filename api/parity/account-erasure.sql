-- Disposable account, no providers or object stores contacted.
BEGIN;
SET LOCAL timezone='UTC';
INSERT INTO public."user"(id,name,email,created_at,updated_at)
 VALUES ('erase-1','Unused','erased@example.test',now(),now()),('erase-2','Keep','kept@example.test',now(),now());
INSERT INTO public.session(id,user_id,token,expires_at,created_at,updated_at)
 VALUES ('erase-session','erase-1','erase-token',now()+interval '1 hour',now(),now());
INSERT INTO public.storage_files(user_id,bucket,region,key,folder,filename,content_type,source,s3_uri,http_url,created_at,updated_at)
 SELECT 'erase-1','bucket','test',name,'private',name,'image/jpeg','profile_picture','s3://bucket/'||name,'https://example.test/'||name,now(),now()
 FROM unnest(ARRAY['shared.jpg','personal.jpg']) name;
UPDATE public."user" SET image='https://example.test/shared.jpg' WHERE id='erase-2';
SET LOCAL ROLE kamille_auth_service;
DO $test$
DECLARE
 j uuid:=gen_random_uuid();
BEGIN
 ASSERT kamille_auth.erase_account(j,'commit')='stale';
 -- A valid proof for one user must not authorize erasing another.
 INSERT INTO kamille_auth.erasures(id,user_id,session_id,binding)
 VALUES(j,'erase-2','erase-session',kamille_auth.erasure_binding('erase-1','erase-session',j));
 ASSERT kamille_auth.erase_account(j,'claim')='stale';
 ASSERT EXISTS(SELECT FROM public."user" WHERE id='erase-2');
 j:=gen_random_uuid();
 INSERT INTO kamille_auth.erasures(id,user_id,session_id,binding)
 VALUES(j,'erase-1','erase-session',kamille_auth.erasure_binding('erase-1','erase-session',j));
 ASSERT kamille_auth.erase_account(j,'claim')='claimed';
 ASSERT kamille_auth.erase_account(j,'claim')='stale';
 UPDATE public.session SET expires_at=now()-interval '1 hour' WHERE id='erase-session';
 ASSERT kamille_auth.erase_account(j,'commit')='stale';
 ASSERT EXISTS(SELECT FROM public."user" WHERE id='erase-1');
 UPDATE public.session SET expires_at=now()+interval '1 hour' WHERE id='erase-session';
 j:=gen_random_uuid();
 INSERT INTO kamille_auth.erasures(id,user_id,session_id,binding)
 VALUES(j,'erase-1','erase-session',kamille_auth.erasure_binding('erase-1','erase-session',j));
 ASSERT kamille_auth.erase_account(j,'claim')='claimed';
 ASSERT kamille_auth.erase_account(j,'wait')='ready';
 BEGIN
   ASSERT kamille_auth.erase_account(j,'commit')='deleted';
   RAISE EXCEPTION 'exercise rollback' USING ERRCODE='P0101';
 EXCEPTION WHEN SQLSTATE 'P0101' THEN NULL;
 END;
 ASSERT EXISTS(SELECT FROM public."user" WHERE id='erase-1');
 ASSERT kamille_auth.erase_account(j,'commit')='deleted';
 ASSERT kamille_auth.erase_account(j,'commit')='stale';
 ASSERT NOT EXISTS(SELECT FROM public."user" WHERE id='erase-1');
 ASSERT EXISTS(SELECT FROM public."user" WHERE id='erase-2');
END;
$test$;
RESET ROLE;
DO $test$
BEGIN
 ASSERT (SELECT count(*)=1 FROM public.storage_erasures WHERE 'personal.jpg'=ANY(keys) AND reason='account_deleted');
 ASSERT NOT EXISTS(SELECT FROM public.storage_erasures WHERE 'shared.jpg'=ANY(keys));
 ASSERT EXISTS(SELECT FROM public.storage_files WHERE key='shared.jpg' AND user_id IS NULL AND deleted_at IS NULL);
 ASSERT NOT EXISTS(SELECT FROM public.task_sync_log WHERE user_id='erase-1');
END;
$test$;
UPDATE public."user" SET account_type='admin' WHERE id='erase-2';
INSERT INTO public.session(id,user_id,token,expires_at,created_at,updated_at)
 VALUES ('last-session','erase-2','last-token',now()+interval '1 hour',now(),now());
SET LOCAL ROLE kamille_auth_service;
DO $test$
DECLARE j uuid:=gen_random_uuid();
BEGIN
 INSERT INTO kamille_auth.erasures(id,user_id,session_id,binding)
 VALUES(j,'erase-2','last-session',kamille_auth.erasure_binding('erase-2','last-session',j));
 ASSERT kamille_auth.erase_account(j,'claim')='last_admin';
 ASSERT kamille_auth.erase_account(j,'commit')='stale';
 ASSERT EXISTS(SELECT FROM public."user" WHERE id='erase-2');
END;
$test$;
ROLLBACK;
