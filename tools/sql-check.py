#!/usr/bin/env python3
"""Compile every literal SQL statement in the backend against the SQLite schema.

Finds Rust string literals (and `concat!` groups of them) that start with a SQL
statement keyword, replaces `$N`/`?N` placeholders with NULL, and runs
`EXPLAIN` on each against an in-memory database built from the SQLite
migrations. SQLite resolves tables, columns and functions when it prepares a
statement, so this catches dialect and schema errors without running the code.
Statements assembled with `format!` or `QueryBuilder` are listed as skipped, though
every literal, fragments included, is still searched for PostgreSQL-only syntax;
tests must cover those.

Usage: tools/sql-check.py [--verbose] [PATH ...]   (default: backend/crates)
Exit status is 1 when any statement fails to compile.
"""

from __future__ import annotations

import re
import sqlite3
import sys
from dataclasses import dataclass
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
MIGRATIONS = ROOT / "backend/crates/thesis-db/migrations"
STATEMENT = re.compile(
    r"^\s*(SELECT\s|WITH\s+(RECURSIVE\s+)?\w+\s*(\(|AS\b)|INSERT\s+INTO\s|UPDATE\s+\w+\s|DELETE\s+FROM\s)"
)
PLACEHOLDER = re.compile(r"[$?]\d+")
FORMAT_CALL = re.compile(r"format!\s*\(\s*$")
SCRIPT_CALL = re.compile(r"raw_sql\s*\(\s*$")
# Timestamp columns hold exactly six fraction digits (backend/vendor/README.md). These
# SQLite clocks write whole seconds, and `%f` alone writes three, so the schema's CHECK
# constraints refuse what they write and text comparison misorders it.
SHORT_CLOCK = re.compile(
    r"\bCURRENT_(TIMESTAMP|TIME)\b|\b(datetime|time)\s*\(\s*'now'|%f(?!000)", re.IGNORECASE
)
# PostgreSQL syntax SQLite lacks. Checked in every string literal, so the fragments a
# QueryBuilder joins (which EXPLAIN cannot compile alone) are covered too.
POSTGRES_ONLY = re.compile(
    r"\bBTRIM\s*\(|\bILIKE\b|::\s*(text|int[248]?|integer|bigint|float[48]|boolean|jsonb?|"
    r"timestamptz|timestamp|date|numeric|varchar|real|regclass)\b|=\s*ANY\s*\(|\bjsonb_\w+\s*\(|"
    r"\barray_agg\s*\(|\bNOW\s*\(\s*\)|\bINTERVAL\s+'|\bDISTINCT\s+ON\b|"
    r"\bIS\s+(NOT\s+)?DISTINCT\s+FROM\b|\bstring_agg\s*\(|\b(plain|websearch_)?to_ts(vector|query)\b|"
    r"\bts_rank\w*\s*\(|\bregexp_\w+\s*\(|\bdate_trunc\s*\(|\bEXTRACT\s*\(|\bGREATEST\s*\(|"
    r"\bLEAST\s*\(|\bgenerate_series\s*\(|\bLATERAL\b|\bunnest\s*\(|\bcardinality\s*\(|"
    r"\barray_length\s*\(|\bFOR\s+UPDATE\b|\bSKIP\s+LOCKED\b|\bxmax\b|\bpg_\w+\s*\(|"
    r"\bAT\s+TIME\s+ZONE\b|\bSIMILAR\s+TO\b|@@|\bbool_(or|and)\s*\(|\bpercentile_\w+|"
    r"\bstddev\w*\s*\(|\bto_char\s*\(|\bmd5\s*\(|\bsplit_part\s*\(|\bconcat_ws\s*\(|\bE'\\",
    re.IGNORECASE,
)
# The bundled SQLite (libsqlite3-sys) is built without SQLITE_ENABLE_MATH_FUNCTIONS, but
# the host SQLite this script uses usually has them, so EXPLAIN would accept these calls.
MATH_FUNCTION = re.compile(
    r"\b(acos|acosh|asin|asinh|atan|atan2|atanh|ceil|ceiling|cos|cosh|degrees|exp|floor|ln|"
    r"log|log10|log2|mod|pi|pow|power|radians|sin|sinh|sqrt|tan|tanh|trunc)\s*\(",
    re.IGNORECASE,
)


@dataclass
class Literal:
    path: Path
    line: int
    text: str
    template: bool
    script: bool


def read_string(source: str, start: int) -> tuple[str, int]:
    """Decode the Rust string literal at `start`; return (value, index after it)."""
    raw = re.match(r'r(#*)"', source[start:])
    if raw:
        hashes = raw.group(1)
        body_start = start + raw.end()
        end = source.index('"' + hashes, body_start)
        return source[body_start:end], end + 1 + len(hashes)
    index, out = start + 1, []
    while source[index] != '"':
        char = source[index]
        if char == "\\":
            follow = source[index + 1]
            if follow == "\n":
                index += 2
                while source[index] in " \t\n":
                    index += 1
                continue
            out.append({"n": "\n", "t": "\t", '"': '"', "\\": "\\", "'": "'", "0": "\0"}.get(follow, follow))
            index += 2
            continue
        out.append(char)
        index += 1
    return "".join(out), index + 1


TOKEN = re.compile(r'concat!\s*\(|r#*"|"|//[^\n]*|\'(?:\\.|[^\\\'])\'')
CONCAT_PART = re.compile(r'\s*(r#*"|")')
CONCAT_SEPARATOR = re.compile(r"\s*,?")


def concat_group(source: str, cursor: int) -> tuple[str, int]:
    """Join the string literals of a `concat!(` whose arguments start at `cursor`."""
    parts = []
    while part := CONCAT_PART.match(source, cursor):
        value, cursor = read_string(source, part.start(1))
        parts.append(value)
        cursor += len(CONCAT_SEPARATOR.match(source, cursor).group())
    return "".join(parts), cursor


def literals(path: Path) -> list[Literal]:
    """String literals in a Rust file, with `concat!` groups joined."""
    source = path.read_text()
    found: list[Literal] = []
    index = 0
    while match := TOKEN.search(source, index):
        text = match.group()
        line = source.count("\n", 0, match.start()) + 1
        if text.startswith(("//", "'")):
            index = match.end()
            continue
        before = max(0, match.start() - 40)
        template = bool(FORMAT_CALL.search(source, before, match.start()))
        script = bool(SCRIPT_CALL.search(source, before, match.start()))
        if text.startswith("concat!"):
            value, index = concat_group(source, match.end())
        else:
            value, index = read_string(source, match.start())
        found.append(Literal(path, line, value, template, script))
    return found


def schema() -> sqlite3.Connection:
    database = sqlite3.connect(":memory:")
    # The table SQLx's migrator creates (sqlx-sqlite 0.8 `ensure_migrations_table`).
    database.execute(
        "CREATE TABLE _sqlx_migrations (version BIGINT PRIMARY KEY, description TEXT NOT NULL, "
        "installed_on TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP, success BOOLEAN NOT NULL, "
        "checksum BLOB NOT NULL, execution_time BIGINT NOT NULL)"
    )
    for migration in sorted(MIGRATIONS.glob("*.sql")):
        database.executescript(migration.read_text())
    return database


def script_statements(text: str) -> list[str]:
    """Split a `raw_sql` script into statements at the semicolons SQLite says end one."""
    statements, current = [], ""
    for piece in text.split(";"):
        current += piece + ";"
        if sqlite3.complete_statement(current):
            statements.append(current)
            current = ""
    statements.append(current)
    return [statement for statement in statements if statement.strip(" \n\t;")]


def compile_error(database: sqlite3.Connection, literal: Literal) -> str | None:
    if math := MATH_FUNCTION.search(literal.text):
        return f"math function {math.group(1)}() is not in the bundled SQLite"
    if clock := SHORT_CLOCK.search(literal.text):
        return f"{clock.group()} is not six fraction digits; use strftime('%Y-%m-%d %H:%M:%f000', ...)"
    statements = script_statements(literal.text) if literal.script else [literal.text]
    try:
        for statement in statements:
            database.execute("EXPLAIN " + PLACEHOLDER.sub("NULL", statement))
    except sqlite3.Error as error:
        return str(error)
    return None


def main(arguments: list[str]) -> int:
    verbose = "--verbose" in arguments
    roots = [Path(a).resolve() for a in arguments if a != "--verbose"] or [ROOT / "backend/crates"]
    files = sorted(p for root in roots for p in ([root] if root.is_file() else root.rglob("*.rs")))
    statements = [lit for path in files if "target" not in path.parts for lit in literals(path) if STATEMENT.match(lit.text)]
    dynamic = [lit for lit in statements if lit.template]
    database = schema()
    failed = fragments = 0
    for literal in statements:
        where = f"{literal.path.relative_to(ROOT)}:{literal.line}"
        error = None if literal in dynamic else compile_error(database, literal)
        if literal in dynamic or error == "incomplete input":
            # format! templates and QueryBuilder prefixes: tests must cover them.
            fragments += 1
            if verbose:
                print(f"skip {where}: {'format! template' if literal in dynamic else 'statement fragment'}")
        elif error:
            failed += 1
            print(f"FAIL {where}: {error}\n     {' '.join(literal.text.split())[:110]}")
    for literal in (lit for path in files if "target" not in path.parts for lit in literals(path)):
        if dialect := POSTGRES_ONLY.search(literal.text):
            failed += 1
            print(f"FAIL {literal.path.relative_to(ROOT)}:{literal.line}: PostgreSQL-only "
                  f"{dialect.group()!r}\n     {' '.join(literal.text.split())[:110]}")
    compiled = len(statements) - fragments
    print(f"{compiled} statements compiled, {failed} failed, {fragments} skipped (format! or fragment)")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
