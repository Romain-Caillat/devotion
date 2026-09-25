# Two images from one file (see docs/install.md):
#   --target web     Caddy: HTTPS, serves the app, forwards /api to the server
#   --target server  the Rust server (the default, last stage)

# ---------------------------------------------------------------- frontend
FROM oven/bun:1 AS front-builder

WORKDIR /app/front
COPY front/package.json front/bun.lock ./
RUN bun install --frozen-lockfile
COPY front/ ./
RUN bun run build

# ---------------------------------------------------------------- web
FROM caddy:2 AS web

COPY deploy/Caddyfile /etc/caddy/Caddyfile
COPY --from=front-builder /app/front/dist /srv
# Fail the build, not the first start, on a broken Caddyfile.
RUN caddy validate --config /etc/caddy/Caddyfile --adapter caddyfile

# ---------------------------------------------------------------- backend
FROM rust:1-bookworm AS builder

WORKDIR /app
COPY Cargo.toml Cargo.lock ./
COPY shared/ shared/
COPY back/ back/
# The desktop shell is a workspace member but has no place in the server
# image; drop it so cargo does not look for its sources.
RUN sed -i 's/, "src-tauri"//' Cargo.toml

RUN cargo build --release --package devotion_back

# ---------------------------------------------------------------- server
FROM debian:bookworm-slim AS server

# pg_dump / pg_restore must match the PostgreSQL 17 server: Debian's own
# client is older and refuses to dump a newer server, so take it from
# the PostgreSQL project's repository. curl stays: the healthcheck uses it.
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && install -d /usr/share/postgresql-common/pgdg \
    && curl -fsSL -o /usr/share/postgresql-common/pgdg/apt.postgresql.org.asc \
        https://www.postgresql.org/media/keys/ACCC4CF8.asc \
    && echo "deb [signed-by=/usr/share/postgresql-common/pgdg/apt.postgresql.org.asc] https://apt.postgresql.org/pub/repos/apt bookworm-pgdg main" \
        > /etc/apt/sources.list.d/pgdg.list \
    && apt-get update \
    && apt-get install -y --no-install-recommends postgresql-client-17 \
    && rm -rf /var/lib/apt/lists/*

COPY --from=builder /app/target/release/devotion_back /usr/local/bin/devotion-server

ENV DEVOTION_FILE_STORAGE=/data/uploads \
    DEVOTION_BACKUP_DIR=/backups \
    PORT=3333

EXPOSE 3333

HEALTHCHECK --interval=30s --timeout=5s --start-period=30s --retries=3 \
    CMD curl -fsS "http://127.0.0.1:${PORT}/api/ready" > /dev/null || exit 1

CMD ["devotion-server"]
