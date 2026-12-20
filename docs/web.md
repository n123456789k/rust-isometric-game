# The browser build

The client is a native `winit` + `wgpu` window. This branch adds a second build
target, `wasm32-unknown-unknown`, so the same engine runs in a page against a
canvas.

```bash
rustup target add wasm32-unknown-unknown
cargo build --target wasm32-unknown-unknown -p client --no-default-features --lib
wasm-bindgen --target web --no-typescript --out-dir <out> target/wasm32-unknown-unknown/debug/client.wasm
```

`--no-default-features` turns off the `native` feature, which is what gates the
`rustbbo` and `layout_views` binaries; the wasm build produces only the library
plus the `run()` entry point in `src/web.rs`.

## What had to change

The engine, the protocol, the UI and text stacks, the asset formats, the renderer
and the sound mixer already built for wasm untouched. The work was in the IO
layer, which the desktop build gets from the operating system:

| Piece | Desktop | Browser |
|---|---|---|
| Transport (`engine/net.rs`) | `tokio-tungstenite` on a worker thread | `web_sys::WebSocket` driving the same `Transport` API |
| HTTP (`assets/fetch.rs`) | `ureq` in a worker pool | synchronous `XMLHttpRequest`, one job per `poll` |
| Entropy | OS | `getrandom` with the `wasm_js` backend (`.cargo/config.toml`) |
| Process stats | `sysinfo` | omitted; the overlay shows frame timings only |
| Clipboard | `arboard` | not wired up yet |
| Demo hotel | a local `TcpListener` inside the client | runs beside the page; the client dials its own origin |
| Entry point (`src/web.rs`) | `main.rs` | `run()`, with the GPU device awaited before the event loop starts |

The demo's local HTTP servers (habbicons, thumbnails) are desktop-only for now,
so the browser build reads those assets from the CDN directly.

## Still to do

- The demo hotel and the asset servers have to run next to the page, and the
  hotel's own gamedata endpoint needs a CORS proxy, since it sends no
  `access-control-allow-origin` while the image CDN does.
- Nothing has been rendered in a browser yet: the build compiles, but the first
  frame, the canvas hand-off and the input mapping are unverified.
