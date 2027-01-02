-- Three accounts for nutrition_tools_answers.rs, which asks as an assistant does: one with
-- a diary, a plan and recipes, a friend with a recipe of their own, and a stranger with
-- nothing. No other test uses or changes them.
-- Dates are fixed, in the spring of 2021, but for one entry on the day it is for the owner.
-- That is not the day in UTC, and it does not end within two hours.
SET timezone='UTC';
INSERT INTO public."user"(id,name,username,email,email_verified,created_at,updated_at)
SELECT id,'Name of '||id,id,id||'@example.test',true,now(),now()
FROM unnest(ARRAY['meals-owner','meals-friend','meals-other']) id;
INSERT INTO public.account(id,user_id,account_id,provider_id,password,created_at,updated_at)
SELECT u.id,u.id,u.id,'credential',a.password,now(),now()
FROM public."user" u CROSS JOIN public.account a WHERE a.id='auth-parity' AND u.id LIKE 'meals-%';
INSERT INTO public.follows(follower_id,followed_id,created_at,updated_at) VALUES
 ('meals-owner','meals-friend',now(),now()),('meals-friend','meals-owner',now(),now());
CREATE TEMP TABLE here AS SELECT zone,(now() AT TIME ZONE zone)::date AS today
FROM (SELECT CASE WHEN extract(hour FROM now())<10 THEN 'Etc/GMT+12' ELSE 'Etc/GMT-14' END AS zone) z;
INSERT INTO public.user_preferences(user_id,fitness_weight_unit,preferences,created_at,updated_at)
SELECT id,CASE id WHEN 'meals-owner' THEN 'lbs' ELSE 'kg' END,jsonb_build_object('timezone',zone,'nutrition',jsonb_build_object('fluidGoalMl',2200)),now(),now()
FROM here CROSS JOIN unnest(ARRAY['meals-owner','meals-friend','meals-other']) id;
CREATE FUNCTION pg_temp.fid(kind text,n int) RETURNS uuid LANGUAGE sql AS
 $$ SELECT (kind||'1690000-0000-4000-8000-'||lpad(n::text,12,'0'))::uuid $$;
-- Foods: of the owner (1), of the friend (2) and of the catalog (3).
INSERT INTO public.nutrition_foods(id,user_id,source,external_id,barcode,name,brand,calories_kcal,protein_g,carbs_g,fat_g,fiber_g,
 fluid_ml_per_100g,servings,created_at,updated_at)
SELECT pg_temp.fid('f',n),owner,source,external,barcode,name,brand,kcal,kcal/20,kcal/10,kcal/40,kcal/80,fluid,servings::jsonb,
 timestamp '2021-02-01'+n*interval '1 minute',timestamp '2021-02-01'+n*interval '1 minute'
FROM (VALUES
 (1,'meals-owner','custom',NULL,'40169001','Wexford porridge','Own Mill',352.5,NULL::numeric,'[{"label":"Bowl","gramWeight":80,"isDefault":true}]'),
 (2,'meals-friend','custom',NULL,NULL,'Wexford stew of the friend',NULL,140,NULL,'[]'),
 (3,NULL,'usda','169003','40169003','Wexford carrots',NULL,41,NULL,'[{"label":"1 medium","gramWeight":61,"isDefault":true}]'),
 (4,NULL,'open_food_facts','40169004',NULL,'Wexford juice','Shared Drinks',45,98.5,'[{"label":"Glass","gramWeight":250,"isDefault":true}]')
) f(n,owner,source,external,barcode,name,brand,kcal,fluid,servings);
INSERT INTO public.nutrition_log_entries(id,user_id,local_date,logged_hour,logged_minute,sort_order,entry_kind,food_id,food_name,brand,
 serving_label,serving_quantity,gram_weight,calories_kcal,protein_g,carbs_g,fat_g,fiber_g,volume_ml,deleted_at,created_at,updated_at)
SELECT pg_temp.fid('e',n),owner,day,hour,n,0,CASE WHEN food IS NULL THEN 'quick_add' ELSE 'food' END,pg_temp.fid('f',food),name,NULL,
 label,quantity,grams,kcal,kcal/20,kcal/10,kcal/40,kcal/80,volume,CASE WHEN gone THEN timestamp '2021-05-12' END,
 day+n*interval '1 minute',day+n*interval '1 minute'
FROM (VALUES
 (1,'meals-owner',date '2021-05-10',8,1,'Wexford porridge','Bowl',1.5,120,423,NULL::numeric,false),
 (2,'meals-owner','2021-05-10',9,4,'Wexford juice','Glass',1,250,112.5,246.3,false),
 (3,'meals-owner','2021-05-10',13,NULL,'Lunch',NULL,1,NULL,1400,NULL,false),
 (4,'meals-owner','2021-05-10',14,NULL,'Removed snack',NULL,1,NULL,99,NULL,true),
 (5,'meals-owner','2021-05-11',8,NULL,'The next day',NULL,1,NULL,500,NULL,false),
 (6,'meals-owner','2021-05-10',15,NULL,'To be deleted',NULL,1,NULL,77,NULL,false),
 (7,'meals-owner',(SELECT today FROM here),0,NULL,'Today of the owner',NULL,1,NULL,321,NULL,false),
 (21,'meals-friend','2021-05-10',8,NULL,'Private meal of the friend',NULL,1,NULL,640,NULL,false)
) e(n,owner,day,hour,food,name,label,quantity,grams,kcal,volume,gone);
INSERT INTO public.nutrition_days(user_id,local_date,status,notes,created_at,updated_at) VALUES
 ('meals-owner','2021-05-11','incomplete','Train all day',now(),now());
INSERT INTO public.nutrition_water_logs(id,user_id,local_date,logged_hour,logged_minute,volume_ml,created_at,updated_at) VALUES
 (pg_temp.fid('a',1),'meals-owner','2021-05-10',7,30,300.5,'2021-05-10','2021-05-10');
INSERT INTO public.nutrition_water_logs(id,user_id,local_date,logged_hour,logged_minute,volume_ml,client_request_id,deleted_at,created_at,updated_at) VALUES
 (pg_temp.fid('a',2),'meals-owner','2021-05-12',12,0,250,'muse:gone','2021-05-12','2021-05-12','2021-05-12');
-- A photo on two meals, and an upload that was attached to it.
INSERT INTO public.storage_files(id,user_id,bucket,region,key,folder,filename,extension,content_type,size_bytes,is_public,
 source,status,s3_uri,http_url,created_at,updated_at)
SELECT pg_temp.fid('2',n),'meals-owner','images','auto','users/meals-owner/meal/fixture/'||n,'users/meals-owner/meal/fixture/',
 n::text,'webp','image/webp',100,false,'user_upload',status,'s3://images/'||n,'https://storage.example.test/images/'||n,
 '2021-05-10','2021-05-10' FROM (VALUES (1,'verified'),(2,'uploaded')) f(n,status);
INSERT INTO public.nutrition_meal_photos(id,user_id,file_id,width,height,created_at) VALUES
 (pg_temp.fid('3',1),'meals-owner',pg_temp.fid('2',1),640,480,'2021-05-10 08:05');
INSERT INTO public.nutrition_meal_photo_entries(photo_id,entry_id,created_at)
SELECT pg_temp.fid('3',1),pg_temp.fid('e',n),'2021-05-10' FROM unnest(ARRAY[1,2]) n;
INSERT INTO public.nutrition_meal_photo_uploads(id,user_id,file_id,entry_ids,status,photo_id,expires_at,created_at,updated_at) VALUES
 (pg_temp.fid('4',1),'meals-owner',pg_temp.fid('2',2),ARRAY[pg_temp.fid('e',1),pg_temp.fid('e',2)],'attached',pg_temp.fid('3',1),
  '2021-05-10 09:00','2021-05-10','2021-05-10');
-- A plan that the person set by hand, which no clock changes. The friend has none, only a profile.
INSERT INTO public.nutrition_profiles(user_id,sex,birth_year,height_cm,activity_level,initial_expenditure_kcal,checkin_day_of_week,
 min_valid_day_kcal,timeline_start_hour,timeline_end_hour,created_at,updated_at) VALUES
 ('meals-owner','female',1990,168,'light',2050,1,800,6,22,'2021-05-01','2021-05-01'),
 ('meals-friend','male',1990,180,'light',2450,1,800,6,22,'2021-05-01','2021-05-01');
INSERT INTO public.nutrition_goals(id,user_id,goal_type,target_rate_pct_per_week,target_weight_kg,started_on,is_active,created_at,updated_at)
 VALUES (pg_temp.fid('c',91),'meals-owner','maintain',0,64,'2021-05-01',true,'2021-05-01','2021-05-01');
INSERT INTO public.nutrition_programs(id,user_id,goal_id,mode,protein_level,macro_split,effective_from,target_calories_kcal,target_protein_g,
 target_carbs_g,target_fat_g,target_fiber_g,is_active,created_at,updated_at) VALUES
 (pg_temp.fid('d',1),'meals-owner',pg_temp.fid('c',91),'manual','moderate','balanced','2021-05-01',2100,110.5,230,80,30,true,
  '2021-05-01','2021-05-01');
-- Recipes. 1 to 3 are the owner's, 21 and 22 the friend's.
INSERT INTO public.recipes(id,user_id,name,description,source_url,prep_minutes,cook_minutes,servings,cooked_weight_g,steps,
 visibility,total_calories_kcal,total_protein_g,total_carbs_g,total_fat_g,total_fiber_g,ingredients_weight_g,created_at,updated_at)
SELECT pg_temp.fid('c',n),owner,name,about,source,prep,cook,servings,weight,steps::jsonb,visibility,kcal,kcal/20,kcal/10,kcal/40,kcal/80,
 grams,timestamp '2021-05-01'+n*interval '1 hour',timestamp '2021-05-02'+n*interval '1 hour'
FROM (VALUES
 (1,'meals-owner','Wexford bake','Warm','https://recipes.example.test/bake',10,NULL::int,4,NULL::numeric,'["One.","Two.","Three."]',
  'followers',1137.55,361),
 (2,'meals-owner','Kept broth',NULL,NULL,NULL,NULL,2,500,'[]','private',0,0),
 -- Nobody knows what this one weighs.
 (3,'meals-owner','Empty plate',NULL,NULL,NULL,NULL,1,NULL,'[]','private',0,0),
 (21,'meals-friend','Stew of the friend','To share',NULL,NULL,90,3,NULL,'["Stir."]','followers',280,200),
 (22,'meals-friend','Kept stew',NULL,NULL,NULL,NULL,1,NULL,'[]','private',0,0)
) r(n,owner,name,about,source,prep,cook,servings,weight,steps,visibility,kcal,grams);
INSERT INTO public.recipe_ingredients(id,recipe_id,position,text,amount,amount_max,unit,name,food_id,food_name,food_source,per_100g,
 grams,grams_source,calories_kcal,protein_g,carbs_g,fat_g,fiber_g,matched,created_at)
SELECT pg_temp.fid('1',recipe*10+pos),pg_temp.fid('c',recipe),pos,text,amount,NULL,unit,name,pg_temp.fid('f',food),food_name,source,
 CASE WHEN kcal IS NOT NULL THEN jsonb_build_object('caloriesKcal',kcal,'proteinG',kcal/20,'carbsG',kcal/10,'fatG',kcal/40,'fiberG',kcal/80) END,
 grams,how,kcal*grams/100,kcal*grams/2000,kcal*grams/1000,kcal*grams/4000,kcal*grams/8000,kcal IS NOT NULL,'2021-05-01'
FROM (VALUES
 (1,0,'300 g porridge',300,'g','porridge',1,'Wexford porridge (Own Mill)','custom',352.5,300,'weight'),
 (1,1,'1 carrot',1,NULL,'carrot',3,'Wexford carrots','usda',41,61,'estimate'),
 (1,2,'Salt to taste',NULL,NULL,'salt',NULL,NULL,NULL,NULL,NULL,NULL),
 (21,0,'200 g stew',200,'g','stew',2,'Wexford stew of the friend','custom',140,200,'estimate')
) l(recipe,pos,text,amount,unit,name,food,food_name,source,kcal,grams,how);
