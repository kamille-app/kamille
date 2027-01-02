-- Two friends for food_servers.rs. The first has a new plan, a recipe with a photo and one
-- without. The second has a check-in that is due and a recipe for friends. A new plan waits
-- a week for its first check-in, so none is due on any day that this runs.
SET timezone='UTC';
INSERT INTO public."user"(id,name,email,email_verified,created_at,updated_at)
SELECT id,'Name of '||id,id||'@example.test',true,now(),now() FROM unnest(ARRAY['food-cook','food-guest']) id;
INSERT INTO public.account(id,user_id,account_id,provider_id,password,created_at,updated_at)
SELECT u.id,u.id,u.id,'credential',a.password,now(),now()
FROM unnest(ARRAY['food-cook','food-guest']) u(id) CROSS JOIN public.account a WHERE a.id='auth-parity';
INSERT INTO public.follows(follower_id,followed_id,created_at,updated_at) VALUES
 ('food-cook','food-guest',now(),now()),('food-guest','food-cook',now(),now());
INSERT INTO public.storage_files(id,user_id,bucket,region,key,folder,filename,content_type,is_public,source,status,s3_uri,http_url,created_at,updated_at)
SELECT ('fb110000-0000-4000-8000-00000000000'||n)::uuid,'food-cook','images','auto','users/food-cook/'||part||'/'||n,part,n::text,'image/webp',false,
 'user_upload','verified','s3://images/food-cook-'||n,'https://storage.example.test/food-cook-'||n,'2021-04-01','2021-04-01'
FROM (VALUES (1,'recipe'),(2,'profile')) f(n,part);
INSERT INTO public.profile_pictures(user_id,file_id,visibility,created_at,updated_at)
VALUES ('food-cook','fb110000-0000-4000-8000-000000000002','friends','2021-04-01','2021-04-01');
INSERT INTO public.nutrition_foods(id,user_id,source,barcode,name,calories_kcal,protein_g,carbs_g,fat_g,fiber_g,servings,created_at,updated_at)
SELECT ('fb110000-0000-4000-8000-00000000001'||n)::uuid,'food-cook','custom','40600063','Rolled oats '||n,100,10,20,5,2,
 '[{"label":"Cup","gramWeight":50,"isDefault":true}]','2021-02-01','2021-02-01' FROM generate_series(2,1,-1) n;
INSERT INTO public.recipes(id,user_id,name,servings,steps,visibility,photo_file_id,photo_width,photo_height,created_at,updated_at)
SELECT ('fb110000-0000-4000-8000-00000000002'||n)::uuid,owner,name,2,'["Mix."]','followers',
 CASE n WHEN 2 THEN 'fb110000-0000-4000-8000-000000000001'::uuid END,CASE n WHEN 2 THEN 800 END,CASE n WHEN 2 THEN 600 END,
 timestamp '2021-04-01'+n*interval '1 hour',timestamp '2021-04-01'+n*interval '1 hour'
FROM (VALUES (1,'food-cook','Plain oats'),(2,'food-cook','Oats with a photo'),(3,'food-guest','Oats of a friend')) r(n,owner,name);
INSERT INTO public.nutrition_profiles(user_id,sex,birth_year,height_cm,activity_level,created_at,updated_at)
SELECT id,'female',1930,170,'moderate',now(),now() FROM unnest(ARRAY['food-cook','food-guest']) id;
INSERT INTO public.nutrition_goals(id,user_id,goal_type,target_rate_pct_per_week,started_on,created_at,updated_at)
SELECT ('fb110000-0000-4000-8000-00000000003'||n)::uuid,id,'maintain',0,current_date,now(),now()
FROM (VALUES (1,'food-cook'),(2,'food-guest')) u(n,id);
INSERT INTO public.nutrition_programs(id,user_id,goal_id,mode,protein_level,macro_split,target_calories_kcal,target_protein_g,target_carbs_g,
 target_fat_g,target_fiber_g,effective_from,created_at,updated_at)
SELECT ('fb110000-0000-4000-8000-00000000004'||n)::uuid,id,('fb110000-0000-4000-8000-00000000003'||n)::uuid,'coached','moderate','balanced',
 2000,120,220,70,28,current_date,now(),now() FROM (VALUES (1,'food-cook'),(2,'food-guest')) u(n,id);
INSERT INTO public.nutrition_check_ins(id,user_id,program_id,scheduled_for,status,adherence_logged_days,adherence_weigh_in_days,
 previous_expenditure_kcal,new_expenditure_kcal,previous_targets,proposed_targets,created_at,updated_at)
SELECT 'fb110000-0000-4000-8000-000000000051','food-guest','fb110000-0000-4000-8000-000000000042',current_date,'pending',6,3,2400,2380,t,t,now(),now()
FROM (SELECT '{"caloriesKcal":2000,"proteinG":120,"carbsG":220,"fatG":70,"fiberG":28}'::jsonb AS t) targets;
