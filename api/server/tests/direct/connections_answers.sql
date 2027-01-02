-- Seven accounts for connections_answers.rs. No other test uses or changes them.
-- full: every service is connected and works. failing and older: every service is
-- connected and its last sync failed, each for another reason. The sentences of some are
-- those of the workers, and the others are from earlier versions. ended: the service
-- or the person ended the connection. friend and stranger have none, and the friend
-- is one of full. calendar may use Google Calendar. The stranger no longer may, and is
-- still connected to it. calendar also has a sync of a service that Kamille does not know.
--
-- Every time has a fixed distance to the newest sync, which is tomorrow. So a sync is
-- still running and a wait goes on, however long the other tests take before.
SET timezone='UTC';
CREATE FUNCTION pg_temp.id(who integer,service integer,n integer) RETURNS uuid LANGUAGE sql IMMUTABLE AS $$
 SELECT ('cc'||who||service||'0000-0000-4000-8000-'||lpad(n::text,12,'0'))::uuid $$;
CREATE TEMP TABLE people(who,id) AS VALUES (1,'connections-full'),(2,'connections-failing'),
 (3,'connections-ended'),(4,'connections-older'),(5,'connections-friend'),(6,'connections-stranger'),
 (7,'connections-calendar');
CREATE TEMP TABLE services(service,slug) AS VALUES (1,'github'),(2,'hardcover'),(3,'hevy'),(4,'spotify'),
 (5,'strava'),(6,'todoist'),(7,'whoop'),(8,'google-calendar'),(9,'connections-other');
CREATE TEMP TABLE clock AS SELECT date_trunc('milliseconds',now() AT TIME ZONE 'UTC')+interval '1 day' AS newest;

INSERT INTO public."user"(id,name,username,email,email_verified,created_at,updated_at)
SELECT id,'Name of '||id,id,id||'@example.test',true,now(),now() FROM people;
INSERT INTO public.account(id,user_id,account_id,provider_id,password,created_at,updated_at)
SELECT p.id,p.id,p.id,'credential',a.password,now(),now() FROM people p CROSS JOIN public.account a WHERE a.id='auth-parity';
INSERT INTO public.follows(follower_id,followed_id,created_at,updated_at) VALUES
 ('connections-full','connections-friend',now(),now()),('connections-friend','connections-full',now(),now());

INSERT INTO public.integration_providers(slug,display_name,category,auth_type,enabled,created_at,updated_at)
 VALUES ('connections-other','never-return','fixture','oauth',false,now(),now());
INSERT INTO public.account_feature_flags(user_id,flag,enabled_at) VALUES ('connections-calendar','google_calendar',now());

-- How each connection is. `synced` counts in minutes. An empty cursor is NULL.
INSERT INTO public.integration_accounts(id,user_id,provider_slug,external_account_id,status,scopes,settings,last_synced_at,last_error,deleted_at,created_at,updated_at)
SELECT pg_temp.id(p.who,s.service,0),p.id,s.slug,'never-return-'||p.who||s.service,a.status,'{never-return}',a.settings::jsonb,
       c.newest+a.synced*interval '1 minute',a.problem,CASE WHEN a.deleted THEN now() END,now(),now()
FROM clock c CROSS JOIN (VALUES
 (1,'github','connected','{"login":"never-return"}',-101,NULL,false),
 (1,'hardcover','connected','{}',-102,NULL,false),
 (1,'hevy','connected','{"secret":"never-return"}',-103,NULL,false),
 (1,'spotify','connected','{}',-104,NULL,false),
 (1,'strava','connected','{}',-105,NULL,false),
 (1,'todoist','connected','{}',-106,NULL,false),
 (1,'whoop','connected','{}',NULL,NULL,false),

 (2,'github','connected','{"shareTotals":false}',-201,NULL,false),
 (2,'hardcover','connected','{}',-202,NULL,false),
 -- A failure can be on the account alone.
 (2,'hevy','connected','{"sendWorkouts":false}',-203,'never-return: Hevy is not configured',false),
 (2,'spotify','connected','{}',-204,NULL,false),
 (2,'strava','connected','{}',-205,NULL,false),
 (2,'todoist','connected','{}',-206,NULL,false),
 (2,'whoop','connected','{}',-207,NULL,false),

 (3,'github','revoked','{"shareTotals":false}',-301,NULL,false),
 (3,'hardcover','error','{}',-302,'Reconnect Hardcover',false),
 (3,'hevy','revoked','{}',-303,NULL,false),
 (3,'spotify','error','{}',-304,NULL,false),
 (3,'strava','error','{}',-305,'Reconnect Strava',false),
 (3,'todoist','connected','{}',-306,NULL,true),
 (3,'whoop','error','{}',-307,'never-return',false),

 -- Settings in a form that nothing writes any more, and a failure without words.
 (4,'github','connected','[]',-401,'  ',false),
 (4,'hardcover','connected','{}',-402,NULL,false),
 (4,'hevy','connected','[]',-403,NULL,false),
 (4,'spotify','connected','{}',-404,NULL,false),
 (4,'strava','connected','{}',-405,NULL,false),
 (4,'todoist','connected','{}',-406,NULL,false),
 (4,'whoop','connected','{}',-407,NULL,false),

 (6,'google-calendar','connected','{}',-601,NULL,false),
 (7,'google-calendar','connected','{}',-701,NULL,false),
 (7,'strava','connected','{}',-702,NULL,false),
 (7,'connections-other','connected','{}',-703,NULL,false)
) a(who,slug,status,settings,synced,problem,deleted)
JOIN people p ON p.who=a.who JOIN services s ON s.slug=a.slug;
INSERT INTO public.integration_sync_state(account_id,last_status,last_error,cursor,created_at,updated_at)
SELECT pg_temp.id(t.who,s.service,0),t.status,t.problem,t.cursor,now(),now()
FROM clock c CROSS JOIN LATERAL (SELECT
  to_char(c.newest+interval '30 minutes','YYYY-MM-DD"T"HH24:MI:SS.MS"Z"') AS later,
  -- An answer says how long that still is, and a day at most. So it stays more than a day.
  floor(extract(epoch FROM c.newest+interval '1 day')*1000) AS retry) w
CROSS JOIN LATERAL (VALUES
 (1,'github','ok',NULL,'{"secret":"never-return"}'::jsonb),
 (1,'hardcover','ok',NULL,NULL),
 (1,'hevy','ok',NULL,NULL),
 (1,'spotify','ok',NULL,jsonb_build_object('waiting',jsonb_build_object('what','playlists','at',w.retry))),
 (1,'strava','ok',NULL,jsonb_build_object('continuesAt',w.later,'isCatchingUp',true)),
 (1,'todoist','ok',NULL,NULL),
 (1,'whoop','ok',NULL,'{"backfillComplete":false,"backfillUntil":"2026-01-02"}'),

 (2,'github','rate_limited','GitHub rate limit reached',NULL),
 (2,'hardcover','error',NULL,NULL),
 -- Spotify says itself how long to wait.
 (2,'spotify','error','Spotify HTTP 429. Please try later.',jsonb_build_object('retryAt',w.retry)),
 (2,'strava','rate_limited','Strava sync failed',jsonb_build_object('continuesAt',w.later,'isCatchingUp',false)),
 (2,'todoist','error','A sync is already in progress',NULL),
 (2,'whoop','rate_limited','Whoop sync failed',NULL),

 (3,'hardcover','error','HTTP 401',NULL),
 (3,'spotify','ok',NULL,NULL),
 (3,'strava','error','HTTP 503',NULL),
 (3,'todoist','ok',NULL,NULL),

 (4,'hardcover','error','The sync was interrupted',NULL),
 (4,'hevy','error','HTTP 429',NULL),
 (4,'spotify','error','Spotify was disconnected during the sync',NULL),
 (4,'strava','error','HTTP 401: never-return',NULL),
 (4,'todoist','error','HTTP 502',NULL),
 (4,'whoop','ok','never-return',NULL)
) t(who,slug,status,problem,cursor) JOIN services s ON s.slug=t.slug;

-- The syncs. `ago` is how many minutes before the newest one it began. Without
-- `found` nothing says what it changed, and `lost` is how many things failed.
CREATE TEMP TABLE runs(who,slug,n,ago,status,trigger,found,lost,summary) AS VALUES
 (1,'hevy',1,0,'ok','manual',3,1,'[{"kind":"workout","added":1,"updated":2,"failed":1},{"kind":"workout_export","sent":1,"sendFailed":2},{"kind":"routine","removed":1}]'),
 (1,'hardcover',1,1,'running','scheduled',NULL,NULL,NULL),
 -- Four began at one time, and two of them are of one service.
 (1,'whoop',1,5,'ok','scheduled',2,0,'[{"kind":"whoop_day","added":1,"updated":1}]'),
 (1,'strava',2,5,'ok','scheduled',1,0,'[{"kind":"activity","added":1}]'),
 (1,'strava',1,5,'ok','scheduled',2,0,'[{"kind":"activity_details","updated":2}]'),
 (1,'github',1,5,'ok','setup',1234,0,'[{"kind":"contribution","added":1234}]'),
 -- The second one began less than a millisecond later.
 (1,'whoop',2,6,'ok','scheduled',1,0,'[{"kind":"measurement","added":1}]'),
 (1,'whoop',3,6,'ok','scheduled',2,0,'[{"kind":"measurement","added":2}]'),
 (1,'spotify',1,7,'ok','scheduled',9,0,'[{"kind":"play","added":1},{"kind":"ranking","updated":4},{"kind":"playlist","removed":1},{"kind":"playlist_song","added":1000000},{"kind":"playlist_feed","added":1},{"kind":"liked_song","added":2},{"kind":"music_insight","changed":1}]'),
 (1,'todoist',1,8,'ok','scheduled',8,2,'[{"kind":"task","added":2,"sent":1},{"kind":"project","changed":1},{"kind":"section","added":1},{"kind":"label","removed":2},{"kind":"change","failed":2}]'),
 (1,'hardcover',2,9,'ok','scheduled',3,0,'[{"kind":"book","added":1},{"kind":"reading_session","added":2}]'),
 (1,'strava',3,10,'error','scheduled',NULL,NULL,NULL),
 (1,'hevy',2,11,'error','scheduled',1,0,'[{"kind":"exercise","added":1},{"kind":"routine_folder","added":1}]'),
 -- It found nothing, so only the whole history has it. A failed part counts.
 (1,'hevy',3,12,'ok','scheduled',0,0,'[{"kind":"workout","added":0}]'),
 (1,'hevy',4,13,'ok','scheduled',0,1,'[{"kind":"workout","failed":1}]'),
 -- A kind that this version does not know.
 (1,'strava',4,14,'ok','scheduled',1,0,'[{"kind":"never-return","added":1}]'),
 -- One that looked only because somebody opened the page. Hidden while it runs.
 (1,'github',2,15,'running','open',NULL,NULL,NULL),
 (1,'github',3,16,'ok','open',1,0,'[{"kind":"contribution","added":1}]'),
 (1,'spotify',2,9000,'ok','scheduled',1,0,'[{"kind":"play","added":1}]'),

 (2,'github',1,20,'error','scheduled',NULL,NULL,NULL),
 (2,'strava',1,21,'cancelled','scheduled',NULL,NULL,NULL),
 (2,'whoop',1,22,'error','scheduled',NULL,NULL,NULL),

 (3,'github',1,30,'ok','scheduled',1,0,'[{"kind":"contribution","added":1}]'),
 (3,'todoist',1,31,'ok','scheduled',1,0,'[{"kind":"task","added":1}]'),
 -- The service ended the access during these two.
 (3,'hardcover',1,0,'running','scheduled',NULL,NULL,NULL),
 (3,'whoop',1,2,'ok','manual',1,0,'[{"kind":"whoop_day","added":1}]'),

 -- It began more than a quarter of an hour ago, so nothing runs any more.
 (4,'whoop',1,3000,'running','scheduled',NULL,NULL,NULL),

 (6,'google-calendar',1,50,'ok','scheduled',1,0,'[{"kind":"event","added":1}]'),
 (7,'google-calendar',1,50,'error','scheduled',NULL,NULL,NULL),
 (7,'google-calendar',2,51,'ok','scheduled',4,0,'[{"kind":"event","added":1,"removed":2},{"kind":"calendar","updated":1}]'),
 (7,'strava',1,52,'ok','scheduled',1,0,'[{"kind":"activity","added":1}]'),
 (7,'connections-other',1,49,'ok','scheduled',1,0,'[{"kind":"activity","added":1}]');
-- With these a page of one item for the app ends before it comes to Strava, if the query
-- returns the calendar. They found nothing, so only the whole history has them.
INSERT INTO runs SELECT 7,'google-calendar',2+n,51,'ok','scheduled',0,0,NULL FROM generate_series(1,8) n;
-- Nothing says that these found nothing, so a page can end before it has an item.
INSERT INTO runs SELECT 4,'strava',n,40+n,'ok','scheduled',NULL::integer,NULL::integer,NULL FROM generate_series(1,23) n;
INSERT INTO runs VALUES (4,'strava',24,64,'ok','scheduled',1,0,'[{"kind":"activity","added":1}]'),
 -- So long ago that the next one by hand does not have to wait.
 (4,'hevy',1,3001,'ok','manual',1,0,'[{"kind":"workout","added":1}]');
INSERT INTO public.integration_sync_runs(id,account_id,started_at,finished_at,status,trigger,error,stats,summary,change_count,failed_count,created_at,updated_at)
SELECT pg_temp.id(r.who,s.service,r.n),pg_temp.id(r.who,s.service,0),b.began,
       CASE WHEN r.status<>'running' THEN b.began+interval '1 minute' END,r.status,r.trigger,
       CASE WHEN r.status NOT IN ('ok','running') THEN 'never-return' END,'{"inserted":77,"note":"never-return"}'::jsonb,
       CASE WHEN r.summary IS NULL THEN CASE WHEN r.who=1 THEN '{"v":1,"changes":[]}'::jsonb END
            ELSE jsonb_build_object('v',1,'changes',r.summary::jsonb) END,r.found,r.lost,now(),now()
FROM runs r JOIN services s ON s.slug=r.slug CROSS JOIN clock c
CROSS JOIN LATERAL (SELECT c.newest-r.ago*interval '1 minute'
  +CASE WHEN (r.who,r.slug,r.n)=(1,'whoop',3) THEN interval '400 microseconds' ELSE interval '0' END AS began) b;

-- What a disconnect of Strava would erase: four workouts, of which the person deleted
-- one and Strava another, and one photo. The fifth workout is not from Strava.
INSERT INTO public.activities(id,user_id,provider_slug,external_id,source,sport,start_time,status,deleted_at,visibility,created_at,updated_at)
SELECT pg_temp.id(1,5,100+n),'connections-full',CASE WHEN n<5 THEN 'strava' END,CASE WHEN n<5 THEN 'connections-'||n END,
       CASE WHEN n<5 THEN 'strava' ELSE 'manual' END,'run','2026-01-02 08:00',CASE WHEN n=2 THEN 'deleted' ELSE 'active' END,
       CASE WHEN n=3 THEN now() END,'private',now(),now() FROM generate_series(1,5) n;
-- One is left from a connection that ended.
INSERT INTO public.activities(id,user_id,provider_slug,external_id,source,sport,start_time,visibility,created_at,updated_at)
 VALUES(pg_temp.id(3,5,101),'connections-ended','strava','connections-6','strava','run','2026-01-02 08:00','private',now(),now());
INSERT INTO public.storage_files(id,user_id,bucket,region,key,folder,filename,content_type,source,status,s3_uri,http_url,created_at,updated_at)
 VALUES(pg_temp.id(1,5,200),'connections-full','images','auto','never-return','activity','1.jpg','image/jpeg','integration','ready','','',now(),now());
INSERT INTO public.strava_activities(user_id,activity_id,provider_activity_id,visibility,sport_type,created_at,updated_at)
 VALUES('connections-full',pg_temp.id(1,5,101),'connections-1','only_me','Run',now(),now());
INSERT INTO public.strava_activity_photos(user_id,provider_activity_id,file_id,created_at,updated_at)
 VALUES('connections-full','connections-1',pg_temp.id(1,5,200),now(),now());
-- What a profile counts while the person shares it.
INSERT INTO public.github_activity(user_id,kind,external_id,repo_id,day,occurred_at,count,created_at,updated_at)
SELECT p.id,'commit','1','1',current_date-3,current_date-3,10+p.who,now(),now() FROM people p WHERE p.who IN (1,2);
DROP TABLE people,services,clock,runs;
