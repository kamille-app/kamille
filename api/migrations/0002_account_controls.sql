-- Settings live with the installation, independent of API restarts and grant refreshes.
ALTER TABLE public."user" ADD COLUMN disabled_at timestamp without time zone;
CREATE SCHEMA IF NOT EXISTS kamille_auth;
REVOKE ALL ON SCHEMA kamille_auth FROM PUBLIC;
CREATE TABLE kamille_auth.registration (
    singleton boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    is_open boolean NOT NULL
);
REVOKE ALL ON kamille_auth.registration FROM PUBLIC;
INSERT INTO kamille_auth.registration (is_open) VALUES (true);
