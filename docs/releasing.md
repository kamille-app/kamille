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
python3 scripts/doc-links.py
cargo fetch --locked --manifest-path api/Cargo.toml
python3 scripts/rust-notices.py --check --strict
cargo fmt --manifest-path api/Cargo.toml --all --check
python3 scripts/crate-layers.py
python3 scripts/features.py --check
python3 scripts/settings.py
python3 scripts/outside.py
python3 scripts/sql-callers.py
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

The [Published images](../.github/workflows/published.yml) workflow follows
the guides with the images in the registry. It installs, takes an older
release, upgrades, puts both documented TLS proxies in front and goes back. It
runs when a pull request changes these guides or the scripts they use. A failure
does not stop publishing. It can come from the change, but also from a registry
outage or from the newest release. The log names the step. Run it with
`bash scripts/published-test.sh` on Linux with port 8080 free.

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

## Make a version

A version is a Git tag such as `v0.1.0` on a commit of `main`. The
[release workflow](../.github/workflows/release.yml) gives the images of that
commit their version and creates the GitHub release. It builds nothing, so a
version is exactly what CI tested.

1. Choose the number. While the first number is 0, raise the second one if
   anybody has to do something for the upgrade, and the third one otherwise.
2. In a pull request, give the version its date in the
   [changelog](../CHANGELOG.md), as in `## 0.1.0 (2027-01-15)`. Put **Needs
   action** first. The release stops without a date.
3. Merge it and wait until **Publish images** has finished for that commit.
4. Tag the commit on `main` and push the tag.

   ```sh
   git tag -a v0.1.0 -m "Kamille 0.1.0" <commit>
   git push origin v0.1.0
   ```

If the images are not there yet, the workflow fails and changes nothing. Run
it again later. A version never moves to another image. If one is broken,
release the next number.

| Image tag | Meaning |
| --- | --- |
| `0.1.0` | One version. Does not change |
| `latest` | The highest version |
| `edge` | The newest commit on `main` that passed CI |
| Full commit | One commit on `main` that passed CI |

## Publish the images of main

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
architectures in each index before updating `edge`. If `main` has moved,
the older run keeps its commit tags and skips `edge`.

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

[`scripts/use-release.sh`](self-hosting.md#install-from-published-images) does
the following for an installation. It checks out the source revision of the
two images and sets the two keys below in `.env` to their digests. You can
also do this by hand. Then run `docker compose up -d --build`. The small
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

## Deploy from your own automation

The workflows in this repository publish images and never deploy them. If you
deploy published images from your own automation, note the following.

- A green CI run does not mean that the images exist. Wait for the
  **Publish images** run that this CI run started. Then check that both
  images have a tag for the full commit SHA.
- The tags of the two images are separate updates, so a failed run can leave
  only one of them. Deploy only when both are there, and pin their digests.
- On a platform without Compose, run `migrate-deploy` from the new API image
  first. See [Update the database before a deploy](self-hosting.md#update-the-database-before-a-deploy)
  for what it changes, and when to skip it for a rollback.
- Keep the previous pair of digests and a database backup. Older images do
  not undo schema changes.
