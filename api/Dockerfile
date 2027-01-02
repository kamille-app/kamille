# Build from the repository root.
FROM rust:1-bookworm@sha256:2c873f08f668851095c2df73442a1a3097ba696d5a3ad46b05b52b69cf6b2e19 AS build
WORKDIR /app/api
ENV CARGO_PROFILE_RELEASE_DEBUG=0 CARGO_PROFILE_RELEASE_OPT_LEVEL=1
COPY api/Cargo.toml api/Cargo.lock ./
COPY api/crates/books/Cargo.toml crates/books/
COPY api/crates/connections/Cargo.toml crates/connections/
COPY api/crates/fitness/Cargo.toml crates/fitness/
COPY api/crates/health/Cargo.toml crates/health/
COPY api/crates/identity/Cargo.toml crates/identity/
COPY api/crates/imports/Cargo.toml crates/imports/
COPY api/crates/music/Cargo.toml crates/music/
COPY api/crates/nutrition/Cargo.toml crates/nutrition/
COPY api/crates/productivity/Cargo.toml crates/productivity/
COPY api/crates/social/Cargo.toml crates/social/
COPY api/crates/watching/Cargo.toml crates/watching/
COPY api/crates/platform/Cargo.toml crates/platform/
COPY api/crates/shared/Cargo.toml crates/shared/
COPY api/server/Cargo.toml server/
RUN mkdir -p server/src/bin && for crate in crates/* server; do mkdir -p "$crate/src" && touch "$crate/src/lib.rs" || exit 1; done && echo 'fn main() {}' >server/src/main.rs && cp server/src/main.rs server/src/bin/kamille.rs && cargo build --jobs 4 --release --locked -p kamille-api --lib && rm -rf crates/*/src server/src
COPY api/reader.json api/retired.json ./
COPY api/crates/ crates/
COPY api/server/src/ server/src/
COPY api/server/templates/ server/templates/
RUN touch crates/*/src/lib.rs server/src/lib.rs && cargo build --jobs 4 --release --locked -p kamille-api --bins

FROM oven/bun:1.5.0@sha256:01967713f1169462f5d7a800801b3371a1061262bb44b9425a9049cee5d8eed8 AS grants
WORKDIR /app
COPY api/reader.json api/grants.ts api/writer-grants.ts ./
RUN bun --no-env-file grants.ts > reader.sql && bun --no-env-file writer-grants.ts > writer.sql

FROM debian:bookworm-slim@sha256:8fc23199a66929a35c183c2592c022cd5a99f07fd512fc0e1b9cee4b7329fe2c
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates postgresql-client curl && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY --from=build /app/api/target/release/kamille /app/api/target/release/kamille-api /app/api/target/release/kamille-migrate /usr/local/bin/
COPY --from=grants /app/reader.sql /app/writer.sql api/grants/
COPY api/grants/auth.sql api/grants/jobs.sql api/grants/
COPY api/migrations/ api/migrations/
COPY web/src/lib/fitness/catalog/exercises.json web/src/lib/fitness/catalog/
COPY --chmod=755 scripts/provision.sh /usr/local/bin/provision
COPY --chmod=755 scripts/migrate-deploy.sh /usr/local/bin/migrate-deploy
ENV KAMILLE_API_BIND=::
COPY LICENSE THIRD_PARTY_NOTICES.md api/DEPENDENCY_NOTICES.txt ./
RUN chmod -R a+rX /app
USER 65532:65532
CMD ["kamille-api"]
