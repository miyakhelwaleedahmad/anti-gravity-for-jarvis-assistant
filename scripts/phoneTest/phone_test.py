"""Step M0 of JARVIS on the phone (docs/implementation/JARVIS_PHONE_PLAN.md).

A harmless page that shows what a phone can do through Tailscale. It is not
JARVIS and does not talk to JARVIS: it reads no file of his, no setting and no
memory. It listens on this PC only (127.0.0.1); Tailscale hands it on.

    python phone_test.py            the port is 7795
    python phone_test.py 8000       another one

What a phone reports is printed here without the name of the PC, of the owner
or of the Tailscale network, so that it can be shown to others.
"""

import json
import sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import urlsplit

PORT = 7795
LARGE = 4096
PAGE = Path(__file__).with_name("phone_test.html")

WORKER = "self.addEventListener('fetch', () => {});\n"
MANIFEST = json.dumps({
    "name": "JARVIS phone test", "short_name": "Phone test", "start_url": "/", "display": "standalone",
    "background_color": "#071019", "theme_color": "#071019",
})
# What the page may report, and nothing else.
REPORTS = {
    "phone": "phone", "opened": "opened from", "safe": "safe address (https)", "key": "pairing key",
    "worker": "helper for messages", "push": "messages", "speech": "voice of the phone",
    "passkey": "fingerprint or face",
}
RULES = "default-src 'self'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; frame-ancestors 'none'"


def plain(value) -> str:
    """One short line of ordinary signs: a report must not be able to draw on the console."""
    return "".join(c for c in str(value) if c.isascii() and c.isprintable())[:120]


def arrived(headers, port: int) -> dict:
    """How the request came, without a name in it."""
    host = (headers.get("Host") or "").lower()
    name = host.rsplit(":", 1)[0]
    if name.endswith(".ts.net"):
        address = "the Tailscale name is handed on"
    elif host in (f"127.0.0.1:{port}", f"localhost:{port}"):
        address = "handed on as this PC"
    else:
        address = "something else"
    owner = "there" if headers.get("Tailscale-User-Login") else "MISSING"
    return {"address": address, "owner": owner}


class Answers(BaseHTTPRequestHandler):
    server_version = "phone-test"
    sys_version = ""

    def log_message(self, *_):
        """The usual lines hold addresses; the reports below are enough."""

    def _send(self, status: int, kind: str, body: str) -> None:
        data = body.encode("utf-8")
        self.send_response(status)
        self.send_header("Content-Type", f"{kind}; charset=utf-8")
        self.send_header("Content-Length", str(len(data)))
        self.send_header("Cache-Control", "no-store")
        self.send_header("X-Content-Type-Options", "nosniff")
        self.send_header("Content-Security-Policy", RULES)
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):  # noqa: N802
        path = urlsplit(self.path).path
        if path == "/":
            self._send(200, "text/html", PAGE.read_text(encoding="utf-8"))
        elif path == "/worker.js":
            self._send(200, "text/javascript", WORKER)
        elif path == "/app.webmanifest":
            self._send(200, "application/manifest+json", MANIFEST)
        elif path == "/arrived":
            self._send(200, "application/json", json.dumps(arrived(self.headers, self.server.server_port)))
        else:
            self._send(404, "text/plain", "Not found.")

    def do_POST(self):  # noqa: N802
        size = self.headers.get("Content-Length") or ""
        origin = self.headers.get("Origin")
        own = origin is None or urlsplit(origin).netloc == self.headers.get("Host")
        json_sent = (self.headers.get("Content-Type") or "").startswith("application/json")
        if self.path != "/report" or not own or not json_sent or not size.isdigit() or int(size) > LARGE:
            self.close_connection = True
            self._send(400, "text/plain", "Refused.")
            return
        try:
            told = json.loads(self.rfile.read(int(size)))
        except ValueError:
            told = None
        if not isinstance(told, dict):
            self._send(400, "text/plain", "Refused.")
            return
        way = arrived(self.headers, self.server.server_port)
        lines = ["", "--- a phone reports ---", f"  address: {way['address']}", f"  name from Tailscale: {way['owner']}"]
        lines += [f"  {title}: {plain(told[key])}" for key, title in REPORTS.items() if key in told]
        print("\n".join(lines), flush=True)
        self._send(200, "application/json", "{}")


def serve(port: int) -> ThreadingHTTPServer:
    return ThreadingHTTPServer(("127.0.0.1", port), Answers)


def main() -> int:
    port = int(sys.argv[1]) if len(sys.argv) > 1 else PORT
    try:
        server = serve(port)
    except OSError as e:
        print(f"Port {port} cannot be used: {e}")
        return 1
    print(f"The phone test is ready on http://127.0.0.1:{port} (this PC only). It is not JARVIS. Ctrl+C ends it.", flush=True)
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        print("Ended.")
    finally:
        server.server_close()
    return 0


if __name__ == "__main__":
    sys.exit(main())
