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
  The same `--seed NUMBER` gives the same data. The default is 1. `--refresh`
  keeps the number that the data was made with and refuses another one.
- A second run changes nothing. `--remove` removes what the command added. The
  time zone stays. **It also takes the person's own changes to demo rows, and any
  subtasks that they added to demo tasks.** The same goes for their own diary
  entries, ratings and reviews of a demo film, show or book. `--refresh` removes
  the same before it adds the data again.
- **If the nutrition plan came from the demo, all of it goes:** every goal, daily
  target and weekly check-in, also those that the person set or accepted, and the
  body data in the plan (sex, birth year, height and activity level). Their own
  food log and weigh-ins stay. A plan that they had before is not touched.
- A demo project or section with the person's own tasks or projects stays, and
  `--refresh` goes on using it. If you add demo data again after `--remove`, use
  the same `--seed`. Otherwise such a project appears twice.
- An account with data is refused. `--force` puts the demo data next to it and
  changes none of it. **The person's real friends then see the invented posts in
  their feed**: workouts, films, books and recipes are shared with friends.
- An account with a connected service is always refused. If somebody connects one
  later, `--refresh` and `--remove` are refused until every service is
  disconnected on the Integrations page. Better do not connect one to an account
  with demo data: Todoist would receive the demo tasks and keep them. Hardcover
  would be sent the demo books with numbers that it does not know, and their
  ratings and reviews. Whoop replaces the demo recovery.
- If `EMAIL_DELIVERY` is `live`, the command refuses to run, because real people
  probably use the installation. `--mail-is-live` confirms that you mean it.
- Adding demo data changes no other account. The two friends are accounts that
  the command creates. Nobody can sign in as them.
- **`--remove` and `--refresh` also delete what other people wrote or liked on the
  demo workouts**, for example real friends of the person. Their likes and comments
  on demo films, books and recipes stay in the database, as for any deleted post.
  Those on a film show again after a `--refresh`.
- When the account is deleted in the app, its data goes with it, but the two
  friends and the demo books and films stay. Run `--remove` with the same address
  afterwards to remove them.
- Demo books and films are in the catalog that all accounts share, so others
  can find them in a search. No refresh from TMDB or Hardcover touches them, and
  an import from Letterboxd never picks or suggests a demo film.

**Whoop and Spotify look connected.** The dashboard, Fitness and Health show
recovery, and Music shows plays, only for a connected account. These two
connections are not real: the command stores no keys and asks no service, and
the app never syncs them. No page shows a time of a last sync, and the command
says the same when it is done.

**What the server can do with the data later.** The command itself sends no mail
and contacts no service. Afterwards the background jobs treat the account as any
other. Where the server sends mail, this is what the demo data can cause:

| What | Can it happen? |
| --- | --- |
| Weekly nutrition check-in: mail, push message, notice | No. The invented plan would cause it every week, so the command switches it off in the notification settings. `--remove` puts the setting back. After you switch it on again, it comes, until the next `--refresh`. |
| The same, with `--force` on an account that has its own nutrition plan | Yes. The command leaves that plan and its settings alone, and the invented food can make its check-in due. **The check-in then calculates from the invented food**, so its new targets are wrong: do not accept them. |
| Daily, weekly or monthly summary by mail | Only if the account has it switched on. It is off by default. It then contains the invented data. |
| Mail or notice about likes, comments and friendship of the two invented friends | No. The command creates none, and nobody can sign in as them to cause another. |
| The same from real people, for example friends of an account with `--force` | Yes, as for any other post. |
| Mail to the two invented friends | No. Their addresses are not confirmed and cannot receive mail. |
| Mail or notice about a streak or a weekly goal | No. The app has none. |
| Mail or notice about a failed sync, or that Whoop or Spotify needs a new sign-in | No. The app never syncs the two demo connections. |
| Mail about sign-ins and the password of the account | Yes, as for any other account. |
| A search for product pictures at Open Food Facts | Only with [`KAMILLE_RUST_PICTURES=1`](configuration.md). It sends the names of the invented foods, also again later if there was no picture. After `--remove` it stops. |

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
