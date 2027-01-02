"""Local integration probes with disposable credentials supplied on stdin."""
import base64
import http.client
import json
import socket
import ssl
import sys
from http.cookies import SimpleCookie
from urllib.parse import urlsplit

origin = sys.argv[2] if len(sys.argv) > 2 else "http://localhost:8080"
# With a port, go through the TLS proxy there instead of around it.
tls = int(sys.argv[3]) if len(sys.argv) > 3 else None
email = "reader@example.invalid"
session = SimpleCookie()


def request(method, path, data=None, expected=200, mime="application/json"):
    # A TLS proxy adds the address it saw after anything the request came with.
    headers = {"Origin": origin, "X-Forwarded-For": "192.0.2.1, 198.51.100.7"}
    if session:
        headers["Cookie"] = "; ".join(f"{key}={v.value}" for key, v in session.items())
    if data is not None:
        headers["Content-Type"] = mime
        if not isinstance(data, bytes):
            data = json.dumps(data).encode()
    conn = http.client.HTTPConnection("127.0.0.1", 8080, timeout=20)
    headers["Host"] = "localhost:8080"
    if tls:
        # The proxy under test has a certificate of its own making.
        headers["Host"] = urlsplit(origin).netloc
        plain = socket.create_connection(("127.0.0.1", tls), timeout=20)
        conn.sock = ssl._create_unverified_context().wrap_socket(plain, server_hostname=headers["Host"])
    try:
        conn.request(method, path, data, headers)
        response = conn.getresponse()
        body = response.read()
        if response.status != expected:
            sys.exit(f"{method} {path.split('?')[0]} returned {response.status}, expected {expected}")
        if expected == 302:
            return response.getheader("Location")
        for key, value in response.getheaders():
            if key.lower() == "set-cookie":
                session.load(value)
        if "application/json" in response.getheader("Content-Type", ""):
            return json.loads(body)
        return body
    finally:
        conn.close()


def view(file_id):
    location = request("GET", f"/api/files/{file_id}/view", expected=302)
    assert location.startswith(origin + "/kamille-uploads/")
    signed = urlsplit(location)
    image = request("GET", signed.path + "?" + signed.query)
    assert image.startswith(b"\x89PNG") or image.startswith(b"RIFF") or image.startswith(b"\xff\xd8")
    request("GET", signed.path, expected=404)


if sys.argv[1] == "revoked":
    session.load(sys.stdin.readline().strip())
    assert request("GET", "/api/auth/get-session") is None
    sys.exit(0)

assert b"<html" in request("GET", "/privacy")
assert b"AFFERO GENERAL PUBLIC LICENSE" in request("GET", "/license.txt")
assert b"Open Food Facts" in request("GET", "/notices.txt")
assert b"react" in request("GET", "/dependencies.txt")
request("GET", "/api/admin/users", expected=404)
request("GET", "/readyz")
assert request("GET", "/api/auth/get-session") is None
request("POST", "/api/auth/sign-in/email", {"email": email, "password": sys.stdin.readline().strip()})
assert request("GET", "/api/auth/get-session")["user"]["email"] == email
if sys.argv[1] == "login":
    sys.exit(0)
if sys.argv[1] == "paused":
    request("GET", "/api/oauth/grants")
    request("PUT", "/api/settings/timezone", {"timeZone": "Europe/Berlin"}, expected=503)
    gone = {"confirmUsername": "reader", "password": "not needed for this"}
    request("POST", "/api/account/delete", gone, expected=503)
    assert request("GET", "/api/auth/get-session")["user"]["email"] == email
    sys.exit(0)
if sys.argv[1] == "restored":
    view(sys.stdin.readline().strip())
    sys.exit(0)

assert request("POST", "/api/auth/sign-up/code/send", {"email": "new@example.invalid"},
               expected=403)["code"] == "REGISTRATION_CLOSED"
png = base64.b64decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=")
ticket = request("POST", "/api/uploads/presign", {"category": "general", "filename": "photo.png",
                                                "contentType": "image/png", "sizeBytes": len(png)})
assert ticket["putUrl"].startswith(origin + "/kamille-uploads/")
url = urlsplit(ticket["putUrl"])
assert "X-Amz-Signature=" in url.query
request("PUT", url.path + "?" + url.query, png, mime="image/png")
request("GET", url.path, expected=404)
saved = request("POST", "/api/uploads/complete", {"fileId": ticket["fileId"]})
assert saved["file"]["id"] == ticket["fileId"]
view(ticket["fileId"])
# The largest upload must fit through every proxy on the way to the storage.
size = 10 * 1024 * 1024
large = request("POST", "/api/uploads/presign", {"category": "general", "filename": "large.png",
                                                 "contentType": "image/png", "sizeBytes": size})
url = urlsplit(large["putUrl"])
request("PUT", url.path + "?" + url.query, bytes(size), mime="image/png")
print("; ".join(f"{key}={v.value}" for key, v in session.items()))
print(ticket["fileId"])
