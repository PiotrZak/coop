# Build from repo root:
#   docker build -f crates/coop-temporal/Dockerfile .
FROM rust:1-bookworm AS build
RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        protobuf-compiler \
        libprotobuf-dev \
    && rm -rf /var/lib/apt/lists/*
# Well-known types live under /usr/include (libprotobuf-dev).
ENV PROTOC=/usr/bin/protoc
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
RUN cargo build --release -p coop-temporal --bin coop-temporal-worker

FROM debian:bookworm-slim AS runtime
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --create-home --uid 10001 coop
WORKDIR /app
COPY --from=build --chown=coop:coop /src/target/release/coop-temporal-worker /app/coop-temporal-worker
USER coop
ENV RUST_LOG=info
ENTRYPOINT ["/app/coop-temporal-worker"]
