#!/usr/bin/env bash
# Runs the native client headlessly to host the demo hotel, then serves the
# browser bundle that talks to it.
set -euo pipefail

PORT="${PORT:-8080}"
XVFB_DISPLAY="${XVFB_DISPLAY:-:99}"
XVFB_SCREEN="${XVFB_SCREEN:-1280x800x24}"
DEMO_PORT="${OC_DEMO_PORT:-9001}"
OC_CACHE="${OC_CACHE:-/data/cache}"

export DISPLAY="$XVFB_DISPLAY"
export OC_DEMO_PORT="$DEMO_PORT"
export OC_CACHE
export WEB_ROOT="${WEB_ROOT:-/opt/web}"
export CONTENT_ROOT="${CONTENT_ROOT:-/opt/content}"
export MIRROR_CACHE="${MIRROR_CACHE:-/data/asset-mirror}"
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

# The client needs a window manager to own the input focus on its window.
matchbox-window-manager -use_titlebar no >/tmp/wm.log 2>&1 &
pids+=($!)

# The demo hotel only exists inside the client: it speaks the real protocol, so
# the browser talks to this process through the relay in the web server.
(
  while true; do
    echo "[entrypoint] starting demo hotel on port $DEMO_PORT"
    rustbbo --demo || echo "[entrypoint] demo hotel exited with status $?"
    sleep 5
  done
) &
pids+=($!)

echo "[entrypoint] waiting for the demo hotel on 127.0.0.1:$DEMO_PORT"
for _ in $(seq 1 240); do
  if (exec 3<>/dev/tcp/127.0.0.1/"$DEMO_PORT") 2>/dev/null; then
    echo "[entrypoint] demo hotel is listening"
    break
  fi
  sleep 0.5
done

echo "[entrypoint] serving the browser bundle on 0.0.0.0:$PORT"
python3 "$WEB_ROOT/server.py"
