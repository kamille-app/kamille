#!/usr/bin/env python3
"""Check that only a rehearsal build can send a request for an outside service elsewhere.

Stored tokens and client secrets go to these services. kamille_platform::outside::service
gives the address, and only with the feature queue-rehearsal is it that of a stand-in.

- No crate has a rehearsal feature on by default or behind a feature with another name,
  and no dependency turns one on.
- No file names one that is not listed in TESTS, such as a Dockerfile or a build script.
  In ci.yml only lints and tests may. Guides and #[cfg] in Rust may too. The settings of a
  hosting platform are out of sight here: the crate refuses a release build with the feature.
- Every address in the Rust sources is given to that function as outside::service(...), or is listed in DIRECT with the
  reason why not. An entry that nothing needs is an error.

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
ADDRESS = re.compile(r"https?://[^/\s]")
GIVEN = re.compile(r"\boutside::service\(\s*$")

OPENED = "a page that the browser or the app opens"
PICTURES = "where pictures are, for the browser"
OWN = "this installation"
NAMES = "a name to compare with, not an address to ask"
SCOPE = "the name of a permission"
PUBLIC = "public data, asked for without anything of an account"
# file: {address: reason}. By feature, so that two moves do not meet: keep the names.
DIRECT = {
    # The server itself, platform, or several features
    "crates/platform/src/mail.rs": {
        "https://api.cloudflare.com/client/v4/accounts/{account}/email/sending/send":
            "mail. EMAIL_DELIVERY stops it, and a stand-in must not look like a delivery",
    },
    "crates/platform/src/origin.rs": {
        "https://kamille.app": OWN, "http://127.0.0.1:58081": OWN,
        "http://localhost:8080": OWN, "http://127.0.0.1:8080": OWN,
    },
    "server/src/home_media.rs": {"https://image.tmdb.org/t/p/": PICTURES},
    "server/src/jobs/push.rs": {
        "https://{host}/3/device/{device}": "push. Its tests give the sender another address",
    },
    "server/src/public/files.rs": {"http://storage:9000": OWN, "http://storage:9000/": OWN},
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
    "server/src/jobs/tmdb.rs": {"https://api.themoviedb.org/3/{endpoint}": "public data, asked for with the key of the installation"},
    "server/src/jobs/tmdb/daily.rs": {"https://image.tmdb.org/t/p": NAMES, "https://image.tmdb.org/t/p/": PICTURES},
    "server/src/media_reads.rs": {"https://image.tmdb.org/t/p/w342": PICTURES},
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
        "https://www.googleapis.com/calendar/v3": "a constant, given to the function in configured()",
        "https://oauth2.googleapis.com/token": "a constant, given to the function in configured()",
    },
    "server/src/jobs/calendar/connection.rs": {
        "https://www.googleapis.com/auth/calendar.calendarlist.readonly": SCOPE,
        "https://www.googleapis.com/auth/calendar.events.readonly": SCOPE,
    },
    "server/src/place_search.rs": {"https://geocoding-api.open-meteo.com/v1/search": PUBLIC},
    "server/src/weather_provider.rs": {
        "https://archive-api.open-meteo.com/v1/archive": PUBLIC, "https://api.open-meteo.com/v1/forecast": PUBLIC,
    },
    # fitness

    # nutrition
    "server/src/public/nutrition_routes/providers.rs": {
        "https://world.openfoodfacts.org": PUBLIC,
        "https://api.nal.usda.gov/fdc/v1": "public data, asked for with the key of the installation",
    },
    "server/src/public/nutrition_routes/recipes/import.rs": {"https://{raw}": "the page that a person asks to import"},
    # productivity
    "server/src/github_reads.rs": {
        "https://github.com/apps/{slug}/installations/new": OPENED, "https://github.com/{}/pull/{}": OPENED,
    },
    # identity
    "server/src/public/oauth/store.rs": {"http://{host}": NAMES},
}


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


def check_addresses(api, direct):
    needed = set()
    for file, code, texts in product(api):
        for at, text in texts.items():
            if not code[at].strip() or not ADDRESS.match(text) or GIVEN.search(code[:at]):
                continue
            if text in direct.get(file, {}):
                needed.add((file, text))
            else:
                yield (f"api/{file}: give {text} to kamille_platform::outside::service, "
                       "or add it to DIRECT in scripts/outside.py with the reason why not")
    for file, addresses in direct.items():
        for address in addresses:
            if (file, address) not in needed:
                yield f"scripts/outside.py: {address} is no longer in api/{file}. Remove it"


def check(root, direct, tests):
    features, errors = check_features(root / "api")
    if not features:
        errors.append("There is no rehearsal feature left. Remove this check")
    return [*errors, *check_builds(root, features, tests), *check_addresses(root / "api", direct)]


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
    direct = {"server/src/jobs/mod.rs": {"https://listed.test/": "a page"}}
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
        (source, '// "https://new.test/v1"\nconst B: &str = "https://";', None),
        (source, '#[test]\nfn a() { get("https://new.test/v1") }', None),
    ]
    for file, extra, expected in cases:
        with tempfile.TemporaryDirectory() as folder:
            for name in {*good, file} - {None}:
                path = Path(folder, name)
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(good.get(name, "") + (extra if name == file else ""))
            errors = check(Path(folder), direct, tests)
            stale = check(Path(folder), {**direct, source: {"https://gone.test/": "a page"}}, tests)
            unnamed = check(Path(folder), direct, {**tests, "compose.yaml": "a test"})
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
    elif problems := check(ROOT, DIRECT, TESTS):
        sys.exit("\n".join(problems))
    else:
        print("Only a rehearsal build asks a stand-in")
