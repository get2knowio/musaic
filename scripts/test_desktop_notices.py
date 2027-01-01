"""Tests of desktop_notices.py: which texts are templates, which licence file is shown.

Standard library only; no cargo-about, registry or node_modules needed. CI runs them
before it writes the notices (.github/actions/desktop-bundle):

    python3 scripts/test_desktop_notices.py
"""
from __future__ import annotations

import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import desktop_notices as dn  # noqa: E402

MIT = "MIT License\n\nCopyright (c) <year> <copyright holders>\n\nPermission is hereby granted"
APPENDIX = """   END OF TERMS AND CONDITIONS

   APPENDIX: How to apply the Apache License to your work.

      To apply the Apache License to your work, attach the following
      boilerplate notice, with the fields enclosed by brackets "[]"
      replaced with your own identifying information.

   Copyright [yyyy] [name of copyright owner]

   Licensed under the Apache License, Version 2.0 (the "License");
   See the License for the specific language governing permissions and
   limitations under the License.
"""


class Placeholders(unittest.TestCase):
    def test_templates(self):
        for line in ("Copyright (c) <year> <owner>.", "Copyright <YEAR> <COPYRIGHT HOLDER>",
                     "Copyright (c) <year> <copyright holders>", "Copyright (c) [year] [fullname]",
                     "Copyright (c) {{ year }} {{ organization }}", "Copyright [yyyy] [name of copyright owner]",
                     "Neither the name of the <organization> nor", "Copyright (C) YEAR by AUTHOR EMAIL"):
            self.assertTrue(dn.placeholders(line), line)

    def test_filled_in_lines_and_code(self):
        for line in ("Copyright (c) [2021] [Marvin Countryman]", "Copyright (c) Microsoft Corporation.",
                     "Copyright 2020 A <a@example.org>", "#[allow(clippy::all)] let x: [u16; 18] = f::<T>();",
                     "the copyright holder or the year", "acknowledgment [including the GNU Public Licence.]"):
            self.assertEqual(dn.placeholders(line), [], line)

    def test_the_apache_appendix_is_not_a_gap(self):
        self.assertEqual(dn.placeholders(APPENDIX), [])
        self.assertEqual(dn.placeholders(APPENDIX.replace("[", "{").replace("]", "}")), [])
        self.assertEqual(dn.placeholders(APPENDIX + "\nISC\n\nCopyright (c) <year> <owner>"), ["<year>", "<owner>"])

    def test_only_a_marked_block_may_have_one(self):
        marked = f"{dn.BLOCK}\nMIT License (MIT)\nUsed by: a 1\n\n{dn.STANDARD_TEXT}\n\n{MIT}\n"
        plain = f"{dn.BLOCK}\nMIT License (MIT)\nUsed by: b 1\n\n{MIT}\n"
        self.assertEqual(dn.unfilled(marked), [])
        [line] = dn.unfilled(marked + plain)
        self.assertIn("Used by: b 1", line)


class LicenceFiles(unittest.TestCase):
    def test_what_counts_as_a_licence_file(self):
        with tempfile.TemporaryDirectory() as tmp:
            d = Path(tmp)
            for name in ("LICENSE_MIT", "license-apache-2.0", "UNLICENSE", "COPYING.txt", "MIT-LICENSE",
                         "LICENSE.spdx", "license.rs", "README.md", "LICENSES/ISC.txt", "src/LICENSE"):
                (d / name).parent.mkdir(exist_ok=True)
                (d / name).write_text("x")
            self.assertEqual(dn.licence_files(d), ["COPYING.txt", "LICENSES/ISC.txt", "LICENSE_MIT", "MIT-LICENSE",
                                                   "UNLICENSE", "license-apache-2.0"])

    def test_the_file_of_the_licence_used(self):
        both = ["LICENSE_APACHE-2.0", "LICENSE_MIT"]
        self.assertEqual(dn.files_for(both, "MIT", "Apache-2.0 OR MIT"), ["LICENSE_MIT"])
        self.assertEqual(dn.files_for(both, "Apache-2.0", "Apache-2.0 OR MIT"), ["LICENSE_APACHE-2.0"])
        self.assertEqual(dn.files_for(["LICENSE", "LICENSE-LIBM-MIT"], "MIT", "Apache-2.0 AND MIT"),
                         ["LICENSE-LIBM-MIT"])
        self.assertEqual(dn.files_for(["LICENSE-MIT", "LICENSE-MIT-0"], "MIT", "MIT OR MIT-0"), ["LICENSE-MIT"])
        self.assertEqual(dn.files_for(["LICENSE-MIT", "LICENSE-MIT-0"], "MIT-0", "MIT OR MIT-0"), ["LICENSE-MIT-0"])
        self.assertEqual(dn.files_for(["LICENSE-BOOST"], "BSL-1.0", "Apache-2.0 OR BSL-1.0"), ["LICENSE-BOOST"])

    def test_a_plain_file_serves_any_licence_and_another_licences_file_none(self):
        self.assertEqual(dn.files_for(["LICENSE"], "ISC", "ISC AND (Apache-2.0 OR ISC)"), ["LICENSE"])
        self.assertEqual(dn.files_for(["LICENSE-APACHE"], "MIT", "MIT OR Apache-2.0"), [])


class RustSection(unittest.TestCase):
    def section(self, tmp: Path, crates: dict[str, dict[str, str]], licences: list[tuple]) -> str:
        """The section for crates {name: {file: text}} and (id, text, source, [names]) from cargo-about."""
        pkgs = {}
        for name, files in crates.items():
            (tmp / name).mkdir()
            for f, text in files.items():
                (tmp / name / f).write_text(text, encoding="utf-8")
            pkgs[name] = {"name": name, "version": "1.0.0", "manifest_path": str(tmp / name / "Cargo.toml"),
                          "authors": [], "repository": f"https://example.org/{name}"}
        out = {"crates": [{"package": p, "license": "MIT"} for p in pkgs.values()],
               "licenses": [{"id": i, "name": i, "text": t, "source_path": s and str(tmp / s),
                             "used_by": [{"crate": pkgs[n]} for n in names]} for i, t, s, names in licences]}
        done = subprocess.CompletedProcess([], 0, json.dumps(out), "")
        with mock.patch.object(dn, "cargo_about", return_value="x"), \
                mock.patch.object(dn.subprocess, "run", return_value=done):
            lines, _ = dn.rust_section("t")
        return "\n".join(lines)

    def test_own_file_standard_text_and_notice(self):
        with tempfile.TemporaryDirectory() as tmp:
            text = self.section(Path(tmp), {
                "has": {"LICENSE_MIT": "Copyright (c) 2017 The Holders", "NOTICE": "made by has"},
                "bare": {}, "merged": {}, "found": {"LICENSE": "MPL text"},
            }, [("MIT", MIT, None, ["bare", "has"]), ("MPL-2.0", "MPL text", "found/LICENSE", ["found", "merged"])])
            self.assertNotIn(tmp, text)
        self.assertEqual(dn.unfilled(text), [])
        self.assertIn("Licence file as shipped: LICENSE_MIT\nUsed by: has 1.0.0\n\nCopyright (c) 2017 The Holders", text)
        self.assertIn(f"MIT (MIT)\nUsed by: bare 1.0.0\n\n{dn.STANDARD_TEXT}\n\n{MIT}", text)
        self.assertIn("2 of them ship no file", text)
        self.assertIn("  bare 1.0.0 (MIT): authors: not stated; repository: https://example.org/bare", text)
        self.assertIn("  merged 1.0.0 (MPL-2.0): ", text)
        self.assertIn("has 1.0.0: its NOTICE file\n\nmade by has", text)

    def test_a_template_in_a_crates_own_file_is_reported(self):
        with tempfile.TemporaryDirectory() as tmp:
            text = self.section(Path(tmp), {"a": {"LICENSE": MIT}}, [("MIT", MIT, "a/LICENSE", ["a"])])
        self.assertEqual(len(dn.unfilled(text)), 1)


if __name__ == "__main__":
    unittest.main()
