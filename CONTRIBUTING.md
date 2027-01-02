# Contributing to Kamille

Keep a change focused on one behavior. Explain how to reproduce it and add a
test that exercises the behavior. Use fictional data and local services.
Omit personal histories, provider exports, production configuration and real
credentials from issues, screenshots and test fixtures.

Everyone here follows the [code of conduct](CODE_OF_CONDUCT.md).

## Development

The [development guide](docs/development.md) covers how to run the app and each test suite.

Use Bun for [web](docs/spa-build.md), stable Rust for [api](api/README.md)
and PostgreSQL 16 and Redis for integration tests. The standalone application
runs without a JavaScript application server.

```sh
(cd web && bun install --frozen-lockfile && bun run --bun typecheck && bun run --bun test:ci)
cargo fmt --manifest-path api/Cargo.toml --all --check
python3 scripts/crate-layers.py
python3 scripts/settings.py
python3 scripts/outside.py
python3 scripts/sql-callers.py
cargo clippy --locked --manifest-path api/Cargo.toml --workspace --all-targets -- -D warnings
cargo clippy --locked --manifest-path api/Cargo.toml --workspace --features queue-rehearsal --all-targets -- -D warnings
cargo test --locked --manifest-path api/Cargo.toml --workspace
```

See the [release checks](docs/releasing.md) for the isolated database, queue,
SPA and Compose suites. The [browser suite](docs/smoke.md) tests the real
stack on macOS. Keep tests offline from live accounts and services.

## Changing contracts

- Read [how Kamille is built](docs/architecture.md) first. It says where a change goes and which checks find a mistake.
- Keep each Rust crate within its [layers](api/README.md#crates). The check
  needs Python 3.11 or later.
- Add consecutive transactional SQLx migrations in `api/migrations`. Keep
  published migrations immutable. Update the restricted grants, schema tests
  and upgrade checks together.
- List a new environment variable in the [settings reference](docs/configuration.md).
  `scripts/settings.py` fails without it and names what is missing.
- Preserve session boundaries and existing mobile contracts. Document
  API changes in [the mobile reference](docs/api-v1.md). Test both configured
  and unconfigured integrations.
- Include dependency lockfile updates and document new licenses and asset
  sources. Run `cargo fetch --locked --manifest-path api/Cargo.toml` then
  `python3 scripts/rust-notices.py` with Python 3.11 or later for Rust notice
  updates. Keep the browser copies of LICENSE and THIRD_PARTY_NOTICES.md in
  sync under `web/public/` as `license.txt` and `notices.txt`.
- Add a line to the newest entry of the [changelog](CHANGELOG.md) if people who
  use or run Kamille notice the change. Say if they have to do something.
- Keep pull requests free of deployment access. For sensitive reports see
  [SECURITY.md](SECURITY.md).

Submit only work you can share under the [project license](LICENSE).
