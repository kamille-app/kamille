# Changelog

What changes for people who run or use Kamille. Each version starts with
**Needs action** if you have to do something before or after the upgrade.
Always [make a backup](docs/backup.md#before-an-upgrade) first.

Versions have three numbers. While the first is 0, a higher second number can
need action and a higher third number does not.

## 0.1.0 (unreleased)

The first version. It covers everything since the source was published on
2026-12-29.

**Needs action** if you installed Kamille from an earlier commit:

- A TLS proxy in its own container has to join the new `front` network. See
  [Updating to the `front` network](docs/self-hosting.md#updating-to-the-front-network).
  ([#14](https://github.com/kamille-app/kamille/pull/14))
- Behind any TLS proxy, have it replace `X-Forwarded-For` and set
  `KAMILLE_WEB_TRUSTED_PROXIES`. Until then all visitors share one address and
  its limits. ([#14](https://github.com/kamille-app/kamille/pull/14))

### New

- Kamille emails people when a new device signs in.
  ([#6](https://github.com/kamille-app/kamille/pull/6))
- `KAMILLE_STORAGE_ORIGIN` limits the hosts that pages may connect to.
  ([#19](https://github.com/kamille-app/kamille/pull/19))
- `migrate-deploy` updates the database before a deploy on platforms without
  Compose. ([#11](https://github.com/kamille-app/kamille/pull/11))
- A static host can serve the website when the API has its own address.
  ([#3](https://github.com/kamille-app/kamille/pull/3))
- Guides for [backups and removal](docs/backup.md),
  [every integration](docs/integrations.md) and [AI assistants](docs/assistants.md).
  ([#31](https://github.com/kamille-app/kamille/pull/31),
  [#34](https://github.com/kamille-app/kamille/pull/34))

### Changed

- The rule that browsers use only HTTPS covers only Kamille's own host unless
  you ask for more, and the API and web containers have memory limits.
  ([#14](https://github.com/kamille-app/kamille/pull/14))
- Signing out clears what the browser kept about the account.
  ([#15](https://github.com/kamille-app/kamille/pull/15))
- A tab from before an upgrade reloads once instead of showing an error.
  ([#8](https://github.com/kamille-app/kamille/pull/8))
- Sign-ins wait briefly when the server is busy, and people share fewer
  request limits with each other.
  ([#23](https://github.com/kamille-app/kamille/pull/23),
  [#27](https://github.com/kamille-app/kamille/pull/27))
- An account has room for 100,000 tasks with 100 MB of text. The website
  duplicates at most 100 selected tasks at once.
  ([#24](https://github.com/kamille-app/kamille/pull/24))
- Saved filters take at most 32 lists and 100 terms.
  ([#18](https://github.com/kamille-app/kamille/pull/18))
- The next date of a repeating task that is long overdue no longer takes long
  to compute. ([#21](https://github.com/kamille-app/kamille/pull/21))
- Syncing with Todoist holds up other requests less.
  ([#25](https://github.com/kamille-app/kamille/pull/25))

### Security

- Requests to connect an AI app are refused if they repeat a parameter.
  ([#13](https://github.com/kamille-app/kamille/pull/13))
- Reading a recipe from a web page has a fixed limit on the work per page.
  ([#16](https://github.com/kamille-app/kamille/pull/16))
- Updated dependencies with known advisories, and a weekly check for new ones.
  ([#20](https://github.com/kamille-app/kamille/pull/20),
  [#22](https://github.com/kamille-app/kamille/pull/22))
