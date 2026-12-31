#!/usr/bin/env python3
"""Check docs/configuration.md against the code. Run --self-test for the rules.

Every environment variable that the API, its commands, the web build and the web
container read must have a row, and every row a reader. Tests, rehearsals and
developer tools do not count.

Rust. A literal in env::var("NAME") is a setting. Some code passes a name on, as
in env::var(key), so every capital literal of such a file is a setting too,
unless NOT_SETTINGS lists it. A public function that passes its argument on, such
as read(name) in settings.rs, counts like env::var wherever settings::read is named. Names made with format! need an entry in PATTERNS.
The check stops when it meets another way to read the environment.
Web. A setting is NAME in process.env.NAME, import.meta.env.NAME or env.NAME.
Other. compose.yaml, web/Caddyfile and web/start.sh.

The column "Where" must match compose.yaml, and so must required values and
the defaults that it gives. .env.integrations.example must offer the settings of OFFERED sections.
"""

from pathlib import Path
import re
import sys


ROOT = Path(__file__).resolve().parents[1]
REFERENCE = "docs/configuration.md"
EXAMPLE = ".env.integrations.example"
OFFERED = {"Email", "Mobile push", "Connected services", "Films, books and food", "Catalogue worker"}
NAME = re.compile(r"[A-Z][A-Z0-9]*(?:_[A-Z0-9]+)*")

# Capital literals in files that pass a name on. They never name a variable.
NOT_SETTINGS = {
    # HTTP methods, SQL states, Redis commands and time zones
    "DELETE", "GET", "HEAD", "PUT", "K0004", "EX", "SET", "MINID", "XTRIM", "UTC",
    # Answers of the API and of Google
    "ACCESS_TOKEN_SCOPE_INSUFFICIENT", "EMAIL_NOT_VERIFIED", "RATE_LIMIT_EXCEEDED",
    "RESOURCE_EXHAUSTED", "SERVICE_DISABLED",
}
# format! text: the parts it is filled with. Each part must be in the same file.
PATTERNS = {
    "MEDIA_CATALOG_{key}_DAILY": ["TMDB", "HARDCOVER", "COVERS"],
    "{prefix}_KEY": ["APNS", "APNS_SANDBOX"],
    "{prefix}_KEY_ID": ["APNS", "APNS_SANDBOX"],
    "{prefix}_CLIENT_{suffix}": ["GOOGLE_CALENDAR+ID", "GOOGLE_CALENDAR+SECRET", "GOOGLE+ID", "GOOGLE+SECRET"],
    # The names in small letters are the providers in the arm with to_uppercase().
    "{key}_CLIENT_ID": ["GITHUB_APP", "GOOGLE_CALENDAR", "GOOGLE", *"todoist spotify strava whoop hardcover".split()],
    "{key}_CLIENT_SECRET": ["GITHUB_APP", "GOOGLE_CALENDAR", "GOOGLE", *"todoist spotify strava whoop hardcover".split()],
}
# The same names under the variable that settings.rs in kamille-platform uses.
PATTERNS |= {f"{{prefix}}_CLIENT_{part}": PATTERNS[f"{{key}}_CLIENT_{part}"] for part in ("ID", "SECRET")}
# Settings of tools for developers. They have no row, because no installation needs them.
DEVELOPMENT = {"KAMILLE_DEV_API"}
# Names in the web sources that have no effect. The build passes on only the
# variables it lists, and a browser has no environment.
NO_EFFECT = {
    "APP_VERSION", "GIT_SHA_SHORT", "LOG_LEVEL", "LOG_REDACT", "MEMORY_LIMIT_MB", "NODE_ENV",
    "OTEL_SERVICE_VERSION", "RAILWAY_GIT_COMMIT_SHA", "S3_BUCKET", "S3_ENDPOINT",
    "S3_PUBLIC_BASE_URL", "SERVICE_NAME", "TZ",
    # Filled in by the build itself
    "KAMILLE_SOURCE_URL", "PROD", "DEV",
}
PLUMBING = {"PATH"}

TOKEN = re.compile(
    r"""//[^\n]*|/\*.*?\*/|\bb?r(?P<hash>\#*)"(?P<raw>.*?)"(?P=hash)|"(?P<text>(?:\\.|[^"\\])*)"|'(?:\\.[^']*|[^'\\])'""",
    re.S,
)
TEST = re.compile(r"#\s*\[\s*(?:cfg\s*\([^\]]*\)|(?:\w+::)*test\b[^\]]*)\s*\]")


class Problem(Exception):
    pass


def blank(text):
    return re.sub(r"[^\n]", " ", text)


def item_end(code, at):
    """Where the item after an attribute ends. Too short only means more to check."""
    depth = 0
    while at < len(code):
        char = code[at]
        if depth == 0 and code.startswith("#[", at):
            at = code.index("]", at)
        elif char in "([{":
            depth += 1
        elif char in ")]}":
            depth -= 1
            if depth < 0:
                return at
            if depth == 0 and char == "}":
                return at + 1
        elif char in ";," and depth == 0:
            return at + 1
        at += 1
    return at


def product(text):
    """Return code without comments, texts and tests, its texts, and its test modules."""
    texts, modules = {}, []

    def mask(match):
        value = match["raw"] if match["raw"] is not None else match["text"]
        if value is None:
            return blank(match[0])
        texts[match.start()] = value
        return '"' + blank(match[0][1:-1]) + '"'

    code = TOKEN.sub(mask, text)
    for match in TEST.finditer(code):
        if not code[match.start():match.end()].strip():
            continue  # It is inside an item that is already blank.
        rule = text[match.start():match.end()]
        if "cfg" in rule and (not re.search(r"\btest\b|rehearsal", rule) or "not" in rule):
            continue
        end = item_end(code, match.end())
        module = re.match(r"\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+(\w+)\s*;", code[match.end():end])
        if module:
            modules.append(module[1])
        code = code[:match.start()] + blank(code[match.start():end]) + code[end:]
        texts = {at: value for at, value in texts.items() if not match.start() <= at < end}
    return code, texts, modules


def rust(sources):
    """Map each setting in {path: text} to the files that read it."""
    parsed, skipped = {}, set()
    for path, text in sources.items():
        code, texts, modules = product(text)
        parsed[path] = code, texts
        base = path.parent if path.name in ("mod.rs", "lib.rs", "main.rs") else path.with_suffix("")
        skipped |= {base / part for name in modules for part in (f"{name}.rs", name)}
    parsed = {
        path: value for path, value in parsed.items()
        if not any(skip == path or skip in path.parents for skip in skipped)
    }
    found, passing, helpers, public = {}, set(), set(), set()
    for path, (code, texts) in parsed.items():
        if re.search(r"\benv::(?:vars|vars_os|\{[^}]*\bvar|var(?:_os)?\s*[;,}])|\boption_env!|\bdotenv", code):
            raise Problem(f"{path}: reads the environment in a way this check does not know")
        for call in re.finditer(r"\benv::var(?:_os)?\b(?:\s*\(\s*)?", code):
            if call.end() in texts:
                found.setdefault(texts[call.end()], set()).add(path)
                continue
            passing.add(path)
            argument = re.match(r"\w+", code[call.end():])
            functions = list(re.finditer(r"(\bpub\b[^\n]*?)?\bfn\s+(\w+)[^(]*\(([^)]*)\)", code[:call.start()]))
            if argument and functions and re.search(rf"\b{argument[0]}\s*:", functions[-1][3]):
                name = functions[-1][2]
                if not functions[-1][1]:
                    helpers.add(name)
                elif path.name in ("lib.rs", "main.rs"):
                    raise Problem(f"{path}: {name} passes a name on and is public. Move it to a module of its own, such as settings.rs")
                else:
                    public.add((path.parent.name if path.name == "mod.rs" else path.stem, name))
    for path, (code, texts) in parsed.items():
        for call in re.finditer(rf"\b(?:{'|'.join(helpers) or '(?!)'})\s*\(\s*", code):
            if "_" in texts.get(call.end(), "") and NAME.fullmatch(texts[call.end()]):
                found.setdefault(texts[call.end()], set()).add(path)
        for module, name in public:
            for call in re.finditer(rf"\b{module}\s*::\s*{name}\b(?:\s*\(\s*)?", code):
                if call.end() in texts:
                    found.setdefault(texts[call.end()], set()).add(path)
                else:
                    passing.add(path)  # With a variable, or handed to other code as a function
            if re.search(rf"\b{module}\s*::\s*\{{[^}}]*\b{name}\b|\b{module}\s+as\b|\buse\b[^;]*\b{module}\s*::\s*{name}\b", code):
                raise Problem(f"{path}: import only the module {module}, and call {module}::{name}")
    parts = {part.upper() for fills in PATTERNS.values() for fill in fills for part in fill.split("+")}
    for path in passing:
        code, texts = parsed[path]
        for value in texts.values():
            if value in PATTERNS:
                for fill in PATTERNS[value]:
                    for part in fill.split("+"):
                        if part not in texts.values():
                            raise Problem(f"{path}: {part} no longer fills {value}")
                    made = re.sub(r"\{\w+\}", "{}", value).format(*fill.upper().split("+"))
                    found.setdefault(made, set()).add(path)
            elif re.search(r"[A-Z]_\{|\}_[A-Z]|[A-Z]_$|^_[A-Z]", value):
                raise Problem(f"{path}: add {value!r} to PATTERNS")
            elif len(value) > 1 and NAME.fullmatch(value) and value not in NOT_SETTINGS | parts:
                found.setdefault(value, set()).add(path)
        for call in re.finditer(r"\bto_(?:ascii_)?uppercase\b", code):
            arm = max(code.rfind(",\n", 0, call.start()), code.rfind("{\n", 0, call.start()))
            slugs = {value for at, value in texts.items() if arm < at < call.start()}
            if slugs != {fill for fill in PATTERNS["{key}_CLIENT_ID"] if fill.islower()}:
                raise Problem(f"{path}: update the providers in PATTERNS")
    return found


def web(sources):
    """Map each name that TypeScript code takes from the environment to the files that do."""
    found = {}
    for path, text in sources.items():
        code = re.sub(r"(?ms:^[ \t]*/\*.*?\*/)|(?m:^\s*//.*$)", "", text)
        for name in re.findall(r"\benv\s*\??\.\s*([A-Z][A-Z0-9_]*)\b", code):
            found.setdefault(name, set()).add(path)
        # The whole environment may only go to a function that reads env.NAME.
        rest = re.sub(r"siteOrigins\(process\.env\)|= process\.env\n\)|\.env\s*\??\.\s*\w+", "", code)
        if re.search(r"\b(?:process|Bun|import\.meta)\.env\b|\bloadEnv\b", rest):
            raise Problem(f"{path}: reads the environment in a way this check does not know")
    return found


def compose(text):
    """Return {name: default, or None if required} and the names with a fixed value."""
    text = re.sub(r"(?m)^\s*#.*$", "", text).replace("$$", "")
    inserted = {}
    for name, sign, default in re.findall(r"\$\{([A-Z0-9_]+)(:?[-?])?([^}]*)\}", text):
        value = None if sign.endswith("?") else default
        if inserted.setdefault(name, value) != value:
            raise Problem(f"compose.yaml: {name} has two defaults")
    fixed = set(re.findall(r"(?m)^\s+([A-Z][A-Z0-9_]*):", text)) - set(inserted)
    return inserted, fixed


def reference(text):
    """Return {name: (section, where, required, default)} from the tables."""
    rows, section = {}, ""
    for line in text.splitlines():
        if line.startswith("## "):
            section = line[3:].strip()
        cells = [cell.strip() for cell in line.strip().strip("|").split(" | ")]
        if not line.startswith("| `") or len(cells) != 5:
            continue
        for name in re.findall(r"`([^`]+)`", cells[0]):
            if name in rows:
                raise Problem(f"{REFERENCE}: {name} is listed twice")
            rows[name] = section, cells[1].strip("`"), cells[2], cells[3]
    return rows


def compose_default(value):
    return f"Compose: `{value}`" if value else "Compose: empty"


def missing(name, where, inserted, readers, container):
    """Say which row to add for a new setting, and where."""
    if container:
        readers = [*readers, "web/Caddyfile or web/start.sh"]
    if name in inserted:
        readers = [*readers, "compose.yaml"]
    section = {
        "Build": 'in section "Website build"', "Fixed": 'in section "Without Compose"',
        "Command": 'in the second table of section "Without Compose"',
    }.get(where, "in the section for its topic")
    default = inserted.get(name)
    if default is not None:
        default = compose_default(default) + (". Without: ..." if len(readers) > 1 else "")
    cells = [f"`{name}`", where if where[0] != "." else f"`{where}`", "Yes" if name in inserted and default is None else "No",
             default or "None", "What it does, and what a wrong value does"]
    return (
        f"{REFERENCE}: {name} is not listed. {', '.join(readers)} reads it.\n"
        f"  Add this row {section} and correct the last three columns:\n"
        f"  | {' | '.join(cells)} |"
        + "\n  If only developers of Kamille set it, add it to DEVELOPMENT in scripts/settings.py instead."
        + ("\n  In the sections for " + ", ".join(sorted(OFFERED)) + f", also add a line to {EXAMPLE}." if where == ".env.integrations" else "")
    )


def compare(api, site, container, composed, text, example):
    inserted, fixed = composed
    rows, problems = reference(text), []
    commands = {name for name, paths in api.items() if all("bin" in path.parts for path in paths)}
    read = set(api) | set(site) | container | set(inserted)

    def place(name):
        return (
            ".env" if name in inserted
            else "Fixed" if name in fixed
            else "Build" if name in site
            else "Command" if name in commands
            else ".env.integrations"
        )

    for name in sorted(read - set(rows)):
        problems.append(missing(name, place(name), inserted, sorted(map(str, api.get(name, set()) | site.get(name, set()))), name in container))
    for name in sorted(set(rows) - read):
        problems.append(f"{REFERENCE}: nothing reads {name} any more. Remove it from section \"{rows[name][0]}\"")
    for name in sorted(read & set(rows)):
        section, where, required, default = rows[name]
        right = place(name)
        if where != right:
            problems.append(f"{REFERENCE}: {name} belongs in {right}, not in {where}")
        if name in inserted and (inserted[name] is None) != required.startswith("Yes"):
            problems.append(f"{REFERENCE}: {name} is {'required' if inserted[name] is None else 'optional'} in compose.yaml")
        if inserted.get(name) is not None:
            start = compose_default(inserted[name])
            if not re.match(re.escape(start) + r"(?:\.|$)", default):
                problems.append(f'{REFERENCE}: compose.yaml gives {name} its default. Start the column "Default" with "{start}"')
            elif (name in api or name in container) != (". Without: " in default):
                problems.append(
                    f'{REFERENCE}: {name} needs "Without: ..." in the column "Default", what happens if it is unset without Compose'
                    if ". Without: " not in default else f"{REFERENCE}: only compose.yaml reads {name}, so remove \"Without: ...\""
                )
    lines = [line for line in example.splitlines() if line and not line.startswith("# ")]
    offered = {line[1:].partition("=")[0] for line in lines if re.fullmatch(r"#[A-Z0-9_]+=.*", line)}
    if len(offered) != len(lines):
        problems.append(f"{EXAMPLE}: every setting must be a line #NAME=value, once")
    expected = {name for name, row in rows.items() if row[0] in OFFERED and row[1] == ".env.integrations"}
    problems += [
        f'{EXAMPLE}: add the line "#{name}=" with an example, because {REFERENCE} lists it in section "{rows[name][0]}"'
        for name in sorted(expected - offered)
    ]
    problems += [f"{EXAMPLE}: remove the line for {name}, or list it in one of the sections it is for" for name in sorted(offered - expected)]
    return problems


def read(paths):
    return {path.relative_to(ROOT): path.read_text(encoding="utf-8") for path in sorted(paths)}


def check():
    api = rust(read([*ROOT.glob("api/server/src/**/*.rs"), *ROOT.glob("api/crates/*/src/**/*.rs")]))
    scripts = [ROOT / "web/vite.config.ts", *ROOT.glob("web/scripts/spa/**/*.ts")]
    sources = [*scripts, *ROOT.glob("web/src/**/*.ts"), *ROOT.glob("web/src/**/*.tsx")]
    site = web(read(path for path in sources if ".test." not in path.name and ROOT / "web/src/test" not in path.parents))
    if stale := NO_EFFECT - set(site) - {"DEV"}:
        raise Problem(f"NO_EFFECT has names that the web sources no longer mention: {sorted(stale)}")
    container = set(re.findall(r"\{\$([A-Z0-9_]+)", (ROOT / "web/Caddyfile").read_text()))
    container |= set(re.findall(r"\$\{?([A-Z][A-Z0-9_]+)", (ROOT / "web/start.sh").read_text()))
    composed = compose((ROOT / "compose.yaml").read_text())
    text, example = ((ROOT / name).read_text(encoding="utf-8") for name in (REFERENCE, EXAMPLE))
    site = {name: paths for name, paths in site.items() if name not in NO_EFFECT | PLUMBING | DEVELOPMENT}
    return compare(api, site, container, composed, text, example), len(reference(text))


def self_test():
    global PATTERNS
    kept, PATTERNS = PATTERNS, {"A_{key}_B": ["ONE"], "{key}_CLIENT_ID": ["acme"]}

    def names(**files):
        base = {"base.rs": '''fn f(){env::var(format!("A_{key}_B"));["ONE"];}
            fn g(){match p {\n"acme" => pair(&provider.to_uppercase()),\n_ => read(&format!("{key}_CLIENT_ID"))}}'''}
        files = base | {f"{name}.rs": text for name, text in files.items()}
        return set(rust({Path("src") / name: text for name, text in files.items()})) - {"A_ONE_B", "ACME_CLIENT_ID"}

    def refused(action):
        try:
            action()
        except Problem:
            return True
        return False

    try:
        assert names(a='fn f(){env::var("PORT"); std::env::var_os(\n "X_Y")}') == {"PORT", "X_Y"}
        assert names(a='// env::var("OLD")\n/* env::var("OLD") */ fn f(){log("env::var(\\"OLD\\")")}') == set()
        # A name in a list, behind a closure, or given to a private function of a parent module
        assert names(a='fn f(){["P_Q","R_S"].iter().all(|k| env::var(k).is_ok())}') == {"P_Q", "R_S"}
        assert names(a='fn get(key: &str){env::var(key)}', b='fn f(){super::get("T_U"); other("V_W")}') == {"T_U"}
        # A public helper counts where it is called through its module
        shared = {"settings": 'pub fn read(name: &str) -> Option<String> {env::var(name).ok()}\npub fn own(){read("S_T")}'}
        assert names(a='fn f(){settings::read("T_U"); kamille_platform::settings::read(\n"PORT")}', **shared) == {"S_T", "T_U", "PORT"}
        assert names(a='fn f(){other::read("T_U"); settings::other("V_W")}', **shared) == {"S_T"}
        for passed in ["|k| settings::read(k)", "settings::read"]:
            assert names(a='fn f(){["P_Q"].map(%s)}' % passed, **shared) == {"S_T", "P_Q"}
        assert names(a='fn f(){read("T_U")}', **{"settings/mod": shared["settings"], "b": 'fn f(){settings::read("V_W")}'}) == {"S_T", "V_W"}
        for hidden in ['use settings::read; fn f(){}', 'use settings::{self, read};', 'use settings as s;']:
            assert refused(lambda: names(a=hidden, **shared)), hidden
        assert refused(lambda: names(lib="pub fn get(key: &str){env::var(key)}"))
        # Tests do not count, but code for anything except tests does
        assert names(a='#[cfg(test)]\nmod tests { fn f(){env::var("T")} }\nfn g(){env::var("U")}') == {"U"}
        # Code after a test module counts, also if tests in the module have attributes of their own
        inner = '#[cfg(test)]\nmod tests {\n#[test]\nfn a(){env::var("T")}\n#[tokio::test]\nasync fn b(){env::var("T")}\n}\n'
        assert names(a=inner + 'fn g(){env::var("U")}\nfn h(){env::var("W")}') == {"U", "W"}
        assert names(a='#[test]\n#[cfg(test)]\nfn a(){env::var("T")}\nfn g(){env::var("U")}') == {"U"}
        assert names(a='#[cfg(all(test, feature = "queue-rehearsal"))]\nmod b;', **{"a/b": 'fn f(){env::var("T")}'}) == set()
        assert names(a='#[cfg(not(test))]\nfn f(){env::var("U")}') == {"U"}
        assert refused(lambda: names(a='fn f(){env::vars()}'))
        assert refused(lambda: names(a='use std::{env::var, fs}; fn f(){var("U")}'))
        assert refused(lambda: names(a='fn f(){env::var(format!("NEW_{key}"))}'))
        assert refused(lambda: names(a='fn f(){match p {\n"acme" | "other" => pair(&p.to_uppercase()), _ => env::var(k)}}'))

        assert set(web({"a.ts": "process.env.A_B ?? import.meta.env.C; env?.D\n// env.E"})) == {"A_B", "C", "D"}
        assert refused(lambda: web({"a.ts": "const { A } = process.env;"}))
        assert refused(lambda: web({"a.ts": "process.env[name]"}))

        composed = compose("x:\n  A: ${A:?}\n  B: ${C:-7}\n  D: x\n  # ${E}\n  - $${F}\n")
        assert composed == ({"A": None, "C": "7"}, {"B", "D"}), composed
        head = "## Email\n| Variable | Where | Required | Default | Notes |\n| --- | --- | --- | --- | --- |\n"
        good = [
            "| `A` | `.env` | Yes | None | x |", "| `C` | `.env` | No | Compose: `7` | x |", "| `D` | Fixed | No | x | x |",
            "| `G`, `H` | `.env.integrations` | No | None | x |", "| `I` | Build | No | None | x |", "| `J` | Command | No | None | x |",
        ]
        api = {name: {Path("src/a.rs")} for name in "AGHD"} | {"J": {Path("src/bin/a.rs")}}

        def run(rows, example="# Text\n#G=\n#H=1\n"):
            return compare(api, {"I": {Path("web/a.ts")}}, set(), composed, head + "\n".join(rows), example)

        assert run(good) == [], run(good)
        assert len(run(good[1:])) == 1 and len(run([*good, "| `K` | Build | No | None | x |"])) == 1
        # A missing row is printed as it has to be added, apart from what only a person can say.
        for name, words in {
            "I": ["web/a.ts reads it", 'section "Website build"', "| `I` | Build | No | None |"],
            "J": ["src/bin/a.rs", "second table", "| `J` | Command | No | None |"],
            "C": ["compose.yaml reads it", "| `C` | `.env` | No | Compose: `7` |"],
            "A": ["src/a.rs, compose.yaml", "| `A` | `.env` | Yes | None |"],
            "D": ['section "Without Compose"', "| `D` | Fixed | No | None |"],
        }.items():
            message, = run([row for row in good if not row.startswith(f"| `{name}`")])
            assert all(word in message for word in words), message
        # Compose's default is not the program's
        shared = {**api, "C": {Path("src/a.rs")}}
        for default, names_read, count in [
            ("`7`", api, 1), ("Compose: `7`", shared, 1), ("Compose: `7`. Without: None", shared, 0),
            ("Compose: `7`. Without: None", api, 1), ("Compose: `77`", api, 1),
        ]:
            rows = [*good[:1], f"| `C` | `.env` | No | {default} | x |", *good[2:]]
            found = compare(names_read, {"I": {Path("web/a.ts")}}, set(), composed, head + "\n".join(rows), "#G=\n#H=1\n")
            assert len(found) == count, (default, found)
        for at, change in [(0, ("Yes", "No")), (1, ("`7`", "`8`")), (2, ("Fixed", "`.env`")), (5, ("Command", "Build"))]:
            assert len(run([*good[:at], good[at].replace(*change), *good[at + 1:]])) == 1, change
        assert run(good, "#G=\n") and run(good, "#G=\n#H=\n#C=\n") and run(good, "#G=\nH=1\n")
    finally:
        PATTERNS = kept


if __name__ == "__main__":
    if sys.argv[1:] == ["--self-test"]:
        self_test()
    elif sys.argv[1:]:
        sys.exit("Usage: scripts/settings.py [--self-test]")
    else:
        try:
            problems, count = check()
        except Problem as problem:
            sys.exit(str(problem))
        if problems:
            sys.exit("\n".join(problems))
        print(f"{REFERENCE} lists all {count} settings")
