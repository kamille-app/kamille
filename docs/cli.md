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

Switching a feature off hides it and deletes nothing. Ask the person to
disconnect Google Calendar before you switch it off. Afterwards they no longer
can, and Kamille keeps the stored calendar and its access.

The commands print what they changed. Kamille keeps no history of operator
commands.

## Fill an account with demo data

`demo-seed` puts four months of invented data into one account: sleep and
recovery, workouts, food, recipes, water, measurements, tasks, books, films,
music, and two friends with posts, likes and comments. Use it to look at the
app with data in it, to develop, or for screenshots. Create an account for it
and do not use one that belongs to a person.

```bash
prompt_password | docker compose run --rm -T cli users create demo@demo.invalid demo Sophie Hartmann
docker compose run --rm cli demo-seed demo@demo.invalid --time-zone Europe/Berlin
docker compose run --rm cli demo-seed demo@demo.invalid --refresh
docker compose run --rm cli demo-seed demo@demo.invalid --remove
```

- The command prints the account and what it is about to do. It then does all of
  it or, after an error, nothing.
- The days count back from today. `--refresh` replaces the data after a while.
  The same `--seed NUMBER` gives the same data. The default is 1.
- A second run changes nothing. `--remove` removes only what the command added.
  The time zone stays.
- An account with data is refused. `--force` puts the demo data next to it and
  changes none of it. An account with a connected service is always refused.
- If `EMAIL_DELIVERY` is `live`, the command refuses to run, because real people
  probably use the installation. `--mail-is-live` confirms that you mean it.
- No other account is changed. The two friends are accounts that the command
  creates. Nobody can sign in as them.
- When the account is deleted in the app, its data goes with it, but the two
  friends and the demo books and films stay. Run `--remove` with the same address
  afterwards to remove them.
- Demo books and films are in the catalog that all accounts share, so others
  can find them in a search.

**Whoop and Spotify look connected.** The dashboard, Fitness and Health show
recovery, and Music shows plays, only for a connected account. These two
connections are not real: the command stores no keys and asks no service, and
the app never syncs them. No page shows a time of a last sync, and the command
says the same when it is done.

Recovery on the dashboard needs no further settings. The Whoop tab, the Music
page and the two rows on the Integrations page appear only on a server with the
[Whoop and Spotify settings](integrations.md). Music also needs the
`INTEGRATIONS_KMS_KEY` of the API. The app shows plays of the last 30 days, so
refresh the data within that time.

## Test locally

With PostgreSQL 16 tools on `PATH`, run the following as a non-root user.
The test creates a temporary cluster accessible only through a private Unix
socket, applies the migrations and grants, and tests the CLI alongside web
and mobile sign-in.

```sh
cargo test --locked --manifest-path api/Cargo.toml -p kamille-api --test cli -- --ignored
```
