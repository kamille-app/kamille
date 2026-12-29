-- Run on the queue fixture only. Simulate an external answer while the
-- recipient overrides the selection, a failed upload and a successful copy.
BEGIN;
SET TIME ZONE 'UTC';
INSERT INTO public.nutrition_log_entries(user_id,local_date,logged_hour,entry_kind,food_name,
 calories_kcal,protein_g,carbs_g,fat_g,fiber_g,created_at,updated_at,deleted_at)
VALUES ('probe',current_date,12,'quick_add','Aqua Lemon',200,10,25,5,1,now(),now(),NULL),
 ('probe',current_date,12,'quick_add','Deleted',200,10,25,5,1,now(),now(),now()),
 ('probe',current_date,12,'food','Recipe',200,10,25,5,1,now(),now(),NULL);
SET LOCAL ROLE km_test_worker;
DO $test$
DECLARE
 batch jsonb;
 item record;
 match_id uuid;
 pending record;
 photo record;
 meta jsonb:='{"small":128,"medium":140,"width":25,"height":23,"size":500,"bucket":"test","region":"local","httpBase":"https://example.invalid/","address":"https://images.openfoodfacts.org/123.jpg"}';
 product jsonb:='{"code":"12345678","name":"Lemon","imageUrl":"https://images.openfoodfacts.org/123.jpg"}';
BEGIN
 SELECT jsonb_agg(jsonb_build_object('id',entry,'key',lower(food->>'foodName'),'name',food->>'foodName','looking',true))
 INTO batch FROM public.kamille_worker_food_entries() WHERE food->>'foodName' IN ('Aqua Lemon','Deleted','Recipe');
 IF jsonb_array_length(batch)<>3 OR public.kamille_worker_food_keys(batch)<>2 OR public.kamille_worker_food_keys(batch)<>0
 THEN RAISE EXCEPTION 'Unexpected key count'; END IF;
 SELECT * INTO STRICT item FROM public.kamille_worker_picture_lookup();
 IF item.term<>'Aqua Lemon' THEN RAISE EXCEPTION 'Recipe or deleted entry leaked'; END IF;
 IF public.kamille_worker_picture_gate('read','claim',0)<>0 OR public.kamille_worker_picture_gate('read','claim',0)<>-1
  OR public.kamille_worker_picture_gate('search','claim',0)<>0 OR public.kamille_worker_picture_gate('search','claim',0)<>-1
  OR public.kamille_worker_picture_gate('search','busy',0)<>60
  OR public.kamille_worker_picture_gate('read','limited',5000)<>1800
  OR public.kamille_worker_picture_gate('image','claim',0)<>0
  OR public.kamille_worker_picture_gate('image','limited',0)<>600
 THEN RAISE EXCEPTION 'Request spacing or cooldown mismatch'; END IF;
 IF public.kamille_worker_picture_match(item.actor,item.identity_key,item.stamp-interval '1 second',product,0,false) IS NOT NULL
 THEN RAISE EXCEPTION 'Stale lookup applied'; END IF;
 match_id:=public.kamille_worker_picture_match(item.actor,item.identity_key,item.stamp,product,0,false);
 SELECT * INTO STRICT photo FROM public.kamille_worker_picture_due(match_id);
 IF photo.id<>match_id OR photo.code<>'12345678' THEN RAISE EXCEPTION 'Wrong picture'; END IF;
 SELECT * INTO STRICT pending FROM public.kamille_worker_picture_reserve(photo.id,photo.stamp,meta);
 IF public.kamille_worker_picture_save(photo.id,photo.stamp-interval '1 second',pending.token,meta)
 THEN RAISE EXCEPTION 'Stale upload applied'; END IF;
 SELECT * INTO STRICT pending FROM public.kamille_worker_picture_reserve(photo.id,photo.stamp,meta);
 IF NOT public.kamille_worker_picture_save(photo.id,photo.stamp,pending.token,meta)
   OR public.kamille_worker_picture_save(photo.id,photo.stamp,pending.token,meta)
 THEN RAISE EXCEPTION 'Upload was not applied exactly once'; END IF;
 PERFORM public.kamille_worker_picture_retry(photo.id,photo.stamp,'gone',0);
END $test$;
RESET ROLE;
DO $check$
BEGIN
 IF NOT EXISTS(SELECT FROM public.nutrition_food_pictures p JOIN public.storage_files f ON p.file_id=f.id
   WHERE p.code='12345678' AND p.status='stored' AND f.status='verified' AND f.user_id IS NULL
   AND (SELECT count(*) FROM public.storage_file_variants WHERE file_id=f.id)=2 AND f.is_public AND f.key LIKE 'catalog/food-pictures/%-12345678.webp' AND p.width=25)
  OR (SELECT count(*) FROM public.storage_erasures WHERE keys[1] LIKE 'catalog/food-pictures/%-12345678.webp')<>1
  OR EXISTS(SELECT FROM public.nutrition_user_food_pictures WHERE food_key='deleted')
  OR NOT EXISTS(SELECT FROM public.nutrition_user_food_pictures WHERE food_key='recipe' AND lookup_status='skipped')
 THEN RAISE EXCEPTION 'Unsafe picture state'; END IF;
END $check$;
ROLLBACK;

-- Leave the provider gate closed for the real Rust consumer. It assigns
-- keys but must make no network request for this synthetic tick.
INSERT INTO public.kamille_food_picture_gate(host,paused) VALUES('api',now()+interval '1 day');
INSERT INTO public.nutrition_user_food_pictures(user_id,food_key,search_name)
VALUES ('probe','aqua lemon','Aqua Lemon');
