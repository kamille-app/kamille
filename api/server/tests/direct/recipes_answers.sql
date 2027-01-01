-- Four accounts for recipes_answers.rs: one with recipes and photos, a friend of it with
-- some of their own, one that the owner has blocked after they were friends, and one who
-- only follows the owner. A shared recipe is for friends, a photo of a meal for nobody
-- else. No other test uses or changes them.
-- Dates are fixed, in the spring of 2021. Only what expires is a day ahead of the clock.
SET timezone='UTC';
INSERT INTO public."user"(id,name,username,email,email_verified,first_name,last_name,created_at,updated_at)
SELECT u.id,'Name of '||u.id,u.id,u.id||'@example.test',true,u.first,u.last,now(),now()
FROM (VALUES ('recipe-owner','Olive','Example'),('recipe-friend',NULL,NULL),('recipe-blocked','Only',''),
 ('recipe-other',NULL,NULL)) u(id,first,last);
INSERT INTO public.account(id,user_id,account_id,provider_id,password,created_at,updated_at)
SELECT u.id,u.id,u.id,'credential',a.password,now(),now()
FROM public."user" u CROSS JOIN public.account a WHERE a.id='auth-parity' AND u.id LIKE 'recipe-%';
INSERT INTO public.follows(follower_id,followed_id,created_at,updated_at) VALUES
 ('recipe-owner','recipe-friend',now(),now()),('recipe-friend','recipe-owner',now(),now()),
 ('recipe-owner','recipe-blocked',now(),now()),('recipe-blocked','recipe-owner',now(),now()),
 ('recipe-other','recipe-owner',now(),now());
INSERT INTO public.user_blocks(blocker_id,blocked_id,created_at) VALUES ('recipe-owner','recipe-blocked',now());
INSERT INTO public.user_social_settings(user_id,recipes_visibility) VALUES ('recipe-friend','private');

-- Files. The third part of the path says what a file is for.
CREATE FUNCTION pg_temp.fid(kind text,n int) RETURNS uuid LANGUAGE sql AS
 $$ SELECT (kind||'1680000-0000-4000-8000-'||lpad(n::text,12,'0'))::uuid $$;
CREATE TEMP TABLE made(n int,owner text,part text,mime text,size int,status text,at timestamp,public boolean);
CREATE TEMP TABLE ahead AS SELECT date_trunc('minute',now() AT TIME ZONE 'UTC')+interval '1 day' AS at;
INSERT INTO made VALUES
 (1,'recipe-owner','recipe','image/webp',1001,'verified','2021-04-01',false),
 (2,'recipe-friend','recipe','image/webp',1002,'verified','2021-04-01',false),
 (3,'recipe-owner','recipe','image/webp',1003,'verified','2021-04-01',false),
 (4,'recipe-owner','recipe','image/webp',1004,'verified','2021-04-01',false),
 (5,'recipe-owner','food','image/webp',1005,'verified','2021-04-01',false),
 (6,NULL,'product','image/webp',1006,'verified','2021-04-01',true),
 (7,NULL,'product','image/webp',1007,'verified','2021-04-01',true),
 (8,'recipe-owner','profile','image/webp',1008,'verified','2021-04-01',false),
 (11,'recipe-owner','meal','image/webp',1011,'verified','2021-04-01',false),
 (12,'recipe-owner','meal','image/webp',1012,'verified','2021-04-01',false),
 (13,'recipe-owner','meal','image/webp',1013,'verified','2021-04-01',false),
 (14,'recipe-owner','meal','image/webp',1014,'verified','2021-04-01',false),
 (15,'recipe-owner','meal','image/webp',1015,'verified','2021-04-01',false),
 (16,'recipe-owner','meal','image/webp',1016,'verified','2021-04-01',false),
 (17,'recipe-owner','meal','image/webp',1017,'verified','2021-04-01',false),
 (18,'recipe-friend','meal','image/webp',1018,'verified','2021-04-01',false);
-- What was sent or is still to be sent, from a browser or an app.
INSERT INTO made SELECT f.n,f.owner,f.part,f.mime,f.size,'pending',coalesce(f.at,ahead.at),false FROM ahead CROSS JOIN (VALUES
 (21,'recipe-owner','meal','image/png',2021,NULL::timestamp),(22,'recipe-owner','meal','image/jpeg',2022,NULL),
 (23,'recipe-owner','meal','image/jpeg',2023,'2021-04-01'),(24,'recipe-owner','meal','image/jpeg',2024,NULL),
 (25,'recipe-friend','meal','image/jpeg',2025,NULL),
 (26,'recipe-owner','recipe-upload','image/png',2026,NULL),(27,'recipe-owner','recipe-upload','image/png',2027,'2021-04-01'),
 (28,'recipe-owner','food-upload','image/png',2028,NULL)) f(n,owner,part,mime,size,at);
INSERT INTO made SELECT 40+n,'recipe-blocked','meal','image/png',2040+n,'pending',at+least(n,9)*interval '1 minute',false
FROM ahead CROSS JOIN generate_series(0,10) n;
INSERT INTO public.storage_files(id,user_id,bucket,region,key,folder,filename,extension,content_type,size_bytes,is_public,
 source,status,s3_uri,http_url,created_at,updated_at)
SELECT pg_temp.fid('2',n),owner,'images','auto',folder||name,folder,name,'x',mime,size,public,
 CASE WHEN owner IS NULL THEN 'integration' ELSE 'user_upload' END,status,'s3://images/'||folder||name,
 'https://storage.example.test/images/'||folder||name,at,at
FROM made CROSS JOIN LATERAL (SELECT coalesce('users/'||owner||'/'||part||'/','integrations/openfoodfacts/')||'fixture/' AS folder,
 'file-'||n AS name) p;
INSERT INTO public.storage_file_variants(id,file_id,variant,bucket,region,key,content_type,s3_uri,http_url,created_at,updated_at)
SELECT pg_temp.fid('d',n),pg_temp.fid('2',n),'medium',bucket,region,key||'-medium',content_type,s3_uri||'-medium',
 http_url||'-medium',created_at,updated_at
FROM public.storage_files f JOIN unnest(ARRAY[1,2,5,6,11]) n ON f.id=pg_temp.fid('2',n);
INSERT INTO public.profile_pictures(id,user_id,file_id,visibility,created_at,updated_at) VALUES
 (pg_temp.fid('d',8),'recipe-owner',pg_temp.fid('2',8),'friends','2021-04-01','2021-04-01');

-- Foods: of the owner (1), of the friend (2) and of the catalog (3). A cooked recipe is a
-- food too, and an earlier version of it stays with what was logged.
INSERT INTO public.nutrition_foods(id,user_id,source,external_id,name,brand,calories_kcal,protein_g,carbs_g,fat_g,fiber_g,
 servings,deleted_at,created_at,updated_at)
SELECT pg_temp.fid('f',n),owner,source,external,name,brand,kcal,kcal/20,kcal/10,kcal/40,kcal/80,servings::jsonb,deleted,
 timestamp '2021-02-01'+n*interval '1 minute',timestamp '2021-02-01'+n*interval '1 minute'
FROM (VALUES
 (11,'recipe-owner','custom',NULL,'Tamsin lentils','Private Mill',352.5,'[{"label":"1 cup","gramWeight":192,"isDefault":true}]',NULL::timestamp),
 (12,'recipe-owner','recipe',pg_temp.fid('c',1)::text,'Lentil soup of Tamsin',NULL,70.3,
  '[{"label":"1 serving","gramWeight":212.5,"isDefault":true},{"label":"100 g","gramWeight":100}]',NULL),
 (13,'recipe-owner','recipe',pg_temp.fid('c',8)::text,'Pie, as it was',NULL,210,'[{"label":"1 serving","gramWeight":90}]','2021-03-01'),
 (21,'recipe-friend','custom',NULL,'Tamsin rice of the friend',NULL,349,'[{"label":"Bowl","gramWeight":150}]',NULL),
 (31,NULL,'usda','168031','Tamsin carrots, raw',NULL,41,'[{"label":"1 medium","gramWeight":61,"isDefault":true}]',NULL),
 (32,NULL,'open_food_facts','16803200','Tamsin stock','Shared Kitchen',12,'[{"label":"2 tbsp","gramWeight":30}]',NULL)
) f(n,owner,source,external,name,brand,kcal,servings,deleted);

-- Recipes. 1 to 9 are the owner's, 21 to 23 the friend's and 31 belongs to the blocked one.
INSERT INTO public.recipes(id,user_id,name,description,source_url,prep_minutes,cook_minutes,servings,cooked_weight_g,steps,
 visibility,photo_file_id,photo_width,photo_height,food_id,copied_from_recipe_id,created_at,updated_at)
SELECT pg_temp.fid('c',n),owner,name,about,source,prep,cook,servings,weight,steps::jsonb,visibility,
 CASE WHEN photo THEN pg_temp.fid('2',CASE n WHEN 22 THEN 2 WHEN 7 THEN 4 ELSE n END) END,CASE WHEN photo THEN 800+n END,CASE WHEN photo THEN 600+n END,
 CASE n WHEN 1 THEN pg_temp.fid('f',12) END,pg_temp.fid('c',copied),timestamp '2021-04-01'+n*interval '1 hour',timestamp '2021-04-02'+changed*interval '1 hour'
FROM (VALUES
 (1,'recipe-owner','Lentil soup of Tamsin','For a cold day','https://recipes.example.test/soup?of=the+day',10,35,4,850,
  '["Rinse the lentils.","Boil all."]','followers',true,NULL::int,1),
 (2,'recipe-owner','Broth nobody sees','never-return-to-others',NULL,NULL,5,2,NULL,'[]','private',false,NULL,2),
 (3,'recipe-owner','Mixed bread','Some lines are not counted',NULL,15,NULL,3,NULL,'["Knead."]','followers',true,NULL,3),
 (4,'recipe-owner','Empty plate',NULL,NULL,NULL,NULL,1,NULL,'{"not":"a list"}','followers',false,NULL,4),
 -- Changed at one time, which the ids then order.
 (5,'recipe-owner','100% rye_bread','',NULL,0,0,7,NULL,'[]','followers',false,NULL,5),
 (6,'recipe-owner','100 rye bread','Without the SOUP',NULL,NULL,NULL,6,0.5,'[]','followers',false,NULL,5),
 (7,'recipe-owner','Rice from the friend',NULL,NULL,NULL,NULL,2,NULL,'["Steam."]','private',true,22,7),
 (8,'recipe-owner','Pie','Made of the soup',NULL,NULL,90,8,1200,'[]','private',false,NULL,8),
 (21,'recipe-friend','Soup of the friend','Shared with friends',NULL,5,5,2,NULL,'["Stir."]','followers',false,NULL,1),
 (22,'recipe-friend','Rice of the friend',NULL,NULL,NULL,20,2,NULL,'["Steam."]','followers',true,NULL,10),
 (23,'recipe-friend','Soup the friend keeps','Not shared',NULL,NULL,NULL,2,NULL,'[]','private',false,NULL,11),
 (31,'recipe-blocked','Soup of the blocked','Shared with friends',NULL,NULL,NULL,2,300,'[]','followers',false,NULL,12)
) r(n,owner,name,about,source,prep,cook,servings,weight,steps,visibility,photo,copied,changed);
UPDATE public.recipes SET description='Only the owner reads this' WHERE id=pg_temp.fid('c',2);
INSERT INTO public.recipe_ingredients(id,recipe_id,position,text,amount,amount_max,unit,name,food_id,food_name,food_source,per_100g,
 grams,grams_source,calories_kcal,protein_g,carbs_g,fat_g,fiber_g,matched,created_at)
-- The ids of the lines go the other way than their places.
SELECT pg_temp.fid('1',recipe*10+9-pos),pg_temp.fid('c',recipe),pos,text,amount,up_to,unit,name,pg_temp.fid('f',food),food_name,source,
 CASE WHEN kcal IS NOT NULL THEN jsonb_build_object('caloriesKcal',kcal,'proteinG',kcal/20,'carbsG',kcal/10,'fatG',kcal/40,'fiberG',kcal/80) END,
 grams,how,round(kcal*grams/100,2),round(kcal*grams/2000,2),round(kcal*grams/1000,2),round(kcal*grams/4000,2),round(kcal*grams/8000,2),
 matched,'2021-04-01'
FROM (VALUES
 -- The third line has a food that is only a name, and the last one is not counted.
 (1,2,'2–3 carrots',2,3,NULL,'carrots',31,'Tamsin carrots, raw','usda',41,152.5,'estimate',true),
 (1,1,'1 1/2 cups lentils',1.5,NULL,'cup','lentils',11,'Tamsin lentils (Private Mill)','custom',352.5,288,'serving',true),
 (1,3,'10 g salt',10,NULL,'g','salt',NULL,NULL,NULL,0,10,NULL,true),
 (1,4,'Pepper to taste',NULL,NULL,NULL,'pepper',NULL,NULL,NULL,NULL,NULL,NULL,false),
 (2,1,'1 l water',1,NULL,'l','water',NULL,'Water','usda',1,1000,'manual',true),
 (3,1,'500 g flour',500,NULL,'g','flour',NULL,NULL,NULL,NULL,NULL,NULL,false),
 (3,2,'20 g stock',20,NULL,'g','stock',32,'Tamsin stock (Shared Kitchen)','open_food_facts',12,20,'weight',true),
 (5,1,'70 g rye',70,NULL,'g','rye',NULL,'Rye','custom',338,70,'weight',true),
 (6,1,'1 g rye',1,NULL,'g','rye',NULL,'Rye','custom',338,1,'weight',true),
 (7,1,'300 g rice',300,NULL,'g','rice',NULL,'rice',NULL,349,300,'weight',true),
 (8,1,'1 bowl of soup',1,NULL,'bowl','soup',12,'Lentil soup of Tamsin','recipe',70.3,425,'manual',true),
 (21,1,'200 g carrots',200,NULL,'g','carrots',31,'Tamsin carrots, raw','usda',41,200,'weight',true),
 (22,1,'300 g rice',300,NULL,'g','rice',21,'Tamsin rice of the friend','custom',349,300,'weight',true),
 (23,1,'1 leek',1,NULL,NULL,'leek',NULL,NULL,NULL,NULL,NULL,NULL,false),
 (31,1,'5 g tea',5,NULL,'g','tea',NULL,'Tea',NULL,1,5,'weight',true)
) l(recipe,pos,text,amount,up_to,unit,name,food,food_name,source,kcal,grams,how,matched);
UPDATE public.recipes r SET total_calories_kcal=s.kcal,total_protein_g=s.p,total_carbs_g=s.c,total_fat_g=s.f,total_fiber_g=s.fi,
 ingredients_weight_g=s.grams FROM (SELECT recipe_id,sum(calories_kcal) kcal,sum(protein_g) p,sum(carbs_g) c,sum(fat_g) f,
 sum(fiber_g) fi,sum(grams)+CASE WHEN bool_or(name='flour') THEN 500 ELSE 0 END grams FROM public.recipe_ingredients WHERE matched
 OR name='flour' GROUP BY recipe_id) s
WHERE s.recipe_id=r.id AND r.id::text LIKE 'c1680000-%' AND s.kcal IS NOT NULL;

-- One day of meals. The name of an entry finds its picture.
INSERT INTO public.nutrition_log_entries(id,user_id,local_date,logged_hour,logged_minute,sort_order,entry_kind,food_name,serving_label,
 serving_quantity,calories_kcal,protein_g,carbs_g,fat_g,fiber_g,deleted_at,created_at,updated_at)
SELECT pg_temp.fid('e',n),owner,day,8,n,0,'quick_add',name,NULL,1,100+n,1,2,3,4,CASE WHEN gone THEN timestamp '2021-04-08' END,
 day+n*interval '1 minute',day+n*interval '1 minute'
FROM (VALUES
 (1,'recipe-owner',date '2021-04-07','Quillon oats, 60 g',false),
 (2,'recipe-owner','2021-04-07','Marrow cola',false),
 (3,'recipe-owner','2021-04-07','Marrow tea',false),
 (4,'recipe-owner','2021-04-07','2x Marrow bread',false),
 (5,'recipe-owner','2021-04-07','Marrow jam',false),
 (6,'recipe-owner','2021-04-07','Marrow peel',false),
 (7,'recipe-owner','2021-04-07','Marrow rice',false),
 (8,'recipe-owner','2021-04-07','Marrow pie',false),
 (9,'recipe-owner','2021-04-07','Marrow salt',false),
 (10,'recipe-owner','2021-04-07','Dinner',false),
 (11,'recipe-owner','2021-04-07','Dessert',false),
 (12,'recipe-owner','2021-04-07','Coffee',false),
 (13,'recipe-owner','2021-04-07','Everything at once',false),
 (14,'recipe-owner','2021-04-07','Removed meal',true),
 (15,'recipe-owner','2021-04-06','The day before',false),
 (21,'recipe-friend','2021-04-07','Marrow cola',false),
 (31,'recipe-blocked','2021-04-07','Tea',false)
) e(n,owner,day,name,gone);
INSERT INTO public.nutrition_meal_photos(id,user_id,file_id,width,height,created_at)
SELECT pg_temp.fid('3',n),CASE WHEN n=18 THEN 'recipe-friend' ELSE 'recipe-owner' END,pg_temp.fid('2',n),300+n,200+n,
 timestamp '2021-04-07 12:00'+CASE WHEN n>12 THEN n ELSE 0 END*interval '1 minute' FROM generate_series(11,18) n;
-- Two photos have one time. The entry with four can take no more.
INSERT INTO public.nutrition_meal_photo_entries(photo_id,entry_id,created_at)
SELECT pg_temp.fid('3',photo),pg_temp.fid('e',entry),'2021-04-07' FROM (VALUES (11,11),(11,9),(11,12),(12,10),(13,13),(14,13),(15,13),(16,13),
 (11,14),(17,14),(18,21)) l(photo,entry);
INSERT INTO public.nutrition_meal_photo_uploads(id,user_id,file_id,entry_ids,status,photo_id,processing_at,expires_at,created_at,updated_at)
SELECT pg_temp.fid('4',n),u.owner,pg_temp.fid('2',n),ARRAY(SELECT pg_temp.fid('e',e) FROM unnest(u.entries) e),u.status,
 pg_temp.fid('3',photo),CASE WHEN u.status='processing' THEN f.created_at END,f.created_at+interval '1 hour',f.created_at,f.created_at
FROM (VALUES (21,'recipe-owner',ARRAY[10,1],'pending',NULL::int),(22,'recipe-owner',ARRAY[11,13,12],'attached',11),
 (23,'recipe-owner',ARRAY[10],'pending',NULL),(24,'recipe-owner',ARRAY[2],'processing',NULL),(25,'recipe-friend',ARRAY[21],'pending',NULL)
) u(n,owner,entries,status,photo) JOIN public.storage_files f ON f.id=pg_temp.fid('2',n)
UNION ALL SELECT pg_temp.fid('4',n),'recipe-blocked',f.id,ARRAY[pg_temp.fid('e',31)],'pending',NULL,NULL,
 f.created_at+interval '1 hour',f.created_at,f.created_at FROM generate_series(40,50) n JOIN public.storage_files f ON f.id=pg_temp.fid('2',n);

-- Pictures of foods: one's own, and those of products, which many accounts share.
INSERT INTO public.nutrition_food_pictures(id,code,product_name,brand,file_id,width,height,status,created_at,updated_at) VALUES
 (pg_temp.fid('5',1),'01668001','Marrow Cola Zero','Marrow',pg_temp.fid('2',6),406,306,'stored','2021-04-01','2021-04-01'),
 (pg_temp.fid('5',2),'01668002',NULL,NULL,NULL,NULL,NULL,'pending','2021-04-01','2021-04-01'),
 (pg_temp.fid('5',3),'01668003','',NULL,pg_temp.fid('2',7),407,307,'stored','2021-04-01','2021-04-01'),
 (pg_temp.fid('5',4),'01668004','Salt','Marrow',NULL,NULL,NULL,'failed','2021-04-01','2021-04-01');
INSERT INTO public.nutrition_user_food_pictures(user_id,food_key,search_name,choice,picture_id,own_file_id,own_width,own_height,
 lookup_status,created_at,updated_at)
SELECT owner,key,initcap(key),choice,pg_temp.fid('5',product),pg_temp.fid('2',own),100+own,200+own,lookup,'2021-04-01',coalesce(at,'2021-04-01')
FROM (VALUES
 ('recipe-owner','quillon oats','own',NULL::int,5,'skipped',NULL::timestamp),
 ('recipe-owner','marrow cola','picked',1,NULL::int,'found',NULL),
 ('recipe-owner','marrow tea','picked',2,NULL,'found',NULL),
 ('recipe-owner','marrow bread','auto',3,NULL,'found',NULL),
 -- Kamille looks for this one now, and gave up on the next.
 ('recipe-owner','marrow jam','auto',NULL,NULL,'pending',(SELECT at FROM ahead)),
 ('recipe-owner','marrow peel','auto',NULL,NULL,'pending',NULL),
 ('recipe-owner','marrow rice','none',1,NULL,'found',NULL),
 ('recipe-owner','marrow salt','picked',4,NULL,'found',NULL),
 ('recipe-friend','marrow cola','none',NULL,NULL,'none',NULL)
) p(owner,key,choice,product,own,lookup,at);
