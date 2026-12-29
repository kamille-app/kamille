BEGIN;
SET LOCAL timezone='UTC';
INSERT INTO public."user"(id,name,email,created_at,updated_at) VALUES ('sync-fixture','Fixture','sync@example.invalid',now(),now());
INSERT INTO public.integration_providers(slug,display_name,category,auth_type,created_at,updated_at)
 VALUES('todoist','Todoist','tasks','oauth',now(),now()) ON CONFLICT DO NOTHING;
INSERT INTO public.integration_accounts(user_id,provider_slug,external_account_id,status,created_at,updated_at)
 VALUES('sync-fixture','todoist','300','connected',now(),now());
DO $$
DECLARE u text:='sync-fixture'; op uuid:=gen_random_uuid(); reply jsonb; t timestamptz; ref uuid;
BEGIN
 SELECT id INTO STRICT ref FROM public.integration_accounts WHERE user_id=u;
 ASSERT public.kamille_api_mobile_sync('other',op,'todoist',NULL)->>'status'='missing';
 reply:=public.kamille_api_mobile_sync(u,op,'todoist',NULL);
 ASSERT reply->>'status'='queued';
 t:=(reply->>'since')::timestamptz;
 ASSERT public.kamille_api_mobile_sync(u,op,'todoist',t)->>'status'='waiting';
 ASSERT public.kamille_api_mobile_sync(u,gen_random_uuid(),'todoist',t)->>'status'='stale';
 ASSERT public.kamille_api_mobile_sync(u,gen_random_uuid(),'todoist',NULL)->>'status'='cooldown';
 DELETE FROM public.kamille_api_sync_jobs WHERE generation=op;
 INSERT INTO public.integration_sync_runs(account_id,started_at,status,created_at,updated_at,trigger)
 VALUES(ref,clock_timestamp(),'running',now(),now(),'manual');
 ASSERT public.kamille_api_mobile_sync(u,op,'todoist',t)->>'status'='running';
 ASSERT public.kamille_api_mobile_sync(u,gen_random_uuid(),'todoist',NULL)->>'status'='running';
 UPDATE public.integration_sync_runs SET status='ok',finished_at=clock_timestamp(),
 stats='{"inserted":2,"updated":3,"skipped":4,"private":"hidden"}' WHERE account_id=ref;
 reply:=public.kamille_api_mobile_sync(u,op,'todoist',t);
 ASSERT reply->>'status'='done' AND reply->'changes'='{"addedCount":2,"updatedCount":3,"unchangedCount":4}';
 ASSERT strpos(reply::text,'hidden')=0;
 UPDATE public.integration_accounts SET status='error' WHERE id=ref;
 ASSERT public.kamille_api_mobile_sync(u,op,'todoist',t)->>'status'='reconnect';
END $$;
ROLLBACK;
