#!/usr/bin/env python3
"""Serves the browser bundle, mirrors the upstream assets, and bridges the demo hotel.

The page talks to one origin only. Nothing in the browser ever contacts the hotel:

* ``/`` and the bundle files come from ``web/``;
* ``/gamedata/...`` is proxied from the hotel's website, which serves it without
  CORS headers, and every hotel host name inside the responses is rewritten to
  this host so the URLs the client follows stay on this origin — that includes the
  asset CDN, so furniture, figures, badges and client bundles all come back here;
* anything else is served from ``CONTENT_ROOT`` if a file exists **at that exact
  path**, and otherwise fetched once from the upstream CDN and cached on disk.

That order is the point: dropping our own file at the same path as an upstream one
takes precedence automatically, so content can be replaced one file at a time
without touching the client or the server.

The demo hotel itself is the native client running with ``--demo`` and
``OC_DEMO_PORT`` set, so it keeps hosting the real protocol.
"""

import hashlib
import os
import re
import select
import socket
import sys
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import urlsplit

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.environ.get("WEB_ROOT", HERE)
CONTENT_ROOT = os.environ.get("CONTENT_ROOT", os.path.join(os.path.dirname(HERE), "content"))
PORT = int(os.environ.get("PORT", "8080"))
DEMO_HOST = os.environ.get("DEMO_HOST", "127.0.0.1")
DEMO_PORT = int(os.environ.get("OC_DEMO_PORT", "9001"))
SITE = os.environ.get("HOTEL_SITE", "https://www.habbo.com")
MIRROR_CACHE = os.environ.get("MIRROR_CACHE", "/data/asset-mirror")
MIRROR_HOSTS = [
    host.strip()
    for host in os.environ.get(
        "MIRROR_HOSTS", "https://images.habbo.com,https://www.habbo.com"
    ).split(",")
    if host.strip()
]
UA = (
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 "
    "(KHTML, like Gecko) Chrome/142.0 Safari/537.36"
)

# Any host of the brand we mirror, in any response that carries URLs.
BRAND = re.compile(r"https?://[a-z0-9.-]*habbo\.[a-z]{2,}(\.[a-z]{2,})?", re.IGNORECASE)

TYPES = {
    ".html": "text/html; charset=utf-8",
    ".js": "text/javascript; charset=utf-8",
    ".mjs": "text/javascript; charset=utf-8",
    ".wasm": "application/wasm",
    ".css": "text/css; charset=utf-8",
    ".json": "application/json",
    ".xml": "application/xml",
    ".txt": "text/plain; charset=utf-8",
    ".png": "image/png",
    ".gif": "image/gif",
    ".jpg": "image/jpeg",
    ".jpeg": "image/jpeg",
    ".svg": "image/svg+xml",
    ".ico": "image/x-icon",
    ".mp3": "audio/mpeg",
    ".ogg": "audio/ogg",
    ".wav": "audio/wav",
}


def content_type(path):
    return TYPES.get(os.path.splitext(path)[1].lower(), "application/octet-stream")


def http_get(url, timeout=60):
    request = urllib.request.Request(url, headers={"User-Agent": UA, "Accept": "*/*"})
    with urllib.request.urlopen(request, timeout=timeout) as response:
        return response.read(), response.headers.get("Content-Type", "")


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    server_version = "rustbbo-web"

    def log_message(self, format, *args):
        sys.stderr.write("[web] %s\n" % (format % args))

    def do_GET(self):
        split = urlsplit(self.path)
        path = split.path
        if path == "/websocket":
            return self.relay_websocket()
        if path.startswith("/gamedata/"):
            return self.proxy_gamedata(path, split.query)
        local = self.resolve(path)
        if local:
            return self.send_file(local, cache=False)
        return self.mirror(path, split.query)

    def resolve(self, path):
        """The file this path maps to, preferring our own content over the bundle."""
        if path in ("/", ""):
            path = "/index.html"
        relative = path.lstrip("/")
        for root in (CONTENT_ROOT, ROOT):
            target = os.path.normpath(os.path.join(root, relative))
            if target.startswith(root) and os.path.isfile(target):
                return target
        return None

    def send_file(self, target, cache):
        with open(target, "rb") as handle:
            body = handle.read()
        self.send_response(200)
        self.send_header("Content-Type", content_type(target))
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "public, max-age=3600" if cache else "no-cache")
        self.end_headers()
        self.wfile.write(body)

    def mirror(self, path, query):
        """Fetch an upstream asset once, cache it, and serve it to everyone after.

        Our own file wins: this is only reached when nothing of ours claims the
        path, so replacing an asset is dropping a file in.
        """
        relative = os.path.normpath(path.lstrip("/"))
        cached = os.path.join(MIRROR_CACHE, relative)
        if query:
            cached += "@" + hashlib.sha1(query.encode()).hexdigest()[:8]
        if not cached.startswith(MIRROR_CACHE):
            return self.fail(404, "not found")
        if os.path.isfile(cached):
            return self.send_file(cached, cache=True)

        suffix = f"?{query}" if query else ""
        for host in MIRROR_HOSTS:
            try:
                body, kind = http_get(f"{host}{path}{suffix}")
            except Exception:
                continue
            # The site answers a path it does not have with its own page. That is not
            # the asset, and serving it would corrupt whatever parses it, so nothing
            # that is not itself HTML may be answered with HTML.
            if kind.lower().startswith("text/html") and not path.lower().endswith((".html", ".htm")):
                self.log_message("%s is not an asset upstream (%s)", path, host)
                continue
            try:
                os.makedirs(os.path.dirname(cached), exist_ok=True)
                temporary = f"{cached}.{os.getpid()}"
                with open(temporary, "wb") as handle:
                    handle.write(body)
                os.replace(temporary, cached)
            except OSError as error:
                self.log_message("cannot cache %s: %s", path, error)
            self.send_response(200)
            self.send_header("Content-Type", kind or content_type(cached))
            self.send_header("Content-Length", str(len(body)))
            self.send_header("Cache-Control", "public, max-age=3600")
            self.send_header("Access-Control-Allow-Origin", "*")
            self.end_headers()
            self.wfile.write(body)
            return

        self.log_message("nothing upstream for %s", path)
        return self.fail(404, "not found")

    def proxy_gamedata(self, path, query):
        try:
            body, kind = http_get(f"{SITE}{path}{'?' + query if query else ''}", timeout=45)
        except Exception as error:  # the hotel site is a third party
            self.log_message("gamedata %s failed: %s", path, error)
            return self.fail(502, "upstream failed")

        # The hotel returns absolute URLs pointing back at itself, including at its
        # asset CDN. The browser cannot be sent there, so every one of its host
        # names comes back to this origin and the mirror answers for it.
        if "text" in kind or "json" in kind or "xml" in kind:
            host = self.headers.get("Host", "")
            text = body.decode("utf-8", "replace")
            if host:
                text = BRAND.sub(self.origin(host), text)
            # Our own definitions are appended and a later definition wins, so these
            # replace the hotel's without depending on the file upstream at all.
            if "external_variables" in path:
                text += self.overrides()
            body = text.encode("utf-8")

        self.send_response(200)
        self.send_header("Content-Type", kind or "application/octet-stream")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Access-Control-Allow-Origin", "*")
        self.end_headers()
        self.wfile.write(body)

    def overrides(self):
        """Our own external_variables, appended so they win over the hotel's."""
        path = os.path.join(CONTENT_ROOT, "gamedata", "external_variables.overrides")
        if not os.path.isfile(path):
            return ""
        with open(path, "r", encoding="utf-8") as handle:
            return "\n" + handle.read()

    def relay_websocket(self):
        try:
            upstream = socket.create_connection((DEMO_HOST, DEMO_PORT), timeout=30)
        except OSError as error:
            self.log_message("demo hotel unreachable: %s", error)
            return self.fail(502, "demo hotel unreachable")

        head = f"{self.command} {self.path} {self.request_version}\r\n"
        for name, value in self.headers.items():
            head += f"{name}: {value}\r\n"
        head += "\r\n"
        upstream.sendall(head.encode("latin-1"))

        client = self.connection
        self.close_connection = True
        try:
            while True:
                ready, _, _ = select.select([client, upstream], [], [], 120)
                if not ready:
                    continue
                for source in ready:
                    other = upstream if source is client else client
                    chunk = source.recv(65536)
                    if not chunk:
                        return
                    other.sendall(chunk)
        except OSError:
            return
        finally:
            upstream.close()

    def origin(self, host):
        """The scheme the page is served under, as seen from inside the container.

        The edge terminates TLS, so it has to be read from the forwarding header;
        without it (a local run) a loopback host is plain HTTP and anything else
        is assumed to be behind HTTPS.
        """
        scheme = self.headers.get("X-Forwarded-Proto")
        if not scheme:
            scheme = "http" if host.split(":")[0] in ("127.0.0.1", "localhost") else "https"
        return f"{scheme}://{host}"

    def fail(self, code, message):
        body = message.encode()
        self.send_response(code)
        self.send_header("Content-Type", "text/plain; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


def main():
    os.makedirs(MIRROR_CACHE, exist_ok=True)
    server = ThreadingHTTPServer(("0.0.0.0", PORT), Handler)
    print(
        f"[web] serving {ROOT} (content {CONTENT_ROOT}) on :{PORT}, "
        f"demo hotel {DEMO_HOST}:{DEMO_PORT}, mirroring {', '.join(MIRROR_HOSTS)} into {MIRROR_CACHE}",
        flush=True,
    )
    server.serve_forever()


if __name__ == "__main__":
    main()
