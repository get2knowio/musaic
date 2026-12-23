#!/usr/bin/env python3
"""List every SQL statement in the app's non-test sources.

One statement
-------------
A statement is one SQL verb written as text in a non-test source file under
`rust/crates/`:

* a Rust string literal (plain, raw, byte or `format!` template) whose first
  word is an SQL verb in capitals followed by the shape that verb needs
  (`UPDATE x SET`, `DELETE FROM x`, `CREATE TABLE`, ...). A statement put
  together from parts is counted once, at the part that holds the verb; the
  other parts do not start with one. A literal that is shared by several call
  sites (a constant, a helper) is counted once, where it is written;
* each `;`-separated statement of such a literal (`execute_batch`) or of a
  `.sql` file, at the line of its own verb;
* a `pragma_update` or `pragma_query` call, which writes a PRAGMA without a
  literal that starts with the word.

Not counted: comments; `#[cfg(test)]` items and the files of `#[cfg(test)]`
modules; `tests/` and `benches/` folders; the crates `musaic-testdata` (test
data), `musaic-store-bench` and `musaic-db-proto` (the measurement itself).
rusqlite's backup API and transaction constructors hold no SQL text and are
not statements; the inventory document names them under its guarantees.

    inventory.py --write FILE   make or refresh the table, keeping annotations
    inventory.py --check FILE   compare the sources with the table (exit 1 if
                                they differ)
"""

import argparse
import hashlib
import os
import re
import subprocess
import sys
from collections import defaultdict, namedtuple

Statement = namedtuple("Statement", "file line kind tables text")

SKIP_CRATES = {"musaic-testdata", "musaic-store-bench", "musaic-db-proto"}

VERBS = re.compile(
    r"""(?x)^(?:
        SELECT\b(?=\s+\S)
      | INSERT\s+(?:OR\s+[A-Z]+\s+)?INTO\b
      | REPLACE\s+INTO\b
      | UPDATE\s+(?:OR\s+[A-Z]+\s+)?[\w{}."]+(?:\s+AS\s+\w+)?\s+SET\b
      | (?:ATTACH|DETACH|SAVEPOINT|REINDEX)\b(?=\s+\S)
      | DELETE\s+FROM\b
      | WITH\s+(?:RECURSIVE\s+)?\w+\s*(?:\([^)]*\)\s*)?AS\s*\(
      | CREATE\s+(?:(?:TEMP|TEMPORARY|UNIQUE|VIRTUAL)\s+)?(?:TABLE|INDEX|VIEW|TRIGGER)\b
      | ALTER\s+TABLE\b
      | DROP\s+(?:TABLE|INDEX|VIEW|TRIGGER)\b
      | PRAGMA\s+[\w{}.]+
      | VACUUM\b
      | (?:BEGIN(?:\s+(?:IMMEDIATE|DEFERRED|EXCLUSIVE))?|COMMIT|ROLLBACK)\s*(?=;|$)
    )"""
)
PRAGMA_CALL = re.compile(r"\.pragma_(?:update|query|query_value)\s*\(")
TEST_ATTR = re.compile(r"#(!?)\[\s*cfg\s*\(\s*(?:test\b|all\s*\(\s*test\b)")
TABLE_AFTER = re.compile(
    r"\b(?:FROM|JOIN|INTO|UPDATE(?:\s+OR\s+[A-Z]+)?|TABLE(?:\s+IF\s+(?:NOT\s+)?EXISTS)?"
    r"|INDEX\s+(?:IF\s+(?:NOT\s+)?EXISTS\s+)?\w+\s+ON)\s+([A-Za-z_{][\w{}]*)"
)
NOT_TABLES = {"SET", "SELECT", "IF", "json_each", "OR"}
RAW_START = re.compile(r'[bc]?r(#*)"')


def lex(source):
    """The source with comments and literal contents blanked, and the string
    literals as (offset of the content, content) pairs."""
    code = list(source)
    strings = []
    i, n = 0, len(source)

    def blank(a, b):
        for k in range(a, b):
            if code[k] != "\n":
                code[k] = " "

    while i < n:
        c = source[i]
        ident_before = i > 0 and (source[i - 1].isalnum() or source[i - 1] == "_")
        if source.startswith("//", i):
            end = source.find("\n", i)
            end = n if end < 0 else end
            blank(i, end)
            i = end
        elif source.startswith("/*", i):
            depth, j = 1, i + 2
            while j < n and depth:
                if source.startswith("/*", j):
                    depth, j = depth + 1, j + 2
                elif source.startswith("*/", j):
                    depth, j = depth - 1, j + 2
                else:
                    j += 1
            blank(i, j)
            i = j
        elif not ident_before and (raw := RAW_START.match(source, i)):
            start = raw.end()
            end = source.find('"' + raw.group(1), start)
            end = n if end < 0 else end
            strings.append((start, source[start:end]))
            blank(start, end)
            i = end + 1 + len(raw.group(1))
        elif c == '"':
            j = i + 1
            while j < n and source[j] != '"':
                j += 2 if source[j] == "\\" else 1
            strings.append((i + 1, source[i + 1 : j]))
            blank(i + 1, j)
            i = j + 1
        elif c == "'":
            if i + 1 < n and source[i + 1] == "\\":
                end = source.find("'", i + 3)
                blank(i + 1, end)
                i = end + 1
            elif i + 2 < n and source[i + 2] == "'":
                blank(i + 1, i + 2)
                i += 3
            else:  # a lifetime or a label
                i += 1
        else:
            i += 1
    return "".join(code), strings


def test_spans(code):
    """The offsets of `#[cfg(test)]` items, and the names of out-of-line test
    modules (`None` in the span list's place for a whole-file attribute)."""
    spans, modules = [], []
    for attr in TEST_ATTR.finditer(code):
        if attr.group(1):
            return [(0, len(code))], []
        depth, i = 0, attr.start()
        while i < len(code):
            ch = code[i]
            if ch in "([":
                depth += 1
            elif ch in ")]":
                depth -= 1
            elif depth == 0 and ch == "{":
                level = 0
                while i < len(code):
                    level += {"{": 1, "}": -1}.get(code[i], 0)
                    i += 1
                    if level == 0:
                        break
                break
            elif depth == 0 and ch in ";,":
                i += 1
                found = re.search(r"\bmod\s+(\w+)\s*;$", code[attr.start() : i])
                if found:
                    modules.append(found.group(1))
                break
            i += 1
        spans.append((attr.start(), i))
    return spans, modules


def unescape(text):
    """Enough of Rust's escapes to read the SQL, keeping the line count: a
    continued line is marked so its indentation reads as one space."""
    text = re.sub(r"\\\n[ \t]*", " \x00", text)
    return text.replace("\\n", " ").replace("\\t", " ").replace('\\"', '"')


def split_sql(text):
    """(offset, segment) for every `;`-separated part, comments removed."""
    text = re.sub(r"--[^\n\x00]*", lambda m: " " * len(m.group()), text)
    parts, start, quote = [], 0, None
    for i, ch in enumerate(text):
        if quote:
            quote = None if ch == quote else quote
        elif ch in "'\"":
            quote = ch
        elif ch == ";":
            parts.append((start, text[start:i]))
            start = i + 1
    parts.append((start, text[start:]))
    return parts


def statements_in(text, first_line, file):
    out = []
    for offset, segment in split_sql(text):
        body = segment.lstrip(" \t\r\n\x00")
        if not VERBS.match(body.replace("\x00", "")):
            continue
        at = offset + len(segment) - len(body)
        line = first_line + text[:at].count("\n") + text[:at].count("\x00")
        shown = " ".join(body.replace("\x00", "").split())
        tables = []
        for name in TABLE_AFTER.findall(shown):
            name = "(dynamic)" if "{" in name else name
            if name not in NOT_TABLES and name not in tables:
                tables.append(name)
        kind = shown.split()[0].rstrip(";").lower()
        out.append(Statement(file, line, kind, ", ".join(tables) or "-", shown))
    return out


def source_files(crates):
    for crate in sorted(os.listdir(crates)):
        if crate in SKIP_CRATES:
            continue
        for folder, dirs, files in os.walk(os.path.join(crates, crate)):
            dirs[:] = sorted(d for d in dirs if d not in ("tests", "benches", "target"))
            for name in sorted(files):
                if name.endswith((".rs", ".sql")):
                    yield os.path.join(folder, name)


def test_module_paths(path, names):
    folder, name = os.path.split(path)
    if name not in ("lib.rs", "main.rs", "mod.rs"):
        folder = os.path.join(folder, name[:-3])
    for module in names:
        yield os.path.join(folder, module + ".rs")
        yield os.path.join(folder, module) + os.sep


def scan(root):
    crates = os.path.join(root, "rust", "crates")
    found, test_only = [], []
    for path in source_files(crates):
        file = os.path.relpath(path, crates).replace(os.sep, "/")
        with open(path, encoding="utf-8") as handle:
            source = handle.read().replace("\r\n", "\n")
        if path.endswith(".sql"):
            found += [(path, s) for s in statements_in(source, 1, file)]
            continue
        code, strings = lex(source)
        spans, modules = test_spans(code)
        test_only += test_module_paths(path, modules)

        def live(offset):
            return not any(a <= offset < b for a, b in spans)

        for offset, content in strings:
            if live(offset):
                line = source.count("\n", 0, offset) + 1
                found += [(path, s) for s in statements_in(unescape(content), line, file)]
        for call in PRAGMA_CALL.finditer(code):
            if live(call.start()):
                line = source.count("\n", 0, call.start()) + 1
                text = " ".join(source[call.start() + 1 : source.find(";", call.start())].split())
                found.append((path, Statement(file, line, "pragma", "-", text)))
    kept = [
        statement
        for path, statement in found
        if not any(path == t or (t.endswith(os.sep) and path.startswith(t)) for t in test_only)
    ]
    return sorted(kept, key=lambda s: (s.file, s.line))


HEADER = (
    "| file | line | module | kind | tables | class | transactional | sketch | statement |\n"
    "|---|---|---|---|---|---|---|---|---|"
)
BEGIN, END = "<!-- statements:begin -->", "<!-- statements:end -->"
COMMIT = re.compile(r"Commit: `([0-9a-f]{7,40})`")
COMMIT_LINE = re.compile(r"Commit: `[^`]*`")


def module_of(file):
    crate, _, rest = file.partition("/")
    parts = rest.removeprefix("src/").rsplit(".", 1)[0].split("/")
    return "::".join([crate] + [p for p in parts if p not in ("lib", "mod", "main")])


def shown_text(statement):
    """The statement as its cell holds it: cut short, with a digest of the
    whole text so two long statements stay apart."""
    text = statement.text.replace("|", "\\|")
    if len(text) <= 100:
        return f"`{text.replace('`', ' ')}`"
    digest = hashlib.sha1(statement.text.encode()).hexdigest()[:6]
    cut = text[:90].rstrip("\\")
    return f"`{cut.replace('`', ' ')}` … {digest}"


def rows_of(document):
    """(file, line, class, transactional, sketch, statement cell) per row."""
    if BEGIN not in document or END not in document:
        return []
    body = document.split(BEGIN, 1)[1].split(END, 1)[0]
    rows = []
    for line in body.split("\n"):
        cells = [c.strip() for c in re.split(r"(?<!\\)\|", line)[1:-1]]
        if len(cells) == 9 and cells[1].isdigit():
            rows.append((cells[0], int(cells[1]), cells[5], cells[6], cells[7], cells[8]))
    return rows


def head(root):
    try:
        done = subprocess.run(
            ["git", "-C", root, "rev-parse", "HEAD"], capture_output=True, text=True, check=True
        )
    except (OSError, subprocess.CalledProcessError):
        return None
    return done.stdout.strip()


def write(root, path, found):
    old = ""
    if os.path.exists(path):
        with open(path, encoding="utf-8") as handle:
            old = handle.read()
    notes = defaultdict(list)
    for file, _, klass, transactional, sketch, cell in rows_of(old):
        notes[(file, cell)].append((klass, transactional, sketch))
    table = [HEADER]
    for s in found:
        cell = shown_text(s)
        kept = notes[(s.file, cell)]
        klass, transactional, sketch = kept.pop(0) if kept else ("?", "-", "-")
        table.append(
            f"| {s.file} | {s.line} | {module_of(s.file)} | {s.kind} | {s.tables} "
            f"| {klass} | {transactional} | {sketch} | {cell} |"
        )
    block = f"{BEGIN}\n" + "\n".join(table) + f"\n{END}"
    commit = head(root) or "unknown"
    if BEGIN in old and END in old:
        # The new line numbers hold at this commit, not at the one named before.
        front = COMMIT_LINE.sub(f"Commit: `{commit}`", old.split(BEGIN, 1)[0], count=1)
        document = front + block + old.split(END, 1)[1]
    else:
        document = f"# Query inventory\n\nCommit: `{commit}`\n\n## Statements\n\n{block}\n"
    with open(path, "w", encoding="utf-8", newline="\n") as handle:
        handle.write(document)
    print(f"{len(found)} statements written to {path}")
    return 0


def check(root, path, found):
    with open(path, encoding="utf-8") as handle:
        document = handle.read()
    named = COMMIT.search(document)
    current = head(root)
    if named and current and not current.startswith(named.group(1)):
        print(
            f"warning: the table was made at {named.group(1)}, the tree is at {current}",
            file=sys.stderr,
        )
    rows = rows_of(document)
    print(f"{len(found)} statements in the sources, {len(rows)} rows in the table")
    want = defaultdict(int)
    for s in found:
        want[(s.file, s.line, shown_text(s))] += 1
    for file, line, _, _, _, cell in rows:
        want[(file, line, cell)] -= 1
    differences = 0
    for (file, line, cell), count in sorted(want.items()):
        for _ in range(count):
            print(f"no row for {file}:{line} {cell}")
            differences += 1
        for _ in range(-count):
            print(f"no statement for the row {file}:{line} {cell}")
            differences += 1
    return 1 if differences or len(found) != len(rows) else 0


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    default_root = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "..", ".."))
    parser.add_argument("--root", default=default_root, help="the repository")
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--write", metavar="FILE")
    mode.add_argument("--check", metavar="FILE")
    args = parser.parse_args(argv)
    found = scan(args.root)
    if args.write:
        return write(args.root, args.write, found)
    return check(args.root, args.check, found)


if __name__ == "__main__":
    sys.exit(main())
