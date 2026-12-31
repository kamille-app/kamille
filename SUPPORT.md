# Support

Ask on GitHub. There is no guaranteed answer time.

## Where to ask

- **Questions about installing or using Kamille:** open a
  [question](https://github.com/kamille-app/kamille/issues/new?template=question.yml).
  Read the [installation guide](docs/self-hosting.md) first.
- **Bugs and ideas:** use the
  [bug or feature form](https://github.com/kamille-app/kamille/issues/new/choose).
- **Security problems:** never open an issue. Follow [SECURITY.md](SECURITY.md).
- **Your account or data:** ask the operator of the Kamille site you use.

## What is supported

| Area | Supported |
| --- | --- |
| Version | The latest commit on `main` and its images. Fixes are not added to older versions |
| Installation | One server with the `compose.yaml` in this repository and Docker Compose 2.24 or newer |
| Processors | AMD64 and ARM64 |
| Database | PostgreSQL 16. Keep the versions in `compose.yaml` |
| Files | The storage service in `compose.yaml` |
| Email | [Cloudflare](docs/origins.md#email-and-privacy-contacts), or none. There is no SMTP |
| Accounts | The [command line](docs/cli.md). There are no admin pages |

This repository contains the web app and the API, but no mobile app. Other
set-ups are possible, such as a [separately hosted website](docs/origins.md#static-site-with-a-separate-api)
or other S3 storage without Compose, but you maintain them yourself.
