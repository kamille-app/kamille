FROM oven/bun:1.5.0 AS build
WORKDIR /app
COPY package.json bun.lock ./
RUN bun install --frozen-lockfile
COPY tsconfig.json vite.config.ts ./
COPY public ./public
COPY src ./src
COPY scripts/spa ./scripts/spa
ARG VITE_KAMILLE_REVISION
RUN bun run build:spa && bun --no-env-file scripts/spa/caddy.ts

FROM caddy:2.11.9-alpine
COPY public/license.txt public/notices.txt /usr/share/doc/kamille/
COPY Caddyfile /etc/caddy/Caddyfile
COPY --from=build /app/dist/caddy/spa.caddy /etc/caddy/spa.caddy
COPY --from=build /app/dist/caddy/site/ /srv/
COPY --from=build /app/dist/caddy/assets/ /opt/assets/
RUN chmod -R a+rX /srv /opt/assets /etc/caddy \
    && mkdir -p /data/assets \
    && chown -R 1000:1000 /data /config
USER 1000:1000
RUN caddy validate --config /etc/caddy/Caddyfile
EXPOSE 80
# Keep prior immutable chunks on the /data volume for open tabs across upgrades.
CMD ["sh", "-ec", "cp -n /opt/assets/* /data/assets/ && exec caddy run --config /etc/caddy/Caddyfile"]
