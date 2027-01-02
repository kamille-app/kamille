# Kamille

Kamille is a personal dashboard and diary for workouts, nutrition, health,
tasks, books, films and music. The [web app](web/) is a static React and
TanStack Start SPA. One [Rust service](api/) handles authentication, web and
mobile APIs, integrations, and background work.

## Try it locally

You need Git, OpenSSL, Docker with Compose v2.24 or newer and an unused port
8080. These commands download the newest [published images](docs/self-hosting.md#install-from-published-images)
for AMD64 or ARM64. Nothing is compiled and no registry account is needed.

<!-- published-test: install -->
```sh
git clone https://github.com/kamille-app/kamille.git
cd kamille
sh scripts/configure.sh
sh scripts/use-release.sh
docker compose up -d --build
docker compose ps -a
curl --fail --retry 15 --retry-all-errors --retry-delay 1 http://localhost:8080/readyz
```

To build the images from your checkout instead, run
`docker compose -f compose.build.yaml build api web` in place of
`sh scripts/use-release.sh`. This compiles the Rust service.

Open [localhost:8080](http://localhost:8080). On a remote server, first
[forward the port](docs/self-hosting.md#first-visit-to-a-remote-server). Registration is open by
default, but signup codes and password recovery need [Cloudflare mail](docs/origins.md#email-and-privacy-contacts).
To sign in without email delivery, run the following in Bash. Substitute
your email, username and names. The CLI marks the email as verified.

```bash
read -r -s -p "New password (8–128 characters) " password
printf '\n'
printf '%s\n' "$password" | docker compose run --rm -T cli users create alex@example.test alex Alex Rivera
unset password
```

Use the same hostname every time. Follow the [installation guide](docs/self-hosting.md)
before inviting anyone or opening the service to a network. It covers HTTPS,
backups, updates and optional third-party requests. Keep the generated
`.env` private and backed up. Regenerating keys can make connected accounts
unusable.

## Guides

- [Look up every setting](docs/configuration.md)
- [Back up, restore and remove an installation](docs/backup.md)
- [Manage accounts and registration](docs/cli.md)
- [Connect services such as Strava, Todoist or TMDB](docs/integrations.md)
- [Connect AI assistants](docs/assistants.md)
- [Configure background jobs](docs/rust-jobs.md)
- [Find your way around the code](docs/architecture.md) before you change it
- [Develop the SPA](docs/spa-build.md) and [run the Rust API](api/README.md)
- [Use the mobile API](docs/api-v1.md)
- [Run and test Kamille while you change it](docs/development.md), without Docker
- [Contribute](CONTRIBUTING.md), [run browser tests](docs/smoke.md) or [report a security problem](SECURITY.md)
- [See what changed](CHANGELOG.md) and [how releases are made](docs/releasing.md)
- [Get help and see what is supported](SUPPORT.md)

## License and name

Kamille's own software is licensed under the [GNU Affero General Public
License, version 3 only](LICENSE). See [third-party notices](THIRD_PARTY_NOTICES.md)
for separately licensed work.

The Kamille name and flower mark are reserved. The software license grants
no trademark rights. Identify forks and independently operated services
clearly and avoid suggesting official endorsement. For a renamed fork, update
the [mark](web/src/components/brand/KamilleMark.tsx), icons, web manifest,
social preview and app titles.

When deploying a modified version, point the **Source code** link at its
corresponding source, including build scripts. Set the public address in `.env`
and build the web image again. The published images already link to the exact
commit they were built from.

```dotenv
VITE_KAMILLE_SOURCE_URL=https://git.example.org/my-kamille/tree/my-release
```
