-- Two accounts with the same kinds of data. Whatever belongs to the second one,
-- was deleted or came from Strava has the word Foreign in it.
-- Run only on the disposable worker cluster.
BEGIN;
SET LOCAL TIME ZONE 'UTC';
INSERT INTO public."user"(id,name,email,username,created_at,updated_at) VALUES
 ('export-own','Own Person','own@example.invalid','export_own',now(),now()),
 ('export-other','Foreign Person','foreign@example.invalid','export_other',now(),now());
INSERT INTO public.user_preferences(user_id,preferences,created_at,updated_at) VALUES
 ('export-own','{"timezone":"Europe/Stockholm"}',now(),now()),('export-other','{"timezone":"Foreign/Zone"}',now(),now());

CREATE TEMP TABLE kinds ON COMMIT DROP AS SELECT * FROM (VALUES
 ('export-own','Own','a',NULL::timestamp),('export-own','Foreign deleted','b',timestamp '2026-03-01'),
 ('export-other','Foreign','c',NULL)) k(person,word,mark,gone);
CREATE FUNCTION pg_temp.uid(mark text,n int) RETURNS uuid LANGUAGE sql AS
 $$SELECT (mark||'7000000-0000-4000-8000-'||lpad(n::text,12,'0'))::uuid$$;

INSERT INTO public.task_projects(id,user_id,name,deleted_at,created_at,updated_at)
 SELECT pg_temp.uid(mark,1),person,word||' project',gone,now(),now() FROM kinds;
INSERT INTO public.task_sections(id,user_id,project_id,name,deleted_at,created_at,updated_at)
 SELECT pg_temp.uid(mark,1),person,pg_temp.uid(mark,1),word||' section',gone,now(),now() FROM kinds;
INSERT INTO public.task_labels(user_id,name,deleted_at,created_at,updated_at)
 SELECT person,word||'-label',gone,now(),now() FROM kinds;
INSERT INTO public.tasks(id,user_id,project_id,section_id,content,description,labels,due_date,deleted_at,created_at,updated_at)
 SELECT pg_temp.uid(mark,1),person,pg_temp.uid(mark,1),pg_temp.uid(mark,1),word||' task, "quoted"',E'Two\nlines',
  ARRAY[word||'-label','second'],'2026-05-10',gone,'2026-01-02 03:04:05',now() FROM kinds;
INSERT INTO public.task_completions(user_id,task_id,content,completed_at,closed,undone_at,created_at)
 SELECT person,pg_temp.uid(mark,1),word||' completion','2026-01-03 04:05:06',true,gone,now() FROM kinds;

INSERT INTO public.nutrition_log_entries(id,user_id,local_date,logged_hour,logged_minute,entry_kind,food_name,calories_kcal,protein_g,carbs_g,fat_g,fiber_g,deleted_at,created_at,updated_at)
 SELECT pg_temp.uid(mark,1),person,'2026-02-03',7,5,'food',word||' oats',210.5,7,38,4,5,gone,now(),now() FROM kinds;
INSERT INTO public.nutrition_log_entries(user_id,local_date,logged_hour,entry_kind,food_name,calories_kcal,protein_g,carbs_g,fat_g,fiber_g,created_at,updated_at)
 VALUES('export-own','2026-02-04',8,'food','=1+1',1,0,0,0,0,now(),now());
-- More rows than fit on two pages, many of them at the same minute.
INSERT INTO public.nutrition_water_logs(user_id,local_date,logged_hour,logged_minute,volume_ml,created_at,updated_at)
 SELECT 'export-own',date '2026-01-01'+(i/300)::int,9,0,i,now(),now() FROM generate_series(1,1203) i;
INSERT INTO public.nutrition_water_logs(user_id,local_date,logged_hour,logged_minute,volume_ml,created_at,updated_at)
 VALUES('export-other','2026-01-01',9,0,4321.5,now(),now());

INSERT INTO public.activities(id,user_id,source,sport,title,notes,visibility,status,start_time,deleted_at,created_at,updated_at)
 SELECT pg_temp.uid(mark,1),person,'manual','strength',word||' workout',word||' note','private','active','2026-02-05 06:07:08',gone,now(),now() FROM kinds;
INSERT INTO public.activity_sets(activity_id,order_index,exercise_name,reps,weight_kg)
 SELECT pg_temp.uid(mark,1),n,word||' squat '||n,5,82.5 FROM kinds,generate_series(0,1) n;
INSERT INTO public.integration_providers(slug,display_name,category,auth_type,created_at,updated_at)
 VALUES ('strava','Strava','fitness','oauth',now(),now()) ON CONFLICT DO NOTHING;
INSERT INTO public.activities(id,user_id,source,provider_slug,sport,title,visibility,status,start_time,created_at,updated_at)
 VALUES(pg_temp.uid('a',2),'export-own','strava','strava','run','Foreign Strava run','private','active','2026-02-06',now(),now());
INSERT INTO public.activity_sets(activity_id,order_index,exercise_name) VALUES(pg_temp.uid('a',2),0,'Foreign Strava set');

INSERT INTO public.fitness_progress_entries(id,user_id,recorded_at,notes,deleted_at,created_at,updated_at)
 SELECT pg_temp.uid(mark,1),person,'2026-02-07 08:09:10',word||' check-in',gone,now(),now() FROM kinds;
INSERT INTO public.fitness_progress_measurements(entry_id,name,kind,value,unit,created_at)
 SELECT pg_temp.uid(mark,1),word||' weight','weight',81.25,'kg',now() FROM kinds;

-- 1: own meal photo. 2: own progress photo. 3: gone from storage. 4: a public
-- file of the other account that a photo of this account points to. 5: theirs.
INSERT INTO public.storage_files(id,user_id,bucket,region,key,folder,filename,content_type,size_bytes,is_public,source,status,s3_uri,http_url,created_at,updated_at)
 SELECT pg_temp.uid('f',n),CASE WHEN n<4 THEN 'export-own' ELSE 'export-other' END,'synthetic','test',
  'export/photo-'||n,'app/images/meal','photo','image/webp',5,n=4,'user_upload','verified','s3://synthetic/'||n,
  'https://example.invalid/'||n,now(),now() FROM generate_series(1,5) n;
INSERT INTO public.nutrition_meal_photos(id,user_id,file_id,width,height,created_at)
 SELECT pg_temp.uid('e',n),CASE WHEN n=5 THEN 'export-other' ELSE 'export-own' END,pg_temp.uid('f',n),9,9,
  timestamp '2026-02-03 12:00'+n*interval '1 minute' FROM unnest(ARRAY[1,3,4,5]) n;
INSERT INTO public.nutrition_meal_photo_entries(photo_id,entry_id,created_at)
 SELECT pg_temp.uid('e',n),pg_temp.uid(CASE WHEN n=5 THEN 'c' ELSE 'a' END,1),now() FROM unnest(ARRAY[1,3,4,5]) n;
INSERT INTO public.fitness_progress_photos(id,entry_id,file_id,order_index,created_at)
 VALUES(pg_temp.uid('e',2),pg_temp.uid('a',1),pg_temp.uid('f',2),0,now());
COMMIT;
