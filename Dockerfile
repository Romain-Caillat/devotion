FROM rust:1.86-bookworm AS builder

WORKDIR /app
COPY Cargo.toml ./
COPY shared/ shared/
COPY back/ back/

RUN cargo build --release --package devotion_back

FROM debian:bookworm-slim

RUN apt-get update && apt-get install -y ca-certificates && rm -rf /var/lib/apt/lists/*

COPY --from=builder /app/target/release/devotion_back /usr/local/bin/devotion-server

EXPOSE 3333

CMD ["devotion-server"]
