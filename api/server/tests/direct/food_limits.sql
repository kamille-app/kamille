-- Three accounts for food_limits.rs, as each may make only so many changes in a minute, with
-- a food to eat, and foods that share a barcode. Those with the higher id come first in the
-- table. Every date of a food is fixed.
INSERT INTO public."user"(id,name,email,email_verified,created_at,updated_at)
SELECT 'food-limits-'||n,'Food limits '||n,'food-limits-'||n||'@example.test',true,now(),now() FROM generate_series(1,3) n;
INSERT INTO public.account(id,user_id,account_id,provider_id,password,created_at,updated_at)
SELECT 'food-limits-'||n,'food-limits-'||n,'food-limits-'||n,'credential',password,now(),now()
FROM public.account, generate_series(1,3) n WHERE id='auth-parity';
INSERT INTO public.nutrition_foods(id,user_id,source,external_id,barcode,name,calories_kcal,protein_g,carbs_g,fat_g,
 fiber_g,servings,created_at,updated_at)
SELECT ('fa110000-0000-4000-8000-0000000000'||n)::uuid,CASE WHEN n IN (11,12) THEN 'food-limits-1' END,
 CASE WHEN n IN (11,12) THEN 'custom' ELSE 'usda' END,CASE WHEN n NOT IN (11,12) THEN 'tie-'||n END,barcode,'Tie '||n,100,10,20,5,2,
 '[{"label":"Cup","gramWeight":50,"isDefault":true}]','2021-02-01','2021-02-01'
FROM (VALUES
 (10,NULL),
 -- Two of the first account, and one that everybody has.
 (12,'40600018'),(11,'40600018'),(20,'40600018'),
 -- Two that everybody has, each with other zeros in front than the package. They can not
 -- have the same.
 (32,'0040600032'),(31,'00040600032'),
 -- One as it is on the package, and one with zeros in front.
 (42,'40600049'),(41,'0040600049')
) f(n,barcode);
