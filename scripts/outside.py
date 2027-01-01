#!/usr/bin/env python3
"""Check that only a rehearsal build can send a request for an outside service elsewhere.

Stored tokens and client secrets go to these services. kamille_platform::outside::service
gives the address, and only with the feature queue-rehearsal is it that of a stand-in.

- No crate has a rehearsal feature on by default or behind a feature with another name,
  and no dependency turns one on.
- No file names one that is not listed in TESTS, such as a Dockerfile or a build script.
  In ci.yml only lints and tests may. Guides and #[cfg] in Rust may too. The settings of a
  hosting platform are out of sight here: the crate refuses a release build with the feature.
- Every address in the Rust sources is given to that function as outside::service(...), or
  is in one of two lists, each with the reason. NOT_ASKED has those that the program sends no
  request to. AROUND has those that it asks without the function: no stand-in can answer for
  them, so no test can show what becomes of an answer. An entry that nothing needs is an error.
- An address that a request is made with on the spot, as in .get(format!("https://...")), is
  not accepted in NOT_ASKED. One in a constant is not noticed, so look at each new entry.
  An address that is put together from pieces, or comes from an answer or a person, is out of
  sight here.
- A client that takes only https cannot reach a stand-in. Write
  .https_only(!cfg!(feature = "queue-rehearsal")), or list the file in HTTPS_ONLY.

Needs Python 3.11+ (tomllib). Run --self-test to check the rules themselves.
"""

import os
from pathlib import Path
import re
import sys
import tempfile
import tomllib

sys.dont_write_bytecode = True
import settings  # noqa: E402


ROOT = Path(__file__).resolve().parents[1]
REHEARSAL = "rehearsal"
WORKFLOW = ".github/workflows/ci.yml"
# Files that may name a rehearsal feature, beside WORKFLOW.
TESTS = {
    "api/parity/ci.sh": "builds the program for the HTTP tests",
    "scripts/outside.py": "this check",
    "scripts/queue-maintenance.sh": "builds the tests of the jobs",
    "scripts/settings.py": "its own test",
    "web/scripts/queue-interop.ts": "builds the tests of the jobs",
    "web/smoke/run.ts": "builds the program for the browser suite",
}
SKIPPED = {".git", "node_modules", "target"}
ADDRESS = re.compile(r"https?://[^/\s]", re.I)
# Anything but a plain false or the switch below may be true.
STRICT = re.compile(r"\bhttps_only\s*\(\s*(?!\s|false\s*\)|!\s*cfg!\s*\(\s*feature\s*=)")
GIVEN = re.compile(r"\boutside::service\(\s*$")
ASKED = re.compile(r"\.\s*(?:get|post|put|patch|delete|head|request)\s*\((?:[^()]*,)?\s*&?\s*(?:format!\s*\(\s*)?$")

OPENED = "a page that the browser or the app opens"
PICTURES = "where pictures are, for the browser"
OWN = "this installation"
NAMES = "a name to compare with, not an address to ask"
SCOPE = "the name of a permission"
GIVEN_LATER = "a constant, given to the function in configured()"
# file: {address: reason}. By feature, so that two moves do not meet: keep the names.
NOT_ASKED = {
    # The server itself, platform, or several features
    "crates/platform/src/files.rs": {"http://storage:9000": OWN, "http://storage:9000/": OWN},
    "crates/platform/src/origin.rs": {
        "https://kamille.app": OWN, "http://127.0.0.1:58081": OWN,
        "http://localhost:8080": OWN, "http://127.0.0.1:8080": OWN,
    },
    "crates/platform/src/posters.rs": {"https://image.tmdb.org/t/p/": PICTURES},
    # music
    "crates/music/src/core/insights.rs": {
        "https://open.spotify.com/playlist/{id}": OPENED, "https://open.spotify.com/user/{oid}": OPENED,
    },
    "crates/music/src/core/playlists.rs": {
        "https://open.spotify.com/collection/tracks": OPENED, "https://open.spotify.com/episode/{id}": OPENED,
    },
    "crates/music/src/outbound/cache.rs": {"https://open.spotify.com/{kind}/{id}": OPENED},
    # connections
    "server/src/oauth_redirect.rs": {
        "https://github.com/login/oauth/authorize": OPENED,
        "https://accounts.google.com/o/oauth2/v2/auth": OPENED,
        "https://www.googleapis.com/auth/calendar.calendarlist.readonly https://www.googleapis.com/auth/calendar.events.readonly": SCOPE,
        "https://hardcover.app/oauth2/authorize": OPENED,
        "https://accounts.spotify.com/authorize": OPENED,
        "https://www.strava.com/oauth/authorize": OPENED,
        "https://app.todoist.com/oauth/authorize": OPENED,
        "https://api.prod.whoop.com/oauth/oauth2/auth": OPENED,
    },
    "server/src/public/integrations/oauth.rs": {
        "https://api.hardcover.app": NAMES, "https://github.com/apps/{}/installations/new": OPENED,
    },
    # books
    "server/src/book_details.rs": {"https://hardcover.app/books/": OPENED},
    # watching
    "server/src/jobs/tmdb/daily.rs": {"https://image.tmdb.org/t/p": NAMES, "https://image.tmdb.org/t/p/": PICTURES},
    "server/src/screen_titles.rs": {"https://image.tmdb.org/t/p/": PICTURES},
    "server/src/web_watching.rs": {"https://image.tmdb.org/t/p/": PICTURES},
    # imports

    # social
    "server/src/public/social.rs": {"https://{e}": "a link in a profile"},
    "server/src/public/social/spotify.rs": {
        "https://open.spotify.com/{kind}/{id}": OPENED, "https://open.spotify.com/collection/tracks": OPENED,
    },
    # health
    "server/src/jobs/calendar/client.rs": {
        "https://www.googleapis.com/calendar/v3": GIVEN_LATER,
        "https://oauth2.googleapis.com/token": GIVEN_LATER,
    },
    "server/src/jobs/calendar/connection.rs": {
        "https://www.googleapis.com/auth/calendar.calendarlist.readonly": SCOPE,
        "https://www.googleapis.com/auth/calendar.events.readonly": SCOPE,
    },
    # fitness

    # nutrition
    "server/src/public/nutrition_routes/providers/pictures.rs": {
        "https://world.openfoodfacts.org/product/{code}": OPENED,
    },
    # productivity
    "server/src/github_reads.rs": {
        "https://github.com/apps/{slug}/installations/new": OPENED, "https://github.com/{}/pull/{}": OPENED,
    },
    # identity
    "server/src/public/oauth/store.rs": {"http://{host}": NAMES},
}
AROUND = {
    "crates/platform/src/mail.rs": {
        "https://api.cloudflare.com/client/v4/accounts/{account}/email/sending/send":
            "mail. EMAIL_DELIVERY stops it, and a stand-in must not look like a delivery",
    },
    "server/src/jobs/push.rs": {
        "https://{host}/3/device/{device}": "push. Its tests give the sender another address",
    },
    "server/src/public/nutrition_routes/recipes/import.rs": {"https://{raw}": "the page that a person asks to import"},
}
HTTPS_ONLY = {
    "server/src/jobs/push.rs": "push. Its tests give the sender another client",
    "server/src/public/nutrition_routes/providers/pictures/worker.rs": "pictures from the address in an answer",
}
LISTS = {"NOT_ASKED": NOT_ASKED, "AROUND": AROUND, "HTTPS_ONLY": HTTPS_ONLY}


def turned_on(manifest):
    """Yield what every dependency table asks for, as (dependency, feature)."""
    for table in [manifest, manifest.get("workspace", {}), *manifest.get("target", {}).values()]:
        for kind in ("dependencies", "build-dependencies", "dev-dependencies"):
            for name, spec in table.get(kind, {}).items():
                for feature in spec.get("features", []) if isinstance(spec, dict) else []:
                    yield name, feature


def check_features(api):
    """Return the names of the rehearsal features, and what is wrong."""
    known, errors = set(), []
    for path in sorted(api.rglob("Cargo.toml")):
        if "target" in path.relative_to(api).parts:
            continue
        manifest = tomllib.loads(path.read_text())
        file = path.relative_to(api.parent).as_posix()
        for feature, parts in manifest.get("features", {}).items():
            if REHEARSAL in feature:
                known.add(feature)
            elif any(REHEARSAL in part for part in parts):
                errors.append(f"{file}: the feature {feature} must not turn on a rehearsal")
        for name, feature in turned_on(manifest):
            if REHEARSAL in feature:
                errors.append(f"{file}: {name} must not be asked for {feature}")
    return known, errors


def check_builds(root, features, tests):
    named = re.compile("|".join(map(re.escape, [*features, "--all-features"])))
    needed = set()
    for folder, folders, files in os.walk(root):
        folders[:] = sorted({*folders} - SKIPPED)
        for path in map(Path(folder).joinpath, sorted(files)):
            file = path.relative_to(root).as_posix()
            # Cargo runs build.rs. In other Rust files and guides it is only a word, and
            # check_features reads Cargo.toml.
            if path.name == "Cargo.toml" or path.suffix in (".md", ".rs") and path.name != "build.rs":
                continue
            if not path.is_file():
                continue
            text = path.read_text(errors="replace")
            if not named.search(text):
                continue
            if file in tests:
                needed.add(file)
                continue
            text = re.sub(r"(?m)(?:^|\s)#.*$", "", text)
            # A command may go on in the next line.
            for line in text.replace("\\\n", " ").splitlines():
                commands = re.findall(r"\bcargo\s+(\S+)", line)
                checks = file == WORKFLOW and commands and {*commands} <= {"clippy", "test"}
                if named.search(line) and not checks:
                    yield f"{file}: only a test may name a rehearsal feature: {line.strip()}"
    for file in sorted({*tests} - needed):
        yield f"scripts/outside.py: {file} no longer names a rehearsal feature. Remove it"


def product(api):
    """Yield the file, code and texts of every source that is not a test."""
    parsed, skipped = {}, set()
    for path in [*api.glob("server/src/**/*.rs"), *api.glob("crates/*/src/**/*.rs")]:
        code, texts, modules = settings.product(path.read_text())
        parsed[path] = code, texts
        base = path.parent if path.name in ("mod.rs", "lib.rs", "main.rs") else path.with_suffix("")
        skipped |= {base / part for name in modules for part in (f"{name}.rs", name)}
    for path, (code, texts) in sorted(parsed.items()):
        if not skipped & {path, *path.parents}:
            yield path.relative_to(api).as_posix(), code, texts


def check_addresses(api, lists):
    needed, strict = set(), set()
    for file, code, texts in product(api):
        if STRICT.search(code):
            strict.add(file)
            if file not in lists["HTTPS_ONLY"]:
                yield f"api/{file}: a stand-in cannot answer a client that may take only https"
        for at, text in texts.items():
            if not code[at].strip() or not ADDRESS.match(text) or GIVEN.search(code[:at]):
                continue
            name = next((n for n in ("NOT_ASKED", "AROUND") if text in lists[n].get(file, {})), None)
            needed.add((name, file, text))
            if not name:
                yield (f"api/{file}: give {text} to kamille_platform::outside::service, "
                       "or add it to a list in scripts/outside.py with the reason why not")
            elif name == "NOT_ASKED" and ASKED.search(code[:at]):
                yield f"api/{file}: {text} is asked here. Give it to kamille_platform::outside::service"
    for name in ("NOT_ASKED", "AROUND"):
        for file, addresses in lists[name].items():
            for address in addresses:
                if (name, file, address) not in needed:
                    yield f"scripts/outside.py: {address} is no longer in api/{file}. Remove it"
    for file in lists["HTTPS_ONLY"].keys() - strict:
        yield f"scripts/outside.py: {file} no longer has a client that takes only https. Remove it"


def check(root, lists, tests):
    features, errors = check_features(root / "api")
    if not features:
        errors.append("There is no rehearsal feature left. Remove this check")
    return [*errors, *check_builds(root, features, tests), *check_addresses(root / "api", lists)]


def self_test():
    good = {
        "api/Cargo.toml": '[workspace.dependencies]\nkamille-platform = { path = "crates/platform" }\n',
        "api/server/Cargo.toml": '[features]\nqueue-rehearsal = ["kamille-platform/queue-rehearsal"]\n',
        "api/crates/platform/Cargo.toml": "[features]\nqueue-rehearsal = []\n",
        "api/server/src/jobs/mod.rs": 'const A: &str = "https://listed.test/";\n#[cfg(test)]\nmod tests;\n',
        "api/server/src/jobs/tests.rs": 'const A: &str = "https://in-a-test.test/";\n',
        "api/Dockerfile": "RUN cargo build --release \\\n  --locked\n",
        "compose.yaml": "services: {}\n",
        ".github/workflows/ci.yml": "  - name: Compose rehearsal\n"
        "  - run: cargo clippy --features queue-rehearsal\n",
        ".github/workflows/publish.yml": "  - run: docker build api\n",
        "scripts/test.sh": "cargo build --features queue-rehearsal\n",
        "docs/guide.md": "Run `cargo clippy --features queue-rehearsal`.\n",
        "node_modules/a/build.sh": "cargo build --all-features\n",
    }
    tests = {"scripts/test.sh": "a test"}
    lists = {
        "NOT_ASKED": {"server/src/jobs/mod.rs": {"https://listed.test/": "a page"}},
        "AROUND": {}, "HTTPS_ONLY": {},
    }  # fmt: skip
    server, platform = "api/server/Cargo.toml", "api/crates/platform/Cargo.toml"
    source = "api/server/src/jobs/mod.rs"
    cases = [  # text added to one file, and the one error it must cause
        (None, "", None),
        (server, 'default = ["queue-rehearsal"]', "feature default must not turn on"),
        (server, 'full = ["kamille-platform/queue-rehearsal"]', "feature full must not turn on"),
        (server, 'default = ["kamille-platform?/queue-rehearsal"]', "feature default must not turn on"),
        (platform, 'default = ["queue-rehearsal"]', "feature default must not turn on"),
        (server, '[dependencies]\na = { features = ["queue-rehearsal"] }', "a must not be asked for"),
        (server, '[dev-dependencies]\na = { features = ["queue-rehearsal"] }', "a must not be asked for"),
        (server, "[target.'cfg(unix)'.dependencies]\na = { features = [\"queue-rehearsal\"] }", "a must not"),
        ("api/Cargo.toml", 'a = { version = "1", features = ["queue-rehearsal"] }', "a must not be asked for"),
        ("api/Dockerfile", "RUN cargo build --features queue-rehearsal", "api/Dockerfile: only a test"),
        ("api/Dockerfile", "RUN cargo test --features queue-rehearsal", "api/Dockerfile: only a test"),
        ("api/Dockerfile", "RUN cargo build \\\n  --all-features", "api/Dockerfile: only a test"),
        ("api/Dockerfile", "# not with queue-rehearsal", None),
        ("compose.yaml", "args: { FEATURES: queue-rehearsal }", "compose.yaml: only a test"),
        (".github/workflows/publish.yml", "  - run: cargo test --features queue-rehearsal", "publish.yml: only"),
        ("deploy/railway.json", '{"buildCommand": "cargo build --features queue-rehearsal"}', "railway.json: only"),
        ("api/server/build.rs", 'println!("cargo:rustc-cfg=feature=\\"queue-rehearsal\\"");', "build.rs: only"),
        ("scripts/build.sh", "cargo build --all-features", "scripts/build.sh: only a test"),
        (".github/workflows/ci.yml", "  - run: cargo build --features queue-rehearsal", "ci.yml: only a test"),
        (".github/workflows/ci.yml", "  - run: cargo test && cargo build --features queue-rehearsal", "ci.yml"),
        (".github/workflows/ci.yml", "  - run: cargo test --features queue-rehearsal", None),
        (source, 'fn a() { get("https://new.test/v1") }', "give https://new.test/v1 to"),
        (source, 'fn a() { get(format!("https://{host}/v1")) }', "give https://{host}/v1 to"),
        (source, 'fn a() { get(outside::service("https://new.test/v1")) }', None),
        (source, 'fn a() { get(outside::service(\n    "https://new.test/v1",\n)) }', None),
        (source, 'fn a() { get(super::service("https://new.test/v1")) }', "give https://new.test/v1 to"),
        (source, 'fn a() { client.get("https://listed.test/") }', "https://listed.test/ is asked here"),
        (source, 'fn a() { client.post(format!("https://listed.test/", b)) }', "is asked here"),
        (source, 'fn a() { client.request(Method::GET, "https://listed.test/") }', "is asked here"),
        (source, 'fn a() { page("https://listed.test/") }', None),
        (source, 'fn a() { client.https_only(true) }', "a stand-in cannot answer"),
        (source, 'fn a() { client.https_only(STRICT) }', "a stand-in cannot answer"),
        (source, 'fn a() { client.https_only( false ) }', None),
        (source, 'fn a() { get("HTTPS://new.test/v1") }', "give HTTPS://new.test/v1 to"),
        (source, 'fn a() { client.https_only(!cfg!(feature = "queue-rehearsal")) }', None),
        (source, '// "https://new.test/v1"\nconst B: &str = "https://";', None),
        (source, '#[test]\nfn a() { get("https://new.test/v1") }', None),
    ]
    for file, extra, expected in cases:
        with tempfile.TemporaryDirectory() as folder:
            for name in {*good, file} - {None}:
                path = Path(folder, name)
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(good.get(name, "") + (extra if name == file else ""))
            errors = check(Path(folder), lists, tests)
            gone = {**lists["NOT_ASKED"], "server/src/jobs/gone.rs": {"https://gone.test/": "a page"}}
            stale = check(Path(folder), {**lists, "NOT_ASKED": gone}, tests)
            unnamed = check(Path(folder), lists, {**tests, "compose.yaml": "a test"})
        if expected is None and errors or expected and [expected in e for e in errors] != [True]:
            sys.exit(f"Self-test failed for {file} {extra!r}: {errors}")
        if not any("no longer names" in error for error in unnamed) and file != "compose.yaml":
            sys.exit("Self-test failed: a test that names nothing was accepted")
        if not any("no longer in" in error for error in stale):
            sys.exit("Self-test failed: an entry that nothing needs was accepted")
    print(f"{len(cases)} cases about outside services pass")


if __name__ == "__main__":
    if sys.argv[1:] == ["--self-test"]:
        self_test()
    elif sys.argv[1:]:
        sys.exit("Usage: scripts/outside.py [--self-test]")
    elif problems := check(ROOT, LISTS, TESTS):
        sys.exit("\n".join(problems))
    else:
        print("Only a rehearsal build asks a stand-in")
