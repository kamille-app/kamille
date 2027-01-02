-- Accounts for nutrition_plan_answers.rs: a coached plan whose check-in is due today, the
-- same with too little logged for it, a manual one that started today, one without a plan,
-- one without a plan that measured two heights at one moment, a coached one in a zone that
-- does not exist, one with a goal of zero, and one with two goals and two weights of the
-- same moment. The last two each have a weigh-in that the calculation of the plan cannot
-- use: one from before 1900, and one that is too low for the height and the age. No other
-- test uses or changes them.
-- The app asks the clock which day it is. So every date here is a number of days before
-- today, in a zone where the day has hours left. A second zone is a day ahead of it.
SET timezone='UTC';
CREATE TEMP TABLE clock AS SELECT zone,ahead,(now() AT TIME ZONE zone)::date AS today,
 extract(dow FROM now() AT TIME ZONE zone)::int AS weekday,extract(year FROM now() AT TIME ZONE zone)::int AS year
FROM (SELECT CASE WHEN h<10 THEN 'Etc/GMT+12' WHEN h<21 THEN 'UTC' ELSE 'Etc/GMT+6' END AS zone,
  CASE WHEN h<10 THEN 'Etc/GMT-10' ELSE 'Etc/GMT-14' END AS ahead FROM extract(hour FROM now()) h) zones;
INSERT INTO public."user"(id,name,username,email,email_verified,created_at,updated_at)
SELECT id,'Name of '||id,id,id||'@example.test',true,now(),now()
FROM unnest(ARRAY['plan-coached','plan-holding','plan-manual','plan-none','plan-heights','plan-nowhere','plan-zero','plan-ties','plan-early','plan-small']) id;
INSERT INTO public.account(id,user_id,account_id,provider_id,password,created_at,updated_at)
SELECT u.id,u.id,u.id,'credential',a.password,now(),now()
FROM public."user" u CROSS JOIN public.account a WHERE a.id='auth-parity' AND u.id LIKE 'plan-%';
INSERT INTO public.user_preferences(user_id,preferences,created_at,updated_at)
SELECT p.id,jsonb_build_object('timezone',CASE p.id WHEN 'plan-manual' THEN ahead WHEN 'plan-nowhere' THEN 'Example/Nowhere' ELSE zone END),now(),now()
FROM clock CROSS JOIN (VALUES ('plan-coached'),('plan-holding'),('plan-manual'),('plan-none'),('plan-nowhere'),('plan-zero'),('plan-ties'),('plan-early'),('plan-small')) p(id);

-- Nobody counts as older than 90. So three of the ages stay the same where one zone is
-- already in the next year and another is not.
INSERT INTO public.nutrition_profiles(user_id,sex,birth_year,height_cm,activity_level,initial_expenditure_kcal,checkin_day_of_week,
 min_valid_day_kcal,timeline_start_hour,timeline_end_hour,created_at,updated_at)
SELECT p.owner,p.sex,year-p.age,p.cm,p.activity,p.kcal,weekday,p.least,6,p.until,now(),now() FROM clock CROSS JOIN (VALUES
 ('plan-coached','male',95,183,'light',NULL,600,22),('plan-holding','female',35,170,'active',NULL,500,22),
 ('plan-manual','female',29,164.5,'sedentary',1700,500,23),('plan-nowhere','female',94,166,'light',NULL,500,22),
 ('plan-zero','male',93,179,'light',NULL,500,22),('plan-ties','female',92,168,'light',NULL,500,22)) p(owner,sex,age,cm,activity,kcal,least,until);
INSERT INTO public.nutrition_goals(id,user_id,goal_type,target_rate_pct_per_week,target_weight_kg,started_on,ended_on,is_active,created_at,updated_at)
SELECT ('c1670000-0000-4000-8000-00000000000'||g.n)::uuid,g.owner,g.kind,g.rate,g.target,today-g.since,today-g.until,g.until IS NULL,
 today-g.since+time '08:00',today-g.since+time '08:00' FROM clock CROSS JOIN (VALUES
 (1,'plan-coached','lose',0.5,76,20,NULL),(2,'plan-manual','gain',0.25,61,60,18),(3,'plan-manual','lose',0.5,59.5,18,NULL),
 (4,'plan-holding','lose',0.5,64,10,NULL),(5,'plan-nowhere','maintain',0,NULL,0,NULL),(6,'plan-zero','lose',0.5,0,0,NULL),
 -- Of the same moment. Their ids say the order, not which was saved first.
 (8,'plan-ties','gain',0.25,75,12,6),(7,'plan-ties','lose',0.5,65,12,6),(9,'plan-ties','maintain',0,NULL,0,NULL)
 ) g(n,owner,kind,rate,target,since,until);
-- A new plan waits a week for its first check-in, and one whose weekday is over comes at once.
-- So a plan without a decision started today or is due today. Any other number of days would
-- give another date on some weekdays.
INSERT INTO public.nutrition_programs(id,user_id,goal_id,mode,protein_level,macro_split,target_calories_kcal,target_protein_g,target_carbs_g,
 target_fat_g,target_fiber_g,effective_from,is_active,created_at,updated_at)
SELECT ('d1670000-0000-4000-8000-00000000000'||p.n)::uuid,p.owner,('c1670000-0000-4000-8000-00000000000'||p.goal)::uuid,p.mode,'high','balanced',
 p.kcal,p.kcal*0.06,p.kcal*0.11,p.kcal*0.035,p.kcal*0.014,today-p.since,true,today-p.since+time '08:00',today-p.since+time '08:00'
FROM clock CROSS JOIN (VALUES (1,'plan-coached',1,'coached',2100,20),(2,'plan-manual',3,'manual',1500,0),
 (3,'plan-holding',4,'coached',1900,10),(4,'plan-nowhere',5,'coached',1950,0),(5,'plan-zero',6,'manual',2150,0),
 (6,'plan-ties',9,'manual',2050,0)) p(n,owner,goal,mode,kcal,since);
-- The last decision is two weeks old, and the next one is for today.
INSERT INTO public.nutrition_check_ins(id,user_id,program_id,scheduled_for,status,adherence_logged_days,adherence_weigh_in_days,
 previous_expenditure_kcal,new_expenditure_kcal,trend_weight_kg,previous_targets,proposed_targets,applied_targets,decided_at,created_at,updated_at)
SELECT '71670000-0000-4000-8000-000000000001','plan-coached','d1670000-0000-4000-8000-000000000001',today-14,'kept',6,3,2400,2380,82.1,t,t,t,
 today-14+time '09:00',today-14+time '06:00',today-14+time '09:00' FROM clock
CROSS JOIN (SELECT '{"caloriesKcal":2100,"proteinG":126,"carbsG":231,"fatG":73.5,"fiberG":29.4}'::jsonb AS t) targets;

-- Today's food counts only where the day is over, which is in the zone ahead.
INSERT INTO public.nutrition_log_entries(user_id,local_date,logged_hour,entry_kind,food_name,calories_kcal,protein_g,carbs_g,fat_g,fiber_g,created_at,updated_at)
SELECT o.id,today-n,12,'quick_add','Dinner',o.kcal+10*n,90,200,60,25,today-n+time '12:00',today-n+time '12:00'
FROM clock CROSS JOIN generate_series(0,24) n CROSS JOIN (VALUES ('plan-coached',2000),('plan-manual',950)) o(id,kcal) WHERE n<>5;
INSERT INTO public.nutrition_days(user_id,local_date,status,created_at,updated_at)
SELECT 'plan-coached',today-d.ago,d.status,now(),now() FROM clock CROSS JOIN (VALUES (5,'fasting'),(6,'incomplete')) d(ago,status);
CREATE TEMP TABLE weighed(n int,owner text,ago int,name text,kind text,value numeric);
INSERT INTO weighed VALUES (1,'plan-coached',20,'Weight','weight',83),(2,'plan-coached',13,'Weight','weight',82.4),
 (3,'plan-coached',8,'Weight','weight',82),(4,'plan-coached',3,'Weight','weight',81.5),(5,'plan-coached',1,'Weight','weight',81.2),
 (6,'plan-manual',19,'Weight','weight',60.3),(7,'plan-manual',12,'Weight','weight',59.1),(8,'plan-manual',5,'Weight','weight',58.8),
 (9,'plan-manual',1,'Weight','weight',58.6),(10,'plan-none',2,'Height','length',171),(11,'plan-none',1,'Height','length',172.5),
 (14,'plan-holding',9,'Weight','weight',66),
 (15,'plan-holding',1,'Weight','weight',67),(12,'plan-heights',1,'Height','length',180),(13,'plan-heights',1,'Height','length',181),
 -- Of two weights of one moment the lower one counts.
 (16,'plan-ties',9,'Weight','weight',71),(17,'plan-ties',9,'Weight','weight',69),(18,'plan-ties',2,'Weight','weight',70),
 (19,'plan-ties',2,'Weight','weight',72);
INSERT INTO public.fitness_progress_entries(id,user_id,recorded_at,created_at,updated_at,origin)
SELECT ('b1670000-0000-4000-8000-0000000000'||lpad(n::text,2,'0'))::uuid,owner,today-ago+time '06:00',today-ago+time '06:00',
 today-ago+time '06:00','kamille' FROM clock CROSS JOIN weighed;
INSERT INTO public.fitness_progress_measurements(entry_id,name,kind,value,unit,created_at)
SELECT ('b1670000-0000-4000-8000-0000000000'||lpad(n::text,2,'0'))::uuid,name,kind,value,CASE kind WHEN 'weight' THEN 'kg' ELSE 'cm' END,now() FROM weighed;
-- Apart from the first weigh-in the one is the same as plan-holding.
INSERT INTO public.nutrition_profiles(user_id,sex,birth_year,height_cm,activity_level,checkin_day_of_week,
 min_valid_day_kcal,timeline_start_hour,timeline_end_hour,created_at,updated_at)
SELECT p.owner,'female',year-p.age,p.cm,p.activity,weekday,500,6,22,now(),now()
FROM clock CROSS JOIN (VALUES ('plan-early',35,170,'active'),('plan-small',95,50,'light')) p(owner,age,cm,activity);
INSERT INTO public.nutrition_goals(id,user_id,goal_type,target_rate_pct_per_week,target_weight_kg,started_on,is_active,created_at,updated_at)
SELECT g.id::uuid,g.owner,g.kind,g.rate,g.target,today-10,true,today-10+time '08:00',today-10+time '08:00' FROM clock CROSS JOIN (VALUES
 ('c1670000-0000-4000-8000-000000000011','plan-early','lose',0.5,64),
 ('c1670000-0000-4000-8000-000000000012','plan-small','maintain',0,NULL)) g(id,owner,kind,rate,target);
INSERT INTO public.nutrition_programs(id,user_id,goal_id,mode,protein_level,macro_split,target_calories_kcal,target_protein_g,target_carbs_g,
 target_fat_g,target_fiber_g,effective_from,is_active,created_at,updated_at)
SELECT replace(g.id::text,'c167','d167')::uuid,g.user_id,g.id,'coached','high','balanced',1900,114,209,66.5,26.6,today-10,true,
 today-10+time '08:00',today-10+time '08:00' FROM clock CROSS JOIN public.nutrition_goals g WHERE g.user_id IN ('plan-early','plan-small');
INSERT INTO weighed VALUES (21,'plan-early',64000,'Weight','weight',70),(22,'plan-early',9,'Weight','weight',66),
 (23,'plan-early',1,'Weight','weight',67),(24,'plan-small',9,'Weight','weight',5);
INSERT INTO public.fitness_progress_entries(id,user_id,recorded_at,created_at,updated_at,origin)
SELECT ('b1670000-0000-4000-8000-0000000000'||n)::uuid,owner,today-ago+time '06:00',today+time '00:00',today+time '00:00','kamille'
FROM clock CROSS JOIN weighed WHERE n>20;
INSERT INTO public.fitness_progress_measurements(entry_id,name,kind,value,unit,created_at)
SELECT ('b1670000-0000-4000-8000-0000000000'||n)::uuid,name,kind,value,'kg',now() FROM weighed WHERE n>20;
DROP TABLE clock,weighed;
-- With one more weight, the check-in of this account cannot be saved, so its plan cannot be
-- shown either. The jobs run this file more than once.
ALTER TABLE public.nutrition_check_ins DROP CONSTRAINT IF EXISTS plan_answers,
 ADD CONSTRAINT plan_answers CHECK (user_id<>'plan-holding' OR adherence_weigh_in_days<3);
