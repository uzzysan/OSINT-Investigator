# Vesica — single binary with the frontend embedded at compile time.
# Stage 1 builds the SPA; stage 2 builds the server with web/dist in place
# (rust-embed bakes it into the release binary); stage 3 is a minimal
# runtime with the data volume owned by an unprivileged user.

FROM node:22-alpine AS web
WORKDIR /web
COPY web/package.json web/package-lock.json ./
RUN npm ci
COPY web/ ./
RUN npm run build

FROM rust:1.95-bookworm AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock rust-toolchain.toml ./
COPY crates ./crates
COPY migrations ./migrations
COPY --from=web /web/dist web/dist
RUN cargo build --release -p vesica

FROM debian:bookworm-slim
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates \
 && rm -rf /var/lib/apt/lists/*
COPY --from=build /src/target/release/vesica /usr/local/bin/vesica
# Case data lives on a volume: the database and the attachment blobs. The
# mountpoint is created here so the anonymous/first-use volume is owned by
# the unprivileged user, not root.
RUN mkdir -p /data && chown 1000:1000 /data
ENV VESICA_DB_PATH=/data/vesica.sqlite \
    VESICA_BLOB_DIR=/data/blobs \
    VESICA_BIND_ADDR=0.0.0.0 \
    VESICA_PORT=8787
USER 1000:1000
VOLUME /data
EXPOSE 8787
ENTRYPOINT ["vesica"]
CMD ["serve"]
