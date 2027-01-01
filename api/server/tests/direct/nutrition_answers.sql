-- Three accounts for nutrition_answers.rs: a full diary with a plan, a friend of it with
-- a diary of their own, and a stranger with two measurements. A diary is private, so the
-- friend may see no more of it than the stranger. No other test uses or changes them.
-- Every date is fixed, in the spring of 2021. 2021-03-17 is a Wednesday. Most amounts
-- differ, so that an answer shows which row it came from.
SET timezone='UTC';
INSERT INTO public."user"(id,name,username,email,email_verified,created_at,updated_at)
SELECT id,'Name of '||id,id,id||'@example.test',true,now(),now()
FROM unnest(ARRAY['diary-owner','diary-friend','diary-other']) id;
INSERT INTO public.account(id,user_id,account_id,provider_id,password,created_at,updated_at)
SELECT u.id,u.id,u.id,'credential',a.password,now(),now()
FROM public."user" u CROSS JOIN public.account a WHERE a.id='auth-parity' AND u.id LIKE 'diary-%';
INSERT INTO public.follows(follower_id,followed_id,created_at,updated_at) VALUES
 ('diary-owner','diary-friend',now(),now()),('diary-friend','diary-owner',now(),now());
-- The goal of the friend is out of range, so the usual one counts.
INSERT INTO public.user_preferences(user_id,fitness_weight_unit,preferences,created_at,updated_at) VALUES
 ('diary-owner','kg','{"timezone":"Europe/Oslo","nutrition":{"fluidGoalMl":3000}}',now(),now()),
 ('diary-friend','lbs','{"nutrition":{"fluidGoalMl":400}}',now(),now());

-- Foods. The first digit of the last group says whose: 1 the owner, 2 the friend, 3 the catalog.
INSERT INTO public.nutrition_foods(id,user_id,source,external_id,barcode,name,brand,calories_kcal,protein_g,carbs_g,
 fat_g,fiber_g,fluid_ml_per_100g,servings,extra_nutrients,deleted_at,created_at,updated_at)
SELECT ('f1660000-0000-4000-8000-00000000'||f.n)::uuid,f.owner,f.source,f.external,f.barcode,f.name,f.brand,f.kcal,f.kcal/20,
 f.kcal/10,f.kcal/40,f.kcal/80,f.fluid,f.servings::jsonb,f.extra::jsonb,f.deleted,f.changed,f.changed
FROM (VALUES
 ('1001','diary-owner','custom',NULL,'40123455','Quillon oats','Example Mill',371.25,NULL::numeric,'[{"label":"Bowl","gramWeight":60},{"label":"Cup","gramWeight":85,"isDefault":true}]',NULL,NULL::timestamp,timestamp '2021-02-01 08:00'),
 ('1002','diary-owner','custom',NULL,NULL,'Élan bar',NULL,412.5,NULL,'[{"label":"½ Stück","gramWeight":25.5,"isDefault":true},{"label":"100 g","gramWeight":100}]',NULL,NULL,'2021-02-02 08:00'),
 ('1003','diary-owner','custom',NULL,'40999997','Quillon crackers, deleted',NULL,455,NULL,'[]',NULL,'2021-03-01 08:00','2021-02-03 08:00'),
 ('1004','diary-owner','custom',NULL,NULL,'Quillon tea',NULL,4,99.5,'[]',NULL,NULL,'2021-02-04 08:00'),
 ('1005','diary-owner','recipe','f1660000-0000-4000-8000-000000009001',NULL,'Quillon soup',NULL,61,NULL,'[{"label":"1 serving","gramWeight":320,"isDefault":true}]',NULL,NULL,'2021-02-05 08:00'),
 ('1006','diary-owner','recipe','f1660000-0000-4000-8000-000000009001',NULL,'Quillon soup, before',NULL,55,NULL,'[{"label":"1 serving","gramWeight":300,"isDefault":true}]',NULL,'2021-02-05 08:00','2021-01-05 08:00'),
 -- The same name twice: the app sorts those by id, the website in no order.
 ('1007','diary-owner','custom',NULL,NULL,'Quillon jam','First jar',250,NULL,'[{"label":" ","gramWeight":15},{"label":"Spoon","gramWeight":0},{"label":" Jar ","gramWeight":340}]',NULL,NULL,'2021-02-06 08:00'),
 ('1008','diary-owner','custom',NULL,NULL,'Quillon jam','Second jar',260,NULL,'[{"label":"Jar","gramWeight":340},{"label":"jar","gramWeight":350}]',NULL,NULL,'2021-02-07 08:00'),
 ('2001','diary-friend','custom',NULL,'40123455','Quillon oats of the friend',NULL,390,NULL,'[{"label":"Bowl","gramWeight":70,"isDefault":true}]',NULL,NULL,'2021-02-08 08:00'),
 ('2002','diary-friend','custom',NULL,NULL,'Hidden stew of the friend',NULL,140,NULL,'[]',NULL,NULL,'2021-02-09 08:00'),
 ('3001',NULL,'usda','166001','40123455','Quillon oats, shared','Shared Mill',379,NULL,'[{"label":"1 cup","gramWeight":81,"isDefault":true}]','{"sodiumMg":6}',NULL,'2021-02-10 08:00'),
 ('3002',NULL,'open_food_facts','401234567890','00401234567890','Quillon cola','Shared Drinks',42,100,'[{"label":"Can","gramWeight":330,"isDefault":true}]',NULL,NULL,'2021-02-11 08:00'),
 ('3003',NULL,'open_food_facts','0401234567890','0401234567890','Quillon cola, other spelling',NULL,43,100,'[]',NULL,NULL,'2021-02-12 08:00'),
 ('3004',NULL,'usda','166004',NULL,'Quillon bread, withdrawn',NULL,265,NULL,'[]',NULL,'2021-03-01 08:00','2021-02-13 08:00')
) f(n,owner,source,external,barcode,name,brand,kcal,fluid,servings,extra,deleted,changed);
-- More foods than one search answers with. The owner's own is older than all of them, and
-- the newest twenty are taken first. Nine were changed at one time.
INSERT INTO public.nutrition_foods(id,user_id,source,external_id,name,calories_kcal,protein_g,carbs_g,fat_g,fiber_g,servings,created_at,updated_at)
SELECT ('f1660000-0000-4000-8000-000000003'||100+n)::uuid,CASE WHEN n=0 THEN 'diary-owner' END,
 CASE WHEN n=0 THEN 'custom' ELSE 'usda' END,CASE WHEN n>0 THEN (166100+n)::text END,'Marrowby '||n,100+n,n,2*n,n/2.0,n/4.0,
 '[{"label":"Piece","gramWeight":50,"isDefault":true}]',at,at
FROM generate_series(0,22) n CROSS JOIN LATERAL (SELECT timestamp '2021-01-10 08:00'+least(n,14)*interval '1 day' AS at) t;

-- What was eaten. The number in `food` is the last part of the food's id, and `made` is
-- how many minutes after noon of 2021-03-17 the row was made, which is the order of the
-- lists of recent foods.
CREATE TEMP TABLE eaten(n int,owner text,day date,hour int,minute int,sort int,food text,name text,label text,quantity numeric,
 grams numeric,kcal numeric,volume numeric,made int,deleted boolean);
INSERT INTO eaten VALUES
 -- One day. Three have one time: two of those one position, and two of those were made at one moment.
 (1,'diary-owner','2021-03-17',8,15,1,'1001','Quillon oats','Bowl',1.5,90,334.13,NULL,10,false),
 (2,'diary-owner','2021-03-17',8,15,0,'1004','Quillon tea','100 g',2.5,250,10,248.8,11,false),
 (3,'diary-owner','2021-03-17',8,15,1,NULL,'Milk',NULL,1,NULL,64.5,NULL,9,false),
 (5,'diary-owner','2021-03-17',12,30,1,'1006','Quillon soup, before','1 serving',1,300,165,NULL,12,false),
 (4,'diary-owner','2021-03-17',12,30,1,'1002','Élan bar','½ Stück',2,51,210.38,NULL,12,false),
 (6,'diary-owner','2021-03-17',7,59,9,'3002','Quillon cola','Can',1,330,138.6,330,13,false),
 (7,'diary-owner','2021-03-17',19,0,0,'1003','Quillon crackers','Pack',1,80,364,NULL,14,false),
 (8,'diary-owner','2021-03-17',19,5,0,'2002','Stew at the friend''s','100 g',3,300,420,NULL,15,false),
 (9,'diary-owner','2021-03-17',20,0,0,NULL,'Removed snack',NULL,1,NULL,999,500,40,true),
 (10,'diary-owner','2021-03-17',21,0,0,NULL,'Quick add',NULL,1,NULL,120,NULL,16,false),
 (11,'diary-owner','2021-03-16',21,0,0,NULL,'quick add ',NULL,1,NULL,120,NULL,5,false),
 (12,'diary-owner','2021-03-16',22,0,0,NULL,'Quick add',NULL,1,NULL,130,55.5,6,false),
 (13,'diary-owner','2021-03-16',23,0,0,NULL,'Removed dinner',NULL,1,NULL,888,NULL,7,true),
 -- What is usual about eight: this food on the first and last day that count, and on two more.
 (14,'diary-owner','2021-02-17',7,0,0,'1001','Quillon oats','Cup',1,85,315.56,NULL,-30000,false),
 (15,'diary-owner','2021-03-10',9,59,0,'1001','Quillon oats','Cup',1,85,315.56,NULL,-10000,false),
 (16,'diary-owner','2021-03-16',8,0,0,'1001','Quillon oats','Cup',2,170,631.13,NULL,-1000,false),
 -- These have only two days that count, one is a day too early and one an hour too late.
 (17,'diary-owner','2021-02-16',8,0,0,'1007','Quillon jam','Jar',0.1,34,85,NULL,-31000,false),
 (18,'diary-owner','2021-03-15',8,0,0,'1007','Quillon jam','Jar',0.1,34,85,NULL,-2000,false),
 (19,'diary-owner','2021-03-15',8,1,0,'1007','Quillon jam','Jar',0.2,68,170,NULL,-1999,false),
 (20,'diary-owner','2021-03-16',8,1,0,'1007','Quillon jam','Jar',0.2,68,170,NULL,-999,false),
 (21,'diary-owner','2021-03-12',10,0,0,'1007','Quillon jam','Jar',0.3,102,255,NULL,-3000,false),
 (22,'diary-owner','2021-03-11',8,0,0,NULL,' Toast ',NULL,1,NULL,181,NULL,-9000,false),
 (23,'diary-owner','2021-03-12',8,0,0,NULL,'toast',NULL,1,NULL,182,12.5,-8000,false),
 (24,'diary-owner','2021-03-13',8,0,0,NULL,'TOAST',NULL,1,NULL,183,NULL,-7000,false),
 -- Less than the smallest day that counts, and a day that is marked as incomplete.
 (25,'diary-owner','2021-03-09',13,0,0,NULL,'A little',NULL,1,NULL,499.99,NULL,-12000,false),
 (26,'diary-owner','2021-03-08',13,0,0,NULL,'Half a day',NULL,1,NULL,900,NULL,-13000,false),
 (40,'diary-friend','2021-03-17',8,15,0,'2001','Quillon oats of the friend','Bowl',1,70,273,NULL,10,false),
 (41,'diary-friend','2021-03-17',9,0,0,NULL,'Hidden juice of the friend',NULL,1,NULL,90,200,11,false),
 -- Older than the last 60 entries, but not than the last 150, and then the one before those.
 (42,'diary-friend','2021-01-02',9,0,0,'3001','Quillon oats, shared','1 cup',1,81,306.99,NULL,-100100,false),
 (43,'diary-friend','2021-01-01',9,0,0,'2002','Hidden stew of the friend','100 g',1,100,140,NULL,-100200,false);
-- Dinners for the plan, which also make the days of other weeks.
INSERT INTO eaten SELECT 100+n,'diary-owner',date '2021-02-20'+n,18,30,0,NULL,'Dinner',NULL,1,NULL,1750+10*n,NULL,-20000+n,false
 FROM generate_series(0,24) n WHERE date '2021-02-20'+n NOT IN ('2021-03-09','2021-03-10','2021-03-08');
INSERT INTO eaten SELECT 200+n,'diary-friend',date '2021-02-25'+n,18,30,0,NULL,'Dinner',NULL,1,NULL,2600-5*n,NULL,-20000+n,false
 FROM generate_series(0,19) n;
-- Every one of these foods on three days, so that more are usual than the answer has room for.
INSERT INTO eaten SELECT 300+10*n+d,'diary-owner',date '2021-03-11'+d,8,30,n,(3100+n)::text,'Marrowby '||n,'Piece',1,50,50+n,NULL,
 -6000+1440*d+n,false FROM generate_series(1,4) n CROSS JOIN generate_series(1,3) d;
-- More foods than the app lists as recent.
INSERT INTO eaten SELECT 400+n,'diary-owner','2021-03-14',15,n,0,(3100+n)::text,'Marrowby '||n,'Piece',1,50,50+n,NULL,-500+n,false
 FROM generate_series(5,14) n;
-- One meal of the friend, again and again, which fills both windows of recent foods.
INSERT INTO eaten SELECT 1000+n,'diary-friend','2021-01-03',n/60,n%60,0,NULL,'Broth',NULL,1,NULL,12,NULL,-100000+1000*(n/60)-n%60,false
 FROM generate_series(0,70) n;
INSERT INTO eaten SELECT 1100+n,'diary-friend','2021-01-02',n/60,n%60,1,NULL,'Broth',NULL,1,NULL,12,NULL,-100150+n,false FROM generate_series(1,56) n;
INSERT INTO public.nutrition_log_entries(id,user_id,local_date,logged_hour,logged_minute,sort_order,entry_kind,food_id,food_name,brand,
 serving_label,serving_quantity,gram_weight,calories_kcal,protein_g,carbs_g,fat_g,fiber_g,volume_ml,deleted_at,created_at,updated_at)
SELECT ('e1660000-0000-4000-8000-00000000'||lpad(e.n::text,4,'0'))::uuid,e.owner,e.day,e.hour,e.minute,e.sort,
 CASE WHEN e.food IS NULL THEN 'quick_add' ELSE 'food' END,f.id,e.name,f.brand,e.label,e.quantity,e.grams,e.kcal,round(e.kcal/20,2),
 round(e.kcal/10,2),round(e.kcal/40,2),round(e.kcal/80,2),e.volume,CASE WHEN e.deleted THEN t.at END,t.at,t.at
FROM eaten e LEFT JOIN public.nutrition_foods f ON f.id=('f1660000-0000-4000-8000-00000000'||e.food)::uuid
CROSS JOIN LATERAL (SELECT timestamp '2021-03-17 12:00'+e.made*interval '1 minute' AS at) t;

INSERT INTO public.nutrition_water_logs(id,user_id,local_date,logged_hour,logged_minute,volume_ml,client_request_id,deleted_at,created_at,updated_at)
SELECT ('a1660000-0000-4000-8000-00000000000'||w.n)::uuid,w.owner,'2021-03-17',w.hour,w.minute,w.ml,w.request,
 CASE WHEN w.deleted THEN w.made END,w.made,w.made FROM (VALUES
 (1,'diary-owner',9,0,250.5,'first glass',false,timestamp '2021-03-17 09:10'),
 (2,'diary-owner',9,0,200,NULL,false,'2021-03-17 09:00'),
 (3,'diary-owner',7,45,300,NULL,false,'2021-03-17 10:00'),
 (4,'diary-owner',11,0,777,NULL,true,'2021-03-17 11:00'),
 (5,'diary-friend',9,0,150,NULL,false,'2021-03-17 09:00')) w(n,owner,hour,minute,ml,request,deleted,made);
INSERT INTO public.nutrition_days(user_id,local_date,status,notes,created_at,updated_at) VALUES
 ('diary-owner','2021-03-17','normal','Slept well',now(),now()),('diary-owner','2021-03-10','fasting',NULL,now(),now()),
 ('diary-owner','2021-03-08','incomplete','Only lunch',now(),now()),('diary-friend','2021-03-17','fasting','Hidden note of the friend',now(),now());

-- Weights. A first one in Kamille, here a deleted one, ends those of other apps, except
-- in old rows without an origin. On one day the last correction wins, and another app never.
CREATE TEMP TABLE weighed(n int,owner text,at timestamp,made timestamp,origin text,provider text,name text,kind text,value numeric,deleted boolean);
INSERT INTO weighed VALUES
 (1,'diary-owner','2021-02-20 06:00','2021-02-20 06:00','whoop','whoop','Weight','weight',63.2,false),
 (2,'diary-owner','2021-02-21 08:00','2021-02-21 08:00','kamille',NULL,'Weight','weight',50,true),
 (3,'diary-owner','2021-02-21 20:00','2021-02-21 20:00','whoop','whoop','Weight','weight',99,false),
 (4,'diary-owner','2021-02-24 08:00','2021-02-24 08:00','kamille',NULL,E'\u00a0weight ','weight',62.9,false),
 (5,'diary-owner','2021-03-01 08:00','2021-03-01 08:00','kamille',NULL,'Weight','weight',62.4,false),
 (6,'diary-owner','2021-03-06 08:00','2021-03-06 08:00','kamille',NULL,'Weight','weight',62.1,false),
 (7,'diary-owner','2021-03-11 08:00','2021-03-11 08:00','kamille',NULL,'Weight','weight',61.7,false),
 (8,'diary-owner','2021-03-15 08:00','2021-03-15 08:00',NULL,'hevy','Weight','weight',61.6,false),
 (9,'diary-owner','2021-03-17 09:00','2021-03-17 09:00','kamille',NULL,'Weight','weight',61.9,false),
 (10,'diary-owner','2021-03-17 07:00','2021-03-17 09:30','kamille',NULL,'Weight','weight',61.25,false),
 (11,'diary-owner','2021-03-17 10:00','2021-03-17 10:00','hevy','hevy','Weight','weight',98,false),
 (12,'diary-owner','2021-03-17 11:00','2021-03-17 11:00','kamille',NULL,'Lean mass','weight',45,false),
 (13,'diary-friend','2021-02-25 08:00','2021-02-25 08:00','kamille',NULL,'Weight','weight',80,false),
 (14,'diary-friend','2021-03-05 08:00','2021-03-05 08:00','kamille',NULL,'Weight','weight',80.6,false),
 (15,'diary-friend','2021-03-14 08:00','2021-03-14 08:00','kamille',NULL,'Weight','weight',81.1,false),
 -- The newest of the friend, if it were still there.
 (18,'diary-friend','2021-03-16 08:00','2021-03-16 08:00','kamille',NULL,'Weight','weight',55,true),
 (16,'diary-other','2021-03-17 08:00','2021-03-17 08:00','hevy','hevy','Weight','weight',70.4,false),
 (17,'diary-other','2021-03-16 08:00','2021-03-16 08:00','hevy','hevy','Height','length',174.5,false);
INSERT INTO public.fitness_progress_entries(id,user_id,recorded_at,deleted_at,created_at,updated_at,provider_slug,external_id,origin)
SELECT ('b1660000-0000-4000-8000-0000000000'||lpad(n::text,2,'0'))::uuid,owner,at,CASE WHEN deleted THEN made END,made,made,provider,
 CASE WHEN provider IS NOT NULL THEN 'diary-'||n END,origin FROM weighed;
INSERT INTO public.fitness_progress_measurements(entry_id,name,kind,value,unit,created_at)
SELECT ('b1660000-0000-4000-8000-0000000000'||lpad(n::text,2,'0'))::uuid,name,kind,value,CASE kind WHEN 'weight' THEN 'kg' ELSE 'cm' END,made FROM weighed;

-- The plans. The friend's has no check-in yet, and the owner's waits for a decision.
INSERT INTO public.nutrition_profiles(user_id,sex,birth_year,height_cm,activity_level,initial_expenditure_kcal,checkin_day_of_week,
 min_valid_day_kcal,timeline_start_hour,timeline_end_hour,created_at,updated_at) VALUES
 ('diary-owner','female',1988,168.5,'moderate',NULL,3,500,5,22,now(),now()),
 ('diary-friend','male',1979,181,'light',2650,1,800,6,23,now(),now());
INSERT INTO public.nutrition_goals(id,user_id,goal_type,target_rate_pct_per_week,target_weight_kg,started_on,ended_on,is_active,created_at,updated_at) VALUES
 ('c1660000-0000-4000-8000-000000000001','diary-owner','maintain',0,NULL,'2021-01-04','2021-02-20',false,'2021-01-04 08:00','2021-02-20 08:00'),
 ('c1660000-0000-4000-8000-000000000002','diary-owner','lose',0.5,62.5,'2021-02-20','2021-03-08',false,'2021-02-20 08:00','2021-03-08 08:00'),
 ('c1660000-0000-4000-8000-000000000003','diary-owner','lose',0.6,60,'2021-03-08',NULL,true,'2021-03-08 08:00','2021-03-08 08:00'),
 ('c1660000-0000-4000-8000-000000000004','diary-friend','gain',0.25,84,'2021-02-25',NULL,true,'2021-02-25 08:00','2021-02-25 08:00');
INSERT INTO public.nutrition_programs(id,user_id,goal_id,mode,protein_level,macro_split,target_calories_kcal,target_protein_g,target_carbs_g,
 target_fat_g,target_fiber_g,effective_from,is_active,created_at,updated_at)
SELECT ('d1660000-0000-4000-8000-00000000000'||p.n)::uuid,p.owner,('c1660000-0000-4000-8000-00000000000'||p.goal)::uuid,p.mode,
 p.protein,p.split,p.kcal,p.kcal*0.06,p.kcal*0.11,p.kcal*0.035,p.kcal*0.014,p.day,p.active,p.made,p.made FROM (VALUES
 (1,'diary-owner',1,'manual','moderate','balanced',2100,date '2021-01-04',false,timestamp '2021-01-04 08:00'),
 (2,'diary-owner',2,'coached','high','balanced',1900,'2021-03-09',false,'2021-03-09 08:00'),
 (3,'diary-owner',3,'coached','high','low_carb',1850,'2021-03-09',false,'2021-03-09 09:00'),
 (4,'diary-owner',3,'coached','high','balanced',1800,'2021-03-10',true,'2021-03-10 08:00'),
 (5,'diary-friend',4,'coached','moderate','low_fat',2800,'2021-03-01',true,'2021-03-01 08:00')) p(n,owner,goal,mode,protein,split,kcal,day,active,made);
-- One more than the twelve that the website looks back on, with two on the last day.
INSERT INTO public.nutrition_check_ins(id,user_id,program_id,scheduled_for,status,adherence_logged_days,adherence_weigh_in_days,
 previous_expenditure_kcal,new_expenditure_kcal,trend_weight_kg,previous_targets,proposed_targets,applied_targets,decided_at,created_at,updated_at)
SELECT ('71660000-0000-4000-8000-0000000000'||lpad(c.n::text,2,'0'))::uuid,'diary-owner','d1660000-0000-4000-8000-000000000004',c.day,c.status,
 c.n%8,c.n,2200+c.n,2200-c.n,CASE WHEN c.n<>3 THEN 62+c.n/10.0 END,t.old,t.new,
 CASE c.status WHEN 'accepted' THEN t.new WHEN 'pending' THEN NULL ELSE t.old END,
 CASE WHEN c.status<>'pending' THEN c.day+time '09:00'+c.n*interval '1 minute' END,c.day+time '06:00',c.day+time '06:00'
FROM (SELECT n,CASE n WHEN 0 THEN date '2021-03-17' WHEN 13 THEN date '2020-12-23' ELSE date '2021-03-17'-7*n END AS day,
  CASE WHEN n=0 THEN 'pending' ELSE (ARRAY['accepted','kept','skipped'])[1+n%3] END AS status FROM generate_series(0,13) n) c
CROSS JOIN LATERAL (SELECT jsonb_build_object('caloriesKcal',1900+c.n,'proteinG',110,'carbsG',200.5,'fatG',60,'fiberG',27) AS old,
 jsonb_build_object('caloriesKcal',1850+c.n,'proteinG',112,'carbsG',190.5,'fatG',58,'fiberG',26) AS new) t;
-- The bell of the one that waits and of an older one. A decision reads only its own.
INSERT INTO public.notifications(user_id,kind,data,dedupe_key,created_at)
SELECT 'diary-owner','checkInReady',jsonb_build_object('checkInId',id),'check-in:'||id,scheduled_for+time '06:00'
FROM public.nutrition_check_ins WHERE user_id='diary-owner' AND scheduled_for>='2021-03-10';
DROP TABLE eaten,weighed;
