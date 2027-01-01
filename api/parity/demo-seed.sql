-- What is left of `kamille demo-seed` after the account was deleted in the app
-- (stage "erased") and after --remove (stage "removed"). Looks at the text of
-- every row in every table.
SELECT set_config('demo.stage',:'stage',false);
DO $check$
DECLARE place record; found bigint; wanted text;
BEGIN
  IF current_setting('demo.stage') NOT IN ('erased','removed') THEN RAISE EXCEPTION 'Unknown stage'; END IF;
  -- The two invented friends are accounts of their own. They, their posts and
  -- the shared books and films stay until --remove, and name the account nowhere.
  wanted:=CASE current_setting('demo.stage') WHEN 'erased' THEN 'demo-seed-account'
    ELSE 'demo-seed-account|5eedda7a-|@demo\.invalid' END;
  FOR place IN SELECT format('%I.%I',schemaname,tablename) AS name FROM pg_tables
    WHERE schemaname IN ('public','kamille_auth')
      -- The journal of the friends' removal is empty: they have no tasks. The
      -- request to delete the account is itself dropped after ten minutes.
      AND (schemaname,tablename)<>('kamille_auth','erasures')
  LOOP
    EXECUTE format('SELECT count(*) FROM %s x WHERE x::text~$1',place.name) INTO found USING wanted;
    IF found>0 THEN
      RAISE EXCEPTION '% rows of the demo data are left in % (%)',found,place.name,current_setting('demo.stage');
    END IF;
  END LOOP;
  IF current_setting('demo.stage')='erased'
    AND (SELECT count(*) FROM public."user" WHERE email LIKE '%@demo.invalid')<>2 THEN
    RAISE EXCEPTION 'Expected the two friends to outlive the account';
  END IF;
  IF current_setting('demo.stage')='removed' AND (EXISTS (SELECT FROM public.books WHERE hardcover_book_id>=2000000000)
    OR EXISTS (SELECT FROM public.screen_titles WHERE tmdb_id>=2000000000)) THEN
    RAISE EXCEPTION 'Demo books or films are left';
  END IF;
END $check$;
