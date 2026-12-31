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

## Administrators

```sh
docker compose run --rm cli admins add alex@example.test
docker compose run --rm cli admins list
docker compose run --rm cli admins remove alex@example.test
```

`admins add` prints the name and the address of the account that it changed.
Check that it is the one you meant.

An installation starts without an administrator and works without one. In this
repository the role does two things:

- Administrators with a confirmed address receive the emails about failed
  background jobs, if [those are switched on](rust-jobs.md#storage-and-administration).
- The only administrator cannot delete their own account.

There are no administration pages in the web app. Accounts, registration and
features are managed with these commands. Reports that people send about posts
and comments are stored in the database, but no page shows them.

Removing the last administrator whose account is enabled needs `--last` after
the address. The change applies at once and signs nobody out.

## Features of one account

Some features are off until an operator switches them on for an account.

```sh
docker compose run --rm cli features list
docker compose run --rm cli features enable alex@example.test google_calendar
docker compose run --rm cli features list alex@example.test
docker compose run --rm cli features disable alex@example.test google_calendar
```

| Feature | What it switches on |
| --- | --- |
| `google_calendar` | The Google Calendar connection. It also needs [an OAuth client](integrations.md). |
| `bowel_movement_tracking` | The bowel movement tools of connected assistants, and a count on the person's own dashboard. |

`features list` without an address shows the names that this version knows.
Other names are refused. The person may have to reload the page.

Switching a feature off hides it and deletes nothing. While an account still has
a connected Google Calendar, `features disable` refuses to switch it off. Ask the
person to disconnect it first. If you add `--connected` at the end, it is switched
off anyway. Then the person can no longer disconnect it, and Kamille keeps the
stored calendar and its access.

The commands print what they changed. Kamille keeps no history of operator
commands.

## Test locally

With PostgreSQL 16 tools on `PATH`, run the following as a non-root user.
The test creates a temporary cluster accessible only through a private Unix
socket, applies the migrations and grants, and tests the CLI alongside web
and mobile sign-in.

```sh
cargo test --locked --manifest-path api/Cargo.toml -p kamille-api --test cli -- --ignored
```
