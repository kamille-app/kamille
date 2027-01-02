#!/usr/bin/env python3
"""Find database functions that nothing calls. Run --self-test for the rules.

A function is called if its name is in a text of the Rust code, such as a query, or if
a trigger, view, default or constraint of the migrations names it, or a function that
is called itself. Tests, comments and grants do not count, and neither do the texts that
only ask at startup whether a function is there.

One that nothing calls must be on its way out: in api/retired.json, or for a worker in the
list `unchecked` of kamille-migrate.rs. See "A migration" in docs/architecture.md.

Needs Python 3.11+ (tomllib).
"""

import json
from pathlib import Path
import re
import sys

sys.dont_write_bytecode = True
import outside  # noqa: E402


ROOT = Path(__file__).resolve().parents[1]
STARTUP = re.compile(r"has_function_privilege\(|::regprocedure|to_regprocedure\(")
MADE = re.compile(r"\bCREATE (?:OR REPLACE )?(?:FUNCTION|PROCEDURE)\b", re.I)
FUNCTION = re.compile(
    MADE.pattern + r"\s+(?:\w+\.)?(\w+)\s*\((?:(?!\bAS\s+\$).)*\bAS\s+(\$\w*\$)(.*?)\2[^;]*;", re.I | re.S
)
# These name a function without calling it.
ABOUT = re.compile(r"^\s*(?:GRANT|REVOKE|COMMENT|(?:ALTER|DROP)\s+(?:FUNCTION|PROCEDURE))\b[^;]*;", re.I | re.M)
DROPPED = re.compile(r"\bDROP (?:FUNCTION|PROCEDURE)\s+(?:IF EXISTS\s+)?(?:\w+\.)?(\w+)", re.I)
UNCHECKED = re.compile(r"let unchecked = \[(.*?)\];", re.S)


def words(text):
    return set(re.findall(r"\w+", text))


def uncommented(sql):
    return re.sub(r"--[^\n]*", "", re.sub(r"/\*.*?\*/", "", sql, flags=re.S))


def database(migrations):
    """The words of each function that is left after all migrations, and those outside of them."""
    functions, others = {}, set()
    for sql in map(uncommented, migrations):
        if len(MADE.findall(sql)) != len(FUNCTION.findall(sql)):
            sys.exit("A migration makes a function in a way that this check cannot read. Write AS $$ … $$;")
        for name in DROPPED.findall(sql):
            functions.pop(name, None)
        for name, _, body in FUNCTION.findall(sql):
            functions[name] = words(body)
        others |= words(ABOUT.sub("", FUNCTION.sub("", sql)))
    return functions, others


def uncalled(migrations, texts):
    """The functions that no text, no other object and no called function names."""
    functions, called = database(migrations)
    for text in texts:
        if not STARTUP.search(text):
            called |= words(text)
    left = set(functions)
    while found := left & called:
        left -= found
        called = set().union(*(functions[name] for name in found))
    return left


def check():
    migrations = [path.read_text() for path in sorted((ROOT / "api/migrations").glob("*.sql"))]
    texts = [text for _, _, texts in outside.product(ROOT / "api") for text in texts.values()]
    leaving = set(json.loads((ROOT / "api/retired.json").read_text())["functions"])
    worker = UNCHECKED.search((ROOT / "api/server/src/bin/kamille-migrate.rs").read_text())
    return sorted(uncalled(migrations, texts) - leaving - words(worker[1]))


def self_test():
    def make(name, body="SELECT 1", tag="$$"):
        return (f"CREATE FUNCTION public.{name}(p text, OUT n integer) RETURNS integer\n    LANGUAGE sql\n"
                f"    SET search_path TO 'pg_catalog'\n    AS {tag}{body}{tag};\n")

    def left(sql, *texts):
        return uncalled([sql] if isinstance(sql, str) else sql, texts)

    assert left(make("one") + make("two"), "SELECT public.one($1)") == {"two"}
    # A name is a whole word.
    assert left(make("one"), "SELECT public.one_more($1)") == {"one"}
    # Through another function, but not through one that nothing calls, itself or a comment.
    chain = make("one", "SELECT two()", "$_$") + make("two", "SELECT three()") + make("three")
    assert not left(chain, "SELECT one()") and left(chain) == {"one", "two", "three"}
    assert left(make("one", "SELECT one()") + make("two", "SELECT three()") + make("three", "SELECT two()")) == {
        "one", "two", "three"}
    assert left(make("one", "-- two()\n/* three()\n */ SELECT 1") + make("two") + make("three"), "one") == {
        "two", "three"}
    # Objects of the database call, and grants and the check at startup do not.
    for statement in ("CREATE TRIGGER t BEFORE INSERT ON a FOR EACH ROW EXECUTE FUNCTION public.one();",
                      "CREATE VIEW v AS SELECT public.one();", "ALTER TABLE a ALTER b SET DEFAULT public.one();"):
        assert not left(make("one") + statement), statement
    for statement in ("GRANT EXECUTE ON FUNCTION public.one(text) TO role;", "COMMENT ON FUNCTION public.one IS 'x';",
                      "REVOKE ALL ON FUNCTION public.one(p text,\n n integer) FROM PUBLIC;",
                      "ALTER FUNCTION public.one(text) OWNER TO a;"):
        assert left(make("one") + statement) == {"one"}, statement
    for text in ("SELECT has_function_privilege('public.one(text)','EXECUTE')",
                 "('public.one(text)'::regprocedure, true)", "to_regprocedure('public.one(text)')"):
        assert left(make("one"), text) == {"one"}, text
    # The last migration counts.
    assert not left([make("one"), "DROP FUNCTION IF EXISTS public.one(text);"])
    again = make("one").replace("CREATE", "CREATE OR REPLACE")
    assert left([make("one", "SELECT two()") + make("two"), again], "one") == {"two"}
    assert left(["DROP FUNCTION public.one(text);" + make("one")]) == {"one"}
    try:
        left("CREATE FUNCTION public.one() RETURNS integer RETURN 1;" + make("two"))
    except SystemExit:
        pass
    else:
        raise AssertionError("a function without a body was left out")


if __name__ == "__main__":
    if sys.argv[1:] == ["--self-test"]:
        self_test()
    elif sys.argv[1:]:
        sys.exit("Usage: scripts/sql-callers.py [--self-test]")
    elif names := check():
        sys.exit("\n".join(f"Nothing calls {name}" for name in names) + "\nSee how to remove a function in "
                 "docs/architecture.md, \"A migration\" for the API and \"An SQL function\" for a worker")
    else:
        print("Every database function has a caller or is being removed")
