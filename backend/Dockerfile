# ---- build ----
FROM rust:1-bookworm AS build
WORKDIR /app
COPY Cargo.toml Cargo.lock* ./
COPY src src
COPY migrations migrations
RUN cargo build --release

# ---- run ----
# trixie: its ffmpeg (7.1) shapes Bangla text in drawtext with harfbuzz; bookworm's 5.1 does not.
# The API uses rustls only, so the bookworm-built binary runs here unchanged.
FROM debian:trixie-slim
# python3-pil + libraqm0: scripts/render-square.py draws the vacancy post picture with Bangla shaped
# correctly (ffmpeg's drawtext here does not shape Bangla).
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates ffmpeg python3 python3-pil libraqm0 \
 && rm -rf /var/lib/apt/lists/*
COPY --from=build /app/target/release/janata-api /usr/local/bin/janata-api
# Content generator: brand DNA, fonts and the ffmpeg render script (docs/04-architecture.md §content).
COPY content /opt/janata/content
COPY scripts/render-post.sh /opt/janata/scripts/render-post.sh
COPY scripts/render-square.py /opt/janata/scripts/render-square.py
ENV CONTENT_DIR=/opt/janata/content
# render-post.sh writes temporary text files inside CONTENT_DIR.
# Strip CR in case the files were checked out with Windows line endings.
RUN sed -i 's/\r$//' /opt/janata/scripts/render-post.sh /opt/janata/content/brand.env \
 && chmod +x /opt/janata/scripts/render-post.sh && chown nobody /opt/janata/content
ENV BIND_ADDR=0.0.0.0:8080
ENV UPLOAD_DIR=/data/uploads
# Photo storage (a Docker volume is mounted here); writable by the non-root user.
RUN mkdir -p /data/uploads && chown nobody /data/uploads
EXPOSE 8080
USER nobody
CMD ["janata-api"]
