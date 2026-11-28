# The `pcx` daemon as release.yml builds it (post-cortex-daemon, with
# SurrealDB storage and Voyage reranking), on Debian.
#
#   docker build -t pcx .
#   docker run --rm -p 3737:3737 -e PC_HOST=0.0.0.0 -e PC_AUTH_TOKEN=change-me \
#     -v pcx-data:/root/.post-cortex pcx start

# Build stage: the workspace's toolchain (rust-version in Cargo.toml), protoc
# and the well-known types' protos (Debian keeps them in libprotobuf-dev) for
# the gRPC stubs, clang for RocksDB's bindings.
FROM rust:1.95-bookworm AS builder
RUN apt-get update \
    && apt-get install -y --no-install-recommends protobuf-compiler libprotobuf-dev clang libclang-dev \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY . .
RUN cargo build --release -p post-cortex-daemon --bin pcx --features surrealdb-storage,rerank-voyage

# Runtime stage
FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/*
COPY --from=builder /app/target/release/pcx /usr/local/bin/pcx
RUN mkdir -p /root/.post-cortex/data
ENV PC_DATA_DIR=/root/.post-cortex/data
ENV RUST_LOG=info
ENTRYPOINT ["pcx"]
