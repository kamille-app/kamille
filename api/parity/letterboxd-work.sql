BEGIN;
INSERT INTO public."user"(id,name,email,email_verified,created_at,updated_at)
 VALUES('lb','Fixture','lb@example.invalid',true,now(),now());
INSERT INTO public.watching_imports(id,user_id,status,counts,created_at,updated_at)
 VALUES('00000000-0000-4000-8000-000000000001','lb','matching','{"ignoredFiles":3}',now(),now());
INSERT INTO public.watching_import_films(import_id,key,position,payload,favourite_position)
 SELECT id,'movie',1,jsonb_build_object('name','Two','year',2001,'liked',true,'watchedOnly',false,'shelfRating',7,
   'logs',(SELECT jsonb_agg(jsonb_build_object('externalId','diary-'||i,'watchedOn','2026-01-02','rating',6,
      'review','Good','source','diary','rewatch',i>1,'tags',jsonb_build_array('movie'))) FROM generate_series(1,251) i)),1
 FROM public.watching_imports WHERE user_id='lb';
SET LOCAL ROLE km_test_worker;
DO $test$
DECLARE ref uuid:='00000000-0000-4000-8000-000000000001'; d jsonb; f uuid; stamp timestamp; hit jsonb;
BEGIN
 ASSERT public.kamille_worker_film_next('other',ref) IS NULL;
 d:=public.kamille_worker_film_next('lb',ref);
 f:=(d->>'film')::uuid; stamp:=(d->>'stamp')::timestamp;
 ASSERT d->>'title'='Two' AND d->>'owned' IS NULL;
 ASSERT public.kamille_worker_film_next('lb',ref) IS NULL;
 ASSERT (public.kamille_worker_film_finish('lb',ref,NULL,NULL,false)->>'wait')::bigint>0;
 hit:='{"searched":true,"decision":"matched","hits":[{"kind":"movie","tmdb":99999999,"title":"Two","year":2001,"date":"2001-03-04"}],"picks":[{"kind":"movie","tmdb":99999999}]}';
 ASSERT NOT public.kamille_worker_film_match('lb',ref,f,stamp-interval '1 second',hit);
 ASSERT public.kamille_worker_film_match('lb',ref,f,stamp,hit);
 ASSERT NOT public.kamille_worker_film_match('lb',ref,f,stamp,hit);
 ASSERT public.kamille_worker_film_finish('lb',ref,NULL,NULL,false)='{"preview":true}';
 ASSERT public.kamille_worker_film_apply('lb',ref,1)=0;
END $test$;
RESET ROLE;
UPDATE public.watching_imports SET status='running',confirm_generation=1 WHERE user_id='lb';
SET LOCAL ROLE km_test_worker;
DO $test$
DECLARE ref uuid:='00000000-0000-4000-8000-000000000001';
BEGIN
 ASSERT public.kamille_worker_film_apply('lb',ref,0)=0;
 ASSERT public.kamille_worker_film_apply('lb',ref,1)=1;
 ASSERT public.kamille_worker_film_finish('lb',ref,1,NULL,false) ? 'wait';
END $test$;
RESET ROLE;
DO $test$
BEGIN
 ASSERT (SELECT count(*)=250 FROM public.watch_logs WHERE user_id='lb');
END $test$;
SET LOCAL ROLE km_test_worker;
DO $test$
DECLARE ref uuid:='00000000-0000-4000-8000-000000000001';
BEGIN
 ASSERT public.kamille_worker_film_apply('lb',ref,1)=1;
 ASSERT public.kamille_worker_film_finish('lb',ref,1,NULL,true)->>'status'='done';
 ASSERT public.kamille_worker_film_finish('lb',ref,1,NULL,true) IS NULL;
END $test$;
RESET ROLE;
DO $test$
BEGIN
 ASSERT (SELECT count(*)=251 FROM public.watch_logs WHERE user_id='lb');
 ASSERT (SELECT count(*)=1 FROM public.notifications WHERE user_id='lb');
 ASSERT (SELECT summary->>'added'='1' AND summary->>'ignoredFiles'='3' FROM public.watching_imports WHERE user_id='lb');
 ASSERT (SELECT favourite_position=1 AND liked AND rating=7 AND visibility='private' FROM public.watch_entries WHERE user_id='lb');
END $test$;
UPDATE public.watch_logs SET deleted_at=now() WHERE user_id='lb' AND external_id='diary-1';
UPDATE public.watch_entries SET rating=9 WHERE user_id='lb';
INSERT INTO public.watching_imports(id,user_id,status,counts,created_at,updated_at)
 VALUES('00000000-0000-4000-8000-000000000002','lb','matching','{}',now(),now());
INSERT INTO public.watching_import_films(import_id,key,position,payload) VALUES('00000000-0000-4000-8000-000000000002','changed',1,
  '{"name":"Renamed","year":2019,"liked":false,"watchedOnly":false,"shelfRating":2,"logs":[{"externalId":"diary-1"}]}');
SET LOCAL ROLE km_test_worker;
DO $test$
DECLARE ref uuid:='00000000-0000-4000-8000-000000000002'; d jsonb;
BEGIN
 d:=public.kamille_worker_film_next('lb',ref);
 ASSERT d->>'owned' IS NOT NULL;
 ASSERT public.kamille_worker_film_match('lb',ref,(d->>'film')::uuid,(d->>'stamp')::timestamp,
  jsonb_build_object('decision','matched','picks',jsonb_build_array(jsonb_build_object('id',d->>'owned'))));
 ASSERT public.kamille_worker_film_finish('lb',ref,NULL,NULL,false)='{"preview":true}';
END $test$;
RESET ROLE;
UPDATE public.watching_imports SET status='running',confirm_generation=1 WHERE user_id='lb' AND status='preview';
SET LOCAL ROLE km_test_worker;
SELECT public.kamille_worker_film_apply('lb','00000000-0000-4000-8000-000000000002',1);
SELECT public.kamille_worker_film_finish('lb','00000000-0000-4000-8000-000000000002',1,NULL,false);
RESET ROLE;
DO $test$
BEGIN
 ASSERT (SELECT count(*)=251 AND count(deleted_at)=1 FROM public.watch_logs WHERE user_id='lb');
 ASSERT (SELECT rating=9 AND liked AND favourite_position=1 FROM public.watch_entries WHERE user_id='lb');
 ASSERT (SELECT summary->>'already'='1' FROM public.watching_imports WHERE id='00000000-0000-4000-8000-000000000002');
END $test$;
ROLLBACK;
