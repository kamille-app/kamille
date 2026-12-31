# Releasing Kamille

[CI](../.github/workflows/ci.yml) runs on pull requests and pushes to
`main`. The [image publisher](../.github/workflows/publish.yml) is a separate
workflow. It starts when CI completes and publishes only if that run
succeeded for a push to `main` in `kamille-app/kamille`. A failed publish
leaves the CI run green. The public workflows end at GitHub Container
Registry (GHCR).

## Check a change locally

Run from the repository root with Bun, stable Rust, Python 3.11+, Docker with Compose,
and the [API test prerequisites](../api/README.md#local-verification).
Use a disposable environment with no production configuration.

```sh
(
  set -e
  cd web
  bun install --frozen-lockfile
  bun run --bun typecheck
  bun run --bun test:ci
  bun run --bun build:spa
  bunx playwright-core install chromium
  bun run --bun test:spa
)
cargo fetch --locked --manifest-path api/Cargo.toml
python3 scripts/rust-notices.py --check --strict
cargo fmt --manifest-path api/Cargo.toml --all --check
python3 scripts/crate-layers.py
cargo clippy --locked --manifest-path api/Cargo.toml --workspace --all-targets -- -D warnings
cargo test --locked --manifest-path api/Cargo.toml --workspace
cargo test --locked --manifest-path api/Cargo.toml -p kamille-api --test cli -- --ignored
bun test ./api/writer-grants.test.ts
bash api/parity/ci.sh --local
bash scripts/queue-maintenance.sh
bash scripts/migrate-deploy-test.sh
bash scripts/compose-test.sh
```

The web job tests the built SPA in Chromium. The Rust job also checks grants,
HTTP behavior, repeated deploy migrations and queue interoperability with
disposable PostgreSQL 16 and Redis instances. Keep the web dependencies installed for the queue test.
The Compose rehearsal runs in a separate job.

## Dependencies and base images

Base images are pinned by digest next to their tag. The digests name the
multi-platform index, so AMD64 and ARM64 builds use the same line. Actions
are pinned by commit. Nothing updates them automatically, so security updates
of the base images arrive only when someone refreshes the digests. The weekly
advisory check below reads the lockfiles, not the images. To find the current
digest of a tag, run

```sh
docker buildx imagetools inspect debian:bookworm-slim
```

and copy the first `Digest`. Include the images in `compose.yaml`, and keep
PostgreSQL on its major version so that it can read the existing data.

The [advisory check](../.github/workflows/advisories.yml) compares
`api/Cargo.lock` and `web/bun.lock` with the public [OSV](https://osv.dev)
data every week and lists the result in the summary of the run. Start it by
hand from the Actions tab. Neither run fails, because GitHub lists them under
the newest commit on `main`. A pull request that changes a lockfile fails
only if it adds an advisory. To run the same lookup locally with
[osv-scanner](https://github.com/google/osv-scanner/releases) and `jq`, use

```sh
bash scripts/advisories.sh /path/to/osv-scanner
```

## Publish a rolling release

The publisher uses the run's built-in GitHub token with `packages: write`.
The test jobs have read-only repository access. Before the first release,
check that the repository can publish both packages. For existing packages,
check their Actions access settings. After first publication, check each
package's visibility and verify that both images can be pulled anonymously
before announcing availability.

| Image | Dockerfile | Build context |
| --- | --- | --- |
| `ghcr.io/kamille-app/kamille-api` | [api/Dockerfile](../api/Dockerfile) | Repository root |
| `ghcr.io/kamille-app/kamille-web` | [web/Dockerfile](../web/Dockerfile) | `web/` |

Native Linux runners build both images on AMD64 and ARM64. They push by
digest first. After both runners succeed, the publisher creates a multi-platform
index for each image tagged with the full Git commit SHA. It verifies both
architectures in each index before updating `latest`. If `main` has moved,
the older run keeps its commit tags and skips `latest`.

Each build gets a second attempt within the run. If publishing still fails,
open the failed **Publish images** run in the Actions tab and choose
**Re-run failed jobs**, or run `gh run rerun <run-id> --failed`. A re-run
publishes the same commit and keeps the digests from the jobs that succeeded.
There is no need to run CI again.

GitHub runs the publisher from the workflow file on `main` and lists each run
under the commit at the tip of `main` when it started. If `main` moved while CI
ran, that is a later commit than the one being published. The image tags and
revision label always use the commit that CI tested.

To inspect a release from a checkout of the published commit, run

```sh
revision=$(git rev-parse HEAD)
for image in kamille-api kamille-web; do
  docker buildx imagetools inspect "ghcr.io/kamille-app/$image:$revision"
done
```

Check for `linux/amd64` and `linux/arm64` on both images. Record the two
top-level index digests with the revision. Tags can move on a rebuild. Pin
each image as `ghcr.io/kamille-app/<image>@sha256:<digest>` for a repeatable
installation.

## Run a published revision

Check out the same source revision as the two images. Set the two keys
below in the generated `.env`, replacing each placeholder with the
corresponding digest. Run `docker compose up -d --build`. The small
storage initializer builds locally from the two upstream images in
`compose.yaml`. Skip the source build command for prebuilt application images.

```dotenv
KAMILLE_API_IMAGE=ghcr.io/kamille-app/kamille-api@sha256:<api-index-digest>
KAMILLE_WEB_IMAGE=ghcr.io/kamille-app/kamille-web@sha256:<web-index-digest>
```

The website's source link points to the release revision. The matching
source is at `https://github.com/kamille-app/kamille/tree/<commit>`.
Keep that revision, build scripts, dependency sources and applicable notices
accessible for distributed releases. Check the packaged files and the
licenses of all container layers before redistribution. The API image
includes its Rust dependency notices in `/app/DEPENDENCY_NOTICES.txt`.
The SPA serves `/dependencies.txt`, `/notices.txt` and `/license.txt`.

## Private production follow-up

A private release process can watch for a successful **CI** run from a
`push` to the canonical repository's `main` branch. CI does not cover
publishing, so a release that uses the images must also wait for the
**Publish images** run that this CI run started. Verify that the revision is
still intended for release and that both commit tags for that exact SHA
resolve to the expected image indexes. A green CI run, a green pull request
or a single package event is insufficient. Registry updates for
the two images are separate operations, so a failed run can leave a partial
pair. Hold the release until publication succeeds for both images.

Keep deployment credentials, infrastructure configuration, approvals and
rollout steps private. Run `migrate-deploy` from the new API image as the
pre-deploy command. It [updates the schema, catalog and grants](self-hosting.md#update-the-database-before-a-deploy)
with the owner login and is safe to repeat. The previous API keeps serving
meanwhile, so check that it works with the new migrations, `auth.sql` and
grants before switching to the pinned pair. Retain the previous pair of
digests and a database recovery plan. Rolling back images alone cannot reverse schema
changes. Skip the pre-deploy command for a rollback, because an older image refuses a
database with newer migrations. This repository's workflows never contact production.
