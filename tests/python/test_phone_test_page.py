"""The harmless page of step M0 (scripts/phoneTest): this PC only, no names in what it prints, and nothing of JARVIS."""

import contextlib
import http.client
import importlib.util
import io
import json
import sys
import threading
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SOURCE = ROOT / "scripts" / "phoneTest" / "phone_test.py"
spec = importlib.util.spec_from_file_location("phone_test", SOURCE)
page = importlib.util.module_from_spec(spec)
spec.loader.exec_module(page)

passed = failed = 0


def ok(label, condition, detail=""):
    global passed, failed
    print(f"  {'PASS' if condition else 'FAIL'}: {label}" + (f" ({detail})" if detail else ""))
    if condition:
        passed += 1
    else:
        failed += 1


server = page.serve(0)
port = server.server_port
threading.Thread(target=server.serve_forever, daemon=True).start()


def ask(method, path, body=None, headers=None):
    c = http.client.HTTPConnection("127.0.0.1", port, timeout=10)
    c.request(method, path, body, headers or {})
    r = c.getresponse()
    return r.status, r.read().decode("utf-8")


SECRETS = {"Host": "owners-pc.some-name.ts.net", "Tailscale-User-Login": "owner@example.com"}
JSON = {"Content-Type": "application/json"}

ok("1. it listens on this PC only", server.server_address[0] == "127.0.0.1", str(server.server_address[0]))
ok("2. the page is there", ask("GET", "/")[0] == 200)
ok("2. a file beside it is not", ask("GET", "/phone_test.py")[0] == 404 and ask("GET", "/../../.env")[0] == 404)
status, told = ask("GET", "/arrived", headers=SECRETS)
ok("3. how it came, through Tailscale", json.loads(told) == {"address": "the Tailscale name is handed on", "owner": "there"}, told)
ok("3. how it came, on this PC", json.loads(ask("GET", "/arrived")[1]) == {"address": "handed on as this PC", "owner": "MISSING"})

out = io.StringIO()
with contextlib.redirect_stdout(out):
    good = ask("POST", "/report", json.dumps({"phone": "Android 15\x1b[2J\nx", "key": "yes", "other": "never shown"}), {**SECRETS, **JSON})[0]
    foreign = ask("POST", "/report", "{}", {**JSON, "Origin": "https://example.com"})[0]
    large = ask("POST", "/report", json.dumps({"key": "x" * 5000}), JSON)[0]
    form = ask("POST", "/report", "{}", {"Content-Type": "text/plain"})[0]
    broken = ask("POST", "/report", "[1", JSON)[0]
said = out.getvalue()
ok("4. a report is printed", good == 200 and "pairing key: yes" in said, said.strip())
ok("4. no name of the PC, the network or the owner", not any(w in said for w in ("owners-pc", "some-name", "example.com")))
ok("4. no signs that draw on the console, and nothing it was not asked for", "\x1b" not in said and "never shown" not in said)
ok("5. another site, a large one, a form and a broken one are refused", [foreign, large, form, broken] == [400] * 4, str([foreign, large, form, broken]))
source = SOURCE.read_text(encoding="utf-8")
ok("6. it takes nothing of JARVIS", "environ" not in source and "import bridge" not in source and "7790" not in source)

server.shutdown()
server.server_close()
print(f"\n=== Results: {passed} passed, {failed} failed ===")
sys.exit(1 if failed else 0)
