-- WHOOP days as they were filed by the day on which a cycle began, and what
-- the wake-day rule makes of them. api/server/src/public/week/whoop_days.rs then reads the result.
-- Run from the repository root on a disposable, migrated database.
\set cases `cat api/parity/whoop-days.json`
-- The dates must not depend on the zone of the session.
SET timezone='Asia/Tokyo';
INSERT INTO public."user"(id,name,email,created_at,updated_at)
 SELECT id,id,id||'@example.invalid',now(),now() FROM unnest(ARRAY['whoop-week','whoop-cases']) id;
INSERT INTO public.integration_providers(slug,display_name,category,auth_type,created_at,updated_at)
 VALUES('whoop','Whoop','fitness','oauth',now(),now()) ON CONFLICT DO NOTHING;
INSERT INTO public.integration_accounts(user_id,provider_slug,status,created_at,updated_at)
 VALUES('whoop-week','whoop','connected',now(),now());
-- Nights in New York, four days earlier so that all are in the week of December 14.
INSERT INTO public.whoop_cycles(user_id,external_id,start_time,end_time,timezone_offset,local_date,strain_state,strain,step_count,
  sleep_end,recovery_score,naps,created_at,updated_at)
SELECT 'whoop-week','night-'||n,start_at-interval '4 days',((c#>>'{cycle,end}')::timestamptz AT TIME ZONE 'UTC')-interval '4 days',
  '-05:00',(start_at-interval '4 days 5 hours')::date,'SCORED',9+n,1000*n,
  ((c#>>'{sleeps,0,end}')::timestamptz AT TIME ZONE 'UTC')-interval '4 days',49+n,'[{"id":"nap"}]','2026-01-01','2026-01-02'
 FROM jsonb_array_elements(:'cases'::jsonb) WITH ORDINALITY t(c,n),
  LATERAL (SELECT (c#>>'{cycle,start}')::timestamptz AT TIME ZONE 'UTC' AS start_at) s WHERE n<=5;
-- A cycle that began at 23:10 on the 19th and has no sleep yet. By the old rule it
-- hides that day, which is over.
INSERT INTO public.whoop_cycles(user_id,external_id,start_time,timezone_offset,local_date,strain_state,created_at,updated_at)
 VALUES('whoop-week','evening','2026-12-20 04:10','-05:00','2026-12-19','PENDING_SCORE',now(),now());
-- Every case, with the last sleep that is not a nap, and a date that is wrong.
INSERT INTO public.whoop_cycles(user_id,external_id,start_time,timezone_offset,local_date,strain_state,sleep_end,created_at,updated_at)
SELECT 'whoop-cases',c->>'name',(c#>>'{cycle,start}')::timestamptz AT TIME ZONE 'UTC',c#>>'{cycle,timezone_offset}','2020-01-01','SCORED',
  (SELECT max((s->>'end')::timestamptz AT TIME ZONE 'UTC') FROM jsonb_array_elements(c->'sleeps') s WHERE s->>'nap'='false'),now(),now()
 FROM jsonb_array_elements(:'cases'::jsonb) c;

CREATE TEMP TABLE filed AS SELECT id,local_date,to_jsonb(c)-'local_date' AS rest FROM public.whoop_cycles c;
DO $before$ BEGIN
 -- The 15th has two cycles, of which one is hidden, and the 18th has none.
 ASSERT (SELECT array_agg(extract(day FROM local_date)::int ORDER BY external_id)=ARRAY[15,15,16,17,19]
   FROM public.whoop_cycles WHERE user_id='whoop-week' AND external_id LIKE 'night-%');
END $before$;
UPDATE public.whoop_cycles
   SET local_date=public.kamille_whoop_day(start_time,sleep_end,timezone_offset)
 WHERE local_date IS DISTINCT FROM public.kamille_whoop_day(start_time,sleep_end,timezone_offset);
CREATE TEMP TABLE moved AS SELECT id,xmin::text AS version,to_jsonb(c) AS whole FROM public.whoop_cycles c;
SELECT set_config('test.cases',:'cases',false) \g /dev/null
DO $after$ DECLARE wrong jsonb; BEGIN
 ASSERT (SELECT array_agg(extract(day FROM local_date)::int ORDER BY external_id)=ARRAY[15,16,17,18,19]
   FROM public.whoop_cycles WHERE user_id='whoop-week' AND external_id LIKE 'night-%');
 -- Three of the five nights, and the evening.
 ASSERT (SELECT array_agg(external_id ORDER BY external_id)=ARRAY['evening','night-2','night-3','night-4']
   FROM public.whoop_cycles c JOIN filed f USING(id) WHERE c.user_id='whoop-week' AND c.local_date<>f.local_date);
 ASSERT (SELECT local_date='2026-12-20' FROM public.whoop_cycles WHERE user_id='whoop-week' AND external_id='evening');
 SELECT jsonb_agg(jsonb_build_array(c.external_id,c.local_date,t->>'day')) INTO wrong
   FROM jsonb_array_elements(current_setting('test.cases')::jsonb) t
   LEFT JOIN public.whoop_cycles c ON c.user_id='whoop-cases' AND c.external_id=t->>'name'
   WHERE c.local_date IS DISTINCT FROM (t->>'day')::date;
 ASSERT wrong IS NULL,wrong::text;
 -- Nothing is deleted and no other column changes, updated_at included.
 ASSERT (SELECT count(*) FROM public.whoop_cycles)=(SELECT count(*) FROM filed);
 ASSERT NOT EXISTS(SELECT FROM filed f LEFT JOIN public.whoop_cycles c USING(id) WHERE to_jsonb(c)-'local_date' IS DISTINCT FROM f.rest);
 ASSERT NOT has_function_privilege('public','public.kamille_whoop_day(timestamp,timestamp,text)','EXECUTE');
END $after$;
UPDATE public.whoop_cycles
   SET local_date=public.kamille_whoop_day(start_time,sleep_end,timezone_offset)
 WHERE local_date IS DISTINCT FROM public.kamille_whoop_day(start_time,sleep_end,timezone_offset);
DO $again$ BEGIN
 ASSERT NOT EXISTS(SELECT FROM moved m FULL JOIN public.whoop_cycles c USING(id)
   WHERE c.xmin::text IS DISTINCT FROM m.version OR to_jsonb(c) IS DISTINCT FROM m.whole);
END $again$;

-- Two cycles that keep one date. On the 14th the last has no value yet.
INSERT INTO public.whoop_cycles(user_id,external_id,start_time,timezone_offset,local_date,strain_state,strain,step_count,recovery_score,created_at,updated_at)
 VALUES('whoop-week','pair-1','2026-12-14 07:00','-05:00','2026-12-14','SCORED',6,6000,56,now(),now()),
 ('whoop-week','pair-2','2026-12-14 20:00','-05:00','2026-12-14','PENDING_SCORE',NULL,NULL,NULL,now(),now()),
 ('whoop-week','pair-3','2026-12-20 07:00','-05:00','2026-12-20','SCORED',6,600,44,now(),now()),
 ('whoop-week','pair-4','2026-12-20 20:00','-05:00','2026-12-20','SCORED',2,70,90,now(),now());
INSERT INTO public.activities(user_id,source,sport,visibility,status,title,start_time,created_at,updated_at)
 SELECT 'whoop-week','manual','run','private','active',day::text,day+time '17:00',now(),now() FROM generate_series('2026-12-14'::timestamp,'2026-12-20','1 day') g(d),
  LATERAL (SELECT d::date AS day) x;
