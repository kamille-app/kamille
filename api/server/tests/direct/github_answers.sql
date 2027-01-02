-- Accounts for github_answers.rs: one with activity on GitHub, one that is being read
-- and keeps its totals private, one whose connection ended, and one without any, which is
-- a friend of the first. The last one made a repository again under the same name, now a
-- public one. No other test uses or changes them.
-- Days are counted from today and from the Monday of this week in the zone of the
-- account, which is another day than in UTC. Every kind has its own numbers, which are
-- powers of two, so that a sum shows what is in it.
SET timezone='UTC';
CREATE TEMP TABLE people(n int,id text,status text);
INSERT INTO people VALUES (1,'github-full','connected'),(2,'github-first','connected'),(3,'github-ended','error'),(4,'github-none',NULL),(5,'github-again','connected');
INSERT INTO public."user"(id,name,username,email,email_verified,created_at,updated_at)
SELECT id,'Name of '||id,id,id||'@example.test',true,now(),now() FROM people;
INSERT INTO public.account(id,user_id,account_id,provider_id,password,created_at,updated_at)
SELECT p.id,p.id,p.id,'credential',a.password,now(),now() FROM people p CROSS JOIN public.account a WHERE a.id='auth-parity';
INSERT INTO public.follows(follower_id,followed_id,created_at,updated_at)
VALUES ('github-full','github-none',now(),now()),('github-none','github-full',now(),now());
CREATE TEMP TABLE clock AS
SELECT zone,(now() AT TIME ZONE zone)::date AS today,date_trunc('week',now() AT TIME ZONE zone)::date AS monday,
       date_trunc('milliseconds',now() AT TIME ZONE 'UTC')-interval '1 day' AS newest
FROM (SELECT CASE WHEN extract(hour FROM now())<10 THEN 'Etc/GMT+12' ELSE 'Etc/GMT-14' END AS zone) z;
INSERT INTO public.user_preferences(user_id,preferences,created_at,updated_at)
SELECT id,jsonb_build_object('timezone',zone),now(),now() FROM clock,people;

INSERT INTO public.integration_providers(slug,display_name,category,auth_type,created_at,updated_at)
VALUES ('github','GitHub','productivity','oauth',now(),now()) ON CONFLICT (slug) DO NOTHING;
INSERT INTO public.integration_accounts(id,user_id,provider_slug,external_account_id,status,settings,last_synced_at,last_error,created_at,updated_at)
SELECT ('78000000-0000-4000-8000-00000000020'||n)::uuid,id,'github','hub-'||n,status,
  jsonb_build_object('login',id||'-name','installationId','never-return')||CASE n WHEN 2 THEN '{"shareTotals":false}'::jsonb ELSE '{}' END,
  CASE WHEN n<>2 THEN newest-(n-1)*interval '10 minutes' END,CASE status WHEN 'error' THEN 'Access ended.' END,now(),now()
FROM people,clock WHERE status IS NOT NULL;
-- The first account is read completely. Of the second one GitHub still has years. There
-- are contributions that GitHub counts without saying where they are.
INSERT INTO public.integration_sync_state(account_id,cursor,last_status,created_at,updated_at)
SELECT ('78000000-0000-4000-8000-00000000020'||n)::uuid,cursor::jsonb,status,now(),now() FROM (VALUES
 (1,'{"v":1,"accountCreatedAt":"2019-02-03T04:05:06Z","nextQuarter":null,"restricted":{"2020Q2":10,"2019Q4":1,"2018Q1":"never-return"},
   "lists":{"pullRequests":{"doneAt":"2026-01-01"},"issues":{"doneAt":"2026-01-01"},"comments":{"doneAt":"2026-01-01"}},"privateCommits":{"backfillDoneAt":"2026-01-01"}}','success'),
 (2,'{"v":1,"accountCreatedAt":"2018-02-03T04:05:06Z","nextQuarter":"2023Q3"}','success'),
 (3,'{"v":1,"accountCreatedAt":"2017-02-03T04:05:06Z","nextQuarter":"2024Q1"}','error'),
 (5,'{"v":1,"accountCreatedAt":"2019-02-03T04:05:06Z","nextQuarter":"2024Q1"}','success')) s(n,cursor,status);
-- A sync that runs, as far as this fixture can tell.
INSERT INTO public.integration_sync_runs(account_id,status,started_at,created_at,updated_at)
VALUES ('78000000-0000-4000-8000-000000000202','running',timezone('utc',now())+interval '1 hour',now(),now());

INSERT INTO public.github_repositories(user_id,repo_id,name_with_owner,is_private,created_at,updated_at)
SELECT 'github-full','repo-'||n,CASE WHEN n=13 THEN 'zeta/last' WHEN n=2 THEN 'Alpha/Two' ELSE 'alpha/'||n END,n=3,now(),now() FROM generate_series(1,13) n;
INSERT INTO public.github_repositories(user_id,repo_id,name_with_owner,created_at,updated_at)
VALUES ('github-first','repo-1','beta/one',now(),now()),('github-ended','repo-1','gamma/one',now(),now());

INSERT INTO public.github_repositories(user_id,repo_id,name_with_owner,is_private,created_at,updated_at)
VALUES ('github-again','repo-1','delta/one',true,now(),now()),('github-again','repo-2','delta/one',false,now(),now()),
 ('github-again','repo-3','delta/two',false,now(),now());

-- `gone` has no repository here any more, so only its counts are left.
INSERT INTO public.github_activity(user_id,kind,external_id,repo_id,day,occurred_at,count,created_at,updated_at)
SELECT owner,kind,kind||'-'||n,repo,CASE base WHEN 'today' THEN today WHEN 'monday' THEN monday ELSE base::date END+ago,now(),count,now(),now()
FROM clock,(VALUES
 (1,'github-full','commit','repo-1','today',0,1),(2,'github-full','commit','repo-3','today',0,2),(3,'github-full','review','repo-2','today',0,1),
 (4,'github-full','comment','repo-2','today',0,1),(5,'github-full','review_comment','repo-2','today',0,2),(6,'github-full','pr_opened','repo-1','today',0,1),
 (7,'github-full','commit','repo-1','today',1,4),
 (8,'github-full','issue_opened','gone','monday',0,1),(9,'github-full','pr_merged','gone','monday',-1,2),
 (10,'github-full','pr_closed','gone','monday',-364,4),(11,'github-full','comment','gone','monday',-365,64),
 (12,'github-full','commit','repo-3','2020-05-06',0,7),(13,'github-full','commit','repo-1','2020-05-06',0,8),
 (14,'github-full','issue_opened','repo-3','2020-04-01',0,1),(15,'github-full','comment','repo-3','2020-04-02',0,16),
 (16,'github-full','review','gone','2019-12-31',0,3),
 (1,'github-again','commit','repo-1','today',0,1),(2,'github-again','review','repo-1','today',0,2),
 (3,'github-again','commit','repo-2','today',0,4),(4,'github-again','pr_opened','repo-2','today',0,8),(5,'github-again','commit','repo-3','today',0,16),
 (1,'github-first','commit','repo-1','today',0,5),(1,'github-ended','commit','repo-1','today',0,6)
) a(n,owner,kind,repo,base,ago,count);
-- Enough repositories that the last ones are left out.
INSERT INTO public.github_activity(user_id,kind,external_id,repo_id,day,occurred_at,count,created_at,updated_at)
SELECT 'github-full','commit','more-'||n,'repo-'||n,today,now(),1,now(),now() FROM clock,generate_series(4,13) n;

-- Two pull requests have the same time, and the first two are left out of a list of ten.
INSERT INTO public.github_pull_requests(user_id,pr_id,repo_id,number,title,state,is_draft,opened_at,merged_at,closed_at,remote_updated_at,created_at,updated_at)
SELECT 'github-full','pull-'||n,CASE WHEN n=12 THEN 'repo-3' ELSE 'repo-1' END,n,CASE WHEN n<>11 THEN 'Change '||n END,
 CASE n%3 WHEN 0 THEN 'merged' WHEN 1 THEN 'open' ELSE 'closed' END,n=10,timestamp '2026-02-01'+least(n,11)*interval '1 day',
 CASE WHEN n%3=0 THEN timestamp '2026-03-01' END,CASE WHEN n%3<>1 THEN timestamp '2026-03-02' END,now(),now(),now() FROM generate_series(1,12) n;
INSERT INTO public.github_pull_requests(user_id,pr_id,repo_id,number,title,state,opened_at,remote_updated_at,created_at,updated_at)
VALUES ('github-ended','pull-1','repo-1',1,'never-return','open','2026-02-01',now(),now(),now());
DROP TABLE clock,people;
-- The sync that waits for the worker.
CREATE SCHEMA github_test;
GRANT USAGE ON SCHEMA github_test TO kamille_parity_auth;
CREATE FUNCTION github_test.sync_of(person text) RETURNS text LANGUAGE sql SECURITY DEFINER SET search_path=pg_catalog AS $$
 SELECT reason FROM public.kamille_api_sync_jobs j JOIN public.integration_accounts a ON a.id=j.account_id WHERE a.user_id=person AND a.provider_slug='github'
$$;
REVOKE ALL ON FUNCTION github_test.sync_of(text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION github_test.sync_of(text) TO kamille_parity_auth;
