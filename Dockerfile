# Multi-stage Dockerfile for Chernobyl: Recall Headless Server & Master Server Nodes
FROM ubuntu:24.04 AS builder

RUN apt-get update && apt-get install -y --no-install-recommends \
    build-essential \
    cmake \
    git \
    ca-certificates \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /src
COPY . .

RUN cmake -B /build \
        -DCMAKE_BUILD_TYPE=Release \
        -DCHERNOBYL_BUILD_SERVER=ON \
        -DCHERNOBYL_BUILD_MASTER_SERVER=ON \
        -DCHERNOBYL_BUILD_CLIENT_MOD=OFF \
        -DCHERNOBYL_BUILD_LAUNCHER=OFF \
    && cmake --build /build --target ChernobylServer ChernobylMasterServer -j"$(nproc)"

FROM ubuntu:24.04 AS runtime

RUN useradd --system --no-create-home chernobyl
WORKDIR /app

COPY --from=builder /build/bin/server/ChernobylServer /usr/local/bin/ChernobylServer
COPY --from=builder /build/bin/master/ChernobylMasterServer /usr/local/bin/ChernobylMasterServer

USER chernobyl

EXPOSE 7777/udp
EXPOSE 17770/udp

ENTRYPOINT []
CMD ["ChernobylServer", "--port", "7777", "--tickrate", "60"]
