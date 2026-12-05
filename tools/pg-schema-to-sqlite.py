#!/usr/bin/env python3
"""Translate the migrated PostgreSQL schema into the SQLite baseline migration.

Input is `pg_dump --schema-only --no-owner --no-privileges --no-comments` of a
database migrated with every file in `backend/crates/thesis-db/migrations-postgres`.
Output is one SQLite migration: STRICT tables with their keys and checks folded
in, indexes, triggers equivalent to the two PL/pgSQL trigger functions, and an
FTS5 table replacing the `idx_articles_search` GIN index.

The script then loads the result into an in-memory SQLite database and checks
that every PostgreSQL table and column exists. See docs/plans/android/00-plan.md.

Usage:
    scripts/with-test-postgres bash -c '...apply migrations...; pg_dump ... > schema.sql'
    tools/pg-schema-to-sqlite.py schema.sql > backend/crates/thesis-db/migrations/202612040001_sqlite_baseline.sql
"""

from __future__ import annotations

import re
import sqlite3
import sys
from dataclasses import dataclass, field

# Every timestamp column, with or without time zone in PostgreSQL, holds UTC as
# `YYYY-MM-DD HH:MM:SS.ffffff`, the form the patched sqlx-sqlite
# (backend/vendor/README.md) writes for both `DateTime<Utc>` and `NaiveDateTime`.
# SQLite's clock has milliseconds; `%f000` pads them to the same width.
NOW = "(strftime('%Y-%m-%d %H:%M:%f000', 'now'))"

TYPE_MAP = [
    (r"^(integer|bigint|smallint)$", "INTEGER"),
    (r"^(double precision|real|numeric(\(.*\))?)$", "REAL"),
    (r"^boolean$", "INTEGER"),
    (r"^bytea$", "BLOB"),
    (r"^(text|character varying(\(\d+\))?|uuid|date|json|jsonb)$", "TEXT"),
    (r"^timestamp with(out)? time zone$", "TEXT"),
    (r"^(text|character varying)\[\]$", "TEXT"),
]

CAST = re.compile(
    r"::(?:\"char\"|regconfig|regclass|text|character varying|"
    r"timestamp with(?:out)? time zone|jsonb?|integer|bigint|double precision|numeric|boolean|date)"
    r"(?:\[\])?"
)
# `x = ANY (ARRAY[...])`, or `x = ANY ((ARRAY[...]))` once the `::text[]` cast is gone.
ANY_ARRAY = re.compile(r"(<>|=) ANY (?:\(\(ARRAY\[([^\]]*)\]\)\)|\(ARRAY\[([^\]]*)\]\))")


@dataclass
class Column:
    name: str
    pg_type: str
    default: str | None
    not_null: bool


@dataclass
class Table:
    name: str
    columns: list[Column] = field(default_factory=list)
    constraints: list[str] = field(default_factory=list)
    primary_key: list[str] = field(default_factory=list)
    autoincrement: str | None = None


def must(match: re.Match[str] | None, what: str) -> re.Match[str]:
    if match is None:
        raise SystemExit(f"cannot parse {what}")
    return match


def sqlite_type(pg_type: str) -> str:
    for pattern, target in TYPE_MAP:
        if re.match(pattern, pg_type):
            return target
    raise SystemExit(f"unmapped PostgreSQL type: {pg_type}")


def expression(text: str) -> str:
    """Rewrite a PostgreSQL CHECK, WHERE or index expression for SQLite."""
    text = CAST.sub("", text)
    text = ANY_ARRAY.sub(
        lambda m: ("IN" if m.group(1) == "=" else "NOT IN") + f" ({m.group(2) or m.group(3)})", text
    )
    text = re.sub(r"\bbtrim\(", "trim(", text)
    text = re.sub(r"\boctet_length\(", "length(", text)
    text = re.sub(r"\bnow\(\)", NOW, text)
    text = re.sub(r"\btrue\b", "1", text)
    return re.sub(r"\bfalse\b", "0", text)


def default(column: Column) -> str | None:
    value = column.default
    if value is None or value.startswith("nextval("):
        return None
    if value == "now()":
        return NOW
    value = CAST.sub("", value)
    return {"true": "1", "false": "0"}.get(value, value)


DIGITS_DATE = "[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]"
DIGITS_TIME = "[0-9][0-9]:[0-9][0-9]:[0-9][0-9]"
# Exactly microseconds.
DIGITS_FRACTION = ".[0-9][0-9][0-9][0-9][0-9][0-9]"


def format_check(column: Column) -> str | None:
    """A CHECK that the column holds its one text form.

    SQLite compares timestamps as text, so all of them share one fixed-width UTC form
    (see NOW): equal instants are equal text, and a value bound as `DateTime<Utc>`
    compares correctly with one bound as `NaiveDateTime`. A write in another form, or
    invalid JSON, fails instead of sorting wrongly.
    """
    name = f'"{column.name}"'
    if column.pg_type.startswith("timestamp"):
        rule = f"{name} GLOB '{DIGITS_DATE} {DIGITS_TIME}{DIGITS_FRACTION}'"
    elif column.pg_type == "date":
        rule = f"{name} GLOB '{DIGITS_DATE}'"
    elif column.pg_type in ("json", "jsonb") or column.pg_type.endswith("[]"):
        rule = f"json_valid({name})"
    else:
        return None
    return f"{name} IS NULL OR ({rule})"


def statements(dump: str) -> list[str]:
    lines = [line for line in dump.splitlines() if not line.startswith("--")]
    body = "\n".join(lines)
    body = re.sub(r"AS \$\$.*?\$\$;", "AS $$ $$;", body, flags=re.S)
    return [part.strip() for part in body.split(";\n") if part.strip()]


COLUMN_LINE = re.compile(r'^"?(\w+)"? (.+?)(?: DEFAULT (.+?))?( NOT NULL)?$')


def parse_table(statement: str) -> Table:
    header, _, rest = statement.partition("(\n")
    table = Table(must(re.search(r"public\.(\w+)", header), header).group(1))
    for raw in rest.rsplit(")", 1)[0].splitlines():
        line = raw.strip().rstrip(",")
        if not line:
            continue
        if line.startswith("CONSTRAINT "):
            table.constraints.append(constraint_sql(line))
            continue
        # PostgreSQL "C" collation compares bytes, as SQLite's default BINARY does.
        match = COLUMN_LINE.match(line.replace(' COLLATE pg_catalog."C"', ""))
        if not match:
            raise SystemExit(f"cannot parse column in {table.name}: {line}")
        name, pg_type, value, not_null = match.groups()
        table.columns.append(Column(name, pg_type, value, bool(not_null)))
    return table


def constraint_sql(line: str) -> str:
    name, _, body = line.removeprefix("CONSTRAINT ").partition(" ")
    if body.startswith("CHECK "):
        return f"CONSTRAINT {name} CHECK {expression(body.removeprefix('CHECK '))}"
    return f"CONSTRAINT {name} {body}"


def apply_alter(statement: str, tables: dict[str, Table]) -> None:
    match = re.match(r"ALTER TABLE (?:ONLY )?public\.(\w+)\s+(.*)", statement, re.S)
    if not match:
        return
    table, action = tables[match.group(1)], " ".join(match.group(2).split())
    sequence = re.match(r"ALTER COLUMN (\w+) (SET DEFAULT nextval|ADD GENERATED)", action)
    if sequence:
        table.autoincrement = sequence.group(1)
        return
    added = re.match(r"ADD CONSTRAINT (\w+) (.*)", action)
    if added:
        add_constraint(table, added.group(1), added.group(2))


def add_constraint(table: Table, name: str, body: str) -> None:
    if body.startswith("PRIMARY KEY"):
        columns = must(re.search(r"\((.*)\)", body), body).group(1)
        table.primary_key = [c.strip().strip('"') for c in columns.split(",")]
        return
    if body.startswith("CHECK"):
        table.constraints.append(f"CONSTRAINT {name} CHECK {expression(body.removeprefix('CHECK '))}")
        return
    table.constraints.append(f"CONSTRAINT {name} {body.replace('public.', '')}")


def table_sql(table: Table) -> str:
    rowid_key = table.autoincrement if table.primary_key == [table.autoincrement] else None
    parts = []
    for column in table.columns:
        piece = f'"{column.name}" {sqlite_type(column.pg_type)}'
        if column.name == rowid_key:
            # AUTOINCREMENT keeps PostgreSQL sequence semantics: deleted ids are never reused.
            piece += " PRIMARY KEY AUTOINCREMENT"
        elif column.not_null:
            piece += " NOT NULL"
        value = default(column)
        if value is not None:
            piece += f" DEFAULT {value}"
        check = format_check(column)
        if check is not None:
            piece += f" CHECK ({check})"
        parts.append(piece)
    if table.primary_key and not rowid_key:
        parts.append("PRIMARY KEY (" + ", ".join(f'"{c}"' for c in table.primary_key) + ")")
    parts.extend(table.constraints)
    return f'CREATE TABLE "{table.name}" (\n    ' + ",\n    ".join(parts) + "\n) STRICT;"


SKIPPED_INDEXES = {
    # Replaced by the articles_fts FTS5 table below.
    "idx_articles_search",
    # GIN over a text[] column; mentioned_countries is a JSON array in SQLite.
    "ix_articles_mentioned_countries_gin",
}


def index_sql(statement: str) -> str | None:
    match = re.match(
        r"CREATE (UNIQUE )?INDEX (\w+) ON public\.(\w+) USING btree \((.*?)\)( WHERE .*)?$",
        statement,
        re.S,
    )
    if not match:
        name = must(re.search(r"INDEX (\w+)", statement), statement[:80]).group(1)
        if name in SKIPPED_INDEXES:
            return None
        raise SystemExit(f"unsupported index: {statement[:120]}")
    unique, name, table, columns, where = match.groups()
    sql = f'CREATE {unique or ""}INDEX "{name}" ON "{table}" ({expression(columns)})'
    if where:
        sql += f" WHERE {expression(where.removeprefix(' WHERE '))}"
    return sql + ";"


def updated_at_triggers(statements_: list[str], tables: dict[str, Table]) -> list[str]:
    """One trigger per PostgreSQL `update_updated_at_column` trigger."""
    out = []
    for statement in statements_:
        match = re.match(r"CREATE TRIGGER (\w+) BEFORE UPDATE ON public\.(\w+) .*update_updated_at_column", statement)
        if not match:
            continue
        name, table_name = match.groups()
        table = tables[table_name]
        column = next(c for c in table.columns if c.name == "updated_at")
        key = " AND ".join(f'"{c}" = NEW."{c}"' for c in table.primary_key)
        out.append(
            f'CREATE TRIGGER "{name}" AFTER UPDATE ON "{table_name}" FOR EACH ROW\n'
            f'BEGIN\n    UPDATE "{table_name}" SET updated_at = {NOW} WHERE {key};\nEND;'
        )
    return out


HANDWRITTEN = f"""
-- PostgreSQL trigger articles_embedding_text_revision: a changed title or summary
-- advances the embedding text revision and marks the embedding stale.
CREATE TRIGGER "articles_embedding_text_revision" AFTER UPDATE OF title, summary ON "articles"
FOR EACH ROW WHEN NEW.title IS NOT OLD.title OR NEW.summary IS NOT OLD.summary
BEGIN
    UPDATE "articles"
    SET embedding_text_revision = OLD.embedding_text_revision + 1, embedding_generated = 0
    WHERE id = NEW.id;
END;

-- Replaces the idx_articles_search GIN index. Column order matches the PostgreSQL
-- weights A (title), B (summary, source), C (category), D (content); queries rank
-- with bm25(articles_fts, 1.0, 0.4, 0.4, 0.2, 0.1).
CREATE VIRTUAL TABLE "articles_fts" USING fts5(
    title, summary, source, category, content,
    content='articles', content_rowid='id', tokenize='porter unicode61'
);

CREATE TRIGGER "articles_fts_insert" AFTER INSERT ON "articles" BEGIN
    INSERT INTO articles_fts (rowid, title, summary, source, category, content)
    VALUES (NEW.id, NEW.title, NEW.summary, NEW.source, NEW.category, NEW.content);
END;

CREATE TRIGGER "articles_fts_delete" AFTER DELETE ON "articles" BEGIN
    INSERT INTO articles_fts (articles_fts, rowid, title, summary, source, category, content)
    VALUES ('delete', OLD.id, OLD.title, OLD.summary, OLD.source, OLD.category, OLD.content);
END;

CREATE TRIGGER "articles_fts_update" AFTER UPDATE OF title, summary, source, category, content
ON "articles" BEGIN
    INSERT INTO articles_fts (articles_fts, rowid, title, summary, source, category, content)
    VALUES ('delete', OLD.id, OLD.title, OLD.summary, OLD.source, OLD.category, OLD.content);
    INSERT INTO articles_fts (rowid, title, summary, source, category, content)
    VALUES (NEW.id, NEW.title, NEW.summary, NEW.source, NEW.category, NEW.content);
END;
"""


def translate(dump: str) -> tuple[str, dict[str, Table]]:
    parts = statements(dump)
    tables: dict[str, Table] = {}
    for statement in parts:
        if statement.startswith("CREATE TABLE public."):
            table = parse_table(statement)
            tables[table.name] = table
    for statement in parts:
        apply_alter(statement, tables)
    indexes = [sql for s in parts if s.startswith(("CREATE INDEX", "CREATE UNIQUE INDEX")) if (sql := index_sql(s))]
    ordered = sorted(tables.values(), key=lambda t: t.name)
    sections = [
        "-- SQLite baseline generated by tools/pg-schema-to-sqlite.py from the PostgreSQL\n"
        "-- schema after every migration in backend/crates/thesis-db/migrations-postgres.\n"
        "-- Timestamps are TEXT in UTC, all as 'YYYY-MM-DD HH:MM:SS.ffffff', the form the patched\n"
        "-- sqlx-sqlite writes chrono values in (backend/vendor/README.md).\n"
        "-- JSON, jsonb and array columns hold JSON text.",
        "\n\n".join(table_sql(table) for table in ordered),
        "\n".join(indexes),
        "\n\n".join(updated_at_triggers(parts, tables)),
        HANDWRITTEN.strip(),
    ]
    return "\n\n".join(sections) + "\n", tables


def verify(sql: str, tables: dict[str, Table]) -> None:
    database = sqlite3.connect(":memory:")
    database.execute("PRAGMA foreign_keys = ON")
    pending = ""
    for line in sql.splitlines(keepends=True):
        pending += line
        if sqlite3.complete_statement(pending):
            try:
                database.execute(pending)
            except sqlite3.Error as error:
                raise SystemExit(f"SQLite rejected ({error}):\n{pending}") from error
            pending = ""
    for table in tables.values():
        names = {row[1] for row in database.execute(f'PRAGMA table_info("{table.name}")')}
        missing = {column.name for column in table.columns} - names
        if missing:
            raise SystemExit(f"{table.name} lost columns: {sorted(missing)}")
    problems = database.execute("PRAGMA foreign_key_check").fetchall()
    if problems:
        raise SystemExit(f"foreign key check failed: {problems}")
    count = database.execute("SELECT count(*) FROM sqlite_schema WHERE type = 'table'").fetchone()[0]
    print(f"verified: {len(tables)} PostgreSQL tables present; {count} SQLite tables", file=sys.stderr)


def main() -> None:
    if len(sys.argv) != 2:
        raise SystemExit(__doc__)
    with open(sys.argv[1], encoding="utf-8") as handle:
        sql, tables = translate(handle.read())
    verify(sql, tables)
    sys.stdout.write(sql)


if __name__ == "__main__":
    main()
