BEGIN;
INSERT INTO public."user"(id,name,email,created_at,updated_at)
 SELECT 'gh-'||n,'GitHub','gh-'||n||'@example.invalid',now(),now() FROM generate_series(1,5) n;
INSERT INTO public.integration_providers(slug,display_name,category,auth_type,created_at,updated_at)
 VALUES('github','GitHub','productivity','oauth',now(),now()) ON CONFLICT (slug) DO NOTHING;
INSERT INTO public.integration_accounts(user_id,provider_slug,status,created_at,updated_at,settings,external_account_id)
 SELECT 'gh-'||n,'github',CASE WHEN n<=2 THEN 'connected' ELSE 'revoked' END,
 now(),CASE WHEN n=3 THEN now() ELSE now()-interval '6 minutes' END,'{"login":"old","share":true}',n
 FROM generate_series(1,5) n;
INSERT INTO public.integration_credentials(account_id,kind,access_token_enc,access_token_iv,created_at,updated_at)
 SELECT id,'oauth','test','iv',now(),now() FROM public.integration_accounts WHERE provider_slug='github';
INSERT INTO public.integration_sync_runs(account_id,started_at,status,created_at,updated_at)
 SELECT id,now(),'running',now(),now() FROM public.integration_accounts WHERE user_id='gh-2';
INSERT INTO public.github_repositories(user_id,repo_id,name_with_owner,created_at,updated_at)
 SELECT user_id,'1','sample',now(),now() FROM public.integration_accounts WHERE provider_slug='github';
INSERT INTO public.notifications(user_id,kind,dedupe_key,created_at)
 VALUES('gh-4','reconnectNeeded','reconnect:github',now());
INSERT INTO public.feed_update_likes(update_key,owner_id,user_id,created_at)
 VALUES('github-week:1','gh-4','gh-1',now()),('other','gh-4','gh-1',now());
SET LOCAL ROLE km_test_worker;
DO $test$
BEGIN
 ASSERT (SELECT count(*)=4 AND count(*) FILTER(WHERE phase='busy' AND actor='gh-2')=1
   AND count(*) FILTER(WHERE phase='sync' AND actor='gh-1')=1
   AND count(*) FILTER(WHERE phase='cleanup')=2 FROM public.kamille_worker_github_targets());
END $test$;
RESET ROLE;
UPDATE public.integration_accounts SET status='connected' WHERE user_id='gh-5';
SELECT id AS old FROM public.integration_accounts WHERE user_id='gh-4' \gset
SELECT id AS fresh FROM public.integration_accounts WHERE user_id='gh-5' \gset
SELECT id AS recent FROM public.integration_accounts WHERE user_id='gh-3' \gset
SET LOCAL ROLE km_test_worker;
SELECT 1 / (public.kamille_worker_github_disconnect(:'fresh',true) IS NULL)::integer;
SELECT 1 / (public.kamille_worker_github_disconnect(:'recent',false) IS NULL)::integer;
SELECT 1 / ((public.kamille_worker_github_disconnect(:'old',false)->>'access') IS NOT DISTINCT FROM 'test')::integer;
SELECT 1 / (public.kamille_worker_github_disconnect(:'old',true) IS NOT DISTINCT FROM 'true'::jsonb)::integer;
SELECT 1 / (public.kamille_worker_github_disconnect(:'old',true) IS NULL)::integer;
RESET ROLE;
DO $test$
BEGIN
 ASSERT (SELECT count(*)=4 FROM public.github_repositories WHERE user_id LIKE 'gh-%');
 ASSERT EXISTS(SELECT FROM public.github_repositories WHERE user_id='gh-5');
 ASSERT NOT EXISTS(SELECT FROM public.github_repositories WHERE user_id='gh-4');
 ASSERT EXISTS(SELECT FROM public.integration_accounts WHERE user_id='gh-4' AND settings='{"share":true}' AND external_account_id IS NULL);
 ASSERT NOT EXISTS(SELECT FROM public.notifications WHERE user_id='gh-4');
 ASSERT EXISTS(SELECT FROM public.kamille_api_effects WHERE user_id='gh-4' AND action='badge');
 ASSERT (SELECT count(*)=1 AND min(update_key)='other' FROM public.feed_update_likes WHERE owner_id='gh-4');
END $test$;
-- Replacing an external identity forgets its history but keeps sharing private.
UPDATE public.integration_accounts SET settings='{"shareTotals":false}' WHERE user_id='gh-5';
INSERT INTO public.kamille_api_provider_jobs(id,user_id,provider,operation,cipher,nonce)
 VALUES('10000000-0000-4000-8000-000000000001','gh-5','github','link','one-time','nonce');
SET LOCAL ROLE km_test_worker;
DO $test$
DECLARE ticket uuid:='10000000-0000-4000-8000-000000000001'; packet jsonb;
BEGIN
 packet:=public.kamille_worker_github_claim_link();
 ASSERT packet->>'cipher'='one-time';
 ASSERT public.kamille_worker_github_claim_link() IS NULL;
 PERFORM public.kamille_worker_github_link(ticket,'install',
    '{"external":"777","login":"new","access":"test","iv":"nonce","seconds":3600,"type":"bearer"}');
 PERFORM public.kamille_worker_github_link(ticket,'failed','{}');
END $test$;
RESET ROLE;
DO $test$
BEGIN
 ASSERT EXISTS(SELECT FROM public.kamille_api_provider_jobs WHERE user_id='gh-5' AND outcome->>'result'='install'
    AND cipher IS NULL AND nonce IS NULL);
 ASSERT EXISTS(SELECT FROM public.integration_accounts a JOIN public.kamille_api_sync_jobs j ON j.account_id=a.id
    JOIN public.integration_credentials c ON c.account_id=a.id WHERE a.user_id='gh-5' AND j.reason='setup'
    AND a.settings->'shareTotals'='false'::jsonb AND a.settings->>'login'='new' AND a.settings ? 'connectedAt'
    AND a.external_account_id='777' AND c.expires_at>now()+interval '58 minutes');
 ASSERT NOT EXISTS(SELECT FROM public.github_repositories WHERE user_id='gh-5');
END $test$;
INSERT INTO public.kamille_api_provider_jobs(id,user_id,provider,operation)
 VALUES('10000000-0000-4000-8000-000000000002','gh-5','github','unlink');
SET LOCAL ROLE km_test_worker;
DO $test$
DECLARE ticket uuid:='10000000-0000-4000-8000-000000000002'; ref uuid;
BEGIN
 ref:=(public.kamille_worker_github_claim_link()->>'account')::uuid;
 ASSERT public.kamille_worker_github_disconnect(ref,false) IS NULL;
 ASSERT public.kamille_worker_github_disconnect(ref,false,ticket)->>'access'='test';
 ASSERT public.kamille_worker_github_disconnect(ref,true,ticket)='true'::jsonb;
 ASSERT public.kamille_worker_github_disconnect(ref,true,ticket) IS NULL;
END $test$;
RESET ROLE;
DO $test$
BEGIN
 ASSERT EXISTS(SELECT FROM public.kamille_api_provider_jobs WHERE user_id='gh-5' AND operation='unlink' AND outcome->>'result'='ok');
 ASSERT NOT EXISTS(SELECT FROM public.integration_accounts a JOIN public.kamille_api_sync_jobs j ON j.account_id=a.id WHERE user_id='gh-5');
 ASSERT EXISTS(SELECT FROM public.integration_accounts WHERE user_id='gh-5' AND status='revoked'
    AND settings->'shareTotals'='false'::jsonb AND NOT settings ? 'login');
END $test$;
ROLLBACK;
