# Build from the repository root.
FROM rust:1-bookworm AS build
WORKDIR /app/api
ENV CARGO_PROFILE_RELEASE_DEBUG=0 CARGO_PROFILE_RELEASE_OPT_LEVEL=1
COPY api/Cargo.toml api/Cargo.lock ./
COPY api/server/Cargo.toml server/
RUN mkdir -p server/src/bin && touch server/src/lib.rs && echo 'fn main() {}' >server/src/main.rs && cp server/src/main.rs server/src/bin/kamille.rs && cargo build --jobs 4 --release --locked -p kamille-api --lib && rm -rf server/src
COPY api/reader.json ./
COPY api/server/src/ server/src/
COPY api/server/templates/ server/templates/
RUN touch server/src/lib.rs && cargo build --jobs 4 --release --locked -p kamille-api --bins

FROM oven/bun:1.4.4 AS grants
WORKDIR /app
COPY api/reader.json api/grants.ts api/writer-grants.ts ./
RUN bun --no-env-file grants.ts > reader.sql && bun --no-env-file writer-grants.ts > writer.sql

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates postgresql-client curl && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY --from=build /app/api/target/release/kamille /app/api/target/release/kamille-api /app/api/target/release/kamille-migrate /usr/local/bin/
COPY --from=grants /app/reader.sql /app/writer.sql api/grants/
COPY api/grants/auth.sql api/grants/jobs.sql api/grants/
COPY api/migrations/ api/migrations/
COPY web/src/lib/fitness/catalog/exercises.json web/src/lib/fitness/catalog/
COPY --chmod=755 scripts/provision.sh /usr/local/bin/provision
ENV KAMILLE_API_BIND=::
COPY LICENSE THIRD_PARTY_NOTICES.md api/DEPENDENCY_NOTICES.txt ./
RUN chmod -R a+rX /app
USER 65532:65532
CMD ["kamille-api"]
