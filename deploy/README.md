# The browser build

The page runs the client itself: `crates/client` is compiled to
`wasm32-unknown-unknown` and the renderer draws into a `<canvas>` through WebGL.
Nothing is streamed or mirrored — there is no remote display involved.

The image carries both halves, because the demo hotel is a real WebSocket server
and cannot run inside a browser tab:

| Piece | Job |
|---|---|
| `rustbbo --demo` (native) | hosts the demo hotel on `OC_DEMO_PORT`; needs `Xvfb` and Mesa `lavapipe` only because the client always opens a window |
| `web/client_bg.wasm` + `client.js` | the client compiled for the browser, produced by `wasm-bindgen` |
| `web/server.py` | serves the bundle, proxies the hotel's gamedata from the hotel's website (which sends no CORS headers) with its host names rewritten to this origin, and relays `/websocket` to the demo hotel |

```bash
docker build -t rust-isometric-game .
docker run --rm -p 8080:8080 -v rust-isometric-game-cache:/data rust-isometric-game
# then open http://localhost:8080/
```

Building the bundle outside the image:

```bash
rustup target add wasm32-unknown-unknown
cargo build --release --target wasm32-unknown-unknown -p client --no-default-features --lib
wasm-bindgen --target web --no-typescript --out-dir web \
  target/wasm32-unknown-unknown/release/client.wasm
```

Environment knobs: `PORT` (web port, default 8080), `OC_DEMO_PORT` (demo hotel,
default 9001), `OC_CACHE` (native asset cache, default `/data/cache`),
`WEB_ROOT` (bundle directory), `HOTEL_SITE` (what the gamedata proxy reads,
default `https://www.habbo.com`), `WGPU_BACKEND` (native half only).

Assets come from the Habbo CDN directly: it sends `access-control-allow-origin:
*`, so the browser can fetch them. Only the hotel's own gamedata endpoint needed
the proxy. Mount a volume at `/data` so the native half's asset cache survives a
restart.

Nothing here is authenticated, so only expose this while you are testing it.
