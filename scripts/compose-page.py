"""Check the page that Caddy serves: a browser runs an inline script only when
the policy sent with the page has its hash, and the scripts name files that
have to be there. The build checks the same before Caddy has a part in it."""
import base64
import hashlib
import re
import sys
from html.parser import HTMLParser
from urllib.request import ProxyHandler, build_opener

site = sys.argv[1] if len(sys.argv) > 1 else "http://localhost:8080"
get = build_opener(ProxyHandler({})).open


class InlineScripts(HTMLParser):
    def __init__(self):
        super().__init__()
        self.scripts, self.inside = [], False

    def handle_starttag(self, tag, attrs):
        if tag == "script" and "src" not in dict(attrs):
            self.inside = True
            self.scripts.append("")

    def handle_endtag(self, tag):
        self.inside = self.inside and tag != "script"

    def handle_data(self, data):
        if self.inside:
            self.scripts[-1] += data


files = set()
for path in ("/", "/privacy"):
    with get(site + path, timeout=20) as response:
        policy = response.headers["Content-Security-Policy"]
        page = response.read().decode()
    parser = InlineScripts()
    parser.feed(page)
    allowed = re.search(r"script-src ([^;]+)", policy)[1].split()
    for script in parser.scripts:
        digest = base64.b64encode(hashlib.sha256(script.encode()).digest()).decode()
        if f"'sha256-{digest}'" not in allowed:
            sys.exit(f"The policy of {path} refuses the script {script[:80]!r}")
    if not any('location.pathname==="/"' in script for script in parser.scripts):
        sys.exit(f"{path} has no script for the files of the landing page")
    files.update(re.findall(r"/assets/[\w.-]+\.(?:js|css)", page))
for path in sorted(files):
    with get(site + path, timeout=20) as response:
        cache = response.headers["Cache-Control"]
    if cache != "public, max-age=31536000, immutable":
        sys.exit(f"{path} has Cache-Control {cache}")
print(f"The policy allows every inline script, and {len(files)} files are there")
