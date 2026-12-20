# The browser build

The client is a native `winit` + `wgpu` window. A second build target,
`wasm32-unknown-unknown`, lets the same engine run in a page against a canvas: the
renderer draws through WebGL2 and nothing is streamed or mirrored.

```bash
rustup target add wasm32-unknown-unknown
cargo build --release --target wasm32-unknown-unknown -p client --no-default-features --lib
wasm-bindgen --target web --no-typescript --out-dir web \
  target/wasm32-unknown-unknown/release/client.wasm
python3 web/server.py     # then open http://localhost:8080/
```

`--no-default-features` turns off the `native` feature, which gates the `rustbbo`
and `layout_views` binaries; the wasm build produces the library plus the `run()`
entry point in `src/web.rs`.

## What had to change

The engine, the protocol, the UI and text stacks, the asset formats, the renderer
and the sound mixer built for wasm untouched. The work was in the IO layer, which
the desktop build gets from the operating system:

| Piece | Desktop | Browser |
|---|---|---|
| Transport (`engine/net.rs`) | `tokio-tungstenite` on a worker thread | `web_sys::WebSocket` driving the same `Transport` API, subprotocol included |
| HTTP (`assets/fetch.rs`) | `ureq` in a worker pool | synchronous `XMLHttpRequest`, one job per `poll` |
| Clock | `std::time` | `web-time` (std's types on native, `performance.now()` on wasm) |
| Dates | `jiff` | `jiff` with its `js` backend |
| Entropy | OS | `getrandom` with the `wasm_js` backend (`.cargo/config.toml`) |
| Threads | `std::thread` | the same work runs at the call site; the fetch pool completes one job per `poll` |
| Process stats | `sysinfo` | omitted; the overlay shows frame timings only |
| Clipboard | `arboard` | not wired up |
| Demo hotel | a local `TcpListener` inside the client | runs beside the page; the client dials its own origin |
| Entry point (`src/web.rs`) | `main.rs` | `run()`, with the GPU device awaited before the event loop starts |

Four things about the browser side are worth knowing before touching it:

- **The backend is WebGL2.** `wgpu` enables only WebGPU for wasm by default, so the
  instance is built with `Backends::GL`.
- **A WebGL2 device needs downlevel limits.** It has no compute, so
  `Limits::downlevel_webgl2_defaults()` is required or the device request fails on
  `max_compute_workgroups_per_dimension`.
- **The subprotocol must be offered**, or the browser rejects the hotel's
  `Sec-WebSocket-Protocol` response header outright.
- **The canvas is winit's**, and it is only appended to the page when the window is
  created with `with_append(true)`.

The demo's local HTTP servers (habbicons, thumbnails) are desktop-only, so the
browser build reads those assets from the CDN.

## Serving it

`web/server.py` is the whole deployment: it serves the bundle, proxies the hotel's
gamedata — which is served without CORS headers, so its host names are rewritten to
this origin, under the scheme the page is really using — and relays `/websocket` to
the demo hotel running beside it. Assets come from the Habbo CDN directly, which
does send `access-control-allow-origin`.
