FROM rust:1.98.1-bookworm AS builder

WORKDIR /build/backend
COPY backend/Cargo.toml backend/Cargo.lock ./
COPY backend/crates ./crates
COPY backend/data ./data
RUN cargo build --locked --release -p thesis-server --features local-embeddings

FROM debian:bookworm-slim

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl libssl3 libstdc++6 libgomp1 \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --create-home scoop \
    && mkdir -p /var/lib/scoop \
    && chown scoop:scoop /var/lib/scoop

WORKDIR /app
COPY --from=builder /build/backend/target/release/thesis-server /usr/local/bin/thesis-server
COPY --chown=scoop:scoop backend/data ./data
ENV THESIS_RUST_BIND=0.0.0.0:8000 \
    SCOOP_DATA_DIR=/var/lib/scoop \
    SOURCE_RESEARCH_CACHE_DIR=/var/lib/scoop/source-profiles \
    DEBUG_LOG_DIR=/var/lib/scoop/logs \
    RUST_LOG=info
USER scoop
EXPOSE 8000
HEALTHCHECK --interval=10s --timeout=5s --start-period=40s --retries=10 \
    CMD curl --fail --silent http://127.0.0.1:8000/health/ready || exit 1
ENTRYPOINT ["/usr/local/bin/thesis-server"]
