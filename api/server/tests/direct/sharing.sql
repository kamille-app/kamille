-- Five accounts of their own for the tests that end friendships and delete
-- accounts. Everyone has a workout and a book for friends, a public workout on a
-- private profile, a private workout and book, and a Strava workout.
INSERT INTO public."user"(id,name,username,email,email_verified,created_at,updated_at)
SELECT id,'Name of '||id,id,id||'@example.test',true,now(),now()
FROM unnest(ARRAY['sharing-owner','sharing-friend','sharing-other','leaving-web','leaving-app']) id;
INSERT INTO public.account(id,user_id,account_id,provider_id,password,created_at,updated_at)
SELECT u.id,u.id,u.id,'credential',a.password,now(),now()
FROM public."user" u CROSS JOIN public.account a
WHERE a.id='auth-parity' AND (u.id LIKE 'sharing-%' OR u.id LIKE 'leaving-%');
INSERT INTO public.books(id,hardcover_book_id,title,authors,created_at,updated_at) VALUES
 ('b0000000-0000-4000-8000-000000000001',990001,'A shared book',ARRAY['An Author'],now(),now()),
 ('b0000000-0000-4000-8000-000000000002',990002,'Another book',ARRAY['An Author'],now(),now());
CREATE TEMP TABLE people(n,id) AS VALUES
 (1,'sharing-owner'),(2,'sharing-friend'),(3,'sharing-other'),(4,'leaving-web'),(5,'leaving-app');
INSERT INTO public.activities(id,user_id,provider_slug,external_id,source,sport,title,start_time,duration_sec,visibility,created_at,updated_at)
SELECT ('a'||p.n||'000000-0000-4000-8000-00000000000'||w.k)::uuid,p.id,w.provider,
       CASE WHEN w.provider IS NOT NULL THEN 'sharing-'||p.n END,coalesce(w.provider,'manual'),'walk',
       w.title||' of '||p.id,timestamp '2026-03-02 08:00'+w.k*interval '1 hour',600,w.visibility,now(),now()
FROM people p CROSS JOIN (VALUES
 (1,NULL,'Shared walk','followers'),(2,NULL,'Shared walk','public'),
 (3,NULL,'Hidden walk','private'),(4,'strava','Hidden walk','followers')) w(k,provider,title,visibility);
INSERT INTO public.reading_entries(id,user_id,book_id,status,review,private_notes,visibility,added_at,created_at,updated_at)
SELECT ('e'||p.n||'000000-0000-4000-8000-00000000000'||b.k)::uuid,p.id,('b0000000-0000-4000-8000-00000000000'||b.k)::uuid,
       'read',b.review||' of '||p.id,'Hidden notes of '||p.id,b.visibility,now(),now(),now()
FROM people p CROSS JOIN (VALUES (1,'Shared review','followers'),(2,'Hidden review','private')) b(k,review,visibility);
INSERT INTO public.reading_sessions(id,user_id,entry_id,started_on,finished_on,created_at,updated_at)
SELECT ('c'||substr(id::text,2))::uuid,user_id,id,'2026-03-01','2026-03-03',now(),now()
FROM public.reading_entries WHERE user_id IN (SELECT id FROM people);
-- The two that leave are friends of the owner, and the owner was told so.
INSERT INTO public.follows(follower_id,followed_id,created_at,updated_at)
SELECT x.a,x.b,now(),now() FROM people p
CROSS JOIN LATERAL (VALUES (p.id,'sharing-owner'),('sharing-owner',p.id)) x(a,b) WHERE p.n>3;
INSERT INTO public.notifications(user_id,kind,actor_id,data,dedupe_key,created_at)
SELECT 'sharing-owner','follows',id,'{"friend":"accepted"}','follow:'||id,now() FROM people WHERE n>3;
-- What the two would leave behind, beside what they do in the tests.
INSERT INTO public.user_preferences(user_id,preferences,created_at,updated_at)
SELECT id,'{"timezone":"UTC"}',now(),now() FROM people WHERE n>3;
INSERT INTO public.user_social_settings(user_id,bio) SELECT id,'About '||id FROM people WHERE n>3;
INSERT INTO public.task_projects(id,user_id,name,is_inbox,created_at,updated_at)
SELECT ('d'||n||'000000-0000-4000-8000-000000000001')::uuid,id,'Inbox',true,now(),now() FROM people WHERE n<>2 AND n<>3;
INSERT INTO public.tasks(user_id,project_id,content,created_at,updated_at)
SELECT id,('d'||n||'000000-0000-4000-8000-000000000001')::uuid,'Task of '||id,now(),now() FROM people WHERE n>3;
INSERT INTO public.storage_files(user_id,bucket,region,key,folder,filename,content_type,is_public,source,status,s3_uri,http_url,created_at,updated_at)
SELECT id,'images','auto','users/'||id||'/meal.jpg','meals','meal.jpg','image/jpeg',false,'test','ready',
       's3://images/'||id,'https://unused.example/'||id,now(),now() FROM people WHERE n>3;
-- And a row in every other table with an account. The rest comes from what they do
-- in the tests. `ref` makes ids that `erased.sql` looks for.
CREATE FUNCTION pg_temp.ref(n integer,k integer) RETURNS uuid LANGUAGE sql IMMUTABLE AS $$
 SELECT ('a'||n||'000000-0000-4000-8000-'||lpad(k::text,12,'0'))::uuid $$;
CREATE TEMP TABLE leaving AS SELECT n,id FROM people WHERE n>3;
INSERT INTO public.integration_providers(slug,display_name,category,auth_type,created_at,updated_at)
SELECT slug,slug,'fixture','oauth',now(),now() FROM unnest(ARRAY['hevy','spotify','google-calendar']) slug ON CONFLICT (slug) DO NOTHING;
-- Hevy and Spotify connections end without a request. The calendar has ended.
INSERT INTO public.integration_accounts(id,user_id,provider_slug,status,deleted_at,created_at,updated_at)
SELECT pg_temp.ref(n,k),id,slug,'connected',CASE WHEN slug='google-calendar' THEN now() END,now(),now()
FROM leaving CROSS JOIN (VALUES (11,'hevy'),(12,'spotify'),(13,'google-calendar')) c(k,slug);
INSERT INTO public.integration_credentials(account_id,kind,access_token_enc,access_token_iv,created_at,updated_at)
SELECT pg_temp.ref(n,11),'api_key','unused','unused',now(),now() FROM leaving;
INSERT INTO public.integration_sync_state(account_id,created_at,updated_at) SELECT pg_temp.ref(n,11),now(),now() FROM leaving;
INSERT INTO public.integration_sync_runs(account_id,started_at,status,created_at,updated_at) SELECT pg_temp.ref(n,11),now(),'ok',now(),now() FROM leaving;
INSERT INTO public.calendar_sources(id,account_id,user_id,google_calendar_id,name,access_role,created_at,updated_at)
SELECT pg_temp.ref(n,14),pg_temp.ref(n,13),id,'calendar','Calendar of '||id,'owner',now(),now() FROM leaving;
INSERT INTO public.calendar_events(source_id,user_id,google_event_id,all_day,busy,status,start_date,end_date,created_at,updated_at)
SELECT pg_temp.ref(n,14),id,'event',true,true,'confirmed','2026-03-02','2026-03-03',now(),now() FROM leaving;
INSERT INTO public.account_feature_flags(user_id,flag,enabled_at) SELECT id,'google_calendar',now() FROM leaving;
INSERT INTO public.weather_locations(user_id,effective_from,name,latitude_tenths,longitude_tenths,created_at,updated_at)
SELECT id,'2026-03-02','Home of '||id,1,1,now(),now() FROM leaving;
INSERT INTO public.streak_days(user_id,day) SELECT id,'2026-03-02' FROM leaving;
INSERT INTO public.profile_pictures(user_id,file_id,created_at,updated_at) SELECT f.user_id,f.id,now(),now() FROM public.storage_files f JOIN leaving l ON l.id=f.user_id;
INSERT INTO public.session(id,token,user_id,expires_at,created_at,updated_at)
SELECT 'device-of-'||id,'device-of-'||id,id,now()+interval '1 day',now(),now() FROM leaving;
INSERT INTO public.push_devices(user_id,session_id,token,environment)
SELECT id,'device-of-'||id,repeat(n::text,64),'development' FROM leaving;
INSERT INTO public.push_budgets(user_id,remaining,counted_at) SELECT id,1,now() FROM leaving;
INSERT INTO public.notifications(user_id,kind,data,created_at) SELECT id,'moderation','{}',now() FROM leaving;
INSERT INTO public.notification_emails(recipient_id,actor_id,kind,created_at) SELECT id,'sharing-owner','likes',now() FROM leaving;
INSERT INTO public.user_blocks(blocker_id,blocked_id,created_at) SELECT id,'sharing-friend',now() FROM leaving;
INSERT INTO public.user_reports(id,reporter_id,reported_user_id,target_kind,target_id,reason,snapshot,created_at)
SELECT pg_temp.ref(n,15),'sharing-owner',id,'person',id,'spam','{}',now() FROM leaving;
INSERT INTO public.user_report_actions(report_id,admin_id,action,created_at) SELECT pg_temp.ref(n,15),id,'dismiss',now() FROM leaving;
INSERT INTO public.oauth_clients(id,name,redirect_uris,token_endpoint_auth_method,created_at) VALUES('sharing-client','Fixture','[]','none',now());
INSERT INTO public.oauth_grants(user_id,client_id,scopes,refresh_token_hash,created_at) SELECT id,'sharing-client','read','hash-'||id,now() FROM leaving;
INSERT INTO public.oauth_authorization_codes(code_hash,client_id,user_id,redirect_uri,code_challenge,scopes,expires_at,created_at)
SELECT 'hash-'||id,'sharing-client',id,'http://127.0.0.1/','unused','read',now(),now() FROM leaving;

INSERT INTO public.apple_health_connections(user_id,connected_at) SELECT id,'2026-03-02 08:00+00' FROM leaving;
INSERT INTO public.bowel_movements(user_id,occurred_at,client_request_id,request_hash,created_at,updated_at)
SELECT id,now(),'fixture','unused',now(),now() FROM leaving;
INSERT INTO public.whoop_cycles(user_id,external_id,start_time,timezone_offset,local_date,strain_state,created_at,updated_at)
SELECT id,'cycle','2026-03-02 01:00','+00:00','2026-03-02','SCORED',now(),now() FROM leaving;
INSERT INTO public.strava_activities(user_id,activity_id,provider_activity_id,visibility,sport_type,created_at,updated_at)
SELECT id,pg_temp.ref(n,4),'sharing-'||n,'everyone','Walk',now(),now() FROM leaving;
INSERT INTO public.strava_activity_comments(user_id,provider_activity_id,comment_id,text,inserted_at,updated_at)
SELECT id,'sharing-'||n,'1','A Strava comment',now(),now() FROM leaving;
INSERT INTO public.strava_activity_kudos(user_id,provider_activity_id,athlete_id,created_at,updated_at)
SELECT id,'sharing-'||n,'1',now(),now() FROM leaving;
INSERT INTO public.strava_activity_photos(user_id,provider_activity_id,file_id,created_at,updated_at)
SELECT f.user_id,'sharing-'||l.n,f.id,now(),now() FROM public.storage_files f JOIN leaving l ON l.id=f.user_id;
INSERT INTO public.exercises(id,user_id,source,external_id,name,tracking_type,created_at,updated_at)
SELECT pg_temp.ref(n,16),id,'custom','exercise-'||n,'Exercise of '||id,'reps_only',now(),now() FROM leaving;
INSERT INTO public.hevy_exercise_links(user_id,exercise_id) SELECT id,pg_temp.ref(n,16) FROM leaving;
INSERT INTO public.hevy_workout_exports(user_id,activity_id) SELECT id,pg_temp.ref(n,1) FROM leaving;
INSERT INTO public.fitness_routine_folders(user_id,provider_slug,external_id,created_at,updated_at) SELECT id,'hevy','folder',now(),now() FROM leaving;
INSERT INTO public.fitness_routines(id,user_id,name,created_at,updated_at) SELECT pg_temp.ref(n,17),id,'Routine of '||id,now(),now() FROM leaving;
INSERT INTO public.fitness_live_workouts(user_id,title,started_at,activity_id,updated_at) SELECT id,'Now',now(),pg_temp.ref(n,18),now() FROM leaving;

INSERT INTO public.nutrition_foods(user_id,source,name,calories_kcal,protein_g,carbs_g,fat_g,fiber_g,created_at,updated_at)
SELECT id,'custom','Food of '||id,1,1,1,1,1,now(),now() FROM leaving;
INSERT INTO public.nutrition_days(user_id,local_date,created_at,updated_at) SELECT id,'2026-03-01',now(),now() FROM leaving;
INSERT INTO public.nutrition_profiles(user_id,sex,birth_year,height_cm,activity_level,created_at,updated_at)
SELECT id,'female',1990,170,'light',now(),now() FROM leaving;
INSERT INTO public.nutrition_goals(id,user_id,goal_type,started_on,created_at,updated_at) SELECT pg_temp.ref(n,19),id,'maintain','2026-03-01',now(),now() FROM leaving;
INSERT INTO public.nutrition_programs(id,user_id,goal_id,mode,protein_level,macro_split,target_calories_kcal,target_protein_g,target_carbs_g,target_fat_g,target_fiber_g,effective_from,created_at,updated_at)
SELECT pg_temp.ref(n,20),id,pg_temp.ref(n,19),'manual','moderate','balanced',2000,100,200,80,20,'2026-03-01',now(),now() FROM leaving;
INSERT INTO public.nutrition_check_ins(user_id,program_id,scheduled_for,adherence_logged_days,adherence_weigh_in_days,previous_expenditure_kcal,new_expenditure_kcal,previous_targets,proposed_targets,created_at,updated_at)
SELECT id,pg_temp.ref(n,20),'2026-03-08',5,2,2000,2000,'{}','{}',now(),now() FROM leaving;
INSERT INTO public.nutrition_meal_photos(user_id,file_id,width,height,created_at)
SELECT f.user_id,f.id,1,1,now() FROM public.storage_files f JOIN leaving l ON l.id=f.user_id;
INSERT INTO public.nutrition_meal_photo_uploads(user_id,file_id,entry_ids,expires_at,created_at,updated_at)
SELECT f.user_id,f.id,'{}',now(),now(),now() FROM public.storage_files f JOIN leaving l ON l.id=f.user_id;
INSERT INTO public.nutrition_user_food_pictures(user_id,food_key,search_name) SELECT id,'food','Food of '||id FROM leaving;
INSERT INTO public.recipes(user_id,name,servings,visibility,created_at,updated_at) SELECT id,'Recipe of '||id,2,'private',now(),now() FROM leaving;

INSERT INTO public.screen_titles(id,kind,tmdb_id,title,fetched_at,created_at,updated_at) VALUES
 ('b0000000-0000-4000-8000-000000000003','movie',990001,'A film',now(),now(),now()),
 ('b0000000-0000-4000-8000-000000000004','tv',990002,'A show',now(),now(),now());
INSERT INTO public.screen_seasons(id,title_id,season_number,fetched_at)
 VALUES('b0000000-0000-4000-8000-000000000005','b0000000-0000-4000-8000-000000000004',1,now());
INSERT INTO public.screen_episodes(id,title_id,season_id,season_number,episode_number,fetched_at)
 VALUES('b0000000-0000-4000-8000-000000000006','b0000000-0000-4000-8000-000000000004','b0000000-0000-4000-8000-000000000005',1,1,now());
INSERT INTO public.watch_entries(id,user_id,title_id,kind,status,visibility,created_at,updated_at)
SELECT pg_temp.ref(n,21),id,'b0000000-0000-4000-8000-000000000004','tv','watching','private',now(),now() FROM leaving;
INSERT INTO public.watch_episode_plays(user_id,entry_id,episode_id,created_at,updated_at)
SELECT id,pg_temp.ref(n,21),'b0000000-0000-4000-8000-000000000006',now(),now() FROM leaving;
INSERT INTO public.watch_logs(user_id,entry_id,review,logged_at,created_at,updated_at) SELECT id,pg_temp.ref(n,21),'Review of '||id,now(),now(),now() FROM leaving;
INSERT INTO public.watch_season_ratings(user_id,entry_id,season_number,rating,created_at,updated_at) SELECT id,pg_temp.ref(n,21),1,8,now(),now() FROM leaving;
INSERT INTO public.watching_imports(user_id,status,counts,created_at,updated_at) SELECT id,'done','{}',now(),now() FROM leaving;
INSERT INTO public.reading_imports(user_id,status,progress,created_at,updated_at) SELECT id,'done','{}',now(),now() FROM leaving;
INSERT INTO public.reading_links(user_id,kind,local_id,remote_id,local_version,synced_at,created_at)
SELECT id,'entry',('e'||n||'000000-0000-4000-8000-000000000001')::uuid,'1',1,now(),now() FROM leaving;
INSERT INTO public.kamille_import_dispatch(actor,job,ref,available_at) SELECT id,'goodreads-match',pg_temp.ref(n,22),'infinity' FROM leaving;

INSERT INTO public.task_sections(user_id,project_id,name,created_at,updated_at)
SELECT id,('d'||n||'000000-0000-4000-8000-000000000001')::uuid,'Section of '||id,now(),now() FROM leaving;
INSERT INTO public.task_labels(user_id,name,created_at,updated_at) SELECT id,'Label of '||id,now(),now() FROM leaving;
INSERT INTO public.task_filters(user_id,name,query,created_at,updated_at) SELECT id,'Filter of '||id,'today',now(),now() FROM leaving;
INSERT INTO public.task_view_options(user_id,view_key,created_at,updated_at) SELECT id,'today',now(),now() FROM leaving;
INSERT INTO public.task_changes(user_id) SELECT id FROM leaving ON CONFLICT DO NOTHING;
INSERT INTO public.task_completions(user_id,task_id,content,completed_at,closed,created_at)
SELECT t.user_id,t.id,t.content,now(),true,now() FROM public.tasks t JOIN leaving l ON l.id=t.user_id;
INSERT INTO public.todoist_links(user_id,kind,local_id,remote_id,local_version,synced_at,created_at)
SELECT t.user_id,'task',t.id,'1',1,now(),now() FROM public.tasks t JOIN leaving l ON l.id=t.user_id;
INSERT INTO public.todoist_comments(user_id,remote_id,remote_task_id,content,posted_at,synced_at) SELECT id,'1','1','A Todoist comment',now(),now() FROM leaving;
INSERT INTO public.todoist_karma_days(user_id,day,karma,updated_at) SELECT id,'2026-03-02',1,now() FROM leaving;
INSERT INTO public.todoist_productivity(user_id,stats,fetched_at) SELECT id,'{}',now() FROM leaving;
INSERT INTO public.github_repositories(user_id,repo_id,name_with_owner,created_at,updated_at) SELECT id,'1',id||'/repository',now(),now() FROM leaving;
INSERT INTO public.github_activity(user_id,kind,external_id,repo_id,day,occurred_at,created_at,updated_at)
SELECT id,'commit','1','1','2026-03-02','2026-03-02 08:00',now(),now() FROM leaving;
INSERT INTO public.github_pull_requests(user_id,pr_id,repo_id,number,state,opened_at,remote_updated_at,created_at,updated_at)
SELECT id,'1','1',1,'open',now(),now(),now(),now() FROM leaving;

-- What connectors sent, and work that waits. The server under test does none of it.
INSERT INTO public.muse_activity_requests(user_id,client_request_id,request_hash,activity_id,created_at) SELECT id,'1','unused',pg_temp.ref(n,1),now() FROM leaving;
INSERT INTO public.fitness_progress_entries(id,user_id,recorded_at,created_at,updated_at) SELECT pg_temp.ref(n,23),id,'2026-03-01',now(),now() FROM leaving;
INSERT INTO public.muse_measurement_requests(user_id,client_request_id,request_hash,entry_id,created_at) SELECT id,'1','unused',pg_temp.ref(n,23),now() FROM leaving;
INSERT INTO public.muse_nutrition_requests(user_id,client_request_id,request_hash,kind,created_at) SELECT id,'1','unused','log_food',now() FROM leaving;
INSERT INTO public.muse_watch_requests(user_id,client_request_id,tool,request_hash,result,created_at) SELECT id,'1','log_watch','unused','{}',now() FROM leaving;
INSERT INTO public.kamille_api_effects(user_id,action,generation,available_at) SELECT id,'todoist-push',gen_random_uuid(),'infinity' FROM leaving;
INSERT INTO public.kamille_api_fitness_effects(id,user_id,action,status,expires_at) SELECT gen_random_uuid(),id,'link','done',now() FROM leaving;
INSERT INTO public.kamille_api_mail_jobs(id,user_id,cadence,claimed,outcome) SELECT gen_random_uuid(),id,'daily',true,'{}' FROM leaving;
INSERT INTO public.kamille_api_media_jobs(id,user_id,action,payload,available_at,answer) SELECT gen_random_uuid(),id,'refresh-images','{}','infinity','{}' FROM leaving;
INSERT INTO public.kamille_api_notice_pages(id,user_id,page_size) SELECT gen_random_uuid(),id,1 FROM leaving;
INSERT INTO public.kamille_api_provider_jobs(id,user_id,provider,operation,claimed,outcome) SELECT gen_random_uuid(),id,'hevy','link',true,'{}' FROM leaving;
INSERT INTO public.kamille_api_task_jobs(id,user_id,action,data,answer) SELECT gen_random_uuid(),id,'unused','{}','{}' FROM leaving;

-- Tables with an account in them where this one has no row.
CREATE SCHEMA sharing_test;
CREATE FUNCTION sharing_test.tables_without(account text) RETURNS SETOF text LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$
DECLARE place record; found boolean;
BEGIN
 FOR place IN SELECT c.conrelid::regclass AS name,string_agg(format('%I=$1',a.attname),' OR ') AS mine
   FROM pg_constraint c JOIN pg_attribute a ON a.attrelid=c.conrelid AND a.attnum=c.conkey[1]
   WHERE c.contype='f' AND c.confrelid='public."user"'::regclass GROUP BY c.conrelid ORDER BY c.conrelid::regclass::text LOOP
   EXECUTE format('SELECT EXISTS(SELECT FROM %s WHERE %s)',place.name,place.mine) INTO found USING account;
   IF NOT found THEN RETURN NEXT place.name::text; END IF;
 END LOOP;
END $$;
REVOKE ALL ON FUNCTION sharing_test.tables_without(text) FROM PUBLIC;
GRANT USAGE ON SCHEMA sharing_test TO kamille_parity_auth;
GRANT EXECUTE ON FUNCTION sharing_test.tables_without(text) TO kamille_parity_auth;
-- Lets nobody read a table until the transaction ends.
CREATE FUNCTION sharing_test.hold(place text) RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$
BEGIN
 EXECUTE format('LOCK TABLE public.%I IN ACCESS EXCLUSIVE MODE',place);
END $$;
REVOKE ALL ON FUNCTION sharing_test.hold(text) FROM PUBLIC;
-- Makes the deletions without an outcome older.
CREATE FUNCTION sharing_test.age_deletions(by interval) RETURNS bigint LANGUAGE sql SECURITY DEFINER SET search_path=pg_catalog AS $$
 WITH aged AS (UPDATE kamille_auth.erasures SET created_at=created_at-by WHERE outcome IS NULL RETURNING 1)
 SELECT count(*) FROM aged
$$;
REVOKE ALL ON FUNCTION sharing_test.age_deletions(interval) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION sharing_test.age_deletions(interval) TO kamille_parity_auth;
GRANT EXECUTE ON FUNCTION sharing_test.hold(text) TO kamille_parity_auth;
-- Keeps changes of a table waiting in the same way. Reading it still works.
CREATE FUNCTION sharing_test.hold_changes(place text) RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$
BEGIN
 EXECUTE format('LOCK TABLE public.%I IN SHARE MODE',place);
END $$;
REVOKE ALL ON FUNCTION sharing_test.hold_changes(text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION sharing_test.hold_changes(text) TO kamille_parity_auth;
-- Everything an account has in the tables of `busy_people.rs`, `busy_media.rs` and
-- `busy_week.rs`, to compare. What others did to it is in there too: its notifications, and what the
-- worker would make notifications of. It stays, because the worker of these tests has a
-- database of its own (api/parity/ci.sh).
CREATE FUNCTION sharing_test.owned(person text) RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$
DECLARE
 place record;
 part jsonb;
 result jsonb:='{}';
BEGIN
 FOR place IN SELECT * FROM (VALUES
  ('activities','user_id'),('activity_comments','user_id'),('activity_likes','user_id'),
  ('api_idempotency_keys','user_id'),('bowel_movements','user_id'),('follow_requests','follower_id'),('follows','follower_id'),
  ('kamille_api_media_jobs','user_id'),('kamille_api_social_effects','recipient_id'),
  ('notifications','user_id'),('push_devices','user_id'),('reading_entries','user_id'),
  ('reading_imports','user_id'),('reading_sessions','user_id'),('storage_files','user_id'),('user','id'),
  ('user_blocks','blocker_id'),('user_preferences','user_id'),('user_reports','reporter_id'),
  ('user_social_settings','user_id'),('watch_entries','user_id'),('watch_logs','user_id'),
  ('watching_imports','user_id'),('weather_locations','user_id')) t(name,owner) LOOP
  EXECUTE format('SELECT coalesce(jsonb_agg(to_jsonb(t) ORDER BY to_jsonb(t)),''[]'') FROM public.%I t WHERE %I=$1',place.name,place.owner)
    INTO part USING person;
  result:=result||jsonb_build_object(place.name,part);
 END LOOP;
 RETURN result;
END $$;
REVOKE ALL ON FUNCTION sharing_test.owned(text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION sharing_test.owned(text) TO kamille_parity_auth;
-- Friends without a request, because those to one person have a limit.
CREATE FUNCTION sharing_test.befriend(a text,b text) RETURNS void LANGUAGE sql SECURITY DEFINER SET search_path=pg_catalog AS $$
 INSERT INTO public.follows(follower_id,followed_id,created_at,updated_at) VALUES (a,b,now(),now()),(b,a,now(),now())
$$;
REVOKE ALL ON FUNCTION sharing_test.befriend(text,text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION sharing_test.befriend(text,text) TO kamille_parity_auth;
-- An import of films that waits to be started, without any film.
CREATE FUNCTION sharing_test.film_import(person text) RETURNS uuid LANGUAGE sql SECURITY DEFINER SET search_path=pg_catalog AS $$
 INSERT INTO public.watching_imports(user_id,status,counts,file_name,created_at,updated_at)
  VALUES(person,'preview','{}','films.zip',now(),now()) RETURNING id
$$;
REVOKE ALL ON FUNCTION sharing_test.film_import(text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION sharing_test.film_import(text) TO kamille_parity_auth;
-- A routine from another service with more exercises than a workout can have.
CREATE FUNCTION sharing_test.long_routine(person text) RETURNS uuid LANGUAGE sql SECURITY DEFINER SET search_path=pg_catalog AS $$
 WITH long AS (INSERT INTO public.fitness_routines(id,user_id,provider_slug,external_id,name,created_at,updated_at)
  VALUES(gen_random_uuid(),person,'hevy','long','Long',now(),now()) RETURNING id),
 items AS (INSERT INTO public.fitness_routine_items(routine_id,day_index,order_index,exercise_name,created_at,updated_at)
  SELECT id,0,n,'Exercise '||n,now(),now() FROM long,generate_series(0,40) n)
 SELECT id FROM long
$$;
REVOKE ALL ON FUNCTION sharing_test.long_routine(text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION sharing_test.long_routine(text) TO kamille_parity_auth;
-- Makes an upload, and a check of it that began, older.
CREATE FUNCTION sharing_test.age_upload(file uuid,by interval) RETURNS void LANGUAGE sql SECURITY DEFINER SET search_path=pg_catalog AS $$
 UPDATE public.storage_files SET created_at=created_at-by,updated_at=updated_at-by WHERE id=file
$$;
REVOKE ALL ON FUNCTION sharing_test.age_upload(uuid,interval) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION sharing_test.age_upload(uuid,interval) TO kamille_parity_auth;
-- A list with a section, and one task of someone else, for the order of tasks.
INSERT INTO public.task_projects(id,user_id,name,created_at,updated_at) VALUES
 ('d1000000-0000-4000-8000-000000000002','sharing-owner','List',now(),now()),
 ('d3000000-0000-4000-8000-000000000002','sharing-other','Other list',now(),now());
INSERT INTO public.task_sections(id,user_id,project_id,name,created_at,updated_at) VALUES
 ('d1000000-0000-4000-8000-000000000003','sharing-owner','d1000000-0000-4000-8000-000000000002','Section',now(),now());
INSERT INTO public.tasks(id,user_id,project_id,content,created_at,updated_at) VALUES
 ('d3000000-0000-4000-8000-000000000004','sharing-other','d3000000-0000-4000-8000-000000000002','Theirs',now(),now());
-- One account sees every connector tool, the others not the hidden ones.
INSERT INTO public.account_feature_flags(user_id,flag,enabled_at) VALUES ('sharing-other','bowel_movement_tracking',now());
