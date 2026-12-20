#!/usr/bin/env bash
# Boots a virtual X display, a window manager, the VNC bridge to the browser and
# the client itself.
set -euo pipefail

PORT="${PORT:-8080}"
XVFB_DISPLAY="${XVFB_DISPLAY:-:99}"
XVFB_SCREEN="${XVFB_SCREEN:-1280x800x24}"
VNC_PORT="${VNC_PORT:-5900}"
OC_CACHE="${OC_CACHE:-/data/cache}"

export DISPLAY="$XVFB_DISPLAY"
export OC_CACHE
export LIBGL_ALWAYS_SOFTWARE=1
export WGPU_BACKEND="${WGPU_BACKEND:-vulkan}"
export WINIT_UNIX_BACKEND=x11
export XDG_RUNTIME_DIR=/tmp/xdg
export RUST_LOG="${RUST_LOG:-info,wgpu_core=warn,wgpu_hal=warn,naga=warn}"

# The lavapipe descriptor is lvp_icd.json on Debian but carries an architecture
# suffix on other Mesa builds, so look it up instead of hard-coding the name.
if [ -z "${VK_ICD_FILENAMES:-}" ]; then
  VK_ICD_FILENAMES="$(ls /usr/share/vulkan/icd.d/lvp_icd*.json 2>/dev/null | head -n1 || true)"
fi
export VK_ICD_FILENAMES
export VK_DRIVER_FILES="$VK_ICD_FILENAMES"
echo "[entrypoint] software vulkan icd: ${VK_ICD_FILENAMES:-<none found, using loader defaults>}"

mkdir -p "$OC_CACHE" "$XDG_RUNTIME_DIR"
chmod 700 "$XDG_RUNTIME_DIR"

pids=()
shutdown() {
  for pid in "${pids[@]:-}"; do
    kill "$pid" 2>/dev/null || true
  done
  wait 2>/dev/null || true
}
trap shutdown EXIT INT TERM

echo "[entrypoint] virtual display $XVFB_DISPLAY ($XVFB_SCREEN)"
Xvfb "$XVFB_DISPLAY" -screen 0 "$XVFB_SCREEN" -nolisten tcp -ac -noreset +extension GLX +extension RANDR +render >/tmp/xvfb.log 2>&1 &
pids+=($!)

ready=0
for _ in $(seq 1 60); do
  if xdpyinfo -display "$XVFB_DISPLAY" >/dev/null 2>&1; then
    ready=1
    break
  fi
  sleep 0.5
done
if [ "$ready" -ne 1 ]; then
  echo "[entrypoint] X display did not come up" >&2
  cat /tmp/xvfb.log >&2 || true
  exit 1
fi

# A window manager is what puts the input focus on the game window. Bare X
# leaves the focus on PointerRoot, the window never sees FocusIn, and the
# client silently drops every keystroke.
if command -v matchbox-window-manager >/dev/null 2>&1; then
  echo "[entrypoint] window manager on $XVFB_DISPLAY"
  matchbox-window-manager -use_titlebar no >/tmp/wm.log 2>&1 &
  pids+=($!)
fi

# Safety net for the same problem: if the window manager dies or never takes,
# keep handing the input focus back to the client's window.
(
  while true; do
    wid="$(xdotool search --name Rustbbo 2>/dev/null | head -n1 || true)"
    if [ -n "$wid" ]; then
      xdotool windowfocus "$wid" >/dev/null 2>&1 || true
    fi
    sleep 5
  done
) >/dev/null 2>&1 &
pids+=($!)

echo "[entrypoint] VNC server on 127.0.0.1:$VNC_PORT"
x11vnc -display "$XVFB_DISPLAY" -localhost -forever -shared -nopw -rfbport "$VNC_PORT" -quiet >/tmp/x11vnc.log 2>&1 &
pids+=($!)

echo "[entrypoint] noVNC on 0.0.0.0:$PORT"
websockify --web=/usr/share/novnc "$PORT" "localhost:$VNC_PORT" >/tmp/websockify.log 2>&1 &
pids+=($!)

while true; do
  echo "[entrypoint] starting client: rustbbo --demo"
  set +e
  rustbbo --demo
  status=$?
  set -e
  echo "[entrypoint] client exited with status $status; restarting in 5s"
  sleep 5
done
