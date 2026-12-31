#!/bin/sh
# Never overwrite an installation's encryption keys or database passwords.
set -euC
umask 077
file=${1:-.env}
command -v openssl >/dev/null
{
  echo 'KAMILLE_PUBLIC_ORIGIN=http://localhost:8080'
  echo 'KAMILLE_LOCAL_HTTP=1'
  # Behind HTTPS, the address of the TLS proxy. See docs/self-hosting.md.
  echo 'KAMILLE_WEB_TRUSTED_PROXIES='
  echo 'KAMILLE_REGISTRATION=open'
  echo 'EMAIL_DELIVERY=off'
  for key in POSTGRES_PASSWORD DB_READER_PASSWORD DB_WRITER_PASSWORD DB_AUTH_PASSWORD DB_JOBS_PASSWORD DB_PUSH_PASSWORD REDIS_PASSWORD MINIO_ROOT_PASSWORD S3_SECRET_ACCESS_KEY BETTER_AUTH_SECRET; do
    value=$(openssl rand -hex 32)
    printf '%s=%s\n' "$key" "$value"
  done
  key=$(openssl rand -base64 32)
  printf 'INTEGRATIONS_KMS_KEY=%s\n' "$key"
} > "$file"
echo "Created $file. Keep it private and back it up before starting Kamille."
