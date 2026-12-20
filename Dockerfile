# The browser build. One image serves both halves: the native client, run
# headless on a virtual display, hosts the demo hotel and the real protocol,
# while the wasm bundle it serves is what the browser actually runs.

FROM rust:bookworm AS builder

ENV CARGO_TERM_COLOR=always \
    CARGO_NET_RETRY=10 \
    CARGO_INCREMENTAL=0

RUN apt-get update \
 && apt-get install -y --no-install-recommends pkg-config libasound2-dev curl ca-certificates xz-utils \
 && rm -rf /var/lib/apt/lists/*

RUN rustup target add wasm32-unknown-unknown

WORKDIR /src

COPY Cargo.toml Cargo.lock rustfmt.toml ./
COPY .cargo ./.cargo
COPY crates ./crates
COPY tools ./tools

RUN cargo build --release -p client
RUN cargo build --release --target wasm32-unknown-unknown -p client --no-default-features --lib

RUN curl -fsSL -o /tmp/wb.tar.gz \
      "https://github.com/rustwasm/wasm-bindgen/releases/download/0.2.130/wasm-bindgen-0.2.130-x86_64-unknown-linux-musl.tar.gz" \
 && tar -xzf /tmp/wb.tar.gz -C /tmp \
 && cp /tmp/wasm-bindgen-0.2.130-x86_64-unknown-linux-musl/wasm-bindgen /usr/local/bin/ \
 && rm -rf /tmp/wb.tar.gz

COPY web ./web
RUN wasm-bindgen --target web --no-typescript --out-dir web target/wasm32-unknown-unknown/release/client.wasm

FROM debian:trixie-slim AS runtime

ENV DEBIAN_FRONTEND=noninteractive

RUN apt-get update \
 && apt-get install -y --no-install-recommends \
      xvfb \
      x11-utils \
      xdotool \
      matchbox-window-manager \
      mesa-vulkan-drivers \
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
      python3 \
      ca-certificates \
      curl \
      procps \
      tini \
 && rm -rf /var/lib/apt/lists/*

COPY --from=builder /src/target/release/rustbbo /usr/local/bin/rustbbo
COPY --from=builder /src/web /opt/web
COPY content /opt/content

COPY deploy/web-entrypoint.sh /opt/deploy/entrypoint.sh
RUN chmod +x /opt/deploy/entrypoint.sh

ENV PORT=8080 \
    OC_DEMO_PORT=9001 \
    OC_CACHE=/data/cache \
    WEB_ROOT=/opt/web \
    CONTENT_ROOT=/opt/content \
    MIRROR_CACHE=/data/asset-mirror

EXPOSE 8080

ENTRYPOINT ["/usr/bin/tini", "--", "/opt/deploy/entrypoint.sh"]
