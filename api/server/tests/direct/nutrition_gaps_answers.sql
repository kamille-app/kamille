-- One account for nutrition_gaps_answers.rs, with meals whose amounts are no numbers, beside
-- good ones. These columns take `NaN`. Those for water do not, because of their upper limit.
-- All dates are fixed, in the spring of 2021. No other test uses or changes this account.
SET timezone='UTC';
INSERT INTO public."user"(id,name,username,email,email_verified,created_at,updated_at)
 VALUES ('gaps-owner','Name of gaps-owner','gaps-owner','gaps-owner@example.test',true,now(),now());
INSERT INTO public.account(id,user_id,account_id,provider_id,password,created_at,updated_at)
 SELECT 'gaps-owner','gaps-owner','gaps-owner','credential',password,now(),now() FROM public.account WHERE id='auth-parity';
INSERT INTO public.user_preferences(user_id,fitness_weight_unit,preferences,created_at,updated_at)
 VALUES ('gaps-owner','kg','{"timezone":"UTC","nutrition":{"fluidGoalMl":2200}}',now(),now());
-- Monday has a bad meal beside a good one, Tuesday nothing else, Wednesday a day without a fault.
INSERT INTO public.nutrition_log_entries(id,user_id,local_date,logged_hour,sort_order,entry_kind,food_name,serving_label,serving_quantity,
 gram_weight,calories_kcal,protein_g,carbs_g,fat_g,fiber_g,volume_ml,created_at,updated_at)
SELECT ('e1710000-0000-4000-8000-00000000000'||n)::uuid,'gaps-owner',day,hour,0,'food',name,'Bowl',quantity,grams,kcal,protein,carbs,fat,fiber,ml,
 day+time '12:00',day+time '12:00'
FROM (VALUES
 (1,date '2021-05-10',8,'Porridge',1.5::numeric,120::numeric,423::numeric,21.15::numeric,42.3::numeric,10.58::numeric,5.29::numeric,NULL::numeric),
 (2,'2021-05-10',9,'Nothing set','NaN','NaN','NaN','NaN','NaN','NaN','NaN','NaN'),
 (3,'2021-05-10',10,'Half set',2,250,112.5,'NaN',11.25,2.83,1.4,246.3),
 (4,'2021-05-11',9,'Nothing set',1,100,'NaN','NaN','NaN','NaN','NaN',NULL),
 (5,'2021-05-12',8,'Soup',1,300,210,9,30,6,4,200)
) m(n,day,hour,name,quantity,grams,kcal,protein,carbs,fat,fiber,ml);
INSERT INTO public.nutrition_water_logs(id,user_id,local_date,logged_hour,logged_minute,volume_ml,created_at,updated_at) VALUES
 ('a1710000-0000-4000-8000-000000000001','gaps-owner','2021-05-10',7,30,300.5,'2021-05-10','2021-05-10');
-- With a plan, the week shows what was eaten.
INSERT INTO public.nutrition_profiles(user_id,sex,birth_year,height_cm,activity_level,initial_expenditure_kcal,checkin_day_of_week,
 min_valid_day_kcal,timeline_start_hour,timeline_end_hour,created_at,updated_at) VALUES
 ('gaps-owner','female',1990,168,'light',2050,1,800,6,22,'2021-05-01','2021-05-01');
INSERT INTO public.nutrition_goals(id,user_id,goal_type,target_rate_pct_per_week,target_weight_kg,started_on,is_active,created_at,updated_at)
 VALUES ('c1710000-0000-4000-8000-000000000001','gaps-owner','maintain',0,64,'2021-05-01',true,'2021-05-01','2021-05-01');
INSERT INTO public.nutrition_programs(id,user_id,goal_id,mode,protein_level,macro_split,effective_from,target_calories_kcal,target_protein_g,
 target_carbs_g,target_fat_g,target_fiber_g,is_active,created_at,updated_at) VALUES
 ('d1710000-0000-4000-8000-000000000001','gaps-owner','c1710000-0000-4000-8000-000000000001','manual','moderate','balanced','2021-05-01',
  2100,110.5,230,80,30,true,'2021-05-01','2021-05-01');
