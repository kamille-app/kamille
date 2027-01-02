-- Nothing that stays may use what api/retired.json names, so that a migration can drop it.
-- Called with -v retired="$(cat api/retired.json)".
SELECT set_config('parity.retired',:'retired',false) IS NOT NULL;
DO $retired$
DECLARE
 list jsonb:=current_setting('parity.retired');
 functions oid[];
 found text[];
BEGIN
 CREATE TEMP TABLE retired_columns ON COMMIT DROP AS
  SELECT v.key AS name,to_regclass('public.'||v.key) AS relation,c.name AS col,a.attnum,
   -- The reader sees nothing else of it.
   NOT EXISTS(SELECT FROM pg_attribute o WHERE o.attrelid=to_regclass('public.'||v.key) AND o.attnum>0
    AND has_column_privilege('kamille_api_reader',o.attrelid,o.attnum,'SELECT') AND NOT v.value ? o.attname) AS whole
  FROM jsonb_each(list->'columns') v
  CROSS JOIN LATERAL jsonb_array_elements_text(v.value) c(name)
  LEFT JOIN pg_attribute a ON a.attrelid=to_regclass('public.'||v.key) AND a.attname=c.name AND NOT a.attisdropped;
 SELECT coalesce(array_agg(p.oid),'{}') INTO functions FROM pg_proc p
  WHERE p.pronamespace='public'::regnamespace AND list->'functions' ? p.proname;
 ASSERT cardinality(functions)=jsonb_array_length(list->'functions'),'a retired function is missing or has two forms';
 ASSERT NOT EXISTS(SELECT FROM retired_columns WHERE attnum IS NULL),'a retired column is missing';

 WITH bodies AS (
  SELECT p.oid::regprocedure::text AS who,
   regexp_replace(regexp_replace(pg_get_functiondef(p.oid),'/\*.*?\*/','','g'),'--[^\n]*','','g') AS body
  FROM pg_proc p WHERE p.pronamespace IN('public'::regnamespace,'kamille_auth'::regnamespace)
   AND p.prokind IN('f','p') AND p.oid<>ALL(functions)
 ), uses AS (
  SELECT who||' names '||f AS use FROM bodies,jsonb_array_elements_text(list->'functions') f WHERE body ~ ('\m'||f||'\M')
  UNION ALL
  SELECT DISTINCT who||' names '||name FROM bodies,retired_columns WHERE body ~ ('\m'||name||'\M') AND (whole OR body ~ ('\m'||col||'\M'))
  UNION ALL
  -- Views, triggers, defaults, constraints and policies, as PostgreSQL itself keeps them.
  SELECT pg_describe_object(d.classid,d.objid,d.objsubid)||' uses '||d.refobjid::regprocedure FROM pg_depend d
   WHERE d.refclassid='pg_proc'::regclass AND d.refobjid=ANY(functions) AND d.deptype<>'e'
  UNION ALL
  SELECT DISTINCT w.ev_class::regclass||' reads '||r.name||'.'||r.col FROM pg_depend d
   JOIN pg_rewrite w ON d.classid='pg_rewrite'::regclass AND w.oid=d.objid
   JOIN retired_columns r ON d.refclassid='pg_class'::regclass AND d.refobjid=r.relation AND (d.refobjsubid=r.attnum OR r.whole)
   WHERE w.ev_class<>r.relation AND w.ev_class NOT IN(SELECT relation FROM retired_columns WHERE whole)
  UNION ALL
  SELECT c.conrelid::regclass||' refers to '||c.confrelid::regclass FROM pg_constraint c
   WHERE c.contype='f' AND c.confrelid IN(SELECT relation FROM retired_columns)
 ) SELECT array_agg(use ORDER BY use) INTO found FROM uses;
 IF found IS NOT NULL THEN
  RAISE EXCEPTION 'Something still uses what is retired: %',found;
 END IF;
END $retired$;
