-- `SELECT setval('refusals',-1)` lets the next change of an import fail, with -2 the next two.
CREATE SEQUENCE refusals MINVALUE -9;
CREATE FUNCTION refuse() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER SET search_path TO 'public' AS $$
BEGIN
 IF nextval('refusals')<=0 THEN RAISE 'not now'; END IF;
 RETURN new;
END $$;
CREATE TRIGGER refuse BEFORE UPDATE ON reading_imports FOR EACH ROW EXECUTE FUNCTION refuse();
CREATE TRIGGER refuse BEFORE UPDATE ON watching_imports FOR EACH ROW EXECUTE FUNCTION refuse();
