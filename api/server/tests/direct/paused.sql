-- An account for paused.rs, with something of its own in several parts of Kamille. It has no
-- connected service and no file, so deleting it asks nobody.
SET timezone='UTC';
INSERT INTO public."user"(id,name,username,email,email_verified,created_at,updated_at)
VALUES ('paused-owner','Paused owner','paused_owner','paused-owner@example.test',true,now(),now());
INSERT INTO public.account(id,user_id,account_id,provider_id,password,created_at,updated_at)
SELECT 'paused-owner','paused-owner','paused-owner','credential',password,now(),now() FROM public.account WHERE id='auth-parity';
INSERT INTO public.nutrition_water_logs(user_id,local_date,logged_hour,volume_ml,created_at,updated_at)
VALUES ('paused-owner','2021-05-06',8,250,'2021-05-06','2021-05-06');
INSERT INTO public.task_projects(id,user_id,name,is_inbox,created_at,updated_at)
VALUES ('fa110000-0000-4000-8000-000000000001','paused-owner','Inbox',true,'2021-05-06','2021-05-06');

-- Every row of every table, in one number for each table, without the time at which somebody
-- was last seen. How long requests took is no data of anybody.
CREATE SCHEMA paused_test;
CREATE FUNCTION paused_test.everything() RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog SET timezone='UTC' AS $$
DECLARE place record; one text; found jsonb:='{}';
BEGIN
 FOR place IN SELECT schemaname s,tablename t FROM pg_tables
     WHERE schemaname IN ('public','kamille_auth') AND tablename<>'route_performance' ORDER BY 1,2 LOOP
  EXECUTE format('SELECT count(*)||'' ''||coalesce(md5(string_agg(r,chr(10) ORDER BY r)),'''') FROM
    (SELECT (to_jsonb(x)-''last_active_at'')::text r FROM %I.%I x) rows',place.s,place.t) INTO one;
  found:=found||jsonb_build_object(place.s||'.'||place.t,one);
 END LOOP;
 RETURN found;
END $$;
REVOKE ALL ON FUNCTION paused_test.everything() FROM PUBLIC;
GRANT USAGE ON SCHEMA paused_test TO kamille_parity_auth;
GRANT EXECUTE ON FUNCTION paused_test.everything() TO kamille_parity_auth;
