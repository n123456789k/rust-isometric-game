# Running the client in a container

The client is a native `winit` + `wgpu` window, so a container has no display and
no GPU to give it. This image supplies both in software and streams the result to
a browser:

| Piece | Job |
|---|---|
| `Xvfb` | a 1280x800 virtual X display |
| `matchbox-window-manager` | puts the X input focus on the game window; without a window manager the focus stays on PointerRoot and the client drops every keystroke |
| Mesa `lavapipe` | a CPU Vulkan implementation, so `wgpu` gets a real adapter with no GPU present |
| `x11vnc` + `websockify`/`noVNC` | the display as a web page on `$PORT` |
| `rustbbo --demo` | the offline demo hotel, so no hotel SSO ticket is needed |

```bash
docker build -t rust-isometric-game .
docker run --rm -p 8080:8080 -v rust-isometric-game-cache:/data rust-isometric-game
# then open http://localhost:8080/
```

Environment knobs: `PORT` (web port, default 8080), `XVFB_SCREEN` (default
`1280x800x24`), `VNC_PORT` (default 5900), `OC_CACHE` (asset cache, default
`/data/cache`), `WGPU_BACKEND` (default `vulkan`).

The first frame takes a while: the client reads the hotel's public gamedata and
its CDN bundles at startup, and software rendering is slow. Mount a volume at
`/data` so the asset cache survives a restart.

Nothing here is authenticated, so only expose this while you are testing it.
