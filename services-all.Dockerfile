# World-Office Microservices — unified multi-service build
# =========================================================
# Builds ALL six Rust microservices in ONE shared compile stage (deps built
# once), then exposes six thin runtime images via --target.
#
# Build one (compiles everything, cached by buildkit for subsequent targets):
#   docker build --target wo-identity-service -t registry.example/world-office/identity-service:latest .
#
# Registry + tag override for the intended push target:
#   REGISTRY=registry.openedusuite.org
#   NAMESPACE=world-office

ARG REGISTRY_NAMESPACE=world-office

# ---------------------------------------------------------------------------
# Stage 1: compile all six service binaries once
# ---------------------------------------------------------------------------
FROM rust:bookworm AS builder

WORKDIR /app

# System deps needed by some crates (xmlsec for samael / identity-service;
# libclang-dev required by bindgen used by samael's xmlsec-rs build script).
RUN apt-get update && \
    apt-get install -y --no-install-recommends libxmlsec1-dev libxml2-dev libclang-dev && \
    rm -rf /var/lib/apt/lists/*

# The full workspace root — Cargo needs every member present for resolution.
COPY Cargo.toml ./
COPY Cargo.lock ./
COPY core/ ./core/
COPY services/ ./services/
COPY core-enterprise/ ./core-enterprise/
COPY services-enterprise/ ./services-enterprise/

ENV CARGO_TARGET_DIR=/app/target
# One invocation → shared dependencies compiled exactly once.
RUN cargo build --release \
      -p identity-service \
      -p storage-service \
      -p conversion-service \
      -p coauthoring-service \
      -p session-service \
      -p api-gateway

# ---------------------------------------------------------------------------
# Runtime base: non-root user, curl for healthchecks, ca-certificates.
# ---------------------------------------------------------------------------
FROM debian:bookworm-slim AS runtime-base
RUN apt-get update && \
    apt-get install -y --no-install-recommends ca-certificates curl libxmlsec1-openssl libxml2 && \
    rm -rf /var/lib/apt/lists/* && \
    groupadd --gid 1001 worldoffice && \
    useradd --uid 1001 --gid worldoffice --create-home --shell /bin/false worldoffice && \
    mkdir -p /var/lib/worldoffice/data /var/lib/worldoffice/logs /var/log/worldoffice && \
    chown -R worldoffice:worldoffice /var/lib/worldoffice /var/log/worldoffice

# ---------------------------------------------------------------------------
# One thin runtime stage per service.
# ---------------------------------------------------------------------------
FROM runtime-base AS wo-identity-service
COPY --from=builder --chown=worldoffice:worldoffice /app/target/release/identity-service /usr/local/bin/identity-service
USER worldoffice
WORKDIR /var/lib/worldoffice
EXPOSE 8001
ENTRYPOINT ["/usr/local/bin/identity-service"]

FROM runtime-base AS wo-storage-service
COPY --from=builder --chown=worldoffice:worldoffice /app/target/release/storage-service /usr/local/bin/storage-service
USER worldoffice
WORKDIR /var/lib/worldoffice
EXPOSE 8002
ENTRYPOINT ["/usr/local/bin/storage-service"]

FROM runtime-base AS wo-conversion-service
COPY --from=builder --chown=worldoffice:worldoffice /app/target/release/conversion-service /usr/local/bin/conversion-service
USER worldoffice
WORKDIR /var/lib/worldoffice
EXPOSE 8003
ENTRYPOINT ["/usr/local/bin/conversion-service"]

FROM runtime-base AS wo-coauthoring-service
COPY --from=builder --chown=worldoffice:worldoffice /app/target/release/coauthoring-service /usr/local/bin/coauthoring-service
USER worldoffice
WORKDIR /var/lib/worldoffice
EXPOSE 8004
ENTRYPOINT ["/usr/local/bin/coauthoring-service"]

FROM runtime-base AS wo-session-service
COPY --from=builder --chown=worldoffice:worldoffice /app/target/release/session-service /usr/local/bin/session-service
USER worldoffice
WORKDIR /var/lib/worldoffice
EXPOSE 8005
ENTRYPOINT ["/usr/local/bin/session-service"]

FROM runtime-base AS wo-api-gateway
COPY --from=builder --chown=worldoffice:worldoffice /app/target/release/api-gateway /usr/local/bin/api-gateway
USER worldoffice
WORKDIR /var/lib/worldoffice
EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/api-gateway"]
