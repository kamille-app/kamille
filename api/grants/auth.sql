-- Run as schema owner. Membership in this group permits credential changes.
-- Give it only to the dedicated login, never to either business API role.
BEGIN;
DO $auth$
BEGIN
 IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname='kamille_auth_service') THEN
    CREATE ROLE kamille_auth_service NOLOGIN;
 ELSIF EXISTS (SELECT FROM pg_roles WHERE rolname='kamille_auth_service'
   AND (rolcanlogin OR rolsuper OR rolcreaterole OR rolcreatedb OR rolbypassrls OR rolreplication)) THEN
    RAISE EXCEPTION 'invalid auth group';
 END IF;
END
$auth$;
CREATE SCHEMA IF NOT EXISTS kamille_auth;
REVOKE ALL ON SCHEMA kamille_auth FROM PUBLIC;
-- Hold a shared lock through the final sign-up transaction. A concurrent
-- close must either precede that transaction or wait for it to commit.
CREATE OR REPLACE FUNCTION kamille_auth.registration_open()
RETURNS boolean LANGUAGE sql VOLATILE SECURITY DEFINER SET search_path = pg_catalog
AS $registration$
 SELECT is_open FROM kamille_auth.registration WHERE singleton FOR SHARE
$registration$;
REVOKE ALL ON FUNCTION kamille_auth.registration_open() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION kamille_auth.registration_open() TO kamille_auth_service;
CREATE OR REPLACE FUNCTION kamille_auth.lookup(text)
RETURNS TABLE(user_id text,session_id text,created_at timestamp,expires_at timestamp,updated_at timestamp)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog
AS $lookup$
 SELECT s.user_id,s.id,s.created_at,s.expires_at,s.updated_at FROM public.session s
 JOIN public."user" u ON u.id=s.user_id AND u.disabled_at IS NULL
 WHERE s.token=$1 AND s.expires_at>timezone('utc',statement_timestamp())
$lookup$;
REVOKE ALL ON FUNCTION kamille_auth.lookup(text) FROM PUBLIC;
CREATE OR REPLACE VIEW kamille_auth.passwords WITH (security_barrier = true) AS
  SELECT u.email, a.user_id, a.password
  FROM public."user" u JOIN public.account a ON a.user_id = u.id
  WHERE u.disabled_at IS NULL AND a.provider_id = 'credential' AND a.password IS NOT NULL;
GRANT USAGE ON SCHEMA kamille_auth, public TO kamille_auth_service;
GRANT EXECUTE ON FUNCTION kamille_auth.lookup(text) TO kamille_auth_service;
GRANT SELECT ON kamille_auth.passwords TO kamille_auth_service;
GRANT SELECT(id,user_id,expires_at,updated_at,created_at,ip_address),
 INSERT(id,user_id,expires_at,updated_at,created_at,ip_address,user_agent,token),
 UPDATE(expires_at,updated_at), DELETE ON public.session TO kamille_auth_service;
GRANT SELECT(id,email,name,first_name,last_name,username,account_type,email_verified,image,created_at,updated_at,last_active_at,disabled_at),
 INSERT(id,email,name,first_name,last_name,username,email_verified,created_at,updated_at),
 UPDATE(email,first_name,last_name,username,email_verified,last_active_at,updated_at)
 ON public."user" TO kamille_auth_service;
GRANT SELECT(id,user_id,provider_id,account_id,password,refresh_token),
 INSERT(id,user_id,provider_id,account_id,password,refresh_token,created_at,updated_at),
 UPDATE(password,access_token,access_token_expires_at,id_token,refresh_token,refresh_token_expires_at,updated_at)
 ON public.account TO kamille_auth_service;
GRANT SELECT, INSERT, UPDATE, DELETE ON public.verification TO kamille_auth_service;
GRANT INSERT(user_id,profile_visibility,created_at,updated_at),SELECT(user_id,profile_visibility)
 ON public.user_social_settings TO kamille_auth_service;
GRANT SELECT(user_id,used_at), UPDATE(used_at) ON public.oauth_authorization_codes TO kamille_auth_service;
GRANT SELECT(user_id,revoked_at), UPDATE(revoked_at) ON public.oauth_grants,public.muse_connector_tokens TO kamille_auth_service;
-- Only native identity can submit an erasure. No credential, session token,
-- email or reusable proof crosses into the worker queue. The worker checks
-- the same session and identity snapshot immediately before claiming it.
CREATE TABLE IF NOT EXISTS kamille_auth.erasures (
 id uuid PRIMARY KEY,
 user_id text UNIQUE,
 session_id text,
 binding bytea,
 created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
 claimed boolean NOT NULL DEFAULT false,
 outcome text CHECK (outcome IN ('deleted','last_admin','failed','stale'))
);
REVOKE ALL ON kamille_auth.erasures FROM PUBLIC;
GRANT INSERT(id,user_id,session_id,binding), SELECT(id,outcome)
 ON kamille_auth.erasures TO kamille_auth_service;
CREATE OR REPLACE FUNCTION kamille_auth.erasure_binding(uid text, sid text, job uuid)
RETURNS bytea LANGUAGE sql STABLE SET search_path=pg_catalog AS $binding$
 SELECT sha256(convert_to(jsonb_build_array(job,uid,sid,u.email,u.username,a.password)::text,'UTF8'))
 FROM public."user" u JOIN public.session s ON s.user_id=u.id
 CROSS JOIN LATERAL (SELECT max(c.password) AS password, count(*) AS n
   FROM public.account c WHERE c.user_id=u.id AND c.provider_id='credential') a
 WHERE u.id=uid AND s.id=sid AND s.expires_at>timezone('utc',statement_timestamp())
 AND (a.n=1 AND length(a.password)>0 OR a.n=0 AND s.created_at>timezone('utc',statement_timestamp())-interval '15 minutes')
$binding$;
REVOKE ALL ON FUNCTION kamille_auth.erasure_binding(text,text,uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION kamille_auth.erasure_binding(text,text,uuid) TO kamille_auth_service;
-- Claim the just-authorized request in the same transaction as submission.
-- Auth may neither write the claim columns nor choose an account for cleanup.
ALTER TABLE kamille_auth.erasures ADD COLUMN IF NOT EXISTS native boolean NOT NULL DEFAULT false;
CREATE OR REPLACE FUNCTION kamille_auth.erase_account(job uuid, phase text)
RETURNS text LANGUAGE plpgsql VOLATILE SECURITY DEFINER
SET search_path=pg_catalog,pg_temp SET lock_timeout='3s' SET timezone='UTC' AS $erase$
DECLARE
 request kamille_auth.erasures%ROWTYPE;
 actor text;
 address text;
 is_admin boolean;
 result text;
BEGIN
 IF phase='claim' THEN
   DELETE FROM kamille_auth.erasures WHERE created_at<now()-interval '10 minutes';
 END IF;
 SELECT * INTO request FROM kamille_auth.erasures WHERE id=job AND outcome IS NULL FOR UPDATE;
 IF NOT FOUND OR phase IS NULL OR phase NOT IN ('claim','wait','commit','fail')
    OR request.claimed IS DISTINCT FROM (phase<>'claim') OR request.claimed<>request.native THEN
   RETURN 'stale';
 END IF;
 actor:=request.user_id;
 IF phase='fail' THEN result:='failed';
 ELSIF phase='wait' THEN
   RETURN CASE WHEN EXISTS(SELECT FROM public.kamille_api_provider_jobs WHERE user_id=actor
      AND operation='unlink' AND outcome IS NULL) THEN 'pending' ELSE 'ready' END;
 ELSE
   IF phase='commit' THEN
     PERFORM 1 FROM public.integration_accounts WHERE user_id=actor FOR UPDATE;
     PERFORM 1 FROM public."user" WHERE account_type='admin' ORDER BY id FOR UPDATE;
   END IF;
   SELECT lower(email),account_type='admin' INTO address,is_admin FROM public."user" WHERE id=actor FOR UPDATE;
   IF NOT FOUND OR request.binding IS NULL OR request.binding IS DISTINCT FROM
         kamille_auth.erasure_binding(actor,request.session_id,job)
       OR request.created_at<=clock_timestamp()-(CASE phase WHEN 'claim' THEN interval '8 seconds' ELSE interval '60 seconds' END) THEN
     result:='stale';
   ELSIF is_admin AND NOT EXISTS(SELECT FROM public."user" WHERE id<>actor AND account_type='admin') THEN
     result:='last_admin';
   ELSIF phase='claim' THEN
     UPDATE kamille_auth.erasures SET claimed=true,native=true WHERE id=job;
     UPDATE public.oauth_authorization_codes SET used_at=now() WHERE user_id=actor AND used_at IS NULL;
     UPDATE public.oauth_grants SET revoked_at=now() WHERE user_id=actor AND revoked_at IS NULL;
     UPDATE public.muse_connector_tokens SET revoked_at=now() WHERE user_id=actor AND revoked_at IS NULL;
     INSERT INTO public.kamille_api_provider_jobs(id,user_id,provider,operation)
       SELECT gen_random_uuid(),actor,provider_slug,'unlink' FROM public.integration_accounts
       WHERE user_id=actor AND deleted_at IS NULL
          AND provider_slug IN ('strava','whoop','todoist','hardcover','github','google-calendar')
       ON CONFLICT DO NOTHING;
     RETURN 'claimed';
   ELSE
     UPDATE public.activities a SET likes_count=greatest(0,a.likes_count-c.n),updated_at=now()
       FROM (SELECT activity_id,count(*)::int n FROM public.activity_likes WHERE user_id=actor GROUP BY activity_id) c
       WHERE a.id=c.activity_id AND a.user_id<>actor;
     UPDATE public.activities a SET comments_count=greatest(0,a.comments_count-c.n),updated_at=now()
       FROM (SELECT activity_id,count(*)::int n FROM public.activity_comments WHERE user_id=actor GROUP BY activity_id) c
       WHERE a.id=c.activity_id AND a.user_id<>actor;
     UPDATE public.activity_comments a SET likes_count=greatest(0,a.likes_count-c.n),updated_at=now()
       FROM (SELECT comment_id,count(*)::int n FROM public.comment_likes WHERE user_id=actor GROUP BY comment_id) c
       WHERE a.id=c.comment_id AND a.user_id<>actor;
     UPDATE public.notifications SET dedupe_key=NULL WHERE actor_id=actor;
     PERFORM 1 FROM public.storage_files WHERE user_id=actor ORDER BY id FOR UPDATE;
     -- Detach shared files first. They remain live, including their variants.
     UPDATE public.storage_files f SET user_id=NULL,updated_at=now() WHERE f.user_id=actor AND (
       EXISTS (SELECT FROM public.books WHERE cover_file_id=f.id)
       OR EXISTS (SELECT FROM public.profile_pictures WHERE file_id=f.id AND user_id IS DISTINCT FROM actor)
       OR EXISTS (SELECT FROM public.fitness_progress_photos p JOIN public.fitness_progress_entries e ON e.id=p.entry_id
                  WHERE p.file_id=f.id AND e.user_id IS DISTINCT FROM actor)
       OR EXISTS (SELECT FROM public.nutrition_meal_photos WHERE file_id=f.id AND user_id IS DISTINCT FROM actor)
       OR EXISTS (SELECT FROM public.nutrition_meal_photo_uploads WHERE file_id=f.id AND user_id IS DISTINCT FROM actor)
       OR EXISTS (SELECT FROM public.nutrition_food_pictures WHERE file_id=f.id)
       OR EXISTS (SELECT FROM public.nutrition_user_food_pictures WHERE own_file_id=f.id AND user_id IS DISTINCT FROM actor)
       OR EXISTS (SELECT FROM public.recipes WHERE photo_file_id=f.id AND user_id IS DISTINCT FROM actor)
       OR EXISTS (SELECT FROM public.activity_media m JOIN public.activities a ON a.id=m.activity_id
                  WHERE m.file_id=f.id AND a.user_id IS DISTINCT FROM actor)
       OR EXISTS (SELECT FROM public.strava_activity_photos WHERE file_id=f.id AND user_id IS DISTINCT FROM actor)
       OR EXISTS (SELECT FROM public."user" u WHERE u.id<>actor AND u.image IS NOT NULL
                  AND (u.image IN (f.http_url,f.cdn_url) OR position(f.id::text IN u.image)>0 OR position(f.key IN u.image)>0))
     );
     INSERT INTO public.storage_erasures(file_id,bucket,keys,reason,not_before,created_at,updated_at)
       SELECT f.id,f.bucket,ARRAY[f.key]||ARRAY(SELECT v.key FROM public.storage_file_variants v WHERE v.file_id=f.id),
           'account_deleted',now()+interval '15 minutes',now(),now() FROM public.storage_files f WHERE f.user_id=actor
       ON CONFLICT(file_id) DO NOTHING;
     UPDATE public.storage_files SET user_id=NULL,updated_at=now(),
       deleted_reason=CASE WHEN deleted_at IS NULL THEN 'account_deleted' ELSE deleted_reason END,
       deleted_at=coalesce(deleted_at,now()) WHERE user_id=actor;
     DELETE FROM public.verification WHERE value=actor OR CASE WHEN identifier LIKE 'change-email-code:%'
       AND pg_input_is_valid(value,'jsonb') THEN value::jsonb #>> '{x,from}'=address ELSE false END;
     DELETE FROM public."user" WHERE id=actor;
     DELETE FROM public.task_sync_log WHERE user_id=actor;
     result:='deleted';
   END IF;
 END IF;
 UPDATE kamille_auth.erasures SET claimed=true,native=true,user_id=NULL,session_id=NULL,binding=NULL,outcome=result WHERE id=job;
 RETURN result;
END
$erase$;
REVOKE ALL ON FUNCTION kamille_auth.erase_account(uuid,text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION kamille_auth.erase_account(uuid,text) TO kamille_auth_service;
COMMIT;
