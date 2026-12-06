FROM lukemathwalker/cargo-chef:latest-rust-1.85-bookworm AS chef
WORKDIR /app

FROM chef AS planner
COPY Cargo.toml Cargo.lock ./
COPY src ./src
RUN cargo chef prepare --recipe-path recipe.json

FROM chef AS builder
COPY --from=planner /app/recipe.json recipe.json
RUN cargo chef cook --release --locked --recipe-path recipe.json
COPY Cargo.toml Cargo.lock ./
COPY src ./src
RUN cargo build --release --locked --bin deadzone-server --bin loadtest

FROM gcr.io/distroless/cc-debian12:nonroot AS runtime
WORKDIR /app
COPY --from=builder /app/target/release/deadzone-server /usr/local/bin/deadzone-server
COPY --from=builder /app/target/release/loadtest /usr/local/bin/loadtest

ENV HTTP_BIND_ADDR=0.0.0.0:8088 \
    UDP_BIND_IP=0.0.0.0 \
    UDP_BASE_PORT=7777 \
    LOBBY_COUNT=1 \
    MAX_PLAYERS_PER_LOBBY=300 \
    TICK_RATE_HZ=60 \
    DB_PATH=/tmp/deadzone_cluster.db \
    SHUTDOWN_GRACE_SECS=10

EXPOSE 8088/tcp
EXPOSE 7777/udp

USER nonroot:nonroot
HEALTHCHECK --interval=15s --timeout=3s --start-period=5s --retries=3 \
    CMD ["/usr/local/bin/deadzone-server", "--healthcheck"]

ENTRYPOINT ["/usr/local/bin/deadzone-server"]
