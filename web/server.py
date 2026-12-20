#!/usr/bin/env python3
"""Serves the browser bundle and bridges it to the demo hotel.

The page talks to one origin only:

* ``/`` and the bundle files come from ``web/``;
* ``/gamedata/...`` is proxied from the hotel's website, which serves it without
  CORS headers, and the hotel's own host names inside the responses are rewritten
  to this host so the URLs the client follows stay on this origin;
* ``/websocket`` is the demo hotel, relayed byte for byte after its handshake.

The demo hotel itself is the native client running with ``--demo`` and
``OC_DEMO_PORT`` set, so it keeps hosting the real protocol.
"""

import os
import select
import socket
import sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import urlsplit

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.environ.get("WEB_ROOT", HERE)
PORT = int(os.environ.get("PORT", "8080"))
DEMO_HOST = os.environ.get("DEMO_HOST", "127.0.0.1")
DEMO_PORT = int(os.environ.get("OC_DEMO_PORT", "9001"))
SITE = os.environ.get("HOTEL_SITE", "https://www.habbo.com")
UA = (
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 "
    "(KHTML, like Gecko) Chrome/142.0 Safari/537.36"
)

TYPES = {
    ".html": "text/html; charset=utf-8",
    ".js": "text/javascript; charset=utf-8",
    ".mjs": "text/javascript; charset=utf-8",
    ".wasm": "application/wasm",
    ".css": "text/css; charset=utf-8",
    ".json": "application/json",
    ".png": "image/png",
    ".svg": "image/svg+xml",
    ".ico": "image/x-icon",
}


def content_type(path):
    return TYPES.get(os.path.splitext(path)[1].lower(), "application/octet-stream")


def fetch_upstream(path, query):
    """Fetch one hotel-site resource with a plain HTTPS client (no CORS here)."""
    import urllib.request

    url = f"{SITE}{path}"
    if query:
        url = f"{url}?{query}"
    request = urllib.request.Request(url, headers={"User-Agent": UA, "Accept": "*/*"})
    with urllib.request.urlopen(request, timeout=45) as response:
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
        return self.serve_file(path)

    def serve_file(self, path):
        if path in ("/", ""):
            path = "/index.html"
        target = os.path.normpath(os.path.join(ROOT, path.lstrip("/")))
        if not target.startswith(ROOT) or not os.path.isfile(target):
            return self.fail(404, "not found")
        with open(target, "rb") as handle:
            body = handle.read()
        self.send_response(200)
        self.send_header("Content-Type", content_type(target))
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-cache")
        self.end_headers()
        self.wfile.write(body)

    def proxy_gamedata(self, path, query):
        try:
            body, kind = fetch_upstream(path, query)
        except Exception as error:  # the hotel site is a third party
            self.log_message("gamedata %s failed: %s", path, error)
            return self.fail(502, "upstream failed")

        # The hotel returns absolute URLs pointing back at itself; the browser
        # cannot fetch those, so send them back to this origin instead — under
        # whichever scheme the browser is actually using.
        if "text" in kind or "json" in kind or "xml" in kind:
            host = self.headers.get("Host", "")
            origin = self.origin(host)
            if host:
                text = body.decode("utf-8", "replace")
                text = text.replace(f"https://{urlsplit(SITE).netloc}", origin)
                text = text.replace(f"http://{urlsplit(SITE).netloc}", origin)
                body = text.encode("utf-8")

        self.send_response(200)
        self.send_header("Content-Type", kind or "application/octet-stream")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Access-Control-Allow-Origin", "*")
        self.end_headers()
        self.wfile.write(body)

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
    server = ThreadingHTTPServer(("0.0.0.0", PORT), Handler)
    print(f"[web] serving {ROOT} on :{PORT}, demo hotel {DEMO_HOST}:{DEMO_PORT}", flush=True)
    server.serve_forever()


if __name__ == "__main__":
    main()
