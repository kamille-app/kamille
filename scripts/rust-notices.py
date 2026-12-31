#!/usr/bin/env python3
"""Generate API dependency notices with Python 3.11+ and Cargo.

Prime a clean cache with cargo fetch --locked --manifest-path api/Cargo.toml.
Generation and --check run offline. Use --check --strict before distribution.
Review missing archive notices against upstream before adding exact pins to
scripts/notices/rust.toml. --report includes the evidence for those reviews.
"""

import argparse
import hashlib
import io
import json
import os
from pathlib import Path, PurePosixPath
import re
import subprocess
import sys
import tarfile

try:
    import tomllib
except ImportError:  # Older Python with tomli installed
    import tomli as tomllib


ROOT = Path(__file__).resolve().parents[1]
API = ROOT / "api"
OUTPUT = API / "DEPENDENCY_NOTICES.txt"
NOTICES = ROOT / "scripts/notices"
TARGETS = ("x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu")
REGISTRY = "registry+https://github.com/rust-lang/crates.io-index"
LEGAL = re.compile(
    r"(?:unlicen[cs]e|licen[cs]es?|copying|copyright|notices?|patents?|authors|"
    r"attributions?|third[-_]party[-_]notices?)(?:[._-].*)?", re.I
)
# Some bundled works (including IJG and parts of ring) have inline grants.
COMMENT = re.compile(rb"/\*.*?\*/|(?:^\s*//(?![!/])[^\n]*\n)+", re.M | re.S)
GRANT = re.compile(
    rb"permission (?:to use, copy|is hereby granted|is granted to anyone)|"
    rb"redistribution and use in source|This Source Code Form is subject to", re.I
)


def graph():
    lock = tomllib.loads((API / "Cargo.lock").read_text())["package"]
    checksums = {}
    local = set()
    for pkg in lock:
        # Only the crates of this workspace come without a source.
        if "source" not in pkg:
            local.add(pkg["name"])
            continue
        if pkg.get("source") != REGISTRY:
            raise ValueError(f"Review unsupported source for {pkg['name']}")
        checksums[pkg["name"], pkg["version"]] = pkg["checksum"]

    targets = {}
    for target in TARGETS:
        rows = subprocess.check_output(
            ["cargo", "tree", "--workspace", "--frozen", "--color", "never",
             "--edges", "normal,build", "--target", target, "--prefix", "none", "--format", "{p}"],
            text=True, cwd=API,
        ).splitlines()
        seen = set()
        for row in filter(None, rows):
            # Only this workspace may have paths. Never print raw Cargo output to the file.
            crate = re.fullmatch(r"([\w-]+) v[\w.+-]+ \((/.+?)\)(?: \(\*\))?", row)
            if crate and crate[1] in local and API.resolve() in Path(crate[2]).resolve().parents:
                seen.add(crate[1])
                continue
            match = re.fullmatch(r"([\w-]+) v([\w.+-]+)(?: \(proc-macro\))?(?: \(\*\))?", row)
            if not match or match.groups() not in checksums:
                raise ValueError(f"Unrecognized dependency for {target}: {row}")
            # Cargo resolves SQLx proc macros for the host even with --target.
            # On macOS this adds an Apple-only iana-time-zone dependency that
            # neither native Linux release build uses. Keep Linux authoritative.
            if sys.platform == "darwin" and match.groups() == ("core-foundation-sys", "0.8.7"):
                continue
            targets.setdefault(match.groups(), set()).add(target)
        if seen != local or not targets:
            raise ValueError(f"Unexpected dependency tree for {target}")
    return {key: (checksums[key], targets[key]) for key in sorted(targets)}


def archive(name, version, checksum):
    # Read verified archive bytes, never the mutable extracted source directory.
    home = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")).resolve()
    filename = f"{name}-{version}.crate"
    for path in sorted((home / "registry/cache").glob(f"*/{filename}")):
        data = path.read_bytes()
        if hashlib.sha256(data).hexdigest() == checksum:
            return tarfile.open(fileobj=io.BytesIO(data), mode="r:gz")
    raise ValueError(f"No cached archive matching Cargo.lock for {filename}. Run cargo fetch --locked.")


def read_crate(name, version, checksum):
    prefix = f"{name}-{version}/"
    with archive(name, version, checksum) as crate:
        def read(path):
            return crate.extractfile(prefix + path).read()

        pkg = tomllib.loads(read("Cargo.toml").decode())["package"]
        if (pkg["name"], pkg["version"]) != (name, version):
            raise ValueError(f"Manifest mismatch for {prefix}")
        files = {}
        vcs = {}
        has_license = False
        for member in crate:
            if not member.isfile():
                continue
            if not member.name.startswith(prefix):
                raise ValueError(f"Unexpected archive layout for {prefix}")
            path = member.name[len(prefix):]
            leaf = PurePosixPath(path).name
            if path == ".cargo_vcs_info.json":
                vcs = json.loads(read(path))["git"]
            elif (LEGAL.fullmatch(leaf) or path.lower().startswith("licenses/")
                  or path == pkg.get("license-file")):
                files[path] = read(path).decode()
                if (path == pkg.get("license-file") or path.lower().startswith("licenses/")
                        or ("/" not in path and re.match(r"(?:un)?licen[cs]e|copying", leaf, re.I))):
                    has_license |= len(files[path].strip()) > 500
            elif path.endswith((".rs", ".c", ".h", ".inl")):
                data = read(path)
                if GRANT.search(data):
                    for match in COMMENT.finditer(data):
                        if GRANT.search(match[0]):
                            line = data.count(b"\n", 0, match.start()) + 1
                            block = match[0].decode().strip()
                            # Stop after complete ISC/Sun headers before unrelated code notes.
                            first = block.split("\n\n", 1)[0]
                            if first.startswith("//") and first.endswith((
                                "PERFORMANCE OF THIS SOFTWARE.", "=================="
                            )):
                                block = first
                            files[f"{path}:{line}"] = block
    return pkg, vcs, files, has_license


def supplement(catalog, pkg, checksum, vcs, files, lines, reviewed):
    """Apply a source review only to the exact archive that was inspected."""
    name = pkg["name"]
    entry = catalog["package"].get(name)
    if not entry or entry["version"] != pkg["version"]:
        return False
    revision = entry["revision"]
    expected = None if entry.get("unrecorded") else revision
    if (entry["checksum"] != checksum or vcs.get("sha1") != expected
            or entry.get("dirty", False) != vcs.get("dirty", False)
            or entry["repository"] != pkg["repository"].removesuffix(".git")
            or not entry["texts"] or not entry["review"]
            or not set(entry.get("required", [])).issubset(files)):
        raise ValueError(f"Upstream evidence mismatch for {name}. Review scripts/notices/rust.toml.")

    base = f"{entry['repository']}/blob/{revision}/"
    # BullMQ's release commit contains the version bump prepared on the dirty base.
    release = entry.get("release", revision)
    manifest = f"{entry['repository']}/blob/{release}/{entry['manifest']}"
    lines.append(f"  Upstream manifest: {manifest}")
    if "credit" in entry:
        lines.append("  " + entry["credit"])
    sources = []
    for key in entry["texts"]:
        record = catalog["text"][key]
        data = (NOTICES / f"{key}.txt").read_bytes()
        if hashlib.sha256(data).hexdigest() != record["sha256"]:
            raise ValueError(f"Notice checksum mismatch for {key}")
        url = record["source"]
        if url.startswith("https://"):
            # Reviewed upstream supplied terms by license identifier only.
            # Credit the published authors without inventing a holder or year.
            authors = [a.split("<", 1)[0].strip() for a in pkg["authors"]]
            if not all(authors) or not authors or key not in pkg["license"].split("/"):
                raise ValueError(f"Check manifest attribution and license for {name}")
            lines.append("  Authors listed in Cargo.toml: " + ", ".join(authors))
            label = f"{key} terms"
        else:
            url = base + url
            label = "Upstream notice"
        files[f"{label}: {url}"] = data.decode()
        sources.append(f"[{key}]({url})")
    reviewed.append(f"### [{name} {pkg['version']}]({manifest})\n\n"
                    f"{entry['review']}\n\nSources include {', '.join(sources)}.\n")
    return True


def generate():
    packages = graph()
    catalog = tomllib.loads((NOTICES / "rust.toml").read_text(encoding="utf-8"))
    lines = [
        "Kamille API | Rust dependency notices",
        "=====================================",
        "",
        "Generated by scripts/rust-notices.py from api/Cargo.lock.",
        "Cargo normal and build dependencies, including procedural macros.",
        "This inventory can include code removed at link time. It excludes system libraries",
        "and the Rust toolchain. Source links download the exact crates.io releases.",
        "Numbers in brackets refer to texts below. Identical texts are printed once.",
        "Supplemental notices link to the reviewed upstream revisions. Where upstream",
        "supplies only a license declaration, author credits accompany the standard",
        "terms. Author credits identify the names listed in the package manifest.",
        "",
        "This software is based in part on the work of the Independent JPEG Group.",
        "",
    ]
    for target in TARGETS:
        count = sum(target in targets for _, targets in packages.values())
        lines.append(f"{target}  {count} packages")
    lines += ["", "PACKAGES", "========"]
    texts = {}
    gaps = []
    reviewed = []
    for (name, version), (checksum, targets) in packages.items():
        pkg, vcs, files, has_license = read_crate(name, version, checksum)
        source = f"https://crates.io/api/v1/crates/{name}/{version}/download"
        license = pkg.get("license") or pkg.get("license-file")
        lines += ["", f"{name} {version}", f"  Declared license: {license or 'unspecified'}",
                  f"  Source: {source}"]
        if len(targets) != len(TARGETS):
            lines.append("  Only on: " + ", ".join(sorted(targets)))

        if not has_license and license:
            has_license = supplement(catalog, pkg, checksum, vcs, files, lines, reviewed)
        if not has_license or not license:
            revision = vcs.get("sha1", "unrecorded")
            if vcs.get("dirty"):
                revision += " (dirty)"
            gaps.append(f"| [{name} {version}]({source}) | {license} | "
                        f"{pkg.get('repository', 'unknown')} | {revision} |")

        for path, text in sorted(files.items()):
            text = "\n".join(line.rstrip() for line in text.splitlines()).strip("\n")
            if not text or "\0" in text:
                raise ValueError(f"Review malformed notice in {name} {version}/{path}")
            number = texts.setdefault(text, len(texts) + 1)
            lines.append(f"  [{number}] {path}")
    lines += ["", "NOTICE TEXTS", "============"]
    for text, number in texts.items():
        lines += ["", f"----- [{number}] -----", text]
    return ("\n".join(lines) + "\n").encode(), gaps, reviewed, len(packages), len(texts)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="fail on outdated output without writing it")
    parser.add_argument("--strict", action="store_true", help="also fail on missing package licenses")
    parser.add_argument("--report", type=Path, help="write a private gap report outside the repository")
    args = parser.parse_args()
    if args.report and args.report.resolve().is_relative_to(ROOT):
        parser.error("Choose a private report location outside the repository")
    output, gaps, reviewed, packages, texts = generate()
    if args.report:
        args.report.touch(mode=0o600)
        args.report.chmod(0o600)
        args.report.write_text("\n".join([
            "# Rust archive notice review", "",
            f"Reviewed {packages} locked crates on both GNU/Linux targets.",
            f"{len(reviewed)} supplements were verified against pinned archives and notice texts.",
            f"{len(gaps)} unresolved package notices.", "",
            "This check covers detected notices in registry sources. Review the toolchain,",
            "system libraries, final images and corresponding source separately. For MIT",
            "declarations with no copyright statement anywhere in the upstream package,",
            "the output pairs the manifest author names with the SPDX permission and",
            "warranty text. It makes no claim about copyright ownership.", "",
            "## Unresolved archives", "",
            *(["| Locked archive | Declared | Repository | Packaged VCS revision |",
               "| --- | --- | --- | --- |", *gaps] if gaps else ["None."]),
            "", "## Supplemental sources", "", *reviewed,
        ]), encoding="utf-8")
    print(f"{packages} crates, {texts} distinct notice texts, {len(reviewed)} supplements, {len(gaps)} require review")
    if args.check:
        if not OUTPUT.exists() or OUTPUT.read_bytes() != output:
            sys.exit("Stale API dependency notices. Regenerate with scripts/rust-notices.py.")
    else:
        OUTPUT.write_bytes(output)
    if args.strict and gaps:
        sys.exit("Missing package license texts. Use --report outside the repository for details.")


if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError, tarfile.TarError, subprocess.CalledProcessError) as exc:
        sys.exit(str(exc))
