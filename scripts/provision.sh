#!/bin/sh
# Credentials are injected only into this one-shot container.
set -eu
kamille-migrate
psql -X -w -v ON_ERROR_STOP=1 <<'SQL'
\i api/grants/reader.sql
\i api/grants/writer.sql
\i api/grants/auth.sql
\getenv reader DB_READER_PASSWORD
\getenv writer DB_WRITER_PASSWORD
\getenv auth DB_AUTH_PASSWORD
\getenv jobs DB_JOBS_PASSWORD
\getenv push DB_PUSH_PASSWORD
BEGIN;
SELECT format('CREATE ROLE %I LOGIN',r)
FROM unnest(ARRAY['km_reader','km_writer','km_auth','km_jobs','km_push']) r
WHERE NOT EXISTS (SELECT FROM pg_roles WHERE rolname=r) \gexec
ALTER ROLE km_reader PASSWORD :'reader';
ALTER ROLE km_reader SET default_transaction_read_only = on;
ALTER ROLE km_writer PASSWORD :'writer';
ALTER ROLE km_auth PASSWORD :'auth';
ALTER ROLE km_jobs PASSWORD :'jobs';
ALTER ROLE km_push PASSWORD :'push';
GRANT kamille_api_reader TO km_reader;
GRANT kamille_api_writer TO km_writer;
GRANT kamille_auth_service TO km_auth;
COMMIT;
\set jobs_role km_jobs
\set push_role km_push
\i api/grants/jobs.sql
SQL
