# Deployment image: the native client runs on a virtual X display with Mesa's
# software Vulkan driver (lavapipe), and the display is streamed to a browser
# through x11vnc + noVNC, which is what makes the desktop build testable from a
# plain URL.

FROM rust:bookworm AS builder

ENV CARGO_TERM_COLOR=always \
    CARGO_NET_RETRY=10 \
    CARGO_INCREMENTAL=0

RUN apt-get update \
 && apt-get install -y --no-install-recommends pkg-config libasound2-dev \
 && rm -rf /var/lib/apt/lists/*

WORKDIR /src

COPY Cargo.toml Cargo.lock rustfmt.toml ./
COPY crates ./crates
COPY tools ./tools

RUN cargo build --release --locked -p client

FROM debian:trixie-slim AS runtime

ENV DEBIAN_FRONTEND=noninteractive

RUN apt-get update \
 && apt-get install -y --no-install-recommends \
      xvfb \
      x11vnc \
      x11-utils \
      xdotool \
      matchbox-window-manager \
      novnc \
      websockify \
      mesa-vulkan-drivers \
      mesa-utils \
      vulkan-tools \
      libvulkan1 \
      libgl1 \
      libglx-mesa0 \
      libgl1-mesa-dri \
      libasound2t64 \
      libxkbcommon-x11-0 \
      libxcursor1 \
      libxrandr2 \
      libxi6 \
      libx11-xcb1 \
      ca-certificates \
      curl \
      procps \
      tini \
 && rm -rf /var/lib/apt/lists/*

COPY --from=builder /src/target/release/rustbbo /usr/local/bin/rustbbo

COPY deploy/entrypoint.sh /opt/deploy/entrypoint.sh
COPY deploy/index.html /usr/share/novnc/index.html

RUN chmod +x /opt/deploy/entrypoint.sh

ENV PORT=8080 \
    OC_CACHE=/data/cache

EXPOSE 8080

ENTRYPOINT ["/usr/bin/tini", "--", "/opt/deploy/entrypoint.sh"]
