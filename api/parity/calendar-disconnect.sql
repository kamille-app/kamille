-- Three connected calendars that are about to be disconnected, for the disposable
-- calendar database of scripts/queue-maintenance.sh only. It runs once for each test.
BEGIN;
DROP ROLE IF EXISTS km_calendar_reader;
CREATE ROLE km_calendar_reader LOGIN PASSWORD :'password' IN ROLE kamille_api_reader;
DELETE FROM public.kamille_api_provider_jobs WHERE user_id LIKE 'gone-%';
DELETE FROM public."user" WHERE id LIKE 'gone-%';
INSERT INTO public."user"(id,name,email,created_at,updated_at)
 SELECT 'gone-'||n,'Test','gone-'||n||'@example.invalid',now(),now() FROM generate_series(1,3) n;
INSERT INTO public.account_feature_flags(user_id,flag,enabled_at)
 SELECT 'gone-'||n,'google_calendar',now() FROM generate_series(1,3) n;
WITH a AS (INSERT INTO public.integration_accounts(user_id,provider_slug,status,created_at,updated_at)
  SELECT 'gone-'||n,'google-calendar','connected',now(),now() FROM generate_series(1,3) n RETURNING id)
 INSERT INTO public.integration_credentials(account_id,kind,refresh_token_enc,refresh_token_iv,created_at,updated_at)
  SELECT id,'oauth','vEwOaMN0Yssxzxs1VyZT0zmJYm8QZ8KTM5vIjl1L','Pd7i4iMz4P+4kM+L',now(),now() FROM a;
INSERT INTO public.integration_sync_runs(account_id,status,trigger,started_at,created_at,updated_at)
 SELECT id,'running','manual',timezone('utc',now()),now(),now() FROM public.integration_accounts WHERE user_id='gone-3';
-- Later than now, so that a slow build cannot let them expire.
INSERT INTO public.kamille_api_provider_jobs(id,user_id,provider,operation,created_at)
 SELECT gen_random_uuid(),'gone-'||n,'google-calendar','unlink',now()+make_interval(mins=>10+n) FROM generate_series(1,3) n;
COMMIT;
