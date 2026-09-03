# adminx-suite — container image for adminx-demo (Axum + MongoDB).
#
# Multi-stage: build in a full Rust image (needs the whole workspace, since
# adminx-demo depends on the other members by path), ship only the compiled
# binary in a slim runtime image.
#
# Build context must be this directory (adminx-suite/), so the build stage can
# see every workspace member adminx-demo depends on.

# ---------- build ----------
FROM rust:1.89-slim-bookworm AS build
WORKDIR /workspace

# System deps needed to compile (OpenSSL for crates that need it at build time;
# the mongodb driver itself is pure-Rust/rustls, no native TLS lib required).
RUN apt-get update && apt-get install -y --no-install-recommends \
    pkg-config libssl-dev \
    && rm -rf /var/lib/apt/lists/*

# Copy the whole workspace — adminx-demo path-depends on every member.
COPY . .

# Build only the demo binary, with the Axum + MongoDB feature combination.
# (See adminx-demo/Cargo.toml for the other combos: actix/seaorm etc.)
RUN cargo build --release -p adminx-demo --no-default-features --features axum,mongo

# ---------- runtime ----------
FROM debian:bookworm-slim AS runtime
WORKDIR /app

RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --create-home --home-dir /app appuser

COPY --from=build /workspace/target/release/adminx-demo /usr/local/bin/adminx-demo

# Uploaded files (adminx-attachments, local backend) persist here — mount a
# volume at this path in docker-compose.yml.
RUN mkdir -p /app/adminx_uploads && chown -R appuser:appuser /app
USER appuser

ENV PORT=8080
EXPOSE 8080

ENTRYPOINT ["adminx-demo"]
