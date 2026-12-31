-- The accounts that were deleted over HTTP are gone from every table: their id,
-- name, address and text, and the ids of their posts and lists.
DO $erased$
DECLARE
 place record;
 left_behind text[]:='{}';
 found boolean;
 control boolean;
 controls integer:=0;
BEGIN
 FOR place IN SELECT c.oid::regclass AS name FROM pg_class c JOIN pg_namespace n ON n.oid=c.relnamespace
   WHERE n.nspname IN ('public','kamille_auth') AND c.relkind='r' ORDER BY c.relname LOOP
   EXECUTE format($sweep$SELECT coalesce(bool_or(t::text LIKE '%%leaving-%%' OR t::text ~ '[acde][45]000000-0000-4000-8000'),false),
     coalesce(bool_or(t::text LIKE '%%sharing-owner%%'),false) FROM %s t$sweep$,place.name) INTO found,control;
   IF found THEN left_behind:=left_behind||place.name::text; END IF;
   controls:=controls+control::integer;
 END LOOP;
 -- The same sweep finds an account that is still there.
 IF controls<10 THEN RAISE EXCEPTION 'The sweep found the control account in % tables only',controls; END IF;
 -- A file is hidden at once, and erased from storage a little later.
 IF left_behind<>ARRAY['storage_erasures','storage_files'] THEN
   RAISE EXCEPTION 'Deleted accounts are still in %',left_behind;
 END IF;
 IF (SELECT count(*) FROM public.storage_files f JOIN public.storage_erasures e ON e.file_id=f.id
      WHERE f.key LIKE 'users/leaving-%' AND f.user_id IS NULL AND f.deleted_reason='account_deleted'
        AND f.deleted_at IS NOT NULL AND e.reason='account_deleted' AND e.keys=ARRAY[f.key])<>2
    OR (SELECT count(*) FROM public.storage_files WHERE key LIKE 'users/leaving-%')<>2 THEN
   RAISE EXCEPTION 'Files of deleted accounts are not all waiting to be erased';
 END IF;
END $erased$;
