-- Three accounts with every service connected and with data from each, and one
-- without any. Every id says whose row it is by its first letter.
SET TIME ZONE 'UTC';
CREATE FUNCTION pg_temp.id(who text, n integer) RETURNS uuid LANGUAGE sql AS
 $$ SELECT (who||'0000000-0000-4000-8000-'||lpad(n::text,12,'0'))::uuid $$;
CREATE TEMP TABLE people(who text, name text);
INSERT INTO people VALUES('a','web'),('b','app'),('c','stays');

INSERT INTO public."user"(id,name,email,created_at,updated_at)
 SELECT name,name,name||'@example.invalid',now(),now() FROM people;
INSERT INTO public."user"(id,name,email,created_at,updated_at) VALUES('new','new','new@example.invalid',now(),now());
INSERT INTO public.session(id,user_id,token,expires_at,created_at,updated_at) VALUES('new','new','new',now()+interval '1 hour',now(),now());
-- The cookie of the website and the token of the app.
INSERT INTO public.session(id,user_id,token,expires_at,created_at,updated_at)
 SELECT p||name,name,p||name,now()+interval '1 hour',now(),now() FROM people, unnest(ARRAY['','app_']) p;
INSERT INTO public.integration_providers(slug,display_name,category,auth_type,created_at,updated_at)
 SELECT p,p,'fixture','oauth',now(),now()
 FROM unnest(ARRAY['github','hardcover','hevy','spotify','strava','todoist','whoop','google-calendar']) p ON CONFLICT DO NOTHING;

-- Ids 1 to 8. The test adds the keys, since it encrypts them.
CREATE TEMP TABLE links AS SELECT who,name,slug,pg_temp.id(who,n::int) AS id
 FROM people, unnest(ARRAY['github','hardcover','hevy','spotify','strava','todoist','whoop','google-calendar']) WITH ORDINALITY s(slug,n);
INSERT INTO public.integration_accounts(id,user_id,provider_slug,external_account_id,status,scopes,settings,last_synced_at,created_at,updated_at)
 SELECT id,name,slug,CASE slug WHEN 'hevy' THEN NULL ELSE ascii(who)||right(id::text,1) END,'connected',ARRAY['read'],
  CASE slug WHEN 'github' THEN jsonb_build_object('login',name||'-login','shareTotals',false)
   WHEN 'hevy' THEN '{"sendWorkouts":true}' ELSE '{}' END,now(),now(),now() FROM links;
INSERT INTO public.integration_sync_state(id,account_id,cursor,created_at,updated_at)
 SELECT pg_temp.id(who,10+right(id::text,1)::int),id,'{"page":1}',now(),now() FROM links;
INSERT INTO public.integration_sync_runs(id,account_id,started_at,finished_at,status,trigger,created_at,updated_at)
 SELECT pg_temp.id(who,20+right(id::text,1)::int),id,now()-interval '1 hour',now(),'ok','scheduled',now(),now() FROM links;

-- Workouts. 30: logged in Kamille and sent to Hevy, 31: waiting for Hevy,
-- 32: copied from Hevy, 33: copied from Strava, 34: the same but deleted here.
INSERT INTO public.activities(id,user_id,provider_slug,external_id,source,sport,title,route_polyline,start_time,deleted_at,created_at,updated_at)
 SELECT pg_temp.id(who,n),name,slug,CASE WHEN slug IS NOT NULL THEN who||n END,coalesce(slug,'manual'),'run','Workout',
  CASE slug WHEN 'strava' THEN 'route' END,'2026-01-02 08:00',CASE n WHEN 34 THEN now() END,now(),now()
 FROM people, (VALUES(30,NULL),(31,NULL),(32,'hevy'),(33,'strava'),(34,'strava')) w(n,slug);
INSERT INTO public.activity_sets(id,activity_id,order_index,exercise_name,reps)
 SELECT pg_temp.id(who,n+10),pg_temp.id(who,n),0,'Bench',5 FROM people, generate_series(30,33) n;
INSERT INTO public.hevy_workout_exports(activity_id,user_id,status,hevy_workout_id)
 SELECT pg_temp.id(who,30),name,'sent',who||'-sent' FROM people
 UNION ALL SELECT pg_temp.id(who,31),name,'failed',NULL FROM people;
-- The friend is always another of the three.
INSERT INTO public.activity_likes(id,activity_id,user_id,created_at,updated_at)
 SELECT pg_temp.id(who,n+20),pg_temp.id(who,n),CASE name WHEN 'stays' THEN 'web' ELSE 'stays' END,now(),now()
 FROM people, generate_series(30,33) n;
INSERT INTO public.activity_comments(id,activity_id,user_id,body,created_at,updated_at)
 SELECT pg_temp.id(who,n+30),pg_temp.id(who,n),name,'Nice',now(),now() FROM people, generate_series(30,33) n;
INSERT INTO public.notifications(id,user_id,kind,data,created_at)
 SELECT pg_temp.id(who,n+40),name,'likes',jsonb_build_object('activityId',pg_temp.id(who,n)),now() FROM people, generate_series(30,33) n;
INSERT INTO public.strava_activities(id,user_id,activity_id,provider_activity_id,visibility,sport_type,created_at,updated_at)
 SELECT pg_temp.id(who,n+50),name,pg_temp.id(who,n),who||n,'only_me','Run',now(),now() FROM people, generate_series(33,34) n;
INSERT INTO public.strava_activity_comments(id,user_id,provider_activity_id,comment_id,text,inserted_at,updated_at)
 SELECT pg_temp.id(who,n+52),name,who||n,n::text,'Good run',now(),now() FROM people, generate_series(33,34) n;
INSERT INTO public.strava_activity_kudos(id,user_id,provider_activity_id,athlete_id,created_at,updated_at)
 SELECT pg_temp.id(who,n+54),name,who||n,'9',now(),now() FROM people, generate_series(33,34) n;
-- 90: a photo from Strava, 91: one that no workout shows any more, 92: an own one.
INSERT INTO public.storage_files(id,user_id,bucket,region,key,folder,filename,content_type,source,status,s3_uri,http_url,created_at,updated_at)
 SELECT pg_temp.id(who,n),name,'images','auto',name||'/'||file,'activity',file,'image/jpeg',source,'ready','','',now(),now()
 FROM people, (VALUES(90,'strava-1.jpg','integration'),(91,'strava-2.jpg','integration'),(92,'own.jpg','upload')) f(n,file,source);
INSERT INTO public.storage_file_variants(id,file_id,variant,bucket,region,key,content_type,s3_uri,http_url,created_at,updated_at)
 SELECT pg_temp.id(who,93),pg_temp.id(who,90),'thumb','images','auto',name||'/thumb.webp','image/webp','','',now(),now() FROM people;
INSERT INTO public.strava_activity_photos(id,user_id,provider_activity_id,file_id,created_at,updated_at)
 SELECT pg_temp.id(who,94),name,who||'33',pg_temp.id(who,90),now(),now() FROM people;

INSERT INTO public.whoop_cycles(id,user_id,external_id,start_time,timezone_offset,local_date,strain_state,recovery_score,sleep_start,workouts,created_at,updated_at)
 SELECT pg_temp.id(who,100),name,'1','2026-01-02','+00:00','2026-01-02','SCORED',66,'2026-01-02','[{"id":"1"}]',now(),now() FROM people;
INSERT INTO public.fitness_progress_entries(id,user_id,recorded_at,provider_slug,external_id,origin,created_at,updated_at)
 SELECT pg_temp.id(who,n),name,'2026-01-02',slug,slug,coalesce(slug,'kamille'),now(),now()
 FROM people, (VALUES(101,NULL),(102,'hevy'),(103,'whoop')) e(n,slug);
INSERT INTO public.fitness_progress_measurements(id,entry_id,name,kind,value,unit,created_at)
 SELECT pg_temp.id(who,n+3),pg_temp.id(who,n),'Weight','weight',70,'kg',now() FROM people, generate_series(101,103) n;

INSERT INTO public.task_projects(id,user_id,name,created_at,updated_at) SELECT pg_temp.id(who,110),name,'House',now(),now() FROM people;
INSERT INTO public.tasks(id,user_id,project_id,content,created_at,updated_at)
 SELECT pg_temp.id(who,111),name,pg_temp.id(who,110),'Water plants',now(),now() FROM people;
INSERT INTO public.todoist_links(id,user_id,kind,local_id,remote_id,local_version,synced_at,created_at)
 SELECT pg_temp.id(who,112),name,'task',pg_temp.id(who,111),'1',1,now(),now() FROM people;
INSERT INTO public.todoist_comments(id,user_id,remote_id,remote_task_id,content,posted_at,synced_at)
 SELECT pg_temp.id(who,113),name,'1','1','A comment',now(),now() FROM people;
INSERT INTO public.todoist_karma_days(user_id,day,karma,updated_at) SELECT name,'2026-01-02',10,now() FROM people;
INSERT INTO public.todoist_productivity(user_id,stats,fetched_at) SELECT name,'{"karma":10}',now() FROM people;

INSERT INTO public.books(id,hardcover_book_id,title,created_at,updated_at) VALUES(gen_random_uuid(),1,'A book',now(),now());
INSERT INTO public.reading_entries(id,user_id,book_id,status,rating,review,private_notes,added_at,created_at,updated_at)
 SELECT pg_temp.id(who,120),name,b.id,'read',4,'Good','Mine',now(),now(),now() FROM people, public.books b;
INSERT INTO public.reading_sessions(id,user_id,entry_id,started_on,created_at,updated_at)
 SELECT pg_temp.id(who,121),name,pg_temp.id(who,120),'2026-01-02',now(),now() FROM people;
INSERT INTO public.reading_links(id,user_id,kind,local_id,remote_id,local_version,synced_at,created_at)
 SELECT pg_temp.id(who,122),name,'entry',pg_temp.id(who,120),'1',1,now(),now() FROM people;

INSERT INTO public.github_repositories(id,user_id,repo_id,name_with_owner,is_private,created_at,updated_at)
 SELECT pg_temp.id(who,130),name,'1','owner/private',true,now(),now() FROM people;
INSERT INTO public.github_activity(id,user_id,kind,external_id,repo_id,day,occurred_at,count,created_at,updated_at)
 SELECT pg_temp.id(who,131),name,'commit','1','1','2026-01-02','2026-01-02',3,now(),now() FROM people;
INSERT INTO public.github_pull_requests(id,user_id,pr_id,repo_id,number,title,state,opened_at,remote_updated_at,created_at,updated_at)
 SELECT pg_temp.id(who,132),name,'1','1',1,'A title','open',now(),now(),now(),now() FROM people;

CREATE TEMP TABLE music AS SELECT who,name,id FROM links WHERE slug='spotify';
INSERT INTO public.spotify_items SELECT id,now(),now()+interval '30 days','track','1','sealed','iv' FROM music;
INSERT INTO public.spotify_list_entries SELECT id,now(),now()+interval '30 days','top_tracks','short_term','1',0 FROM music;
INSERT INTO public.spotify_plays SELECT id,now(),now()+interval '30 days','2026-01-02','1' FROM music;
INSERT INTO public.spotify_play_sources SELECT id,now(),now()+interval '30 days','2026-01-02','1','list' FROM music;
INSERT INTO public.spotify_playlist_owners SELECT id,now(),now()+interval '30 days','list','me' FROM music;
INSERT INTO public.spotify_playlist_reads(account_id,first_read_at,expires_at,playlist_id) SELECT id,now(),now()+interval '30 days','list' FROM music;
INSERT INTO public.spotify_playlist_tracks(account_id,first_read_at,expires_at,playlist_id,position,kind,item_id)
 SELECT id,now(),now()+interval '30 days','list',0,'track','1' FROM music;
INSERT INTO public.spotify_playlist_snapshots SELECT id,now(),now()+interval '30 days','list','1',now() FROM music;
INSERT INTO public.spotify_playlist_updates SELECT pg_temp.id(who,140),id,now(),now()+interval '30 days','list','2026-01-02' FROM music;
INSERT INTO public.spotify_playlist_additions SELECT id,now(),now()+interval '30 days',pg_temp.id(who,140),'list','1',now() FROM music;
INSERT INTO public.spotify_feed_settings(account_id,enabled_at) SELECT id,now() FROM music;
INSERT INTO public.spotify_liked_songs_feed SELECT id,true,now() FROM music;
-- What friends wrote below a shared song and below a week on GitHub.
CREATE TEMP TABLE updates AS SELECT who,name,CASE name WHEN 'stays' THEN 'web' ELSE 'stays' END AS friend,n,
  CASE n WHEN 150 THEN 'spotify-playlist:'||pg_temp.id(who,140) ELSE 'github-week:'||who||':2026-01-05' END AS key
 FROM people, unnest(ARRAY[150,160]) n;
INSERT INTO public.feed_update_likes(id,update_key,owner_id,user_id,created_at) SELECT pg_temp.id(who,n),key,name,friend,now() FROM updates;
INSERT INTO public.feed_update_comments(id,update_key,owner_id,user_id,body,created_at,updated_at)
 SELECT pg_temp.id(who,n+1),key,name,friend,'Nice',now(),now() FROM updates;
INSERT INTO public.feed_update_comment_likes(id,comment_id,user_id,created_at) SELECT pg_temp.id(who,n+2),pg_temp.id(who,n+1),name,now() FROM updates;

INSERT INTO public.apple_health_connections(id,public_id,user_id) OVERRIDING SYSTEM VALUE SELECT ascii(who),pg_temp.id(who,170),name FROM people;
INSERT INTO public.apple_health_streams(id,connection_id,key,kind,type,source) OVERRIDING SYSTEM VALUE
 SELECT ascii(who),ascii(who),pg_temp.id(who,171),'quantity','steps','{}' FROM people;
INSERT INTO public.apple_health_samples(uuid,start_at,value,connection_id,stream_id)
 SELECT pg_temp.id(who,172),now(),10,ascii(who),ascii(who) FROM people;

INSERT INTO public.account_feature_flags(user_id,flag,enabled_at) SELECT name,'google_calendar',now() FROM people
 UNION ALL SELECT 'new','google_calendar',now();
INSERT INTO public.calendar_sources(id,account_id,user_id,google_calendar_id,name,is_primary,access_role,selected,created_at,updated_at)
 SELECT pg_temp.id(who,180),id,name,'main','Main',true,'owner',true,now(),now() FROM links WHERE slug='google-calendar';
INSERT INTO public.calendar_events(id,source_id,user_id,google_event_id,title,all_day,start_date,end_date,busy,status,created_at,updated_at)
 SELECT pg_temp.id(who,181),pg_temp.id(who,180),name,'1','Dentist',true,'2026-01-02','2026-01-03',true,'confirmed',now(),now() FROM people;
