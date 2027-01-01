-- The travel map. A place is a pin. A mark is a country or state someone ticked
-- without a pin. Positions are kept to a tenth of a degree, about 11 km.
CREATE TABLE public.travel_maps (
    user_id text NOT NULL,
    visibility text DEFAULT 'private'::text NOT NULL,
    CONSTRAINT travel_maps_visibility_check CHECK (visibility IN ('private', 'followers'))
);

CREATE TABLE public.travel_places (
    id uuid NOT NULL,
    user_id text NOT NULL,
    name text NOT NULL,
    country text,
    region text,
    latitude_tenths smallint NOT NULL,
    longitude_tenths smallint NOT NULL,
    year smallint,
    month smallint,
    created_at timestamp without time zone NOT NULL,
    updated_at timestamp without time zone NOT NULL,
    CONSTRAINT travel_places_name_check CHECK (char_length(name) BETWEEN 1 AND 100),
    CONSTRAINT travel_places_country_check CHECK (country COLLATE "C" ~ '^[A-Z]{2}$'),
    CONSTRAINT travel_places_region_check CHECK (region COLLATE "C" ~ '^[A-Z]{2}-[A-Z0-9]{1,3}$'),
    CONSTRAINT travel_places_region_country_check CHECK (region IS NULL OR (country IS NOT NULL AND left(region, 2) = country)),
    CONSTRAINT travel_places_latitude_check CHECK (latitude_tenths BETWEEN -900 AND 900),
    CONSTRAINT travel_places_longitude_check CHECK (longitude_tenths BETWEEN -1800 AND 1800),
    CONSTRAINT travel_places_year_check CHECK (year BETWEEN 1900 AND 2100),
    CONSTRAINT travel_places_month_check CHECK (month IS NULL OR (year IS NOT NULL AND month BETWEEN 1 AND 12))
);

CREATE TABLE public.travel_marks (
    user_id text NOT NULL,
    code text NOT NULL,
    CONSTRAINT travel_marks_code_check CHECK (code COLLATE "C" ~ '^[A-Z]{2}(-[A-Z0-9]{1,3})?$')
);

ALTER TABLE ONLY public.travel_maps
    ADD CONSTRAINT travel_maps_pkey PRIMARY KEY (user_id);
ALTER TABLE ONLY public.travel_places
    ADD CONSTRAINT travel_places_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.travel_marks
    ADD CONSTRAINT travel_marks_pkey PRIMARY KEY (user_id, code);
CREATE INDEX travel_places_user_idx ON public.travel_places USING btree (user_id);
ALTER TABLE ONLY public.travel_maps
    ADD CONSTRAINT travel_maps_user_id_user_id_fk FOREIGN KEY (user_id) REFERENCES public."user"(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.travel_places
    ADD CONSTRAINT travel_places_user_id_user_id_fk FOREIGN KEY (user_id) REFERENCES public."user"(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.travel_marks
    ADD CONSTRAINT travel_marks_user_id_user_id_fk FOREIGN KEY (user_id) REFERENCES public."user"(id) ON DELETE CASCADE;

CREATE FUNCTION public.kamille_api_travel(p_user text, p_operation uuid, p_action text, p_data jsonb) RETURNS jsonb
    LANGUAGE plpgsql SECURITY DEFINER
    SET search_path TO 'pg_catalog', 'pg_temp'
    SET lock_timeout TO '5s'
    AS $$
DECLARE
  v_now timestamp := date_trunc('milliseconds', clock_timestamp() AT TIME ZONE 'UTC');
  v_id uuid;
BEGIN
  IF jsonb_typeof(p_data) IS DISTINCT FROM 'object' THEN
    RAISE EXCEPTION 'Invalid travel request' USING ERRCODE = '22023';
  END IF;
  PERFORM public.kamille_api_claim_web(p_user, p_operation);
  -- One map changes one request at a time, so that the limits below hold.
  INSERT INTO public.travel_maps (user_id) VALUES (p_user) ON CONFLICT (user_id) DO NOTHING;
  PERFORM 1 FROM public.travel_maps WHERE user_id = p_user FOR UPDATE;

  CASE p_action
  WHEN 'save' THEN
    v_id := (p_data ->> 'id')::uuid;
    IF NOT EXISTS (SELECT FROM public.travel_places WHERE id = v_id)
       AND (SELECT count(*) FROM public.travel_places WHERE user_id = p_user) >= 2000 THEN
      RETURN '{"code":"full"}';
    END IF;
    -- The page names a new place, so saving it twice makes one pin. An id
    -- of someone else changes nothing.
    INSERT INTO public.travel_places AS place
      (id, user_id, name, country, region, latitude_tenths, longitude_tenths, year, month, created_at, updated_at)
    VALUES
      (v_id, p_user, p_data ->> 'name', p_data ->> 'country', p_data ->> 'region',
       (p_data ->> 'latitude')::smallint, (p_data ->> 'longitude')::smallint,
       (p_data ->> 'year')::smallint, (p_data ->> 'month')::smallint, v_now, v_now)
    ON CONFLICT (id) DO UPDATE
      SET name = excluded.name, country = excluded.country, region = excluded.region,
          latitude_tenths = excluded.latitude_tenths, longitude_tenths = excluded.longitude_tenths,
          year = excluded.year, month = excluded.month, updated_at = excluded.updated_at
      WHERE place.user_id = p_user;
    IF NOT FOUND THEN RETURN '{"code":"missing"}'; END IF;
  WHEN 'remove' THEN
    DELETE FROM public.travel_places WHERE id = (p_data ->> 'id')::uuid AND user_id = p_user;
  WHEN 'mark' THEN
    IF (SELECT count(*) FROM public.travel_marks WHERE user_id = p_user) >= 2000 THEN
      RETURN '{"code":"full"}';
    END IF;
    INSERT INTO public.travel_marks (user_id, code) VALUES (p_user, p_data ->> 'code')
    ON CONFLICT (user_id, code) DO NOTHING;
  WHEN 'unmark' THEN
    DELETE FROM public.travel_marks WHERE user_id = p_user AND code = p_data ->> 'code';
  WHEN 'share' THEN
    UPDATE public.travel_maps SET visibility = p_data ->> 'visibility' WHERE user_id = p_user;
  ELSE
    RAISE EXCEPTION 'Invalid travel request' USING ERRCODE = '22023';
  END CASE;
  RETURN '{}';
END;
$$;
REVOKE ALL ON FUNCTION public.kamille_api_travel(p_user text, p_operation uuid, p_action text, p_data jsonb) FROM PUBLIC;
