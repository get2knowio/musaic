"""Tests of inventory.py on invented sources. Run by hand:

    python3 -m unittest discover -s scripts/bench/store -p "test_*.py"
"""

import contextlib
import io
import os
import sys
import tempfile
import unittest
from unittest import mock

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import inventory  # noqa: E402

LIB = r'''
//! "SELECT 1 FROM in_a_doc_comment"
// conn.execute("SELECT 1 FROM in_a_comment", [])
/* "DELETE FROM in_a_block_comment" /* nested */ */
fn one_line(c: &C) { c.execute("DELETE FROM a WHERE id = ?1", []); }
fn multi_line(c: &C) {
    c.query(
        "SELECT x FROM b \
         WHERE y = ?1",
    );
}
fn raw(c: &C) { c.query(r#"UPDATE c SET "d" = 1"#); }
fn formatted(c: &C) {
    let mut sql = format!("SELECT {COLS} FROM e");
    sql.push_str(" WHERE f = ?");
    sql.push_str(" ORDER BY g");
}
fn batch(c: &C) {
    c.execute_batch(
        "CREATE TABLE h (i TEXT DEFAULT ';');
         -- a comment; with a semicolon
         CREATE INDEX h_i ON h(i);",
    );
    c.pragma_update(None, "foreign_keys", "ON");
}
fn prose() { let _ = ("Delete the file", "DELETE", "update the tags", '"', b"}"); }
fn lifetimes<'a>(s: &'a str) -> &'a str { s }

#[cfg(test)]
mod tests {
    fn t(c: &C) { c.execute("DELETE FROM in_a_test WHERE x = '}'", []); }
}

#[cfg(test)]
fn test_only(c: &C) { c.execute("DELETE FROM in_a_test_fn", []); }

#[cfg(test)]
mod outline;

fn after(c: &C) { c.execute("INSERT OR IGNORE INTO j (k) VALUES (?1)", []); }
'''

SQL_FILE = """-- SELECT 1 FROM a_comment;
CREATE TABLE k (l TEXT);
ALTER TABLE k ADD COLUMN m;
"""


def tree(root):
    def put(path, text):
        full = os.path.join(root, *path.split("/"))
        os.makedirs(os.path.dirname(full), exist_ok=True)
        with open(full, "w", encoding="utf-8", newline="\n") as f:
            f.write(text)

    put("rust/crates/one/src/lib.rs", LIB)
    put("rust/crates/one/src/schema.sql", SQL_FILE)
    put("rust/crates/one/src/outline.rs", 'const X: &str = "DELETE FROM outline";')
    put("rust/crates/one/tests/t.rs", 'const X: &str = "DELETE FROM in_tests";')
    for skipped in ("musaic-testdata", "musaic-store-bench", "musaic-db-proto"):
        put(f"rust/crates/{skipped}/src/lib.rs", 'const X: &str = "DELETE FROM skipped";')


class Inventory(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.root = self.tmp.name
        tree(self.root)
        self.table = os.path.join(self.root, "inventory.md")

    def tearDown(self):
        self.tmp.cleanup()

    def run_main(self, *args):
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = inventory.main(["--root", self.root, *args])
        return code, out.getvalue() + err.getvalue()

    def test_finds_each_form_once_and_skips_comments_and_tests(self):
        found = inventory.scan(self.root)
        got = [(s.file, s.line, s.kind, s.tables) for s in found]
        lib, sql = "one/src/lib.rs", "one/src/schema.sql"
        self.assertEqual(
            got,
            [
                (lib, 5, "delete", "a"),
                (lib, 8, "select", "b"),
                (lib, 12, "update", "c"),
                (lib, 14, "select", "e"),
                (lib, 20, "create", "h"),
                (lib, 22, "create", "h"),
                (lib, 24, "pragma", "-"),
                (lib, 40, "insert", "j"),
                (sql, 2, "create", "k"),
                (sql, 3, "alter", "k"),
            ],
        )

    def test_check_passes_for_a_matching_table_and_keeps_annotations(self):
        self.assertEqual(self.run_main("--write", self.table)[0], 0)
        with open(self.table, encoding="utf-8") as f:
            text = f.read()
        text = text.replace("| ? | - | - |", "| point | a guarantee | S1 |", 1)
        with open(self.table, "w", encoding="utf-8") as f:
            f.write(text)
        code, out = self.run_main("--check", self.table)
        self.assertEqual(code, 0, out)
        self.assertIn("10 statements in the sources, 10 rows", out)
        self.run_main("--write", self.table)
        with open(self.table, encoding="utf-8") as f:
            self.assertIn("| point | a guarantee | S1 |", f.read())

    def test_a_refreshed_table_names_the_commit_it_was_made_at(self):
        for commit in ("a" * 40, "b" * 40):
            with mock.patch.object(inventory, "head", return_value=commit):
                self.run_main("--write", self.table)
                code, out = self.run_main("--check", self.table)
            self.assertEqual(code, 0, out)
            self.assertNotIn("warning", out)

    def check_after(self, edit):
        self.run_main("--write", self.table)
        with open(self.table, encoding="utf-8") as f:
            lines = f.read().split("\n")
        at = next(i for i, line in enumerate(lines) if "DELETE FROM a " in line)
        lines = edit(lines, at)
        with open(self.table, "w", encoding="utf-8") as f:
            f.write("\n".join(lines))
        return self.run_main("--check", self.table)

    def test_check_names_a_missing_row(self):
        code, out = self.check_after(lambda ls, i: ls[:i] + ls[i + 1 :])
        self.assertEqual(code, 1)
        self.assertIn("no row for one/src/lib.rs:5", out)

    def test_check_names_a_row_too_many(self):
        code, out = self.check_after(lambda ls, i: ls[:i] + [ls[i]] + ls[i:])
        self.assertEqual(code, 1)
        self.assertIn("no statement for the row one/src/lib.rs:5", out)

    def test_check_names_a_row_at_another_line(self):
        code, out = self.check_after(
            lambda ls, i: ls[:i] + [ls[i].replace("| 5 |", "| 6 |")] + ls[i + 1 :]
        )
        self.assertEqual(code, 1)
        self.assertIn("one/src/lib.rs:6", out)
        self.assertIn("one/src/lib.rs:5", out)


if __name__ == "__main__":
    unittest.main()
