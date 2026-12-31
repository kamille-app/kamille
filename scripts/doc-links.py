#!/usr/bin/env python3
"""Check that every relative link in the Markdown files leads somewhere.

A link must name a file or folder that Git tracks, or that is new and not
ignored, with the same upper and lower case. A #heading must exist in the
Markdown file it points to. Links to websites are not opened.
Run --self-test to check the rules themselves.
"""

from pathlib import Path, PurePosixPath
from urllib.parse import unquote
import posixpath
import re
import subprocess
import sys


ROOT = Path(__file__).resolve().parents[1]
FENCE = re.compile(r"^\s*(`{3,}|~{3,})")
CODE = re.compile(r"(?<!`)(`+)(?!`)(.+?)(?<!`)\1(?!`)")
# [text](target "title"), also for images, and [name]: target.
LINK = re.compile(r"\]\(\s*<?([^\s<>()]*(?:\([^\s<>()]*\)[^\s<>()]*)*)>?(?:\s+[\"'][^)]*)?\s*\)")
REFERENCE = re.compile(r"^ {0,3}\[(?!\^)[^\]]+\]:\s*<?([^\s<>]+)")
HTML = re.compile(r"""<(?:a|img)\b[^>]*?\b(?:href|src)=["']([^"']+)["']""")
HEADING = re.compile(r"^ {0,3}#{1,6}\s+(.*?)(?:\s+#+)?\s*$")
ELSEWHERE = re.compile(r"^(?:[a-zA-Z][a-zA-Z0-9+.-]*:|//)")


def lines(text):
    """Yield (number, line) outside fenced code."""
    fence = None
    for number, line in enumerate(text.splitlines(), 1):
        mark = FENCE.match(line)
        if fence:
            if mark and mark[1].startswith(fence) and not line.strip(" `~"):
                fence = None
        elif mark:
            fence = mark[1]
        else:
            yield number, line


def anchors(text):
    """The anchors that GitHub gives to the headings."""
    found, seen = set(), {}
    for _, line in lines(text):
        heading = HEADING.match(line)
        if not heading:
            continue
        title = re.sub(r"!?\[([^\]]*)\]\([^)]*\)", r"\1", heading[1])
        slug = re.sub(r"[^\w\- ]", "", title.lower()).replace(" ", "-")
        count = seen.get(slug, 0)
        seen[slug] = count + 1
        found.add(f"{slug}-{count}" if count else slug)
    return found


def links(text):
    for number, line in lines(text):
        line = CODE.sub("``", line)
        for pattern in (LINK, REFERENCE, HTML):
            for match in pattern.finditer(line):
                yield number, match[1]


def problems(files, read):
    """Check the Markdown among `files`, all paths of the repository."""
    known = set(files)
    for name in files:
        known.update(str(parent) for parent in PurePosixPath(name).parents)
    headings = {}
    for source in sorted(name for name in files if name.endswith(".md")):
        for number, target in links(read(source)):
            if ELSEWHERE.match(target):
                continue
            path, _, anchor = target.partition("#")
            path = unquote(path.partition("?")[0])
            if path.startswith("/"):
                yield f"{source}:{number}: use a relative link instead of {target}"
                continue
            goal = posixpath.normpath(posixpath.join(posixpath.dirname(source), path)) if path else source
            if goal not in known:
                yield f"{source}:{number}: nothing at {target}"
            elif anchor and goal.endswith(".md"):
                if goal not in headings:
                    headings[goal] = anchors(read(goal))
                if unquote(anchor) not in headings[goal]:
                    yield f"{source}:{number}: no heading for {target}"


def self_test():
    guide = """# Guide
## Two `words`, one-word
## Again
## Again
[file](../api/main.rs) [folder](../api) [folder](../api/) [web](https://example.org/x#y)
[own](#two-words-one-word) [again](#again-1) ![picture](a%20b.png "Title") <a href="#guide">top</a>
`[code](missing.md)` and `` [code](missing.md) ``
```md
[code](missing.md)
# Not a heading
```
[name]: ../README.md#start
[^1]: A footnote
"""
    files = {"docs/guide.md": guide, "docs/a b.png": "", "api/main.rs": "", "README.md": "# Start\n"}

    found = list(problems(list(files), files.__getitem__))
    assert found == [], found
    moved = {name: text for name, text in files.items() if name != "api/main.rs"}
    moved["api/server/main.rs"] = ""
    assert list(problems(list(moved), moved.__getitem__)) == [
        "docs/guide.md:5: nothing at ../api/main.rs"
    ]
    for line, message in {
        "[a](Guide.md)": "nothing at Guide.md",
        "[a](../../other)": "nothing at ../../other",
        "[a](/docs/guide.md)": "use a relative link instead of /docs/guide.md",
        "[a](guide.md#again-2)": "no heading for guide.md#again-2",
        "[a](guide.md#not-a-heading)": "no heading for guide.md#not-a-heading",
        "| [a](b.md) | [c](guide.md) |": "nothing at b.md",
        "[a]: b.md": "nothing at b.md",
        '<img alt="" src="b.png">': "nothing at b.png",
        "[a](b.md 'Title')": "nothing at b.md",
        "`` ` `` [a](b.md)": "nothing at b.md",
    }.items():
        now = {**files, "docs/new.md": "\n" + line}
        found = list(problems(list(now), now.__getitem__))
        assert found == [f"docs/new.md:2: {message}"], (line, found)
    print("The rules work.")


def main():
    if sys.argv[1:] == ["--self-test"]:
        return self_test()
    if sys.argv[1:]:
        sys.exit("Usage: scripts/doc-links.py [--self-test]")
    listed = subprocess.run(
        ["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard"],
        cwd=ROOT, check=True, capture_output=True, text=True,
    ).stdout.split("\0")
    # A file that was deleted but not committed is still in the index.
    files = [name for name in dict.fromkeys(listed) if name and (ROOT / name).exists()]
    found = list(problems(files, lambda name: (ROOT / name).read_text(encoding="utf-8")))
    if found:
        sys.exit("\n".join(found))
    print(f"Checked {sum(name.endswith('.md') for name in files)} Markdown files.")


if __name__ == "__main__":
    main()
