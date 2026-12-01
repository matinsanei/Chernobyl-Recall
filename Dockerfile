# Multi-stage Dockerfile for Chornobyl: Recall Headless Server & Master Server Nodes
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
        -DCHORNOBYL_BUILD_SERVER=ON \
        -DCHORNOBYL_BUILD_MASTER_SERVER=ON \
        -DCHORNOBYL_BUILD_CLIENT_MOD=OFF \
        -DCHORNOBYL_BUILD_LAUNCHER=OFF \
    && cmake --build /build --target ChornobylServer ChornobylMasterServer -j"$(nproc)"

FROM ubuntu:24.04 AS runtime

RUN useradd --system --no-create-home chornobyl
WORKDIR /app

COPY --from=builder /build/bin/server/ChornobylServer /usr/local/bin/ChornobylServer
COPY --from=builder /build/bin/master/ChornobylMasterServer /usr/local/bin/ChornobylMasterServer

USER chornobyl

EXPOSE 7777/udp
EXPOSE 17770/udp

ENTRYPOINT []
CMD ["ChornobylServer", "--port", "7777", "--tickrate", "60"]
