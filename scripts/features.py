#!/usr/bin/env python3
"""Show what is left of each feature in api/server, before it moves to its crate.

Without an argument: the table in docs/architecture.md under "What is left to move". With the
name of a feature: its files, what they take from other files of the server and who takes
something from them. That is the list to start a move with.

A module belongs to the feature in the comment above its `mod` line, such as "// books" in
main.rs, and its own modules follow it unless they have such a comment too. A comment there
that names no feature is an error, and so is a module that belongs to nobody.

It knows modules by paths that begin with crate or super, also through "use ... as ...". It
misses what a file takes from a module below itself, such as the routes that the server mounts,
what a macro builds and what "use super::*" brings in, and it does not look into SQL functions. It reads
only api/server: when a feature moves to its crate, its lines go, and so do the names that it
shared. The remaining features then look more separate than they are.

--check fails if the table in the guide is out of date: a feature or a shared name differs,
or its lines of code by more than a tenth and 100. Without that room every change in the
server would have to touch the table. The lines of tests may differ by any number, because
many people add tests at the same time.

Usage: scripts/features.py [--self-test | --check | FEATURE]
"""

import importlib.util
import json
import re
import sys
import tempfile
from collections import defaultdict
from pathlib import Path

FEATURES = [
    "connections", "books", "watching", "imports", "social",
    "health", "fitness", "nutrition", "productivity", "identity",
]  # fmt: skip
SERVER = "server"
ROOT = Path(__file__).resolve().parents[1]
THE_SERVER = "The server itself"
COMMENT = re.compile(r"\s*//(?![/!])\s*(.*?)\s*$")
GUIDE = "docs/architecture.md"
MODULE = re.compile(r"\s*(?:pub(?:\([^)]*\))?\s+)?mod (\w+);")
TEST_MODULE = re.compile(r"#\[cfg\((?:all\()?test\b[^\]]*\]\s*(?:pub(?:\([^)]*\))?\s+)?mod (\w+)\s*([;{])")
PATH = re.compile(r"\b(?:crate|super|kamille_api)\s*::\s*")
VISIBLE_IN = re.compile(r"\bpub\s*\(\s*in\b[^)]*\)")
ELSEWHERE = re.compile(r'#\[path\s*=\s*"([^"]+)"\]\s*(?:#\[[^\]]*\]\s*)*(?:pub(?:\([^)]*\))?\s+)?mod (\w+);')
USE = re.compile(r"\buse\s+(?=[\w{])")
HEAD = re.compile(r"(?:\w+\s*::\s*)+")
STEP = re.compile(r"\s*(\w+|\*)\s*(?:as\s+(\w+)\s*)?(::)?\s*")


def layers():
    """The rules for names in SQL are those of crate-layers.py."""
    sys.dont_write_bytecode = True
    spec = importlib.util.spec_from_file_location("layers", ROOT / "scripts/crate-layers.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def absolute(name, here):
    """A path from the root of the server. `name` begins with a root or with a module of `here`."""
    if name[0] in ("crate", "kamille_api"):
        return name[1:]
    if name[0] == "self":
        return (*here, *name[1:])
    ups = next((i for i, part in enumerate(name) if part != "super"), len(name))
    return (*here[: max(len(here) - ups, 0)], *name[ups:])


def inside(name, here, modules):
    return name[0] in ("crate", "kamille_api", "self", "super") or (*here, name[0]) in modules


def module_of(path, source):
    parts = path.relative_to(source).with_suffix("").parts
    return () if parts in (("main",), ("lib",)) else tuple(p for p in parts if p != "mod")


def paths(code, start, before=()):
    """Yield every path that begins at `start`, with its groups opened, and its new name."""
    if code[start : start + 1] != "{":
        if step := STEP.match(code, start):
            name = (*before, step[1])
            if step[3]:
                yield from paths(code, step.end(), name)
            else:
                # a::{self} is a itself.
                name = name[:-1] if step[1] == "self" and before else name
                yield name, step[2] or name[-1]
        return
    depth, item = 0, start + 1
    for at in range(start, len(code)):
        depth += (code[at] == "{") - (code[at] == "}")
        if depth == 0 or (depth == 1 and code[at] == ","):
            while item < at and code[item].isspace():
                item += 1
            if item < at:
                yield from paths(code, item, before)
            item = at + 1
        if depth == 0:
            return


def uses(code):
    """Yield every path to a module of the server, also those inside a group."""
    done = 0
    for match in PATH.finditer(code):
        if match.start() < done or code[: match.start()].rstrip().endswith("::"):
            continue
        yield from (name for name, _ in paths(code, match.start()))
        done, depth = HEAD.match(code, match.start()).end(), 0
        while code[done : done + 1] == "{" or depth:
            depth += (code[done] == "{") - (code[done] == "}")
            done += 1


def owners(path, here, code):
    """Yield each module that a file declares, its feature if a comment there says so, and
    whether the file has such comments at all."""
    feature = comment = None
    lines = code.split("\n")
    grouped = any(known(m[1]) for m in map(COMMENT.match, lines) if m)
    for number, line in enumerate(lines, 1):
        if match := COMMENT.match(line):
            comment = match[1]
            feature = known(comment) or feature
        elif module := MODULE.match(line):
            if comment and not known(comment) and (grouped or re.fullmatch(r"\w+", comment)):
                raise Problem(f"{path}:{number}: \"// {comment}\" above a module names no feature")
            yield (*here, module[1]), feature, grouped
        elif line.strip() and not line.strip().startswith("#["):
            comment = None


def known(comment):
    if comment.startswith(THE_SERVER):
        return SERVER
    return comment if comment in FEATURES else None


class Problem(Exception):
    pass


def read(root):
    """Return the size, the names in SQL and the uses of each feature, and its files."""
    rules = layers()
    source = root / "api/server/src"
    views = {*json.loads((root / "api/reader.json").read_text())}
    texts = {module_of(p, source): p for p in sorted(source.glob("**/*.rs")) if p.name != "lib.rs"}
    everything = [*source.glob("**/*.rs")]
    owner, tests, renamed, alone = {(): SERVER, ("bin",): SERVER}, set(), {}, []
    follows = {}
    for path in everything:
        here, code = module_of(path, source), path.read_text()
        for module, feature, grouped in owners(path.relative_to(root), here, code):
            if feature:
                owner[module] = feature
            elif grouped or not here:
                alone.append(module)
        # A file in another place has the name of that place, and goes with who declares it.
        for file, name in ELSEWHERE.findall(code):
            there = module_of((path.parent / file).resolve(), source.resolve())
            renamed[*here, name], follows[there] = there, (*here, name)
        for use in USE.finditer(code):
            for name, new in paths(code, use.end()):
                renamed[*here, new] = absolute(name, here) if inside(name, here, texts) else None
        tests |= {(*here, m[1]) for m in TEST_MODULE.finditer(code) if m[2] == ";"}

    def nearest(module, found):
        return next((module[:n] for n in range(len(module), 0, -1) if module[:n] in found), None)

    def feature_of(module):
        module = follows.get(module, module)
        if module and not (near := nearest(module, owner)):
            raise Problem(f"The module {'::'.join(module)} belongs to nobody")
        return owner[near] if module else SERVER

    # Inside a feature a module may follow it. What lies in the server itself has to say so.
    for module in alone:
        if feature_of(module[:-1]) == SERVER:
            raise Problem(f"The module {'::'.join(module)} stands above every group")

    def followed(name):
        """Where a path leads. Nothing if that is outside the server."""
        for _ in range(8):
            module = nearest(name, texts)
            # main.rs and lib.rs have no name of their own.
            at = len(module or ()) + 1
            if name[:at] in renamed and name[:at] not in texts and renamed[name[:at]] != name[:at]:
                if not renamed[name[:at]]:
                    return None
                name = (*renamed[name[:at]], *name[at:])
            else:
                return name
        return name

    features = {
        f: {"files": [], "lines": 0, "tests": 0, "names": defaultdict(set), "uses": defaultdict(set)}
        for f in [*FEATURES, SERVER]
    }
    for path in everything:
        here, code = module_of(path, source), path.read_text()
        mine = feature_of(here)
        entry, lines = features[mine], code.count("\n")
        inline = next((m.start() for m in TEST_MODULE.finditer(code) if m[2] == "{"), len(code))
        code = "" if nearest(here, tests) else code[:inline]
        entry["lines"] += code.count("\n")
        entry["tests"] += lines - code.count("\n")
        entry["files"].append((path.relative_to(source).as_posix(), code.count("\n")))
        for text in (match[0] for match in rules.COMMENT_OR_TEXT.finditer(code)):
            if text.startswith("/"):
                continue
            found = {*rules.IN_SCHEMA.findall(text)} | ({*rules.AFTER_KEYWORD.findall(text)} & views)
            for name in found:
                entry["names"][name].add(path.relative_to(source).as_posix())
        code = VISIBLE_IN.sub("pub", rules.COMMENT_OR_TEXT.sub(" ", code))
        for name in uses(code):
            full = followed(absolute(name, here))
            module = full and nearest(full, texts)
            if module and (other := feature_of(module)) != mine:
                entry["uses"][other].add("::".join(full[: len(module) + 1]))
    return features


def shared_names(features, feature):
    """Return the other features that name something this one names too."""
    mine, others = features[feature]["names"], defaultdict(set)
    for other in FEATURES:
        if other != feature and (both := mine.keys() & features[other]["names"].keys()):
            others[other] = both
    return others


def table(features):
    yield "| Feature | Lines | Lines of tests | Names in SQL that another feature has too |"
    yield "| --- | --- | --- | --- |"
    for feature in FEATURES:
        others = shared_names(features, feature)
        names = len(set().union(*others.values()))
        who = f"{names}: {', '.join(others)}" if names else "none"
        entry = features[feature]
        yield f"| {feature.capitalize()} | {entry['lines']:,} | {entry['tests']:,} | {who} |"


def check(root, rows):
    """Return the rows of the table that are out of date in the guide."""
    guide = (root / GUIDE).read_text().split("\n")
    return [row for row in rows if not any(close(row, line) for line in guide)]


def close(row, line):
    """Whether a line says the same as a row, but for the tests and a few lines of code."""
    (ours, our_lines), (theirs, their_lines) = split(row), split(line)
    return ours == theirs and abs(our_lines - their_lines) <= 100 + max(our_lines, their_lines) // 10


def split(row):
    """Return what has to be the same, and the lines of code. The lines of tests are left out."""
    cells = [cell.strip() for cell in row.split("|")]
    if len(cells) != 6 or not re.fullmatch(r"[\d,]+", cells[2]):
        return row, 0
    return (cells[1], cells[4]), int(cells[2].replace(",", ""))


def details(features, feature):
    entry = features[feature]
    yield f"{feature}: {entry['lines']:,} lines, and {entry['tests']:,} of tests"
    yield "\nFiles, with their lines without tests"
    yield from (f"  {lines:6,}  {file}" for file, lines in sorted(entry["files"]))
    yield "\nTakes from other files of the server"
    for other, names in sorted(entry["uses"].items()):
        yield from (f"  {other}: {name}" for name in sorted(names))
    yield "\nGives to other files of the server"
    for other, there in features.items():
        yield from (f"  {other}: {name}" for name in sorted(there["uses"].get(feature, ())))
    yield "\nNames in SQL that another feature has too"
    for other, names in shared_names(features, feature).items():
        for name in sorted(names):
            yield f"  {name}: here in {', '.join(sorted(entry['names'][name]))}"
            yield f"    {other}: {', '.join(sorted(features[other]['names'][name]))}"


def self_test():
    files = {
        "main.rs": "// The server itself, or several features\nmod day;\nmod public;\n\n"
        "// books\nmod reading;\n\n// health\nmod sleep;\n",
        "day.rs": "use crate::{reading::{self, shelf}, sleep};\nfn a() { kamille_api::sleep::nights() }\n"
        "pub(in crate::reading) fn b() { crate::public::Line::new(crate::public::input::A) }\n",
        "reading.rs": "// crate::sleep is only a comment\nuse crate::day;\n"
        'const A: &str = "SELECT FROM public.books JOIN nights n";\n'
        "#[cfg(test)]\nmod tests {\n    use crate::sleep;\n}\n",
        "sleep.rs": '#[path = "naps.rs"]\nmod short;\nconst A: &str = "SELECT FROM nights JOIN later";\n#[cfg(test)]\nmod check;\n',
        "naps.rs": "fn a() {}\n",
        "sleep/check.rs": "use crate::reading;\n",
        "public/mod.rs": "// The server itself\nmod media;\npub use media::shelf::{self, Row as Line};\n"
        "use kamille_platform::input;\n",
        "public/media.rs": "// books\nmod shelf;\n\n// health\nmod bed;\n",
        "public/media/shelf.rs": "use super::{bed::{Bed, Size}, super::media};\n",
        "public/media/bed.rs": "",
        "lib.rs": "// books\npub mod cache;\n",
        "cache.rs": "fn a() {}\n",
    }

    def found_in(files):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            for name, text in {**files, "../../reader.json": '{"nights": {}}'}.items():
                path = root / "api/server/src" / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(text)
            return read(root)

    found = found_in(files)
    books, health, server = (found[f] for f in ("books", "health", SERVER))
    expected = [
        (books["lines"], 3 + 1 + 1),
        (books["tests"], 4),
        (books["files"], "reading.rs public/media/shelf.rs cache.rs".split()),
        (books["uses"], {SERVER: {"day", "public::media"}, "health": {
            "public::media::bed::Bed", "public::media::bed::Size"}}),
        (health["tests"], 1),
        (health["uses"], {}),
        (server["uses"], {"books": {"reading", "reading::shelf", "public::media::shelf::Row"},
                          "health": {"sleep", "sleep::nights"}}),
        (health["files"], "sleep.rs sleep/check.rs naps.rs public/media/bed.rs".split()),
        (shared_names(found, "books"), {"health": {"nights"}}),
        (len([*table(found)]), 2 + len(FEATURES)),
    ]  # fmt: skip
    for number, (left, right) in enumerate(expected, 1):
        if isinstance(right, list):
            left, right = sorted(file for file, _ in left), sorted(right)
        assert left == right, f"case {number}: {left} is not {right}"
    assert "  health: public::media::bed::Bed" in [*details(found, "books")]
    wrong = [
        ({"main.rs": files["main.rs"].replace("// health", "// helth")}, "names no feature"),
        ({"main.rs": files["main.rs"].replace("// health", "// helth\n")}, "names no feature"),
        ({"reading.rs": "// novels\nmod shelf;\n"}, "names no feature"),
        ({"main.rs": "mod early;\n\n" + files["main.rs"]}, "early stands above every group"),
        ({"public/mod.rs": "mod early;\n\n" + files["public/mod.rs"]}, "early stands above every group"),
        ({"lost.rs": "fn a() {}\n"}, "lost belongs to nobody"),
    ]
    for change, expected in wrong:
        try:
            found_in({**files, **change})
        except Problem as problem:
            assert expected in str(problem), f"{problem} is not about: {expected}"
        else:
            raise AssertionError(f"nobody noticed: {expected}")
    row = "| Books | 4,000 | 50 | 2: social |"
    for line, same in [
        (row, True), (row.replace("4,000", "4,390"), True), (row.replace("| 50", "| 5,000"), True),
        (row.replace("4,000", "5,000"), False), (row.replace("2: social", "1: social"), False),
        (row.replace("Books", "Health"), False), ("Books", False),
    ]:  # fmt: skip
        assert close(row, line) == same, line
    print("features.py works")


def main():
    asked = sys.argv[1:]
    if asked == ["--self-test"]:
        return self_test()
    if len(asked) > 1 or not {*asked} <= {*FEATURES, "--check"}:
        sys.exit(f"Usage: scripts/features.py [--self-test | --check | {' | '.join(FEATURES)}]")
    try:
        features = read(ROOT)
    except Problem as problem:
        sys.exit(str(problem))
    if asked == ["--check"]:
        if old := check(ROOT, table(features)):
            sys.exit(f"{GUIDE} is out of date. Replace the table by what scripts/features.py prints:\n" + "\n".join(old))
        return print(f"The table in {GUIDE} is up to date")
    print("\n".join(details(features, asked[0]) if asked else table(features)))


if __name__ == "__main__":
    main()
