-- Only in a fresh, isolated database with all migrations applied.
SET TIME ZONE 'UTC';
BEGIN;
INSERT INTO public."user"(id,name,email,created_at,updated_at) VALUES ('probe','Probe','probe@example.invalid',now(),now());
INSERT INTO public.integration_providers(slug,display_name,category,auth_type,created_at,updated_at) VALUES ('spotify','Fixture','music','oauth',now(),now()) ON CONFLICT (slug) DO NOTHING;
INSERT INTO public.integration_accounts(id,user_id,provider_slug,created_at,updated_at) VALUES ('00000000-0000-4000-8000-000000000001','probe','spotify',now(),now());
INSERT INTO public.integration_sync_state(account_id,created_at,updated_at,last_full_sync_at) SELECT id,now(),now(),now() FROM public.integration_accounts;
INSERT INTO public.integration_sync_runs(account_id,started_at,status,created_at,updated_at)
 SELECT id,now()-n*interval '1 day', CASE WHEN n=42 THEN 'running' ELSE 'success' END,now(),now()
 FROM public.integration_accounts CROSS JOIN generate_series(40,42) n;
INSERT INTO public.spotify_playlist_updates(id,account_id,first_read_at,expires_at,playlist_id,day)
 SELECT gen_random_uuid(),id, now()-interval '2 days',now()+n*interval '1 day','list'||n,'2026-12-24'
 FROM public.integration_accounts CROSS JOIN (values(-1),(1)) x(n);
INSERT INTO public.feed_update_likes(update_key,owner_id,user_id,created_at) SELECT 'spotify-playlist:'||id,'probe','probe',now() FROM public.spotify_playlist_updates;
INSERT INTO public.spotify_list_entries(account_id,first_read_at,expires_at,list,range,item_id)
 SELECT id,now()-interval '3 days',now()-interval '1 day','tracks','medium_term','expired' FROM public.integration_accounts;
INSERT INTO public.api_idempotency_keys(user_id,key,request_hash,status,created_at)
 SELECT 'probe',gen_random_uuid(),'hash',200,now()-interval '32 days' FROM generate_series(1,5001);
INSERT INTO public.api_idempotency_keys(user_id,key,request_hash,status,created_at) VALUES ('probe',gen_random_uuid(),'keep',200,now()-interval '30 days');
INSERT INTO public.task_sync_log(user_id,xid,kind,key,changed_at) SELECT 'probe',pg_current_xact_id(),'task','t'||n,now()-interval '1 day'*n FROM (values(99),(101)) x(n);
INSERT INTO public.oauth_clients(id,name,redirect_uris,token_endpoint_auth_method,created_at)
 SELECT 'test'||n,'Fixture','[]','none',now()-n*interval '1 day' FROM (values(1),(3)) x(n);
INSERT INTO public.verification(id,identifier,value,expires_at,created_at,updated_at)
 SELECT 'test'||n,'test','test',now()+n*interval '1 day',now(),now() FROM (values(-1),(1)) x(n);
INSERT INTO public.session(id,token,user_id,expires_at,created_at,updated_at)
 SELECT 'test'||n,'test'||n,'probe',now()-n*interval '1 day',now(),now() FROM (values(0),(2)) x(n);
INSERT INTO public.screen_titles(kind,tmdb_id,title,overview,fetched_at,created_at,updated_at)
 VALUES ('tv',72221,'Keep','Expired',now()-interval '181 days',now(),now());
INSERT INTO public.watch_entries(user_id,title_id,kind,status,created_at,updated_at)
 SELECT 'probe',id,kind,'watching',now(),now() FROM public.screen_titles WHERE tmdb_id=72221;
COMMIT;
INSERT INTO public.apple_health_connections(user_id,erase_after)
 VALUES ('probe',null),(null,now()+interval '1 day'),(null,null);
INSERT INTO public.apple_health_streams(connection_id,key,kind,type,source)
 SELECT id,gen_random_uuid(),'quantity','probe','{}' FROM public.apple_health_connections
 CROSS JOIN generate_series(1,201);
INSERT INTO public.apple_health_samples(uuid,start_at,connection_id,stream_id)
 SELECT gen_random_uuid(),now(),c.id,s.id FROM public.apple_health_connections c
 CROSS JOIN LATERAL (SELECT min(id) AS id FROM public.apple_health_streams WHERE connection_id=c.id) s
 CROSS JOIN generate_series(1,5001);
INSERT INTO public.storage_files(user_id,bucket,region,key,folder,filename,content_type,source,status,s3_uri,http_url,created_at,updated_at)
 SELECT 'probe','test','local',k,'users/probe/'||category||'/','test.jpg','image/jpeg','user_upload','pending',
  's3://test/'||k,'https://example.invalid/'||k,now()-age,now()-age
 FROM (VALUES ('expire','meal',interval '4 days'),('attached','general',interval '3 days'),
  ('new','general',interval '5 min'),('abandoned','recipe-upload',interval '3 hours'),('leftover','meal',interval '2 days')) AS x(k,category,age);
UPDATE public."user" SET image='https://example.invalid/attached' WHERE id='probe';
INSERT INTO public.nutrition_meal_photo_uploads(user_id,file_id,entry_ids,status,expires_at,created_at,updated_at)
 SELECT 'probe',id,'{}','pending',now()-interval '1 day',created_at,updated_at FROM public.storage_files WHERE key='expire';
-- The oldest day that is kept, also when the day changes before the clean-up runs.
INSERT INTO public.usage_counters(day,kind,key,count)
 VALUES(current_date-91,'limit','old',1),((now()+interval '15 minutes')::date-90,'limit','keep',1);
INSERT INTO public.notification_emails(recipient_id,actor_id,kind,dedupe_key,created_at)
 VALUES ('probe','probe','comments',NULL,now()-interval '3 days'),
 ('probe','probe','comments','keep',now()-interval '3 days');
INSERT INTO public.storage_file_variants(file_id,variant,bucket,region,key,content_type,s3_uri,http_url,created_at,updated_at)
 SELECT id,'small',bucket,region,key||'-small',content_type,s3_uri||'-small',http_url||'-small',created_at,updated_at
   FROM public.storage_files WHERE key='expire';
INSERT INTO public.kamille_api_operations(id,created_at,request)
 SELECT gen_random_uuid(),now()-interval '3 minutes','["test","test"]' FROM generate_series(1,501);
-- From tomorrow, so that it is not too old when the workers see it, however slow the
-- machine is. maintenance-check.sql tests the limit itself.
INSERT INTO public.kamille_api_operations(id,created_at,answer)
 VALUES('00000000-0000-4000-8000-000000000099',now()+interval '1 day','["fresh","test"]');
INSERT INTO public.session(id,token,user_id,expires_at,created_at,updated_at)
 VALUES('badge','badge','probe',now()+interval '1 hour',now(),now());
INSERT INTO public.push_devices(id,user_id,session_id,token,environment)
 VALUES ('00000000-0000-4000-8000-000000000098','probe','badge',repeat('b',64),'production');
INSERT INTO public.kamille_api_effects(user_id,action,generation)
 VALUES('probe','badge',gen_random_uuid()),('probe','todoist-push',gen_random_uuid());
INSERT INTO public.storage_files(user_id,bucket,region,key,folder,filename,content_type,source,status,s3_uri,http_url,created_at,updated_at,deleted_at)
 SELECT 'probe','test','local',k,'users/probe/profile/','test.jpg','image/jpeg','user_upload','verified',
  's3://test/'||k,'https://example.invalid/'||k,now(),now(),CASE WHEN k='gone' THEN now() END
 FROM unnest(ARRAY['old','corrupt','later','gone']) k;
INSERT INTO public.storage_file_variants(file_id,variant,bucket,region,key,content_type,s3_uri,http_url,created_at,updated_at)
 SELECT f.id,v, f.bucket,f.region,k,'image/webp','s3://test/'||k,'https://example.invalid/'||k,now(),now()-interval '1 hour'
 FROM (VALUES ('old','next','new.webp'),('old','medium','previous-medium'),('corrupt','next','drop.webp'),
              ('later','next','later.webp'),('gone','small','gone-small')) x(original,v,k)
 JOIN public.storage_files f ON f.key=x.original;
INSERT INTO public.storage_erasures(file_id,bucket,keys,reason,not_before,created_at,updated_at)
 SELECT coalesce(f.id,gen_random_uuid()),b,ARRAY[k],'upload_processed',now()-interval '1 hour',now(),now()
 FROM (VALUES ('gone','test'),('forgotten','test'),('retry','test'),('attached','test'),('mismatch','other')) x(k,b)
 LEFT JOIN public.storage_files f ON f.key=x.k AND x.k='gone';
INSERT INTO public.integration_providers(slug,display_name,category,auth_type,created_at,updated_at)
 VALUES ('todoist','Fixture todoist','productivity','oauth',now(),now()) ON CONFLICT (slug) DO NOTHING;
INSERT INTO public.integration_accounts(id,user_id,provider_slug,status,created_at,updated_at)
 VALUES ('00000000-0000-4000-8000-000000000091','probe','todoist','connected',now(),now());
INSERT INTO public.kamille_api_effects(user_id,action,generation)
 VALUES('probe','todoist-hook',gen_random_uuid()),('probe','todoist-open',gen_random_uuid());
INSERT INTO public.activities(id,user_id,source,sport,created_at,updated_at)
 VALUES('00000000-0000-4000-8000-000000000090','probe','manual','strength',now(),now());
INSERT INTO public.hevy_workout_exports(user_id,activity_id)
 VALUES ('probe','00000000-0000-4000-8000-000000000090');
INSERT INTO public.kamille_api_fitness_effects(id,user_id,action,activity_id,expires_at)
 VALUES(gen_random_uuid(),'probe','hevy','00000000-0000-4000-8000-000000000090',now()+interval '10 minutes'),
       (gen_random_uuid(),'probe','link',NULL,now()+interval '10 minutes');

-- Choose an offset whose local clock stays past 07:00 even over an hour boundary.
INSERT INTO public.user_preferences(user_id,preferences,created_at,updated_at)
 VALUES('probe',jsonb_build_object('timezone',CASE WHEN extract(hour FROM now()) BETWEEN 8 AND 20 THEN 'UTC' ELSE 'Etc/GMT-12' END),now(),now());
INSERT INTO public.nutrition_profiles(user_id,sex,birth_year,height_cm,activity_level,created_at,updated_at)
 VALUES ('probe','male',1990,180,'light',now(),now());
INSERT INTO public.nutrition_goals(id,user_id,goal_type,started_on,created_at,updated_at)
 VALUES ('00000000-0000-4000-8000-000000000081','probe','maintain',current_date,now(),now());
INSERT INTO public.nutrition_programs(id,user_id,goal_id,mode,protein_level,macro_split,target_calories_kcal,
 target_protein_g,target_carbs_g,target_fat_g,target_fiber_g,effective_from,created_at,updated_at)
 VALUES ('00000000-0000-4000-8000-000000000082','probe','00000000-0000-4000-8000-000000000081',
 'coached','moderate','balanced',2000,100,200,80,20,current_date,now(),now());
INSERT INTO public.nutrition_log_entries(user_id,local_date,logged_hour,entry_kind,food_name,
 calories_kcal,protein_g,carbs_g,fat_g,fiber_g,created_at,updated_at)
 VALUES ('probe',current_date,12,'quick_add','Test',200,10,25,5,1,now(),now());
INSERT INTO public.nutrition_check_ins(id,user_id,program_id,scheduled_for,status,adherence_logged_days,
 adherence_weigh_in_days,previous_expenditure_kcal,new_expenditure_kcal,previous_targets,proposed_targets,created_at,updated_at)
 VALUES('00000000-0000-0000-0000-00000000006f','probe','00000000-0000-4000-8000-000000000082',
 '2026-01-04','pending',5,2,2000,2000,'{}','{}',now(),now());

INSERT INTO public.integration_providers(slug,display_name,category,auth_type,created_at,updated_at)
 VALUES('github','GitHub','productivity','oauth',now(),now()),('hardcover','Hardcover','reading','oauth',now(),now()) ON CONFLICT (slug) DO NOTHING;
INSERT INTO public.integration_accounts(id,user_id,provider_slug,status,created_at,updated_at)
 VALUES('00000000-0000-4000-8000-000000000092','probe','github','connected',now(),now()),
       ('00000000-0000-4000-8000-000000000093','probe','hardcover','connected',now(),now());
INSERT INTO public.kamille_api_sync_jobs(account_id,generation,reason)
 VALUES('00000000-0000-4000-8000-000000000092',gen_random_uuid(),'setup'),
       ('00000000-0000-4000-8000-000000000093',gen_random_uuid(),'manual');
INSERT INTO public.kamille_api_media_jobs(id,user_id,action,payload)
 VALUES(gen_random_uuid(),'probe','hardcover-push','{}'),(gen_random_uuid(),'probe','hardcover-push','{}'),
       (gen_random_uuid(),'probe','refresh-images','{}');
INSERT INTO public.kamille_api_media_jobs(id,user_id,action,payload)
 VALUES (gen_random_uuid(),'probe','refresh-shows','{"titleIds":["not-an-id"]}');

-- Two pages, one permanently unavailable source and a deleted reading entry.
WITH books AS (
 INSERT INTO public.books(id,hardcover_book_id,title,cover_source_url,created_at,updated_at)
 SELECT ('10000000-0000-4000-8000-00000000000'||n)::uuid,n,'Cover fixture','https://example.invalid/cover-'||n,now(),now()
 FROM generate_series(1,6) n RETURNING id,hardcover_book_id
)
INSERT INTO public.reading_entries(user_id,book_id,status,added_at,created_at,updated_at,deleted_at)
 SELECT 'probe',id,'read',now(),now(),now(),CASE WHEN hardcover_book_id=6 THEN now() END FROM books;

-- A second user's private exercise occupies the UUIDv5 of probe's custom exercise.
INSERT INTO public."user"(id,name,email,created_at,updated_at)
 VALUES ('link-other','Other','exercise@example.invalid',now(),now());
INSERT INTO public.exercises(id,user_id,source,external_id,name,tracking_type,created_at,updated_at)
 VALUES('b106674c-11a1-5234-b070-3f51c2f58799','link-other','custom','other','Lunge Plus','weight_reps',now(),now()),
       ('00000000-0000-4000-8000-000000000177','probe','hevy','bench-id','Bench (Hevy)','weight_reps',now(),now());
UPDATE public.activities SET provider_data='{"raw":{"exercises":[{"title":"Bench","exercise_template_id":"bench-id"}]}}'
 WHERE id='00000000-0000-4000-8000-000000000090';
INSERT INTO public.activity_sets(activity_id,order_index,exercise_name)
 SELECT '00000000-0000-4000-8000-000000000090',i,CASE WHEN i=1 THEN 'Bench' ELSE '  Ｌunge  Plus' END FROM generate_series(1,401)i;
INSERT INTO public.integration_providers(slug,display_name,category,auth_type,created_at,updated_at)
 VALUES ('hevy','Hevy','fitness','oauth',now(),now()) ON CONFLICT (slug) DO NOTHING;
INSERT INTO public.integration_accounts(id,user_id,provider_slug,status,created_at,updated_at)
 VALUES('00000000-0000-4000-8000-000000000178','link-other','hevy','connected',now(),now());
INSERT INTO public.integration_sync_state(account_id,cursor,created_at,updated_at)
 VALUES('00000000-0000-4000-8000-000000000178','{"exerciseTemplatesSyncedAt":"yesterday","exerciseTemplatesFailed":true}',now(),now());
INSERT INTO public.fitness_routines(id,user_id,provider_slug,external_id,created_at,updated_at)
 VALUES ('00000000-0000-4000-8000-000000000179','probe','hevy','r1',now(),now()),
        ('00000000-0000-4000-8000-000000000180','link-other','hevy','r2',now(),now());
INSERT INTO public.fitness_routine_items(routine_id,day_index,order_index,exercise_name,exercise_template_id,created_at,updated_at)
 SELECT id,0,0,'Lunge Plus','bench-id',now(),now() FROM public.fitness_routines;
INSERT INTO public.kamille_api_fitness_effects(id,user_id,action,expires_at)
 VALUES(gen_random_uuid(),'link-other','link',now()+interval '10 minutes');

INSERT INTO public."user"(id,name,email,email_verified,created_at,updated_at)
 SELECT id,'Test',id||'@example.invalid',true,now(),now() FROM (VALUES ('social-probe'),('social-viewer')) AS t(id);
INSERT INTO public.follow_requests(follower_id,followed_id) VALUES ('social-probe','social-viewer');
INSERT INTO public.kamille_api_social_effects(actor_id,recipient_id,event)
 SELECT follower_id,followed_id,jsonb_build_object('kind','friend','effect',jsonb_build_object('requestId',id,'email',true))
 FROM public.follow_requests WHERE follower_id='social-probe';

INSERT INTO public.books(hardcover_book_id,title,cover_source_url,created_at,updated_at)
 VALUES(999,'Shared','https://assets.hardcover.app/fixture.jpg',now(),now());

-- An hourly poll should add the first account and leave the pending sync of the second.
INSERT INTO public."user"(id,name,email,created_at,updated_at)
 VALUES('hourly','Fixture','hourly@example.invalid',now(),now()),('limited','Fixture','limited@example.invalid',now(),now());
INSERT INTO public.integration_accounts(user_id,provider_slug,status,created_at,updated_at)
 VALUES('hourly','github','connected',now(),now()),('limited','github','connected',now(),now());

-- Run the actual BullMQ continuation for both import phases without network access.
INSERT INTO public."user"(id,name,email,created_at,updated_at)
SELECT who,'User',who||'@example.invalid',now(),now() FROM unnest(ARRAY['match-fixture','import-fixture']) who;
INSERT INTO public.screen_titles(kind,tmdb_id,title,year,fetched_at,created_at,updated_at)
 VALUES('movie',772225,'Offline movie',2000,now(),now(),now());
INSERT INTO public.watching_imports(id,user_id,status,counts,confirm_generation,created_at,updated_at) VALUES
 ('00000000-0000-4000-8000-000000000201','match-fixture','matching','{}',0,now(),now()),
 ('00000000-0000-4000-8000-000000000202','import-fixture','running','{}',1,now(),now());
INSERT INTO public.watching_import_films(import_id,key,position,payload,decision,match_state,title_id)
 SELECT i.id,'film-'||j,j,jsonb_build_object('name','Offline movie','year',2000,'watchedOnly',true,'liked',false,
  'logs',jsonb_build_array(jsonb_build_object('externalId','diary-'||j,'tags','[]'::jsonb))),
  CASE WHEN i.status='running' THEN 'matched' END,CASE WHEN i.status='running' THEN 'done' ELSE 'pending' END,
  CASE WHEN i.status='running' THEN t.id END FROM public.watching_imports i CROSS JOIN generate_series(1,26) j
    CROSS JOIN public.screen_titles t WHERE t.tmdb_id=772225 AND i.user_id IN ('match-fixture','import-fixture');
INSERT INTO public.books(hardcover_book_id,title,details_fetched_at,isbn_13,created_at,updated_at)
 VALUES(287,'Cached',now(),'9789999999999',now(),now());
INSERT INTO public.reading_imports(id,user_id,status,source,progress,rows,created_at,updated_at)
 SELECT '00000000-0000-4000-8000-000000000287','match-fixture','preview','goodreads','{"cursor":0,"total":201}',
 jsonb_build_object('unmatched',jsonb_agg(jsonb_build_object('rowNumber',n,'title','Cached','isbn13','9789999999999'))),now(),now()
 FROM generate_series(1,201)n;
INSERT INTO public.reading_imports(id,user_id,status,source,progress,rows,created_at,updated_at)
 SELECT '00000000-0000-4000-8000-000000000288','import-fixture','running','storygraph','{"cursor":0,"total":251}',
 jsonb_agg(jsonb_build_object('rowNumber',n,'kind','unmatched')),now(),now() FROM generate_series(1,251)n;

INSERT INTO public."user"(id,name,email,email_verified,created_at,updated_at)
 VALUES('digest-probe','Test','digest-probe@example.invalid',true,now(),now());
-- The workers take a request of the last 20 seconds. This one waits for them longer.
INSERT INTO public.kamille_api_mail_jobs(id,created_at,user_id,cadence)
 VALUES(gen_random_uuid(),now()+interval '1 day','digest-probe','monthly');
