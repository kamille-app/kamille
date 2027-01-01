#!/usr/bin/env python3
"""Check which crates under api/ may depend on which. Needs Python 3.11+ (tomllib).

kamille-shared stays pure, kamille-platform builds only on it, and in a feature
crate src/core knows no framework and no kamille-platform, whose types come from
one, and src/outbound does not know src/inbound. src/core names nothing of its own
crate but itself, or an alias in lib.rs could bring a framework in. src/inbound holds
the handlers and jobs, and leaves queries and requests to outside services to
src/outbound: of sqlx it may name only PgPool.
Only the sign-in check may say that a request comes from a signed-in session.
Exceptions live in api/layers.toml. An exception that nothing needs is an error.
Run --self-test to check the rules themselves.
"""

from pathlib import Path
import re
import sys
import tempfile
import tomllib


ROOT = Path(__file__).resolve().parents[1]
SHARED, PLATFORM = "kamille-shared", "kamille-platform"
# Matches both the crate names (sea-orm) and the paths in code (sea_orm).
OUTSIDE = r"(?:axum|hyper|sqlx|sea[-_]orm|reqwest|redis|aws)(?:[-_]\w+)*"
IMPURE = re.compile(rf"{OUTSIDE}|tower(?:-\w+)*")
# src/inbound holds the pools of the routes and jobs, and only passes them on.
# Every other way to run a query needs another name from sqlx, or one of these calls.
REACHES_OUT = re.compile(
    r"\b(sqlx)\b(?!\s*::\s*PgPool\b)|\b(sea_orm|reqwest)\b"
    r"|\.\s*((?:try_)?(?:begin|acquire))(?:_\w+)?\s*\("
)
IMPURE_TOKIO = {"net", "fs", "process", "full"}
# Where kamille-platform defines the call, and the sign-in check that makes it.
SIGNED_IN = "after_sign_in"
SIGN_IN_CHECK = {"api/crates/platform/src/request.rs", "api/server/src/public/mod.rs"}
TEST_SESSIONS = "test-sessions"
COMMENT_OR_TEXT = re.compile(
    r"""//[^\n]*|/\*.*?\*/|\bb?r(\#*)".*?"\1|"(?:\\.|[^"\\])*"|'(?:\\.[^']*|[^'\\])'""", re.S
)
# A path from the crate root or a parent, up to its first name or its group.
LOCAL = re.compile(r"\b((?:(?:crate|super)\s*::\s*)+)(?:(\w+|\*)|\{)")


def dependencies(manifest, common):
    """Yield (package, features) for every dependency table of one manifest."""
    for table in [manifest, *manifest.get("target", {}).values()]:
        for kind in ("dependencies", "build-dependencies", "dev-dependencies"):
            for name, spec in table.get(kind, {}).items():
                spec = {} if isinstance(spec, str) else spec
                base = common.get(name, {}) if spec.get("workspace") else {}
                base = {} if isinstance(base, str) else base
                package = base.get("package") or spec.get("package") or name
                yield package, {*base.get("features", []), *spec.get("features", [])}


def local_names(code):
    """Yield the start and the first name of each crate:: or super:: path, looking inside groups."""
    for match in LOCAL.finditer(code):
        start = re.findall(r"\w+", match[1])
        if match[2]:
            yield start, match[2]
            continue
        depth, item = 1, ""
        for char in code[match.end():]:
            depth += (char == "{") - (char == "}")
            if depth == 0 or (depth == 1 and char == ","):
                yield start, re.match(r"\s*(\w*|\*)", item)[1]
                item = ""
                if depth == 0:
                    break
            else:
                item += char


def outside_core(path, folder, code):
    """Yield the names that a file of src/core takes from the crate root, except core itself."""
    module = [part for part in path.relative_to(folder / "src").with_suffix("").parts if part != "mod"]
    for start, name in local_names(code):
        # A module inside the file is one step deeper, so for it this is stricter than needed.
        if name not in ("", "core") and (start[0] == "crate" or len(start) >= len(module)):
            yield name


def layer_files(crate, layer):
    return [*crate.glob(f"src/{layer}.rs"), *crate.glob(f"src/{layer}/**/*.rs")]


def check(root):
    api = root / "api"
    workspace = tomllib.loads((api / "Cargo.toml").read_text())
    common = workspace["workspace"].get("dependencies", {})
    crates, errors = {}, []
    # Tests alone may build a session, so nothing else may ask for the helper.
    # A feature in the workspace's list counts for every kind of dependency.
    if TEST_SESSIONS in str(workspace):
        errors.append(f"api/Cargo.toml must not turn on {TEST_SESSIONS} for every crate")
    for path in [api / "server/Cargo.toml", *sorted(api.glob("crates/*/Cargo.toml"))]:
        manifest = tomllib.loads(path.read_text())
        name = manifest["package"]["name"]
        crates[name] = (path.parent, [*dependencies(manifest, common)])
        elsewhere = {**manifest, "dev-dependencies": {}}
        if name == PLATFORM:  # It defines the feature, but no other feature may include it.
            features = manifest.get("features", {})
            elsewhere["features"] = {k: v for k, v in features.items() if k != TEST_SESSIONS}
        if TEST_SESSIONS in str(elsewhere):
            errors.append(f"{name} may turn on {TEST_SESSIONS} only in [dev-dependencies]")
        for file in path.parent.glob("src/**/*.rs"):
            source = file.relative_to(root).as_posix()
            code = COMMENT_OR_TEXT.sub(" ", file.read_text())
            if source not in SIGN_IN_CHECK and re.search(rf"\b{SIGNED_IN}\b", code):
                errors.append(f"{source} must not call {SIGNED_IN}. Only the sign-in check may")

    errors += [f"Missing crate {name}" for name in (SHARED, PLATFORM) if name not in crates]
    found = {}  # (from, to) pairs that an exception may allow
    for name, (folder, needs) in crates.items():
        if folder.parent != api / "crates":
            continue
        for package, features in needs:
            if name == SHARED and (IMPURE.fullmatch(package)
                                   or package == "tokio" and features & IMPURE_TOKIO):
                errors.append(f"{name} must stay pure but depends on {package}")
            if package not in crates or package == name:
                continue
            if name == SHARED or name == PLATFORM and package != SHARED:
                errors.append(f"{name} must not depend on {package}")
            elif name != PLATFORM and package not in (SHARED, PLATFORM):
                found[name, package] = "depends on another feature"
        for path in layer_files(folder, "inbound"):
            file = path.relative_to(root).as_posix()
            for used in REACHES_OUT.findall(COMMENT_OR_TEXT.sub(" ", path.read_text())):
                found[file, "".join(used)] = "inbound must leave queries and requests to outbound"
        for layer in ("core", "outbound"):
            for path in layer_files(folder, layer):
                file = path.relative_to(root).as_posix()
                code = COMMENT_OR_TEXT.sub(" ", path.read_text())
                names = {name for _, name in local_names(code)}
                if "inbound" in names:
                    found[file, "inbound"] = f"{layer} must not know this layer"
                if layer == "core":
                    if "outbound" in names:
                        found[file, "outbound"] = "core must not know this layer"
                    for name in {*outside_core(path, folder, code)} - {"inbound", "outbound"}:
                        found[file, name] = "core may name only crate::core from its own crate"
                    for used in re.findall(rf"\b(?:{OUTSIDE}|kamille_platform)\b", code):
                        found[file, used] = "core must not know the outside world"

    allowed = set()
    for entry in tomllib.loads((api / "layers.toml").read_text()).get("allow", []):
        pair = entry["from"], entry["to"]
        if not entry.get("reason", "").strip():
            errors.append(f"Exception {pair[0]} -> {pair[1]} needs a reason")
        if pair in allowed or pair not in found:
            errors.append(f"Exception {pair[0]} -> {pair[1]} is no longer needed. Remove it")
        allowed.add(pair)
    return errors + [f"{a} -> {b}: {why}" for (a, b), why in found.items() if (a, b) not in allowed]


def self_test():
    good = {
        "api/Cargo.toml": '[workspace.dependencies]\ntokio = { version = "1", features = ["net"] }',
        "api/layers.toml": '[[allow]]\nfrom = "kamille-social"\nto = "kamille-music"\nreason = "Feed"',
        "api/server/Cargo.toml": '[package]\nname = "kamille-api"\n[dependencies]\naxum = "0.8"',
        "api/crates/shared/Cargo.toml": '[package]\nname = "kamille-shared"\n[dependencies]\n',
        "api/crates/platform/Cargo.toml": '[package]\nname = "kamille-platform"\n'
        '[dependencies]\nkamille-shared = {}\nsqlx = "0.8"\n',
        "api/crates/music/Cargo.toml": '[package]\nname = "kamille-music"\n'
        '[dependencies]\nkamille-platform = {}\naxum = "0.8"\n',
        "api/crates/social/Cargo.toml": '[package]\nname = "kamille-social"\n'
        '[dependencies]\nkamille-music = {}\n',
        "api/crates/music/src/core/mod.rs": "// axum::Json and crate::inbound\n"
        "use crate::core::play;\nconst QUOTE: [char; 2] = ['\\'', '\"'];\nconst SQL: &str = \"sqlx crate::outbound\";",
        "api/crates/music/src/outbound/mod.rs": "use crate::core::play;\nuse sqlx::PgPool;",
        "api/crates/music/src/inbound/mod.rs": "use crate::{core::play, outbound::read};",
    }
    shared, platform, music = (f"api/crates/{c}/Cargo.toml" for c in ("shared", "platform", "music"))
    core, outbound, inbound = (
        f"api/crates/music/src/{layer}/mod.rs" for layer in ("core", "outbound", "inbound")
    )
    stale = '\n[[allow]]\nfrom = "kamille-music"\nto = "kamille-social"\nreason = "Old"'
    cases = [  # text added to one file, and the one error it must cause
        (None, "", None),
        (shared, 'db = { package = "sea-orm", version = "1" }', "pure but depends on sea-orm"),
        (shared, "tokio = { workspace = true }", "pure but depends on tokio"),
        (shared, "[dev-dependencies]\nkamille-platform = {}", "must not depend on kamille-platform"),
        (platform, "kamille-music = {}", "must not depend on kamille-music"),
        (music, "kamille-social = {}", "kamille-music -> kamille-social"),
        (core, "\nfn a(_: axum::Json<u8>) {}", f"{core} -> axum"),
        (core, "\nuse aws_sigv4::sign;", f"{core} -> aws_sigv4"),
        (core, "\nuse kamille_shared::ids; // not kamille_platform", None),
        (core, "\nuse kamille_platform::reply::ApiError;", f"{core} -> kamille_platform"),
        (core, "\nuse crate::{core::{a, b}, outbound::read};", f"{core} -> outbound"),
        (core, "\nuse super::super::inbound::page;", f"{core} -> inbound"),
        (core, "\nuse crate::ApiError;", f"{core} -> ApiError"),
        (core, "\nuse crate::{core::play::{Play, Song}, Pool};", f"{core} -> Pool"),
        (core, "\nuse crate::*;", f"{core} -> *"),
        (core, "\nuse super::ApiError;", f"{core} -> ApiError"),
        (outbound, "\nuse crate::inbound::page;", f"{outbound} -> inbound"),
        (inbound, "\nfn a() { sqlx::query_scalar(SQL); }", f"{inbound} -> sqlx"),
        (inbound, "\nuse sqlx::{PgPool, query};", f"{inbound} -> sqlx"),
        (inbound, "\nuse reqwest::Client;", f"{inbound} -> reqwest"),
        (inbound, "\nuse sqlx::PgPool;\nfn a(pool: &sqlx::PgPool) { read(pool) }", None),
        (inbound, "\nuse sqlx::QueryBuilder;", f"{inbound} -> sqlx"),
        (inbound, "\nuse sqlx::Executor;\nfn a() { pool.execute(SQL); }", f"{inbound} -> sqlx"),
        (inbound, "\nfn a() { pool.begin().await; }", f"{inbound} -> begin"),
        (inbound, "\nfn a() { pool\n  .try_acquire(); }", f"{inbound} -> try_acquire"),
        (inbound, "\nfn a() { AppSession::after_sign_in(id, 0); }", f"{inbound} must not call"),
        (inbound, "\n// after_sign_in is not for this file", None),
        (music, 'kamille-shared = { features = ["test-sessions"] }', "only in [dev-dependencies]"),
        (music, '[dev-dependencies]\nkamille-platform = { features = ["test-sessions"] }', None),
        ("api/Cargo.toml", '\nkamille-platform = { features = ["test-sessions"] }', "every crate"),
        (platform, "[features]\ntest-sessions = []", None),
        (platform, '[features]\ntest-sessions = []\ndefault = ["test-sessions"]', "only in [dev"),
        ("api/layers.toml", stale, "no longer needed"),
        ("api/layers.toml", stale.replace("Old", ""), "needs a reason"),
    ]
    for file, extra, expected in cases:
        with tempfile.TemporaryDirectory() as folder:
            for name, text in good.items():
                path = Path(folder, name)
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(text + extra if name == file else text)
            errors = check(Path(folder))
        if (expected is None and errors) or (expected and not any(expected in e for e in errors)):
            sys.exit(f"Self-test failed for {file} {extra!r}: {errors}")
    print(f"{len(cases)} layer rule cases pass")


if __name__ == "__main__":
    if sys.argv[1:] == ["--self-test"]:
        self_test()
    elif sys.argv[1:]:
        sys.exit("Usage: scripts/crate-layers.py [--self-test]")
    elif problems := check(ROOT):
        sys.exit("\n".join(problems))
    else:
        print("Crate layers are in order")
