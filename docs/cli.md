# Managing accounts

Run commands from the repository root after the database migrations and grants
have completed. The Compose `cli` service runs once and exits. It uses
`KAMILLE_MIGRATION_DATABASE_URL` and the same `BETTER_AUTH_SECRET` as the API.
Limit access to these credentials and to the Docker host. The running API
uses a separate, restricted database login.

## Public registration

Public registration starts open. Use these commands to check the effective
setting or change it immediately for the entire database.

```sh
docker compose run --rm cli registrations status
docker compose run --rm cli registrations close
docker compose run --rm cli registrations open
```

Closing registration blocks requests for signup codes, code verification
and final account creation, including signups already in progress. Existing
users can still sign in. The database setting survives restarts.

To keep registration closed from the first startup, set
`KAMILLE_REGISTRATION=closed` in the environment for both API and CLI.
This overrides the database. The CLI refuses to open registrations while
this override is active. To lift it, set `KAMILLE_REGISTRATION=open`,
recreate the API with the new environment, then check `registrations status`.
An open environment permits the database setting to take effect. Any other
value is invalid.

## Create an account

Operators can create accounts even when public registration is closed or
email delivery is unavailable. Verify the address with its owner first.
Creation marks the email as verified and starts a regular account with a
private profile. It sends no email.

The arguments are email, username, first name and last name, in that order.
Use 3–30 lowercase letters, digits, hyphens or underscores for the username.
Quote names containing spaces.

Pass a single password line on standard input. The CLI accepts 8–128 UTF-16
code units, preserves spaces and refuses terminal input. `-T` disables the
container terminal. These examples use Bash's hidden prompt. A password
manager that writes the password to a pipe also works.

```bash
prompt_password() (
  set +x
  IFS= read -r -s -p "New password " password || exit 1
  printf '\n' >&2
  printf '%s\n' "$password"
)

prompt_password | docker compose run --rm -T cli users create alex@example.test alex Alex Rivera
docker compose run --rm cli users list
```

The list includes email, username and account status. Treat it as private.
Never place passwords in command arguments, shell history or Compose files.

## Disable, re-enable or reset a password

```bash
docker compose run --rm cli users disable alex@example.test
docker compose run --rm cli users enable alex@example.test
prompt_password | docker compose run --rm -T cli users reset-password alex@example.test
```

Disabling preserves the account and its data. It blocks web and mobile sign-in.
Disabling and resetting a password both revoke browser and app sessions,
OAuth codes and grants, connector tokens and outstanding password reset
links. Enabling an account does not restore revoked access. Resetting a
disabled account's password leaves it disabled.

## Test locally

With PostgreSQL 16 tools on `PATH`, run the following as a non-root user.
The test creates a temporary cluster accessible only through a private Unix
socket, applies the migrations and grants, and tests the CLI alongside web
and mobile sign-in.

```sh
cargo test --locked --manifest-path api/Cargo.toml --features native-auth --test cli -- --ignored
```
