# ===========================================================================
# World-Office Document Server — multi-stage Docker build
# Image: worldoffice/documentserver:latest
# ===========================================================================

# ---------------------------------------------------------------------------
# Stage 1: Build the Rust binary
# ---------------------------------------------------------------------------
FROM rust:bookworm AS builder

WORKDIR /app

# Copy the workspace Cargo.toml and all member directories — Cargo requires
# all workspace members to be present for dependency resolution, even when
# building a single crate with -p.
COPY Cargo.toml ./
COPY Cargo.lock ./
COPY core/ ./core/
COPY services/ ./services/
COPY core-enterprise/ ./core-enterprise/
COPY services-enterprise/ ./services-enterprise/

# Build only the wo-docserver binary in release mode.
# CARGO_TARGET_DIR is set to /app/target to avoid polluting the source tree.
ENV CARGO_TARGET_DIR=/app/target
RUN cargo build --release -p wo-docserver

# ---------------------------------------------------------------------------
# G-RASTER: stage the pdfium runtime for the pdf→png conversion.
#
# wo-pdf-render's build.rs vendors libpdfium (auto-download, or the CI cache
# from .github/actions/setup-pdfium-cache) and the docserver binary dlopen()s
# it AT RUNTIME — the conversion service cannot serve pdf→png without the
# .so present in the runtime image. Copy whatever version was vendored to a
# stable path; this fails the build loudly if pdfium went missing (a
# converter that dlopens nothing in prod is a fake).
# ---------------------------------------------------------------------------
RUN mkdir -p /app/pdfium && \
    vendored="$(find /usr/local/cargo/pdfium-vendored "$HOME/.cargo/pdfium-vendored" \
        -name 'libpdfium.so' -print -quit 2>/dev/null)" && \
    [ -n "$vendored" ] && \
    cp "$vendored" /app/pdfium/libpdfium.so

# ---------------------------------------------------------------------------
# Stage 2: Minimal runtime image
# ---------------------------------------------------------------------------
FROM debian:bookworm-slim AS runtime

# Install runtime dependencies: curl for the HEALTHCHECK, ca-certificates for
# HTTPS outbound requests (WOPI callbacks, reqwest).
RUN apt-get update && \
    apt-get install -y --no-install-recommends ca-certificates curl && \
    rm -rf /var/lib/apt/lists/*

# Create a non-root user and group (matching the OpenCloud Dockerfile pattern).
RUN groupadd --gid 1001 worldoffice && \
    useradd --uid 1001 --gid worldoffice --create-home --shell /bin/false worldoffice

WORKDIR /app

# Copy the compiled binary from the builder stage.
COPY --from=builder --chown=worldoffice:worldoffice /app/target/release/wo-docserver /usr/local/bin/wo-docserver

# G-RASTER: the pdf→png conversion (wo-docserver pdf_png, via
# wo_pdf_render::render_page_png) dlopen()s libpdfium AT RUNTIME. Without
# this library in the runtime stage every pdf→png conversion would answer
# "pdfium render backend unavailable" — an honest failure, but a converter
# that cannot run in prod is a fake. PDFIUM_BINDINGS_LIBRARY_PATH is the
# first resolution step in PdfiumBackend::new(), so pinning it here makes
# the load independent of the path build.rs baked in at compile time.
ENV PDFIUM_BINDINGS_LIBRARY_PATH=/app/pdfium/libpdfium.so
COPY --from=builder --chown=worldoffice:worldoffice /app/pdfium/libpdfium.so /app/pdfium/libpdfium.so

# Copy pre-built frontend editor UI assets (built by CI and extracted to
# frontend-dist/).  Each subdirectory matches a Vite base path:
#   word/ sheet/ slide/ pdf/ diagram/
# These are served by wo-docserver's static_files::editor_ui_service().
COPY --chown=worldoffice:worldoffice frontend-dist/ /app/editor-ui/

# Copy Hunspell dictionaries for the frontend spellchecker. The
# /dictionaries/{*path} route handler serves these with locale code
# normalization (en-US → en_US).
COPY --chown=worldoffice:worldoffice assets/dictionaries/ /app/assets/dictionaries/

# Copy a minimal demo document for the standalone demo endpoint.
COPY --chown=worldoffice:worldoffice assets/demo.docx /app/assets/demo.docx

# Writable data dir for saved editor documents (DOCSERVER_DATA_DIR default
# "./data" resolves to /app/data in the container workdir).
RUN mkdir -p /app/data && chown worldoffice:worldoffice /app/data

# Create data directories expected by the OpenCloud integration volumes.
RUN mkdir -p /var/www/worldoffice/Data /var/log/worldoffice /var/lib/worldoffice && \
    chown -R worldoffice:worldoffice /var/www/worldoffice /var/log/worldoffice /var/lib/worldoffice

# Switch to the non-root user.
USER worldoffice

# ---------------------------------------------------------------------------
# Environment variables — documented for operators.
#
#   DOCSERVER_HOST    Bind host             (default: 0.0.0.0)
#   DOCSERVER_PORT    Bind port             (default: 80)
#   JWT_SECRET        JWT signing key       (REQUIRED — must match OCIS secret)
#   WOPI_HOST_URL     WOPI upstream URL     (default: http://ocis:9200)
#   EDITOR_UI_DIR     Editor UI assets dir  (default: ./editor-ui)
#   DOCSERVER_DATA_DIR Local data directory (default: ./data)
#
# Only set the port explicitly so the default (80) is clear to operators.
# ---------------------------------------------------------------------------
ENV DOCSERVER_PORT=80
ENV DEMO_DOC_PATH=/app/assets/demo.docx

# Expose the default bind port.  The OpenCloud compose maps this internally
# via DOCUMENT_SERVER_INTERNAL_PORT=80 and publishes through Traefik.
EXPOSE 80

# Health check against the /health endpoint.
HEALTHCHECK --interval=30s --timeout=3s --start-period=10s --retries=3 \
    CMD curl -f http://localhost:${DOCSERVER_PORT}/health || exit 1

ENTRYPOINT ["wo-docserver"]
