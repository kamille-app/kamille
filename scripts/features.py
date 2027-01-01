#!/usr/bin/env python3
"""Show what is left of each feature in api/server, before it moves to its crate.

Without an argument: the table in docs/architecture.md under "What is left to move". With the
name of a feature: its files, what they take from other files of the server and who takes
something from them. That is the list to start a move with.

A module belongs to the feature in the comment above its `mod` line, such as "// books" in
main.rs, and its own modules follow it unless they have such a comment too. This is a guide
and not a check. It knows modules by their paths, so it misses what a macro builds or what
"use super::*" brings in, and it does not look into SQL functions.

Usage: scripts/features.py [--self-test | FEATURE]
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
GROUP = re.compile(rf"\s*// ({'|'.join(FEATURES)}|The server itself.*)$")
MODULE = re.compile(r"\s*(?:pub(?:\([^)]*\))?\s+)?mod (\w+);")
TEST_MODULE = re.compile(r"#\[cfg\((?:all\()?test\b[^\]]*\]\s*(?:pub(?:\([^)]*\))?\s+)?mod (\w+)\s*([;{])")
PATH = re.compile(r"\b(?:crate|super|kamille_api)\s*::\s*")
HEAD = re.compile(r"(?:\w+\s*::\s*)+")
STEP = re.compile(r"\s*(\w+|\*)\s*(::)?\s*")


def layers():
    """The rules for names in SQL are those of crate-layers.py."""
    sys.dont_write_bytecode = True
    spec = importlib.util.spec_from_file_location("layers", ROOT / "scripts/crate-layers.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def module_of(path, source):
    parts = path.relative_to(source).with_suffix("").parts
    return () if parts in (("main",), ("lib",)) else tuple(p for p in parts if p != "mod")


def paths(code, start, before=()):
    """Yield every path that begins at `start`, with its groups opened."""
    if code[start : start + 1] != "{":
        if step := STEP.match(code, start):
            name = (*before, step[1])
            if step[2]:
                yield from paths(code, step.end(), name)
            else:
                yield name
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
        yield from paths(code, match.start())
        done, depth = HEAD.match(code, match.start()).end(), 0
        while code[done : done + 1] == "{" or depth:
            depth += (code[done] == "{") - (code[done] == "}")
            done += 1


def read(root):
    """Return the size, the names in SQL and the uses of each feature, and its files."""
    rules = layers()
    source = root / "api/server/src"
    known = {*json.loads((root / "api/reader.json").read_text())}
    texts = {module_of(p, source): p for p in sorted(source.glob("**/*.rs")) if p.name != "lib.rs"}
    everything = [*source.glob("**/*.rs")]
    owner, tests = {}, set()
    for path in everything:
        here, feature = module_of(path, source), None
        code = path.read_text()
        for line in code.split("\n"):
            if group := GROUP.match(line):
                feature = group[1] if group[1] in FEATURES else SERVER
            elif (module := MODULE.match(line)) and feature:
                owner[*here, module[1]] = feature
        tests |= {(*here, m[1]) for m in TEST_MODULE.finditer(code) if m[2] == ";"}

    def nearest(module, found):
        return next((module[:n] for n in range(len(module), 0, -1) if module[:n] in found), None)

    def feature_of(module):
        return owner.get(nearest(module, owner), SERVER)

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
            found = {*rules.IN_SCHEMA.findall(text)} | ({*rules.AFTER_KEYWORD.findall(text)} & known)
            for name in found:
                entry["names"][name].add(path.relative_to(source).as_posix())
        code = rules.COMMENT_OR_TEXT.sub(" ", code)
        for name in uses(code):
            ups = next((i for i, part in enumerate(name) if part != "super"), len(name))
            full = (*here[: max(len(here) - ups, 0)], *name[ups:]) if ups else name[1:]
            module = nearest(full, texts)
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
        "day.rs": "use crate::{reading::{self, shelf}, sleep};\nfn a() { kamille_api::sleep::nights() }\n",
        "reading.rs": "// crate::sleep is only a comment\nuse crate::day;\n"
        'const A: &str = "SELECT FROM public.books JOIN nights n";\n'
        "#[cfg(test)]\nmod tests {\n    use crate::sleep;\n}\n",
        "sleep.rs": 'const A: &str = "SELECT FROM nights JOIN later";\n#[cfg(test)]\nmod check;\n',
        "sleep/check.rs": "use crate::reading;\n",
        "public/mod.rs": "mod media;\n",
        "public/media.rs": "// books\nmod shelf;\n\n// health\nmod bed;\n",
        "public/media/shelf.rs": "use super::{bed::{Bed, Size}, super::media};\n",
        "public/media/bed.rs": "",
        "lib.rs": "// books\npub mod cache;\n",
        "cache.rs": "fn a() {}\n",
    }
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        for name, text in {**files, "../../reader.json": '{"nights": {}}'}.items():
            path = root / "api/server/src" / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(text)
        found = read(root)
    books, health, server = (found[f] for f in ("books", "health", SERVER))
    expected = [
        (books["lines"], 3 + 1 + 1),
        (books["tests"], 4),
        (books["files"], "reading.rs public/media/shelf.rs cache.rs".split()),
        (books["uses"], {SERVER: {"day", "public::media"}, "health": {
            "public::media::bed::Bed", "public::media::bed::Size"}}),
        (health["tests"], 1),
        (health["uses"], {}),
        (server["uses"], {"books": {"reading::self", "reading::shelf"}, "health": {"sleep", "sleep::nights"}}),
        (shared_names(found, "books"), {"health": {"nights"}}),
        (len([*table(found)]), 2 + len(FEATURES)),
    ]  # fmt: skip
    for number, (left, right) in enumerate(expected, 1):
        if isinstance(right, list):
            left, right = sorted(file for file, _ in left), sorted(right)
        assert left == right, f"case {number}: {left} is not {right}"
    assert "  health: public::media::bed::Bed" in [*details(found, "books")]
    print("features.py works")


def main():
    asked = sys.argv[1:]
    if asked == ["--self-test"]:
        return self_test()
    if len(asked) > 1 or not {*asked} <= {*FEATURES}:
        sys.exit(f"Usage: scripts/features.py [--self-test | {' | '.join(FEATURES)}]")
    features = read(ROOT)
    print("\n".join(details(features, asked[0]) if asked else table(features)))


if __name__ == "__main__":
    main()
