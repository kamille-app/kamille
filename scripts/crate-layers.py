#!/usr/bin/env python3
"""Check which crates under api/ may depend on which. Needs Python 3.11+ (tomllib).

kamille-shared stays pure, and kamille-platform builds only on it. In a feature crate
- src/core knows no framework and no kamille-platform, whose types come from one, and
  does not read the clock. It names nothing of its own crate but itself.
- src/outbound knows neither HTTP nor the layers that call it. Its queries go through
  kamille_platform::database, which follows DATABASE_PREPARED_STATEMENTS.
- src/inbound holds the handlers and jobs, and src/service what the server calls. Both
  leave queries and requests to outside services to src/outbound: of sqlx they may name
  only PgPool. src/service knows no HTTP either. The modules of kamille-platform that run
  queries or send requests are for src/outbound too, except those in OPEN.
- Nothing but these and lib.rs is in src, and they name each other by these names, not
  by what lib.rs passes on. lib.rs only declares them and passes on names of src/inbound
  and src/service.
No crate passes on a framework with pub use, in src/lib.rs or under another name, or the
checks above could not see it.
Only the server knows the queue library, so no crate may name it.
Each table, view and SQL function belongs to one feature, and only its crate names it.
What is in NOBODYS belongs to none: a function of kamille-platform reads it for all.
Only the sign-in check may say that a request comes from a signed-in session.
A feature connects, disconnects and switches only its own services, listed in SERVICES.
A feature signs, reads, writes and deletes files by their key only as listed in BY_KEY.
Whatever else those modules offer is in ASKS. What is in neither list is an error.

A feature crate can have exceptions in a layers.toml beside its Cargo.toml. Each names
what breaks the rule and why, and one that nothing needs is an error:

    # One file that names something its layer must not know. It says how often, so that
    # nothing is added meanwhile, and until when. All of a crate say the same: what has
    # moved is sorted before the next part moves in.
    [[allow]]
    from = "api/crates/music/src/core/plays.rs"
    to = "sqlx"
    uses = 2
    until = "the plays are sorted"
    reason = "The row type moves to outbound with the next query."

    # What is in NOBODYS, for the whole crate. It needs both fields too.
    [[allow]]
    from = "kamille-music"
    to = "public.user_preferences"
    uses = 1
    until = "the plays are sorted"
    reason = "One query joins it. That one is split when it moves to outbound."

    # This feature using another one
    [[allow]]
    from = "kamille-social"
    to = "kamille-music"
    reason = "The feed shows what friends listened to."

    # This feature naming a table, view or SQL function of another one
    [[allow]]
    from = "kamille-social"
    to = "public.kamille_api_books"
    reason = "The feed sorts books and workouts in one query."

Run --self-test to check the rules themselves.
"""

from pathlib import Path
import json
import re
import sys
import tempfile
import tomllib


ROOT = Path(__file__).resolve().parents[1]
SHARED, PLATFORM = "kamille-shared", "kamille-platform"
# Matches both the crate names (sea-orm) and the paths in code (sea_orm).
HTTP = r"(?:axum|hyper|tower)(?:[-_]\w+)*"
STORES = r"(?:sea[-_](?:orm|query)|reqwest|redis|aws)(?:[-_]\w+)*"
OUTSIDE = rf"(?:{HTTP}|{STORES}|sqlx(?:[-_]\w+)*)"
IMPURE = re.compile(rf"{OUTSIDE}|http")
QUEUE = re.compile(r"\b(bullmq(?:_\w+)?)\b")
# In code, http is also a good name for a variable.
OUTSIDE_PATH = rf"\b(?:{OUTSIDE}\b|http\b(?=\s*::))"
HTTP_PATH = rf"\b(?:{HTTP}\b|http\b(?=\s*::))"
LAYERS = {"core", "inbound", "outbound", "service"}
# src/inbound holds the pools of the routes and jobs, and only passes them on.
# Every other way to run a query needs another name from sqlx, one of these calls or
# the rest of kamille_platform::database.
REACHES_OUT = re.compile(
    rf"\b(sqlx)\b(?!\s*::\s*PgPool\b)|\b({STORES}|hyper(?:_\w+)?)\b"
    r"|(?:\.|::)\s*((?:try_)?(?:begin|acquire)(?:_\w+)?)\b"
)
RUNS_NO_QUERY = {"", "self", "Error", "BUSY", "is_busy", "log", "state", "waited_for"}
# Ways around kamille_platform::database, which forget DATABASE_PREPARED_STATEMENTS.
# SeaORM runs a query only on a connection of its own.
PLAIN_QUERY = re.compile(r"query(?:_\w+)?|raw_sql|QueryBuilder|\*")
UNPREPARED = re.compile(
    r"\b(sea_query_binder|build_sqlx|SqlxPostgres\w+|DbConn|Database(?:Connection|Transaction)"
    r"|(?:Connection|Stream|Transaction)Trait)\b"
)
# A file from elsewhere would escape the rules of its layer.
MOVED = re.compile(r"#\s*!?\s*\[\s*(path)\s*=|\b(include)\s*!")
INLINE = re.compile(r"\bmod\s+\w+\s*\{|[{}]")
CLOCK = re.compile(r"\b((?:Utc|Local|SystemTime|Instant)\s*::\s*now)\b")
PASSED_ON = re.compile(rf"\bpub(?:\s*\([^)]*\))?\s+(?:use|extern\s+crate)\b[^;]*?({OUTSIDE_PATH})")
RENAMED = re.compile(rf"\b({OUTSIDE}|kamille_platform|database)\s+as\b")
# The crate root or a parent under another name would hide which layer a path leads to.
RENAMED_ROOT = re.compile(
    r"\b(crate|super)\s+as\b|\b(crate|super)\s*::\s*\{[^;]*?\bself\s+as\b"
)
# All that src/lib.rs may hold.
LIBRARY = re.compile(
    r"\bmod\s+(?:core|inbound|outbound|service)\s*;"
    r"|\bpub\s+use\s+(?:inbound|service)\s*::[^;]*;|#\s*!?\s*\[[^\]]*\]"
)
IMPURE_TOKIO = {"net", "fs", "process", "full"}
# Where kamille-platform defines the call, and the sign-in check that makes it.
SIGNED_IN = "after_sign_in"
SIGN_IN_CHECK = {"api/crates/platform/src/request.rs", "api/server/src/public/mod.rs"}
TEST_SESSIONS = "test-sessions"
# The services whose connection a feature may change through kamille_platform::connections.
# Only kamille-connections may take one by its name, from the address of a request.
SERVICES = {
    "kamille-music": ("Spotify",),
    "kamille-books": ("Hardcover",),
    "kamille-health": ("GoogleCalendar", "Whoop"),
    "kamille-fitness": ("Hevy", "Strava", "Whoop"),
    "kamille-productivity": ("Github", "Todoist"),
}
EVERY_SERVICE = "kamille-connections"
SERVICE = "ConnectedService|ConnectionSwitch"
OTHER_SERVICE_NAME = re.compile(rf"\b({SERVICE})\s*(?:>|as\b)|\btype\s+\w+\s*=[^;]*\b({SERVICE})\b")
# Modules of kamille-platform with a query or a request in them that src/inbound and
# src/service may still name, and why. Every other one counts as soon as it has one.
OPEN = {
    "database": "it has a rule of its own, RUNS_NO_QUERY",
    "jobs": "what every job does before and after its work",
    "lane": "a handler runs its change in there. It only waits for its turn",
    "origin": "it only takes an address apart",
    "pictures": "it only waits for its turn to decode",
}
# What kamille_platform::files and ::uploads do with a file by its key, without asking who
# may see it. A crate may name what it has an SQL function for that checks the account and
# then gives it the key. Nobody here may name Store and FileStore, which erase and copy the
# files of every feature: the server has the jobs for that and hands over a store of Covers.
BY_KEY = {
    "presign_put": {"kamille-imports", "kamille-nutrition"},
    "presign_put_at": {"kamille-imports", "kamille-nutrition"},
    "signed_put": {"kamille-fitness", "kamille-identity"},
    "head": {"kamille-nutrition"},
    "download": {"kamille-imports", "kamille-nutrition"},
    "put": {"kamille-nutrition"},
    "remove": {"kamille-imports", "kamille-nutrition"},
    "variants": {"kamille-nutrition"},
    "catalog_variants": {"kamille-nutrition"},
    "Covers": {"kamille-books", "kamille-fitness"},
    "Store": set(),
    "FileStore": set(),
}
FILES = "files|uploads"
# The rest of both modules, for every crate: it gets no key, asks the database who may see
# the file, or is only a type or a setting.
ASKS = {
    "link", "shown", "loadable", "book_cover", "avatar", "Link", "Error", "Copies", "MoveFailure",
    "public_base", "location", "record", "verify", "request", "camel", "SignedPut", "Unfit",
    "FIXTURE", "fixture_url",  # only in a rehearsal
}
OFFERED = re.compile(
    r"\bpub\s+(?:(?:async|const|unsafe)\s+)*(?:fn|struct|enum|union|trait|type|static|const|mod|use)\s+(\w+)"
)
TESTS = re.compile(r"#\[cfg\(test\)\]\s*mod\s+\w+\s*\{")
# A number can be called files too.
OTHER_FILES_NAME = re.compile(rf"\b({FILES})\s+as\b(?!\s+(?:[iuf]\d+|usize|isize)\b)")
COMMENT_OR_TEXT = re.compile(
    r"""//[^\n]*|/\*.*?\*/|\bb?r(\#*)".*?"\1|"(?:\\.|[^"\\])*"|'(?:\\.[^']*|[^'\\])'""", re.S
)
# In SQL, a name after one of these can also be that of a WITH query, so it counts only
# if reader.json has it. Another schema is not for a feature.
IN_SCHEMA = re.compile(r'\bpublic\s*\.\s*\\?"?(\w+)')
AFTER_KEYWORD = re.compile(r'\b(?:FROM|JOIN|INTO|UPDATE)\s+\\?"?(\w+)', re.I)
ENTITY = re.compile(r'\btable_name\s*=\s*"(\w+)"')
# Nobody owns these. What to name in their place.
NOBODYS = {
    "user_preferences": "a function of kamille_platform::preferences, or of ::zones for the time "
    "zone and the day. Add one there if none fits",
}
# The first move was made before an exception had to say uses and until. Its reasons end with
# when, which is enough for what these files named then. How often is not counted. While one of
# them is left, health may also name user_preferences. Remove this with them.
FIRST_MOVE = {
    f"api/crates/health/src/inbound/{file}": names.split()
    for file, names in {
        "forecast.rs": "reqwest",
        "places.rs": "reqwest",
        "saved.rs": "sqlx",
        "app/weather.rs": "begin scalar sqlx",
        "jobs/weather.rs": "command record",
        "web/weather.rs": "begin record scalar sqlx zones",
    }.items()
}
FIRST_REASON = re.compile(r"when (the weather is sorted)\.$")
# The tests that have a database may prepare the rows of another feature.
WITH_DATABASE = {"database", "rehearsal"}
LOCAL = "crate|super"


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


def names(code, roots):
    """Yield the start, the first name and the place of each path from one of the roots.

    A group gives one for each of its items. One with another name for the root itself gives
    "self as"."""
    for match in re.finditer(rf"\b((?:(?:{roots})\s*::\s*)+)(?:(\w+|\*)|\{{)", code):
        start = re.findall(r"\w+", match[1])
        if match[2]:
            yield start, match[2], match.start()
            continue
        depth, item = 1, ""
        for char in code[match.end():]:
            depth += (char == "{") - (char == "}")
            if depth == 0 or (depth == 1 and char == ","):
                yield start, " ".join(re.match(r"\s*(\*|self\s+as\b|\w*)", item)[1].split()), match.start()
                item = ""
                if depth == 0:
                    break
            else:
                item += char


def root_names(path, source, code):
    """Yield the names that a file takes from the crate root."""
    module = [part for part in path.relative_to(source).with_suffix("").parts if part != "mod"]
    inline, blocks = [], []  # where the code is in a module of its own, inside this file
    for match in INLINE.finditer(code):
        if match[0] == "}":
            start = blocks.pop() if blocks else None
            if start is not None:
                inline.append((start, match.start()))
        else:
            blocks.append(match.end() if match[0] != "{" else None)
    for start, name, at in names(code, LOCAL):
        depth = len(module) + sum(begin <= at < end for begin, end in inline)
        if name and (start[0] == "crate" or len(start) >= depth):
            yield name


def sql(folder):
    """Yield the text of each file of a crate, and what in it can be SQL."""
    for path in [*folder.glob("src/**/*.rs"), *folder.glob("**/*.sql")]:
        parts = path.relative_to(folder).parts
        if parts[0] == "tests" or WITH_DATABASE & {part.split(".")[0] for part in parts}:
            continue
        text = path.read_text()
        if path.suffix == ".rs":
            parts = (match[0] for match in COMMENT_OR_TEXT.finditer(text))
            yield text, " ".join(part for part in parts if not part.startswith("/"))
        else:
            yield "", re.sub(r"--[^\n]*", " ", text)


def stored(folder, known):
    """Return the tables, views and SQL functions that the code of a crate names."""
    found = {name for name in NOBODYS if mentions(folder, name)}
    for code, strings in sql(folder):
        found.update(ENTITY.findall(code))
        found.update(IN_SCHEMA.findall(strings))
        found.update({*AFTER_KEYWORD.findall(strings)} & known)
    return found


def mentions(folder, name):
    """Return how often the strings and the SQL of a crate name what is in NOBODYS.

    No feature may name it, so every mention counts, wherever it is in a query."""
    texts = (re.sub(r"\\[nrt]", " ", strings) for _, strings in sql(folder))
    return sum(len(re.findall(rf"\b{name}\b", text, re.I)) for text in texts)


def until(entry):
    """Return what has to be done before an exception can go, if it says that."""
    first = entry.get("to") in FIRST_MOVE.get(entry.get("from"), ()) and "uses" not in entry
    first = first and FIRST_REASON.search(entry.get("reason", ""))
    return entry.get("until", "").strip() or (first and first[1]) or None


def exceptions(folder):
    path = folder / "layers.toml"
    return tomllib.loads(path.read_text()).get("allow", []) if path.exists() else []


def uses(code, name):
    """Return how often the code names what an exception allows, such as sqlx or files::put."""
    last = re.escape(name.split("::")[-1].strip())
    return len(re.findall(rf"\b{last}\b" if last != r"\*" else r"::\s*(?:\{{[^}}]*)?\*", code))


def modules(platform):
    """Yield the module of kamille-platform, the path and the code of each of its files.

    Tests do not count. They come last in a file, or have one of their own."""
    for path in platform.glob("src/**/*.rs"):
        parts = path.relative_to(platform / "src").with_suffix("").parts
        if "tests" not in parts:
            code = COMMENT_OR_TEXT.sub(" ", path.read_text())
            yield parts[0], path, TESTS.split(code)[0]


def http_modules(platform):
    """Return the modules of kamille-platform that know HTTP, themselves or through another one."""
    http, uses = {"request", "*"}, {}
    for module, path, code in modules(platform):
        uses.setdefault(module, set()).update(root_names(path, platform / "src", code))
        if re.search(HTTP_PATH, code):
            http.add(module)
    while more := {module for module, used in uses.items() if used & http} - http - {"lib"}:
        http |= more
    return http


def reaching_modules(platform):
    """Return the modules of kamille-platform that run a query or send a request."""
    found = set()
    for module, _, code in modules(platform):
        helpers = {name for _, name, _ in names(code, "database")} - RUNS_NO_QUERY
        if helpers or REACHES_OUT.search(code):
            found.add(module)
    return found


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
    http = http_modules(crates[PLATFORM][0]) if PLATFORM in crates else set()
    reaching = reaching_modules(crates[PLATFORM][0]) if PLATFORM in crates else set()
    for module in reaching & http - OPEN.keys():
        errors.append(f"No layer could use {module}: it knows HTTP, and it has a query or a request")
    for module in OPEN.keys() - reaching:
        if [*(api / "crates/platform/src").glob(f"{module}*")]:
            errors.append(f"OPEN has {module}, which reaches nothing outside. Remove it")
    reader = api / "reader.json"
    known = {*json.loads(reader.read_text())} if reader.exists() else set()
    users = {}  # the feature crates that name a table, view or SQL function
    for name, (folder, needs) in crates.items():
        if folder.parent != api / "crates":
            continue
        if name not in (SHARED, PLATFORM):
            for used in stored(folder, known):
                users.setdefault(f"public.{used}", set()).add(name)
        for package, features in needs:
            if QUEUE.match(package):
                errors.append(f"{name} must not depend on {package}. Only the server has the queue")
            if name == SHARED and (IMPURE.fullmatch(package)
                                   or package == "tokio" and features & IMPURE_TOKIO):
                errors.append(f"{name} must stay pure but depends on {package}")
            if package not in crates or package == name:
                continue
            if name == SHARED or name == PLATFORM and package != SHARED:
                errors.append(f"{name} must not depend on {package}")
            elif name != PLATFORM and package not in (SHARED, PLATFORM):
                found[name, package] = "depends on another feature"
        for path in folder.glob("src/**/*.rs"):
            source = folder / "src"
            layer = path.relative_to(source).parts[0].removesuffix(".rs")
            file = path.relative_to(root).as_posix()
            code = COMMENT_OR_TEXT.sub(" ", path.read_text())
            roots = rf"{OUTSIDE}|kamille_platform|database"
            inside = [start[-1] for start, used, _ in names(code, roots) if used == "self as"]
            for used in PASSED_ON.findall(code) + RENAMED.findall(code) + inside:
                found[file, used] = "must not be passed on or renamed"
            for used in {*QUEUE.findall(code)}:
                errors.append(f"{file} must not name {used}. Only the server has the queue")
            if name == PLATFORM:
                here = set(OFFERED.findall(code)) if layer in FILES.split("|") else set()
                for used in here - BY_KEY.keys() - ASKS:
                    errors.append(f"{file} offers {used}. List it in BY_KEY, or in ASKS if it gets no key")
                if re.search(rf"\bpub\s+use\b[^;]*\b(?:{FILES})\b", code):
                    errors.append(f"{file} must not pass on what files and uploads offer")
            if name in (SHARED, PLATFORM):
                continue
            if layer not in {*LAYERS, "lib"}:
                errors.append(f"{file} is in none of the layers {', '.join(sorted(LAYERS))}")
            for used in MOVED.findall(code):
                errors.append(f"{file} must not take code from elsewhere with {''.join(used)}")
            for used in RENAMED_ROOT.findall(code) + OTHER_SERVICE_NAME.findall(code):
                found[file, "".join(used)] = "must not be passed on or renamed"
            for (*_, kind), used, _ in names(code, SERVICE):
                if name != EVERY_SERVICE and not used.startswith(SERVICES.get(name, "-")):
                    found[file, f"{kind}::{used}"] = "a feature changes only its own services"
            for used in OTHER_FILES_NAME.findall(code):
                found[file, used] = "must not be passed on or renamed"
            for (*_, module), used, _ in names(code, FILES):
                if used == "self as":
                    found[file, module] = "must not be passed on or renamed"
                elif used not in ASKS | {"", "self"} and name not in BY_KEY.get(used, ()):
                    found[file, f"{module}::{used}"] = "no SQL function of this crate gives it keys"
            own = {*root_names(path, source, code)}
            runs = {name for _, name, _ in names(code, "sea_orm")} & {"Database"}
            for used in {*UNPREPARED.findall(code), *runs}:
                found[file, used] = "queries must go through kamille_platform::database"
            if layer == "lib":
                for used in re.findall(OUTSIDE_PATH, code):
                    found[file, used] = "src/lib.rs must not know the outside world"
                if stray := LIBRARY.sub(" ", code).split():
                    errors.append(f"{file} may only declare the layers and pass on names of "
                                  f"inbound and service, not {' '.join(stray)[:40]}")
                continue
            if layer in ("inbound", "service"):
                helpers = {name for _, name, _ in names(code, "database")} - RUNS_NO_QUERY
                for used in {*map("".join, REACHES_OUT.findall(code)), *helpers}:
                    found[file, used] = f"{layer} must leave queries and requests to outbound"
                modules = {name for _, name, _ in names(code, "kamille_platform")}
                for used in modules & reaching - OPEN.keys():
                    found[file, used] = f"{layer} must leave what this module does to outbound"
            if layer in ("outbound", "service"):
                helpers = {name for _, name, _ in names(code, "kamille_platform")} & http
                for used in {*re.findall(HTTP_PATH, code), *helpers}:
                    found[file, used] = f"{layer} must not know HTTP"
            if layer == "outbound":
                for _, used, _ in names(code, "sqlx"):
                    if PLAIN_QUERY.fullmatch(used):
                        found[file, used] = "queries must go through kamille_platform::database"
            for other in own & {"core": {"inbound", "outbound", "service"},
                                "outbound": {"inbound", "service"},
                                "service": {"inbound"}}.get(layer, set()):
                found[file, other] = f"{layer} must not know this layer"
            for used in own - LAYERS:
                found[file, used] = "a layer must name the layer that has this, not the crate root"
            if layer == "core":
                for used in re.findall(rf"{OUTSIDE_PATH}|\bkamille_platform\b", code):
                    found[file, used] = "core must not know the outside world"
                for used in CLOCK.findall(code):
                    found[file, used] = "core must be given the time"

    for table, instead in NOBODYS.items():
        for name in users.pop(f"public.{table}", ()):
            if any("until" not in entry and until(entry) for entry in exceptions(crates[name][0])):
                continue  # The weather reads it, see FIRST_MOVE.
            found[name, f"public.{table}"] = f"no feature names it. Use {instead}"
    shared = {used: those for used, those in users.items() if len(those) > 1}
    for used, those in shared.items():
        for name in those:
            others = ", ".join(sorted(those - {name}))
            found[name, used] = f"{others} names it too. It belongs to one feature"

    allowed = set()
    if (api / "layers.toml").exists():
        errors.append("api/layers.toml is not read. Each crate has its own beside its Cargo.toml")
    for path in sorted(api.glob("crates/*/layers.toml")):
        own = path.parent.relative_to(root).as_posix()
        crate = next((name for name, (folder, _) in crates.items() if folder == path.parent), None)
        steps = set()
        for entry in exceptions(path.parent):
            texts = [entry.get("from"), entry.get("to"), entry.get("until", ""), entry.get("reason", "")]
            if not all(isinstance(text, str) for text in texts):
                errors.append(f"{own}/layers.toml has an exception without from or to, or with a number for text")
                continue
            pair = entry["from"], entry["to"]
            table = pair[1].removeprefix("public.")
            # Only what one feature asks of another may stay for good.
            passes = pair[0] != crate or table in NOBODYS
            if pair[0] != crate and not pair[0].startswith(f"{own}/"):
                errors.append(f"Exception {pair[0]} -> {pair[1]} is not about {own}")
            if not entry.get("reason", "").strip():
                errors.append(f"Exception {pair[0]} -> {pair[1]} needs a reason")
            if pair in allowed or pair not in found:
                errors.append(f"Exception {pair[0]} -> {pair[1]} is no longer needed. Remove it")
            elif passes and ("until" in entry or not until(entry)):
                if pair[0] == crate:
                    now = mentions(path.parent, table)
                else:
                    now = uses(COMMENT_OR_TEXT.sub(" ", (root / pair[0]).read_text()), pair[1])
                before = entry.get("uses")
                if type(before) is not int or now < before:
                    errors.append(f"Exception {pair[0]} -> {pair[1]} needs uses = {now}")
                elif now > before and pair[0] == crate:
                    errors.append(f"{pair[0]} names {pair[1]} {now} times, and its exception allows "
                                  f"{before}. Every string counts. Use {NOBODYS[table]}. If the query "
                                  "only moves here as it was, raise uses and say so in the pull request")
                elif now > before:
                    errors.append(f"{pair[0]} names {pair[1]} {now} times, and its exception allows "
                                  f"{before}. Put a new query or request into the layer where it belongs. If it "
                                  "is neither, raise uses and say so in the pull request")
            if passes:
                if not until(entry):
                    errors.append(f"Exception {pair[0]} -> {pair[1]} needs an until: what has to be done first")
                steps.add(until(entry) or "")
            allowed.add(pair)
        if len(steps) > 1:
            errors.append(f"{own}/layers.toml has exceptions until {' and until '.join(sorted(steps))}. "
                          "Sort what has moved before the next part moves in")
    for used, those in shared.items():
        owners = [name for name in those if (name, used) not in allowed]
        if not owners:
            errors.append(f"{used} needs an owner: one crate that names it without an exception")
        elif len(owners) == 1:
            del found[owners[0], used]
    return errors + [f"{a} -> {b}: {why}" for (a, b), why in found.items() if (a, b) not in allowed]


def left(root):
    """Say how many exceptions each crate has until something is done."""
    for path in sorted(root.glob("api/crates/*/layers.toml")):
        if waits := [*filter(None, map(until, exceptions(path.parent)))]:
            many = "exception" if len(waits) == 1 else "exceptions"
            yield f"{path.parent.name} has {len(waits)} {many} until {waits[0]}"


def self_test():
    good = {
        "api/Cargo.toml": '[workspace.dependencies]\ntokio = { version = "1", features = ["net"] }',
        "api/reader.json": '{"plays": ["id"], "songs": ["id"], "user_preferences": ["user_id"]}',
        "api/crates/social/layers.toml": '[[allow]]\nfrom = "kamille-social"\nto = "kamille-music"\n'
        'reason = "Feed"\n[[allow]]\nfrom = "kamille-social"\nto = "public.songs"\nreason = "Feed"',
        "api/crates/social/src/outbound.rs": 'const SQL: &str = "FROM posts JOIN public.songs s";',
        "api/crates/music/src/outbound/plays.rs": 'const SQL: &str = "SELECT id FROM songs, \\\"x\\\"";\n'
        'const ONE: &str = r#"WITH recent AS (SELECT FROM plays) SELECT FROM recent"#;',
        "api/server/Cargo.toml": '[package]\nname = "kamille-api"\n[dependencies]\naxum = "0.8"',
        "api/crates/shared/Cargo.toml": '[package]\nname = "kamille-shared"\n[dependencies]\n',
        "api/crates/platform/Cargo.toml": '[package]\nname = "kamille-platform"\n'
        '[dependencies]\nkamille-shared = {}\nsqlx = "0.8"\n',
        "api/crates/music/Cargo.toml": '[package]\nname = "kamille-music"\n'
        '[dependencies]\nkamille-platform = {}\naxum = "0.8"\n',
        "api/crates/health/Cargo.toml": '[package]\nname = "kamille-health"\n',
        "api/crates/imports/Cargo.toml": '[package]\nname = "kamille-imports"\n',
        "api/crates/social/Cargo.toml": '[package]\nname = "kamille-social"\n'
        '[dependencies]\nkamille-music = {}\n',
        "api/crates/music/src/core/mod.rs": "// axum::Json and crate::inbound\n"
        "use crate::core::play;\nconst QUOTE: [char; 2] = ['\\'', '\"'];\nconst SQL: &str = \"sqlx crate::outbound\";",
        "api/crates/music/src/outbound/mod.rs": "use crate::core::play;\nuse sqlx::PgPool;",
        "api/crates/music/src/inbound/mod.rs": "use crate::{core::play, outbound::read};",
        "api/crates/music/src/service.rs": "use crate::{core::play, outbound::read};\nuse sqlx::PgPool;",
        "api/crates/music/src/lib.rs": "mod core;\npub use inbound::{routes, web::page};",
        "api/crates/platform/src/database.rs": "use sqlx::{PgPool, query_scalar};",
        "api/crates/shared/src/dates.rs": "use crate::text::trim;",
        "api/crates/platform/src/reply.rs": "use axum::Json;\n#[cfg(test)]\nmod tests {\n use sqlx::Error;\n}",
        "api/crates/platform/src/request.rs": "pub struct Writer;",
        "api/crates/platform/src/mail.rs": "use crate::database::log;",
        "api/crates/platform/src/files.rs": "use crate::database::{self, scalar};",
        "api/crates/platform/src/fetch/mod.rs": "// reqwest",
        "api/crates/platform/src/fetch/client.rs": "use reqwest::Client;",
        "api/crates/platform/src/lane.rs": "fn a() { turns.acquire_owned(); }",
        "api/crates/platform/src/turns.rs": "mod inner {\n use super::super::reply::ApiError;\n}",
        "api/crates/platform/src/periods/mod.rs": "fn a() { super::turns::take() }",
    }
    shared, platform, music = (f"api/crates/{c}/Cargo.toml" for c in ("shared", "platform", "music"))
    core, outbound, inbound = (
        f"api/crates/music/src/{layer}/mod.rs" for layer in ("core", "outbound", "inbound")
    )
    service, library = "api/crates/music/src/service.rs", "api/crates/music/src/lib.rs"
    database, files = (f"api/crates/platform/src/{m}.rs" for m in ("database", "files"))
    exceptions = "api/crates/social/layers.toml"
    allow = (f'\n[[allow]]\nfrom = "{inbound}"\nto = "sqlx"\nuses = 2\nuntil = "music is sorted"\n'
             'reason = "Moved as it was"')
    asks = "use sqlx::PgPool;\nfn a() { sqlx::query(SQL); }"
    prefs = ('\n[[allow]]\nfrom = "kamille-music"\nto = "public.user_preferences"\n'
             'uses = 1\nuntil = "music is sorted"\nreason = "Moved as it was"')
    stale = '\n[[allow]]\nfrom = "kamille-social"\nto = "kamille-books"\nreason = "Old"'
    cases = [  # text added to one file, and the one error it must cause
        (shared, "", None),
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
        (inbound, "\nfn a() { PgPool::begin(&pool).await; }", f"{inbound} -> begin"),
        (inbound, "\nfn a() { pools.map(PgPool::acquire); }", f"{inbound} -> acquire"),
        (inbound, "\nfn a() { begin(); item.beginning(); }", None),
        (inbound, "\nfn a(_: redis::Client) {}", f"{inbound} -> redis"),
        (inbound, "\nuse aws_sdk_s3::Client;", f"{inbound} -> aws_sdk_s3"),
        (inbound, "\nuse hyper::client::conn::http1;", f"{inbound} -> hyper"),
        (inbound, "\nuse sea_query::Query;", f"{inbound} -> sea_query"),
        (inbound, "\nuse sea_query_binder::SqlxBinder;", f"{inbound} -> sea_query_binder"),
        (inbound, "\nuse kamille_platform::database::{Error, rows};", f"{inbound} -> rows"),
        (inbound, "\nfn a() { database::scalar(SQL); }", f"{inbound} -> scalar"),
        (inbound, "\nuse kamille_platform::{database::Error, reply::ApiError};", None),
        (inbound, "\nuse kamille_platform::database as db;", f"{inbound} -> database"),
        (inbound, "\nuse sqlx::{self as db};", f"{inbound} -> sqlx"),
        (outbound, "\npub(crate) use sqlx::query;", f"{outbound} -> sqlx: must not be passed on"),
        (outbound, "\npub use self::sea_orm::{Select, sqlx};", f"{outbound} -> sea_orm: must not be"),
        (outbound, "\npub(crate) use rows::find;\nuse sea_orm::Select;", None),
        (outbound, "\nuse axum::http::StatusCode;", f"{outbound} -> axum"),
        (outbound, "\nfn a(_: http::StatusCode) {}", f"{outbound} -> http"),
        (outbound, "\nfn a(_: reqwest::StatusCode) { let http = 1; }", None),
        (outbound, "\nuse kamille_platform::{database::rows, reply::ApiError};", f"{outbound} -> reply"),
        (outbound, "\nuse kamille_platform::{database::rows, settings};", None),
        (outbound, "\nfn a() { sqlx::query_scalar(SQL); }", f"{outbound} -> query_scalar"),
        (outbound, "\nuse sqlx::{PgPool, query_as};", f"{outbound} -> query_as"),
        (outbound, "\nfn a() { select.build_sqlx(Postgres); }", f"{outbound} -> build_sqlx"),
        (outbound, "\nfn a() { crate::service::page(); }", f"{outbound} -> service"),
        (service, "\nfn a() { scalar(SQL); sqlx::query(SQL); }", f"{service} -> sqlx"),
        (service, "\nuse kamille_platform::request::Writer;", f"{service} -> request"),
        (service, "\nuse crate::inbound::page;", f"{service} -> inbound"),
        (service, "\nmod tests {\n use super::*;\n fn a() { super::super::routes() }\n}", f"{service} -> routes"),
        (service, "\nmod tests {\n use super::*;\n}", None),
        (outbound, "\nfn a() { crate::web_routes(); }", f"{outbound} -> web_routes"),
        (outbound, "\nuse super::web_routes;", f"{outbound} -> web_routes"),
        (inbound, "\nuse crate::{core::play, music_status};", f"{inbound} -> music_status"),
        (outbound, "\nuse kamille_platform::turns;", f"{outbound} -> turns"),
        (service, "\nuse kamille_platform::{database::Error, periods::day};", f"{service} -> periods"),
        (service, "\nuse kamille_platform::{database, mail};", None),
        (inbound, "\nuse kamille_platform::database::{self, Error, record};", f"{inbound} -> record"),
        (inbound, "\nuse kamille_platform::database::*;", f"{inbound} -> *"),
        (outbound, '\n#[path = "../../../server/src/a.rs"]\nmod a;', "from elsewhere with path"),
        (outbound, '\ninclude!("a.rs");', "from elsewhere with include"),
        (outbound, '\nconst SQL: &str = include_str!("a.sql");', None),
        (library, "\nuse sqlx::query;", f"{library} -> sqlx"),
        (library, "\nuse sqlx as db;", f"{library} -> sqlx"),
        (library, "\n#![deny(missing_docs)]\n#[cfg(test)]\nmod service;\npub use service::{week, day as today};", None),
        (library, "\npub fn a() -> u8 { 1 }", "pass on names of inbound and service, not pub fn a()"),
        (library, "\nmod helpers;", "not mod helpers"),
        (library, "\npub use outbound::read;", "not pub use outbound"),
        (library, "\npub mod inbound;", "not pub"),
        (outbound, "\nuse crate as root;\nfn a() { root::web_routes() }", f"{outbound} -> crate"),
        (outbound, "\nuse crate::{self as root};", f"{outbound} -> crate"),
        (core, "\nmod a {\n use super::super as up;\n}", f"{core} -> super"),
        (inbound, "\nfn a(kind: Kind) { kind as u8; self as u8; }", None),
        (database, "\npub use sqlx::query;", f"{database} -> sqlx"),
        (core, "\nfn a() { chrono::Utc::now(); }", f"{core} -> Utc::now"),
        (core, "\nfn a(now: i64) -> i64 { now }", None),
        (core, "\nuse crate::service::page;", f"{core} -> service"),
        (core, "\nuse sea_query::Query;", f"{core} -> sea_query"),
        (inbound, "\nfn a() { AppSession::after_sign_in(id, 0); }", f"{inbound} must not call"),
        (inbound, "\n// after_sign_in is not for this file", None),
        (music, 'kamille-shared = { features = ["test-sessions"] }', "only in [dev-dependencies]"),
        (music, '[dev-dependencies]\nkamille-platform = { features = ["test-sessions"] }', None),
        ("api/Cargo.toml", '\nkamille-platform = { features = ["test-sessions"] }', "every crate"),
        (platform, "[features]\ntest-sessions = []", None),
        (platform, '[features]\ntest-sessions = []\ndefault = ["test-sessions"]', "only in [dev"),
        (exceptions, stale, "no longer needed"),
        (exceptions, stale.replace("Old", ""), "needs a reason"),
        (exceptions, stale.replace("social", "music"), "not about api/crates/social"),
        ("api/layers.toml", stale, "api/layers.toml is not read"),
        (music, 'bullmq-official = "1"', "kamille-music must not depend on bullmq-official"),
        (platform, 'bullmq-official = "1"', "kamille-platform must not depend on bullmq-official"),
        (inbound, "\nfn a(_: bullmq::Job) {}", f"{inbound} must not name bullmq"),
        (inbound, "\n// bullmq runs this", None),
        (outbound, "\nfn a() { (ConnectedService::Spotify, ConnectionSwitch::SpotifyPlaylists) }", None),
        (outbound, "\nfn a() { ConnectedService::Strava }", f"{outbound} -> ConnectedService::Strava"),
        (outbound, "\nuse connections::ConnectionSwitch::{Hevy, SpotifyPlaylists};", "Switch::Hevy"),
        (outbound, "\nuse connections::ConnectedService::*;", "ConnectedService::*"),
        (outbound, "\nfn a() { ConnectedService::from_slug(slug) }", "ConnectedService::from_slug"),
        (outbound, "\nuse connections::ConnectedService as Service;", f"{outbound} -> ConnectedS"),
        (outbound, "\ntype Service = connections::ConnectedService;", f"{outbound} -> ConnectedS"),
        (outbound, "\nfn a() { <ConnectedService>::Strava }", f"{outbound} -> ConnectedS"),
        (outbound, "\nfn a(service: ConnectedService) { job(service) }", None),
        (inbound, "\nuse kamille_platform::files;", f"{inbound} -> files: inbound must leave"),
        (inbound, "\nuse kamille_platform::{files::{self, Link}, reply};", f"{inbound} -> files"),
        (inbound, "\nfn a() { kamille_platform::fetch::get(url) }", f"{inbound} -> fetch"),
        (inbound, "\nuse kamille_platform::{lane, mail};", None),
        (service, "\nuse kamille_platform::files::link;", f"{service} -> files"),
        (outbound, "\nuse kamille_platform::{fetch, files::{self, link, shown}};", None),
        (outbound, "\nfn a() { files::put(key, mime, bytes) }", f"{outbound} -> files::put"),
        (outbound, "\nuse kamille_platform::files::{link, remove as gone};", "files::remove"),
        (outbound, "\nuse kamille_platform::files::*;", f"{outbound} -> files::*"),
        (outbound, "\nuse kamille_platform::files as f;", f"{outbound} -> files: must not"),
        (outbound, "\nuse kamille_platform::files::{self as f};", f"{outbound} -> files: must not"),
        (outbound, "\nfn a(files: u8) { files as u64; }", None),
        (outbound, "\nuse kamille_platform::files::{link, *};", f"{outbound} -> files::*"),
        (outbound, "\nuse kamille_platform::files::{link, self as f};", f"{outbound} -> files: must not"),
        (outbound, "\nuse kamille_platform::{files::{link, self as f}, mail};", f"{outbound} -> files: must"),
        (outbound, "\nuse kamille_platform::{mail, self as p};", f"{outbound} -> kamille_platform: must"),
        (outbound, "\nuse kamille_platform::files::rename;", f"{outbound} -> files::rename"),
        (inbound, "\nuse kamille_platform::database::{Error, *};", f"{inbound} -> *"),
        (inbound, "\nuse kamille_platform::database::{Error, self as db};", f"{inbound} -> database"),
        (files, "\npub async fn rename(key: &str) {}", "offers rename. List it in BY_KEY"),
        (files, "\nimpl Link {\n pub const fn raw(key: &str) {}\n}", "offers raw. List it in BY_KEY"),
        (files, "\npub(crate) fn inner(key: &str) {}\nfn own() {}", None),
        (database, "\npub use crate::files::put;", "must not pass on what files"),
        (outbound, "\nfn a() { uploads::signed_put(&row, mime, 1) }", "uploads::signed_put"),
        (outbound, "\nuse kamille_platform::files::FileStore;", f"{outbound} -> files::FileStore"),
        ("api/crates/platform/src/origin.rs", "fn a() {}", "OPEN has origin"),
        (files, "\nuse crate::reply::ApiError;", "No layer could use files"),
        (files, "\n#[cfg(test)]\nmod tests {\n use axum::http;\n}", None),
    ]
    layer, other = "api/crates/music/src", "api/crates/social/src/outbound"
    shared_sql = "kamille-social -> public.plays: kamille-music names it too"
    cases += [  # a file of its own, and the one error it must cause
        (f"{layer}/repository/books.rs", "use crate::core::play;", "repository/books.rs is in none of"),
        (f"{layer}/helpers.rs", "fn a() {}", "helpers.rs is in none of"),
        (f"{layer}/outbound_sql.rs", "fn a() {}", "outbound_sql.rs is in none of"),
        (f"{layer}/service/week.rs", "use crate::{core::play, outbound::read};", None),
        (f"{layer}/service/week.rs", "use axum::Json;", "service/week.rs -> axum"),
        (f"{layer}/core/play.rs", "mod tests {\n use super::*;\n use super::super::list;\n}", None),
        (f"{layer}/core/play.rs", "use super::list;", None),
        (f"{layer}/core/play.rs", "use super::super::Pool;", "core/play.rs -> Pool"),
        (f"{layer}/outbound/books.rs", "mod tests { use super::super::super::page; }", "books.rs -> page"),
        (f"{layer}/outbound/books.rs",
         "use sea_orm::DatabaseConnection;\nfn a() { select.all(&DatabaseConnection::from(pool)) }",
         "outbound/books.rs -> DatabaseConnection"),
        (f"{layer}/outbound/books.rs",
         "use sea_orm::entity::prelude::*;\nfn a(db: &DbConn) {}", "outbound/books.rs -> DbConn"),
        (f"{layer}/outbound/books.rs", "use sea_orm::{Database, Select};", "books.rs -> Database"),
        (f"{layer}/outbound/books.rs", "use kamille_platform::database::{Error, record};\n"
         "fn a() { Err(Error::Database(e)) }", None),
        (f"{other}/feed.rs", 'const SQL: &str = "SELECT id FROM public.plays";', shared_sql),
        (f"{other}/feed.rs", 'const SQL: &str = "select id from a\njoin plays p";', shared_sql),
        (f"{other}/feed.rs", '#[sea_orm(schema_name = "public", table_name = "plays")]', shared_sql),
        (f"{other}/feed.sql", "SELECT id FROM plays -- and public.more", shared_sql),
        (f"{other}/feed.rs", '// FROM plays\nconst SQL: &str = "FROM recent";\nfn plays() {}', None),
        (f"{other}/feed/database.rs", 'const SQL: &str = "INSERT INTO public.plays";', None),
        ("api/crates/imports/src/outbound.rs", "use kamille_platform::files::{download, remove};", None),
        ("api/crates/imports/src/outbound.rs", "use kamille_platform::files::head;", "files::head"),
        ("api/crates/music/layers.toml", '[[allow]]\nfrom = "kamille-music"\nto = "public.songs"\n'
         'reason = "Feed"', "public.songs needs an owner"),
    ]
    wishes, music_exceptions = f"{layer}/outbound/wishes.rs", "api/crates/music/layers.toml"
    reads_them = 'const SQL: &str = "SELECT a FROM user_preferences";'
    health = "api/crates/health/src/inbound/calendar.rs"
    weather, prefs_of_health = "api/crates/health/src/inbound/web/weather.rs", "api/crates/health/src/outbound.rs"
    health_exceptions = "api/crates/health/layers.toml"
    first = f'\n[[allow]]\nfrom = "{weather}"\nto = "sqlx"\nreason = "It moves when the weather is sorted."'
    calendar = (f'\n[[allow]]\nfrom = "{health}"\nto = "begin"\nuses = 1\nuntil = "the calendar is sorted"\n'
                'reason = "Moved as it was"')
    begin_with = allow.replace('"sqlx"', '"begin_with"').replace("uses = 2", "uses = 1")
    more = [  # several files, and the one error that they must cause
        ({inbound: asks, music_exceptions: allow}, None),
        ({inbound: asks + "\nfn b() { sqlx::query(MORE); }", music_exceptions: allow}, "sqlx 3 times, and its exception allows 2"),
        ({inbound: "fn a() { sqlx::query(SQL); }", music_exceptions: allow}, "needs uses = 1"),
        ({inbound: asks, music_exceptions: allow.replace("uses = 2\n", "")}, "needs uses = 2"),
        ({inbound: asks, music_exceptions: allow.replace("uses = 2", 'uses = "2"')}, "needs uses = 2"),
        ({inbound: asks, music_exceptions: allow.replace("from", "form")}, "an exception without from"),
        ({inbound: asks, music_exceptions: allow.replace("music is sorted", "")}, "needs an until"),
        ({inbound: asks + "\nfn b() { pool.begin(); }", music_exceptions: allow}, f"{inbound} -> begin"),
        ({inbound: "fn a() { pool.begin_with(SQL); }", music_exceptions: begin_with}, None),
        ({inbound: "fn a() { pool.begin_with(SQL); pool.begin_with(SQL); }", music_exceptions: begin_with},
         "begin_with 2 times, and its exception allows 1"),
        ({wishes: reads_them}, "public.user_preferences: no feature names it. Use a function of kamille_platform"),
        ({wishes: reads_them, music_exceptions: prefs}, None),
        ({wishes: reads_them, music_exceptions: prefs.replace("until", "# until")}, "needs an until"),
        ({wishes: reads_them, music_exceptions: prefs.replace("uses = 1\n", "")}, "needs uses = 1"),
        ({wishes: reads_them, f"{layer}/outbound/more.rs": reads_them, music_exceptions: prefs},
         "public.user_preferences 2 times, and its exception allows 1. Every string counts. Use a function"),
        ({wishes: reads_them, other + "/feed.rs": reads_them, music_exceptions: prefs}, "kamille-social -> public.user_pref"),
        ({inbound: asks, wishes: reads_them, music_exceptions: allow + prefs.replace("music is", "plays are")},
         "until music is sorted and until plays are sorted. Sort what has moved"),
        # What the first move left needs neither field, and nothing else of that crate is spared.
        ({weather: asks, prefs_of_health: reads_them, health_exceptions: first}, None),
        ({weather: asks, health_exceptions: first.replace("weather is", "calendar is")}, "needs uses = 2"),
        ({weather: asks, health: "fn a() { pool.begin(); }", health_exceptions: first + calendar},
         "until the calendar is sorted and until the weather is sorted. Sort what has moved"),
        # Only for what these files named then, and only in health.
        ({health: asks, health_exceptions: first.replace(weather, health)}, "needs uses = 2"),
        ({health: asks, health_exceptions: first.replace(weather, health)}, "needs an until"),
        ({weather: "use reqwest::Client;", health_exceptions: first.replace("sqlx", "reqwest")}, "needs uses = 1"),
        ({inbound: asks, music_exceptions: first.replace(weather, inbound)}, "needs an until"),
        ({inbound: asks, wishes: reads_them, music_exceptions: first.replace(weather, inbound)},
         "kamille-music -> public.user_preferences"),
        ({health: asks, prefs_of_health: reads_them, health_exceptions: first.replace(weather, health)},
         "kamille-health -> public.user_preferences"),
        ({prefs_of_health: reads_them}, "kamille-health -> public.user_preferences"),
    ]
    more += [({wishes: text}, "public.user_preferences: no feature names it") for text in (
        'const SQL: &str = "SELECT a FROM plays, user_preferences";',
        'const SQL: &str = "SELECT a FROM ONLY user_preferences";',
        'const SQL: &str = "SELECT a FROM /* theirs */ user_preferences";',
        'const SQL: &str = "SELECT a FROM \\\n    user_preferences";',
        'const SQL: &str = r#"SELECT a FROM "public"."user_preferences""#;',
        'fn a() { format!("SELECT a FROM {}", "user_preferences"); }',
        'const SQL: &str = concat!("SELECT a FROM ", "user_preferences");',
        'fn a() { Alias::new("user_preferences"); }',
        'const SQL: &str = "SELECT a FROM\\nuser_preferences";',
        'const SQL: &str = "SELECT a FROM\\tuser_preferences";',
        'const SQL: &str = "SELECT a FROM USER_PREFERENCES";',
    )]
    more += [
        ({"api/crates/music/sql/wishes.sql": "SELECT a\nFROM user_preferences"}, "no feature names it"),
        ({wishes: '// user_preferences\nconst SQL: &str = "FROM user_preferences_history";'}, None),
    ]
    cases = [({file: good.get(file, "") + extra}, expected) for file, extra, expected in cases] + more
    for changed, expected in cases:
        with tempfile.TemporaryDirectory() as folder:
            for name, text in {**good, **changed}.items():
                path = Path(folder, name)
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(text)
            errors = check(Path(folder))
        if (expected is None and errors) or (expected and not any(expected in e for e in errors)):
            sys.exit(f"Self-test failed for {changed}: {errors}")
    print(f"{len(cases)} layer rule cases pass")


if __name__ == "__main__":
    if sys.argv[1:] == ["--self-test"]:
        self_test()
    elif sys.argv[1:]:
        sys.exit("Usage: scripts/crate-layers.py [--self-test]")
    elif problems := check(ROOT):
        sys.exit("\n".join(problems))
    else:
        print(". ".join(["Crate layers are in order", *left(ROOT)]))
