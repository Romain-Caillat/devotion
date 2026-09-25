FROM rust:1-bookworm AS builder

WORKDIR /app
COPY Cargo.toml Cargo.lock ./
COPY shared/ shared/
COPY back/ back/
# The desktop shell is a workspace member but has no place in the server
# image; drop it so cargo does not look for its sources.
RUN sed -i 's/, "src-tauri"//' Cargo.toml

RUN cargo build --release --package devotion_back

FROM debian:bookworm-slim

# pg_dump / pg_restore must match the PostgreSQL 17 server: Debian's own
# client is older and refuses to dump a newer server, so take it from
# the PostgreSQL project's repository.
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && install -d /usr/share/postgresql-common/pgdg \
    && curl -fsSL -o /usr/share/postgresql-common/pgdg/apt.postgresql.org.asc \
        https://www.postgresql.org/media/keys/ACCC4CF8.asc \
    && echo "deb [signed-by=/usr/share/postgresql-common/pgdg/apt.postgresql.org.asc] https://apt.postgresql.org/pub/repos/apt bookworm-pgdg main" \
        > /etc/apt/sources.list.d/pgdg.list \
    && apt-get update \
    && apt-get install -y --no-install-recommends postgresql-client-17 \
    && apt-get purge -y curl && apt-get autoremove -y \
    && rm -rf /var/lib/apt/lists/*

COPY --from=builder /app/target/release/devotion_back /usr/local/bin/devotion-server

ENV DEVOTION_FILE_STORAGE=/data/uploads \
    DEVOTION_BACKUP_DIR=/backups

EXPOSE 3333

CMD ["devotion-server"]
