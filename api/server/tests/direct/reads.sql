-- One account that has a little of everything, for the sweep over all GET
-- routes in reads.rs, and a friend. No other test uses or changes them. The one from
-- unusual.sql is a stranger to both.
SET timezone='UTC';
INSERT INTO public."user"(id,name,email,email_verified,first_name,last_name,username,created_at,updated_at) VALUES
 ('reads','Robin Reader','reads@example.test',true,'Robin','Reader','reads',now(),now()),
 ('reads-friend','Frankie Friend','reads-friend@example.test',true,'Frankie','Friend','reads_friend',now(),now());
INSERT INTO public.account(id,user_id,account_id,provider_id,password,created_at,updated_at)
 SELECT id,id,id,'credential',:'hash',now(),now() FROM unnest(ARRAY['reads','reads-friend']) id;
INSERT INTO public.user_preferences(user_id,preferences,created_at,updated_at)
 VALUES('reads','{"timezone":"Europe/Oslo"}',now(),now());
INSERT INTO public.user_social_settings(user_id,profile_visibility,created_at,updated_at)
 VALUES('reads','friends',now(),now()),('reads-friend','friends',now(),now());
INSERT INTO public.follows(follower_id,followed_id,created_at,updated_at)
 VALUES('reads','reads-friend',now(),now()),('reads-friend','reads',now(),now());

-- Files. None of them exists in a bucket, their links are only signed.
INSERT INTO public.storage_files(id,user_id,bucket,region,key,folder,filename,content_type,size_bytes,is_public,source,status,s3_uri,http_url,created_at,updated_at)
SELECT ('c5010000-0000-4000-8000-00000000000'||i)::uuid,'reads','images','auto','reads/'||i||'.jpg','reads',i||'.jpg','image/jpeg',1000,false,
 'user_upload','verified','s3://images/reads/'||i||'.jpg','https://unused.example/reads-'||i,now(),now() FROM generate_series(1,2) i;

-- Tasks.
INSERT INTO public.task_projects(id,user_id,name,is_inbox,created_at,updated_at) VALUES
 ('c5020000-0000-4000-8000-000000000001','reads','Inbox',true,now(),now()),
 ('c5020000-0000-4000-8000-000000000002','reads','Garden',false,now(),now());
INSERT INTO public.task_sections(id,user_id,project_id,name,created_at,updated_at)
 VALUES('c5020000-0000-4000-8000-000000000003','reads','c5020000-0000-4000-8000-000000000002','Beds',now(),now());
INSERT INTO public.task_labels(id,user_id,name,created_at,updated_at)
 VALUES('c5020000-0000-4000-8000-000000000004','reads','outside',now(),now());
INSERT INTO public.task_filters(id,user_id,name,query,created_at,updated_at)
 VALUES('c5020000-0000-4000-8000-000000000005','reads','Outside','@outside',now(),now());
INSERT INTO public.tasks(id,user_id,project_id,section_id,content,labels,due_date,created_at,updated_at) VALUES
 ('c5020000-0000-4000-8000-000000000006','reads','c5020000-0000-4000-8000-000000000002','c5020000-0000-4000-8000-000000000003','Plant beans','{outside}',current_date,now(),now()),
 ('c5020000-0000-4000-8000-000000000007','reads','c5020000-0000-4000-8000-000000000001',NULL,'Sort seeds','{}',NULL,now(),now());
INSERT INTO public.tasks(id,user_id,project_id,content,checked,completed_at,created_at,updated_at)
 VALUES('c5020000-0000-4000-8000-000000000008','reads','c5020000-0000-4000-8000-000000000001','Buy a spade',true,now(),now(),now());
INSERT INTO public.task_completions(user_id,task_id,content,completed_at,closed,created_at)
 VALUES('reads','c5020000-0000-4000-8000-000000000008','Buy a spade',now(),true,now());
INSERT INTO public.task_view_options(user_id,view_key,sorted_by,created_at,updated_at) VALUES('reads','today','priority',now(),now());

-- Books, films and shows.
INSERT INTO public.books(id,hardcover_book_id,title,authors,page_count,cover_file_id,details_fetched_at,created_at,updated_at)
 VALUES('c5030000-0000-4000-8000-000000000001',1934531121,'The Test Garden','{"Ada Example"}',120,'c5010000-0000-4000-8000-000000000001',now(),now(),now());
INSERT INTO public.reading_entries(id,user_id,book_id,status,rating,added_at,created_at,updated_at)
 VALUES('c5030000-0000-4000-8000-000000000002','reads','c5030000-0000-4000-8000-000000000001','read',4,now(),now(),now());
INSERT INTO public.reading_sessions(user_id,entry_id,started_on,finished_on,created_at,updated_at)
 VALUES('reads','c5030000-0000-4000-8000-000000000002',current_date-9,current_date-2,now(),now());
INSERT INTO public.reading_imports(id,user_id,status,source,rows,progress,created_at,updated_at)
 VALUES('c5030000-0000-4000-8000-000000000003','reads','preview','goodreads',
  '[{"rowNumber":1,"title":"The Test Garden","kind":"already","status":"read","hardcoverBookId":1934531121}]',
  '{"total":1,"done":1}',now(),now());
INSERT INTO public.screen_titles(id,kind,tmdb_id,title,release_date,year,runtime_minutes,fetched_at,detail_fetched_at,movie_credits_at,created_at,updated_at) VALUES
 ('c5030000-0000-4000-8000-000000000004','movie',1934531122,'A Test Film','2020-02-02',2020,90,now(),now(),now(),now(),now()),
 ('c5030000-0000-4000-8000-000000000005','tv',1934531123,'A Test Show','2021-02-02',2021,30,now(),now(),NULL,now(),now());
INSERT INTO public.screen_people(tmdb_id,name,fetched_at,filmography_at) VALUES(1934531124,'Pat Player',now(),now());
INSERT INTO public.screen_movie_credits(title_id,person_id,source,role,character,position,fetched_at)
 VALUES('c5030000-0000-4000-8000-000000000004',1934531124,'movie','actor','Someone',0,now());
INSERT INTO public.screen_seasons(id,title_id,season_number,name,episode_count,fetched_at,episodes_fetched_at)
 VALUES('c5030000-0000-4000-8000-000000000006','c5030000-0000-4000-8000-000000000005',1,'Season 1',1,now(),now());
INSERT INTO public.screen_episodes(id,title_id,season_id,season_number,episode_number,name,air_date,fetched_at)
 VALUES('c5030000-0000-4000-8000-000000000007','c5030000-0000-4000-8000-000000000005','c5030000-0000-4000-8000-000000000006',1,1,'First','2021-02-02',now());
INSERT INTO public.watch_entries(id,user_id,title_id,kind,status,rating,created_at,updated_at) VALUES
 ('c5030000-0000-4000-8000-000000000008','reads','c5030000-0000-4000-8000-000000000004','movie','watched',8,now(),now()),
 ('c5030000-0000-4000-8000-000000000009','reads','c5030000-0000-4000-8000-000000000005','tv','watching',NULL,now(),now());
INSERT INTO public.watch_logs(id,user_id,entry_id,watched_on,logged_at,rating,created_at,updated_at)
 VALUES('c5030000-0000-4000-8000-000000000010','reads','c5030000-0000-4000-8000-000000000008',current_date-1,now(),8,now(),now());
INSERT INTO public.watching_imports(id,user_id,status,counts,file_name,created_at,updated_at)
 VALUES('c5030000-0000-4000-8000-000000000011','reads','preview','{}','films.zip',now(),now());
INSERT INTO public.watching_import_films(import_id,key,position,payload,decision,title_id,match_state)
 VALUES('c5030000-0000-4000-8000-000000000011','a',0,'{"name":"A Test Film","year":2020}','matched','c5030000-0000-4000-8000-000000000004','done');

-- Training, health and body measurements.
INSERT INTO public.exercises(id,user_id,source,external_id,name,tracking_type,created_at,updated_at)
 VALUES('c5040000-0000-4000-8000-000000000001','reads','custom','reads-press','Test Press','weight_reps',now(),now());
INSERT INTO public.activities(id,user_id,source,sport,title,visibility,status,start_time,end_time,duration_sec,created_at,updated_at) VALUES
 ('c5040000-0000-4000-8000-000000000002','reads','manual','strength','Morning lifts','followers','active',now()-interval '1 day',now()-interval '23 hours',3600,now(),now()),
 ('c5040000-0000-4000-8000-000000000003','reads','manual','strength','Lifting now','private','active',now(),NULL,NULL,now(),now());
INSERT INTO public.activity_sets(activity_id,order_index,exercise_name,exercise_id,reps,weight_kg)
 VALUES('c5040000-0000-4000-8000-000000000002',0,'Test Press','c5040000-0000-4000-8000-000000000001',5,60);
INSERT INTO public.activity_comments(activity_id,user_id,body,created_at,updated_at)
 VALUES('c5040000-0000-4000-8000-000000000002','reads-friend','Well done',now(),now());
INSERT INTO public.fitness_routines(id,user_id,name,created_at,updated_at)
 VALUES('c5040000-0000-4000-8000-000000000004','reads','Push day',now(),now());
INSERT INTO public.fitness_routine_items(id,routine_id,day_index,order_index,exercise_name,exercise_id,created_at,updated_at)
 VALUES('c5040000-0000-4000-8000-000000000005','c5040000-0000-4000-8000-000000000004',0,0,'Test Press','c5040000-0000-4000-8000-000000000001',now(),now());
INSERT INTO public.fitness_progress_entries(id,user_id,recorded_at,created_at,updated_at)
 VALUES('c5040000-0000-4000-8000-000000000006','reads',now()-interval '2 days',now(),now());
INSERT INTO public.fitness_progress_measurements(entry_id,name,kind,value,unit,created_at)
 VALUES('c5040000-0000-4000-8000-000000000006','Weight','weight',70,'kg',now());
INSERT INTO public.integration_providers(slug,display_name,category,auth_type,created_at,updated_at) VALUES
 ('whoop','WHOOP','fitness','oauth',now(),now()),('strava','Strava','fitness','oauth',now(),now()),
 ('github','GitHub','developer','oauth',now(),now()) ON CONFLICT(slug) DO NOTHING;
INSERT INTO public.integration_accounts(id,user_id,provider_slug,status,created_at,updated_at) VALUES
 ('c5040000-0000-4000-8000-000000000007','reads','whoop','connected',now(),now()),
 ('c5040000-0000-4000-8000-000000000008','reads','github','connected',now(),now());
INSERT INTO public.integration_sync_runs(account_id,started_at,finished_at,status,change_count,trigger,created_at,updated_at)
 VALUES('c5040000-0000-4000-8000-000000000007',now(),now(),'ok',1,'manual',now(),now());
INSERT INTO public.whoop_cycles(user_id,external_id,start_time,timezone_offset,local_date,strain_state,strain,recovery_state,recovery_score,created_at,updated_at)
 VALUES('reads','reads-1','2026-05-09 22:00','+02:00','2026-05-10','SCORED',9.5,'SCORED',71,now(),now());

-- Food.
INSERT INTO public.nutrition_foods(id,user_id,source,barcode,name,calories_kcal,protein_g,carbs_g,fat_g,fiber_g,created_at,updated_at)
 VALUES('c5050000-0000-4000-8000-000000000001','reads','custom','4006381333931','Test oats',370,13,59,7,10,now(),now());
INSERT INTO public.nutrition_log_entries(id,user_id,local_date,logged_hour,entry_kind,food_id,food_name,gram_weight,calories_kcal,protein_g,carbs_g,fat_g,fiber_g,created_at,updated_at)
 VALUES('c5050000-0000-4000-8000-000000000002','reads','2026-05-10',8,'food','c5050000-0000-4000-8000-000000000001','Test oats',100,370,13,59,7,10,now(),now());
INSERT INTO public.nutrition_water_logs(user_id,local_date,logged_hour,volume_ml,created_at,updated_at) VALUES('reads','2026-05-10',9,250,now(),now());
INSERT INTO public.recipes(id,user_id,name,servings,visibility,photo_file_id,photo_width,photo_height,created_at,updated_at)
 VALUES('c5050000-0000-4000-8000-000000000003','reads','Overnight oats',2,'private','c5010000-0000-4000-8000-000000000002',10,10,now(),now());
INSERT INTO public.recipe_ingredients(recipe_id,position,text,name,grams,matched,created_at)
 VALUES('c5050000-0000-4000-8000-000000000003',0,'100 g oats','oats',100,false,now());

-- A post by the friend, a notice about it, and an AI app.
INSERT INTO public.activities(id,user_id,source,sport,title,visibility,status,start_time,created_at,updated_at)
 VALUES('c5060000-0000-4000-8000-000000000001','reads-friend','manual','run','Evening run','followers','active',now()-interval '3 hours',now(),now());
INSERT INTO public.notifications(user_id,kind,actor_id,data,created_at)
 VALUES('reads','follows','reads-friend','{}',now());
INSERT INTO public.weather_locations(user_id,effective_from,name,latitude_tenths,longitude_tenths,created_at,updated_at)
 VALUES('reads','2025-01-01','Oslo',599,107,now(),now());
-- Stored for good, so that nobody asks the weather service.
INSERT INTO public.weather_days(latitude_tenths,longitude_tenths,date,temperature_max_c,temperature_min_c,precipitation_mm,weather_code,final,fetched_at)
 VALUES(599,107,'2025-01-01',3,-2,0,1,true,now());

-- A workout that is still going on, with the document of its editor.
INSERT INTO public.fitness_live_workouts(id,user_id,title,started_at,activity_id,document,updated_at)
 VALUES('c5040000-0000-4000-8000-000000000009','reads','Lifting now',now(),'c5040000-0000-4000-8000-000000000003','{"exercises":[]}',now());

-- A calendar, which only accounts with this flag can use.
INSERT INTO public.account_feature_flags(user_id,flag,enabled_at) VALUES('reads','google_calendar',now());
INSERT INTO public.integration_accounts(id,user_id,provider_slug,status,created_at,updated_at)
 VALUES('c5060000-0000-4000-8000-000000000002','reads','google-calendar','connected',now(),now());
INSERT INTO public.calendar_sources(user_id,account_id,google_calendar_id,name,selected,access_role,created_at,updated_at)
 VALUES('reads','c5060000-0000-4000-8000-000000000002','reads-calendar','Home',true,'owner',now(),now());

-- Music. The names are those of music.sql, which only the server can read.
INSERT INTO public.integration_accounts(id,user_id,provider_slug,status,scopes,created_at,updated_at)
 VALUES('c5060000-0000-4000-8000-000000000003','reads','spotify','connected','{user-library-read}',now(),now());
INSERT INTO public.spotify_items(account_id,first_read_at,expires_at,kind,item_id,details_enc,details_iv)
 SELECT 'c5060000-0000-4000-8000-000000000003',i.first_read_at,i.expires_at,i.kind,CASE i.item_id WHEN 'List1' THEN 'ReadsList' ELSE i.item_id END,i.details_enc,i.details_iv
 FROM public.spotify_items i JOIN public.integration_accounts a ON a.id=i.account_id
 WHERE a.user_id='auth-parity' AND i.item_id<>'List2';
INSERT INTO public.spotify_list_entries(account_id,first_read_at,expires_at,list,range,item_id,position) VALUES
 ('c5060000-0000-4000-8000-000000000003',now(),now()+interval '6 days','track','short_term','Song1',0),
 ('c5060000-0000-4000-8000-000000000003',now(),now()+interval '6 days','playlist','all','ReadsList',0);
INSERT INTO public.spotify_plays(account_id,first_read_at,expires_at,played_at,track_id)
 VALUES('c5060000-0000-4000-8000-000000000003',now(),now()+interval '6 days',now()-interval '1 hour','Song1');
INSERT INTO public.spotify_playlist_reads(account_id,first_read_at,expires_at,playlist_id,snapshot_id,item_count)
 VALUES('c5060000-0000-4000-8000-000000000003',now(),now()+interval '6 days','ReadsList','snapshot',1);
INSERT INTO public.spotify_playlist_tracks(account_id,first_read_at,expires_at,playlist_id,staged,position,kind,item_id)
 VALUES('c5060000-0000-4000-8000-000000000003',now(),now()+interval '6 days','ReadsList',false,0,'track','Song1');

-- An old import of books is looked at again, whoever it belongs to. This makes them as new as
-- they are at the start, however long the tests have been running.
CREATE SCHEMA reads_test;
CREATE FUNCTION reads_test.imports_from_now() RETURNS bigint LANGUAGE sql SECURITY DEFINER SET search_path=pg_catalog AS $$
 WITH new AS (UPDATE public.reading_imports SET updated_at=now() AT TIME ZONE 'UTC'
  WHERE status IN ('preview','running') RETURNING 1) SELECT count(*) FROM new
$$;
REVOKE ALL ON FUNCTION reads_test.imports_from_now() FROM PUBLIC;
GRANT USAGE ON SCHEMA reads_test TO kamille_parity_auth;
GRANT EXECUTE ON FUNCTION reads_test.imports_from_now() TO kamille_parity_auth;
