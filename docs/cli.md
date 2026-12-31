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

## Fill an account with demo data

`demo-seed` puts four months of made-up data into one account: sleep and
recovery, workouts, food, recipes, water, measurements, tasks, books, films,
music, and two friends with posts, likes and comments. Use it to look at the
app with data in it, to develop, or for screenshots.

```bash
prompt_password | docker compose run --rm -T cli users create demo@demo.invalid demo Sophie Hartmann
docker compose run --rm cli demo-seed demo@demo.invalid --time-zone Europe/Berlin
docker compose run --rm cli demo-seed demo@demo.invalid --refresh
docker compose run --rm cli demo-seed demo@demo.invalid --remove
```

- The days count back from today. `--refresh` replaces the data after a while.
- The same `--seed NUMBER` gives the same data. The default is 1.
- A second run changes nothing. `--remove` removes only what the command added.
- An account with data is refused. `--force` puts the demo data next to it.
  An account with a connected service is always refused.
- Nothing is sent and no service is asked. Whoop and Spotify look connected,
  because the app shows their data only then, but they are never synced.
- Music needs `INTEGRATIONS_KMS_KEY`, the same as the API uses. The
  Music page and the Whoop tab also need the [Spotify and Whoop settings](integrations.md).
  The app shows plays of the last 30 days, so refresh the data within that time.
- Demo books and films are in the catalog that all accounts share, so others
  can find them in a search. Removing the data removes them.

## Offer a read-only demo

Set `KAMILLE_DEMO_ACCOUNT=demo@demo.invalid` for the API to show "Try the
demo" on the start page. A visitor then sees that account for up to two hours
without a password and cannot change anything. It is off by default.

The address must end in `.invalid`, `.test` or `.example`, so that a real
person's account cannot be opened by mistake. Everything in the account is
public while the setting is on. Refresh its data every night, for example
with a scheduled `demo-seed demo@demo.invalid --refresh`.

## Test locally

With PostgreSQL 16 tools on `PATH`, run the following as a non-root user.
The test creates a temporary cluster accessible only through a private Unix
socket, applies the migrations and grants, and tests the CLI alongside web
and mobile sign-in.

```sh
cargo test --locked --manifest-path api/Cargo.toml -p kamille-api --test cli -- --ignored
```
