BEGIN;
INSERT INTO public."user"(id,name,email,email_verified,created_at,updated_at)
 VALUES ('gh','Fixture','gh@example.invalid',true,now(),now());
INSERT INTO public.integration_providers(slug,display_name,category,auth_type,created_at,updated_at)
 VALUES('github','GitHub','productivity','oauth',now(),now()) ON CONFLICT (slug) DO NOTHING;
INSERT INTO public.integration_accounts(user_id,provider_slug,status,created_at,updated_at)
 VALUES('gh','github','connected',now(),now());
INSERT INTO public.integration_credentials(account_id,kind,access_token_enc,access_token_iv,created_at,updated_at)
 SELECT id,'oauth','test','iv',now(),now() FROM public.integration_accounts WHERE user_id='gh';
INSERT INTO public.kamille_api_sync_jobs(account_id,generation,reason)
 SELECT id,gen_random_uuid(),'manual' FROM public.integration_accounts WHERE user_id='gh';
SET LOCAL ROLE km_test_worker;
DO $test$
DECLARE ticket jsonb; rid uuid; cred uuid; page jsonb; result jsonb;
BEGIN
 ticket:=public.kamille_worker_github_start(NULL);
 rid:=(ticket->>'run')::uuid; cred:=(ticket->>'credential')::uuid;
 ASSERT rid IS NOT NULL AND cred IS NOT NULL;
 ASSERT public.kamille_worker_github_start('gh') IS NULL;
 ASSERT public.kamille_worker_github_start(NULL) IS NULL;
 PERFORM public.kamille_worker_github_step(rid,cred,'renew','{"access":"rotated","iv":"iv","seconds":3600}');
 page:='{"zone":"America/New_York","cursor":{"v":1,"restartRequestedAt":"bad"},
    "repos":[{"id":"R","name":"A/B","private":true}],"replace":"2026Q4",
    "events":[{"kind":"commit","bucket":"2026Q4","repo":"R","n":3,"at_time":"2026-10-02T04:00:00Z"},
        {"kind":"commit","bucket":"2026Q4","repo":"R","n":2,"at_time":"2026-10-02T04:00:00Z"}]}';
 result:=public.kamille_worker_github_step(rid,cred,'page',page);
 ASSERT result->>'inserted'='1';
 result:=public.kamille_worker_github_step(rid,cred,'page',page);
 ASSERT result->>'skipped'='1';
 page:='{"zone":"America/New_York","cursor":{"v":1},"repos":[],"replace_private":"R",
   "events":[{"kind":"commit","bucket":"private:2026Q4","repo":"R","n":1,"at_time":"2026-11-02T01:30:00Z"},
     {"kind":"commit","bucket":"private:2026Q3","repo":"R","n":1,"at_time":"2026-09-02T01:30:00Z"}]}';
 ASSERT public.kamille_worker_github_step(rid,cred,'page',page)->>'inserted'='1';
 ASSERT public.kamille_worker_github_step(rid,cred,'page',(page-'replace_private')||'{"add":true}')->>'updated'='1';
 page:='{"zone":"UTC","cursor":{"v":1,"backfillDoneAt":"done"},"repos":[],
   "pulls":[{"id":"P","repo":"R","num":1,"title":"Sample","state":"closed","draft":false,
     "opened":"2026-11-01T00:00:00Z","closed":"2026-11-02T00:00:00Z","modified":"2026-11-02T00:00:00Z"}],
   "events":[{"kind":"pr_closed","id":"P","repo":"R","n":1,"at_time":"2026-11-02T00:00:00Z"}]}';
 ASSERT public.kamille_worker_github_step(rid,cred,'page',page)->>'inserted'='1';
 page:=jsonb_set(jsonb_set(jsonb_set(page,'{events}','[]'),'{pulls,0,state}','"open"'),'{pulls,0,modified}','"2026-11-03T00:00:00Z"');
 ASSERT public.kamille_worker_github_step(rid,cred,'page',page)->>'updated'='1';
 ASSERT public.kamille_worker_github_step(rid,cred,'rate','{"changes":3,"summary":{"v":1},"stats":{}}')='{}'::jsonb;
 ASSERT public.kamille_worker_github_step(rid,cred,'page',page) IS NULL;
 ticket:=public.kamille_worker_github_start('gh');
 ASSERT ticket->>'access'='rotated' AND ticket->'cursor'->>'restartRequestedAt' IS NULL;
 ASSERT public.kamille_worker_github_step((ticket->>'run')::uuid,gen_random_uuid(),'page',page) IS NULL;
 ticket:=public.kamille_worker_github_start('gh');
 ASSERT public.kamille_worker_github_step((ticket->>'run')::uuid,cred,'auth','{"changes":0,"stats":{},"summary":{}}') IS NOT NULL;
END $test$;
RESET ROLE;
DO $test$
BEGIN
 ASSERT (SELECT count(*)=2 FROM public.github_activity WHERE user_id='gh');
 ASSERT EXISTS(SELECT FROM public.github_activity WHERE user_id='gh' AND day='2026-09-01' AND count=2);
 ASSERT EXISTS(SELECT FROM public.github_activity WHERE user_id='gh' AND day='2026-10-02' AND count=5);
 ASSERT EXISTS(SELECT FROM public.notifications WHERE user_id='gh' AND kind='reconnectNeeded');
 ASSERT EXISTS(SELECT FROM public.integration_accounts WHERE user_id='gh' AND status='error');
END $test$;
ROLLBACK;
