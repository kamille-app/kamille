-- After the test of calendar-disconnect.sql.
DO $verify$
BEGIN
 ASSERT (SELECT count(*)=3 AND bool_and(outcome='{"result":"ok"}') FROM public.kamille_api_provider_jobs WHERE user_id LIKE 'gone-%');
 ASSERT (SELECT count(*)=3 AND bool_and(status='revoked') FROM public.integration_accounts WHERE user_id LIKE 'gone-%');
 ASSERT NOT EXISTS(SELECT FROM public.integration_credentials c JOIN public.integration_accounts a ON a.id=c.account_id WHERE a.user_id LIKE 'gone-%');
 -- Reading the grant leaves no sync behind. Only the one that was running is there.
 ASSERT (SELECT count(*)=1 AND bool_and(a.user_id='gone-3' AND r.status='error') FROM public.integration_sync_runs r
   JOIN public.integration_accounts a ON a.id=r.account_id WHERE a.user_id LIKE 'gone-%');
END $verify$;
