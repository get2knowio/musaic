"""Write the desktop bundle's NOTICES.txt (third-party licence notices).

    python3 scripts/desktop_notices.py [--target aarch64-apple-darwin] [--out FILE]

Default output: rust/target/desktop-notices/NOTICES.txt (gitignored), which
scripts/package_macos.sh ships as Musaic.app/Contents/Resources/NOTICES.txt
through rust/crates/musaic-desktop/tauri.bundle.conf.json.

Sections, in order:

1. Chromaprint / rusty-chromaprint (notices/chromaprint.txt + the LGPL-2.1
   text in notices/LGPL-2.1.txt). Whether a port of Chromaprint carries
   LGPL obligations is an open question; the notice is included without
   prejudice to it.
2. SQLite (bundled into the binary by libsqlite3-sys; public domain).
3. Rust crates linked into the binary for --target: `cargo about generate
   --frozen --fail --format json` with notices/about.toml (normal
   dependencies of musaic-desktop only, workspace crates skipped). Each
   distinct licence text once, with the crates it covers. `--frozen`: no
   network; run `cargo fetch --locked` (crates.io) first on a fresh
   machine. A licence not in about.toml's `accepted` list fails the run.
   Where cargo-about recognised no licence file it gives the standard text,
   whose copyright line is a template ("<year> <owner>"). Those crates get
   their own licence file instead, whole. A crate that ships none keeps the
   standard text, in a block that says so, and is listed with the authors and
   repository its manifest names. NOTICE files of the crates come last.
4. npm packages bundled into the SPA: every non-dev package in
   frontend/package-lock.json, licence text read from frontend/node_modules
   (run `npm ci` first). A package without a licence file gets its
   package.json licence id, author and repository and the standard text in
   notices/<id>.txt.
5. IBM Plex Sans / Mono (frontend/public/fonts/*/OFL.txt).

The run fails when a licence text still has a template's placeholder outside
the blocks marked as standard text. Tests: scripts/test_desktop_notices.py.

Needs cargo-about on PATH or in ~/.cargo/bin (`cargo install cargo-about
--locked --features cli`). Standard library only.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import re
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CRATE = ROOT / "rust" / "crates" / "musaic-desktop"
NOTICES_DIR = CRATE / "notices"
FRONTEND = ROOT / "frontend"
DEFAULT_OUT = ROOT / "rust" / "target" / "desktop-notices" / "NOTICES.txt"
RULE = "=" * 78
BLOCK = "-" * 78
# Marks a block whose text is a standard one, printed because the component
# ships no file with it: the only place a template's placeholder may stand.
STANDARD_TEXT = ("Standard licence text. The component ships no file with this licence, so the copyright "
                 "line\nbelow, if any, is the template's and names nobody.")

# What the SPDX templates (the texts cargo-about falls back to) and the common
# licence pickers leave to be filled in, in <>, [] or {}. 0BSD has no brackets.
PLACEHOLDER = re.compile(
    r"[<\[{]\s*(?:years?|y{4}|x{4}|(?:the )?(?:copyright )?(?:owner|holder)s?|authors?|full ?name"
    r"|(?:owner )?organi[sz]ation|licensor name|(?:name|names) of [^<>\[\]{}\n]+|copyright holder's name)"
    r"\s*[>\]}]|\bYEAR by AUTHOR\b", re.IGNORECASE)
# The Apache licence's own appendix shows such a line as an example of how to
# apply it: part of the licence, not a gap.
APACHE_APPENDIX = re.compile(
    r"How to apply the Apache License to your work\..{0,1800}?limitations\s+under\s+the\s+License",
    re.IGNORECASE | re.DOTALL)

LICENCE_FILE = re.compile(r"(?:^|[-_.])(?:un)?licen[sc]e|^copying", re.IGNORECASE)
LICENCE_DIRS = ("license", "licence", "licenses", "licences")
# Not licence texts although named so: SPDX package metadata, source code.
NOT_A_TEXT = (".spdx", ".rs", ".js", ".ts")
# How a file name names a licence, where that is not the id's first part.
NAMED = {"MIT": "mit", "MIT-0": "mit0", "BSL-1.0": "(?:bsl|boost).*"}


def placeholders(text: str) -> list[str]:
    """The unfilled template placeholders in a licence text."""
    return PLACEHOLDER.findall(APACHE_APPENDIX.sub("", text))


def unfilled(notices: str) -> list[str]:
    """One line per block of a whole NOTICES.txt that has a placeholder it should not have."""
    bad = []
    for block in re.split(rf"^(?:{BLOCK}|{RULE})$", notices, flags=re.MULTILINE):
        found = placeholders(block)
        if found and STANDARD_TEXT not in block:
            bad.append(f"{', '.join(sorted(set(found)))} in: " + " / ".join(block.split("\n")[1:3])[:400])
    return bad


def licence_files(d: Path) -> list[str]:
    """Names of the licence files at the top of a package or in its licence folder."""
    found = []
    for p in d.iterdir():
        if p.is_dir() and p.name.lower() in LICENCE_DIRS:
            found += [f"{p.name}/{f.name}" for f in p.iterdir() if f.is_file()]
        elif p.is_file() and LICENCE_FILE.search(p.name):
            found.append(p.name)
    return sorted(f for f in found if not f.lower().endswith(NOT_A_TEXT))


def names_licence(file: str, spdx_id: str) -> bool:
    tokens = re.split(r"[^a-z0-9]+", re.sub(r"mit[-_.]0", "mit0", file.lower()))
    pattern = NAMED.get(spdx_id) or re.escape(spdx_id.split("-")[0].lower()) + ".*"
    return any(re.fullmatch(pattern, t) for t in tokens)


def files_for(files: list[str], spdx_id: str, declared: str) -> list[str]:
    """The licence files to show for `spdx_id`: those named after it, else those
    named after none of the licences the package declares (a plain LICENSE)."""
    named = [f for f in files if names_licence(f, spdx_id)]
    if named:
        return named
    ids = set(re.findall(r"[A-Za-z0-9.+-]+", declared)) - {"AND", "OR", "WITH"}
    return [f for f in files if not any(names_licence(f, i) for i in ids)]


def read(path: Path) -> str:
    return path.read_text(encoding="utf-8", errors="replace").strip()


def cargo_about() -> str:
    found = shutil.which("cargo-about") or str(Path.home() / ".cargo" / "bin" / "cargo-about")
    if not Path(found).is_file():
        sys.exit("cargo-about not found: cargo install cargo-about --locked --features cli")
    return found


def rust_section(target: str) -> tuple[list[str], int]:
    out = subprocess.run(
        [cargo_about(), "about", "generate", "--frozen", "--fail", "--format", "json",
         "--target", target,
         "-m", str(CRATE / "Cargo.toml"), "-c", str(NOTICES_DIR / "about.toml")],
        cwd=ROOT / "rust", capture_output=True, text=True)
    if out.returncode != 0:
        sys.exit(f"cargo about failed ({out.returncode}):\n{out.stderr[-4000:]}")
    data = json.loads(out.stdout)
    crates = sorted({(c["package"]["name"], c["package"]["version"], c["license"])
                     for c in data["crates"]})
    declared = {(n, v): lic for n, v, lic in crates}
    texts: dict[tuple[str, str], dict] = {}  # cargo-about's, one per distinct text
    own: dict[str, dict] = {}                # files of crates it recognised none in
    no_file: dict[str, tuple[set[str], dict]] = {}
    for lic in data["licenses"]:
        for u in lic["used_by"]:
            p = u["crate"]
            name = f'{p["name"]} {p["version"]}'
            d = Path(p["manifest_path"]).parent
            source = lic.get("source_path")  # null: the standard text
            files = licence_files(d)
            chosen = files_for(files, lic["id"], declared[p["name"], p["version"]])
            if not source and chosen:
                for f in chosen:
                    b = own.setdefault(read(d / f), {"files": set(), "used": set()})
                    b["files"].add(f)
                    b["used"].add(name)
                continue
            # Equal texts are merged, so a crate without a file can also stand
            # under a text found in another crate.
            if not source or (not files and not Path(source).is_relative_to(d)):
                no_file.setdefault(name, (set(), p))[0].add(lic["id"])
            b = texts.setdefault((lic["id"], lic["text"].strip()),
                                 {"name": lic["name"], "used": set(), "standard": not source})
            b["used"].add(name)
    lines = [RULE, f"Rust crates linked into the Musaic binary ({target})", RULE, "",
             f"{len(crates)} crates. Licence expression per crate (as declared):", ""]
    lines += [f"  {n} {v}: {lic}" for n, v, lic in crates]
    lines.append("")
    if no_file:
        lines += [f"{len(no_file)} of them ship no file for the licence they are used under. Its standard "
                  "text is included;", "the attribution available is what their manifests state:", ""]
        for name, (ids, p) in sorted(no_file.items()):
            lines.append(f'  {name} ({", ".join(sorted(ids))}): authors: '
                         f'{", ".join(p.get("authors") or []) or "not stated"}; '
                         f'repository: {p.get("repository") or "not stated"}')
        lines.append("")
    for (spdx_id, text), b in sorted(texts.items(), key=lambda t: (t[0][0], sorted(t[1]["used"]), t[0][1])):
        lines += [BLOCK, f'{b["name"]} ({spdx_id})', "Used by: " + ", ".join(sorted(b["used"])), ""]
        if b["standard"]:
            lines += [STANDARD_TEXT, ""]
        lines += [text, ""]
    for text, b in sorted(own.items(), key=lambda t: (sorted(t[1]["used"]), sorted(t[1]["files"]))):
        lines += [BLOCK, f'Licence file as shipped: {", ".join(sorted(b["files"]))}',
                  "Used by: " + ", ".join(sorted(b["used"])), "", text, ""]
    for c in sorted(data["crates"], key=lambda c: (c["package"]["name"], c["package"]["version"])):
        p = c["package"]
        d = Path(p["manifest_path"]).parent
        for f in sorted(f.name for f in d.iterdir() if f.is_file() and f.name.lower().startswith("notice")):
            if not f.lower().endswith(NOT_A_TEXT):
                lines += [BLOCK, f'{p["name"]} {p["version"]}: its {f} file', "", read(d / f), ""]
    return lines, len(crates)


def npm_section() -> tuple[list[str], int]:
    lock = json.loads((FRONTEND / "package-lock.json").read_text())
    pkgs = []
    for key, meta in lock["packages"].items():
        if not key or meta.get("dev"):
            continue
        d = FRONTEND / key
        if not d.is_dir():
            sys.exit(f"{d} missing: (cd frontend && npm ci)")
        pj = json.loads((d / "package.json").read_text())
        files = licence_files(d)
        if files:
            text = "\n\n".join(read(d / f) for f in files)
        else:
            author = pj.get("author")
            if isinstance(author, dict):
                author = author.get("name")
            standard = NOTICES_DIR / f"{pj.get('license')}.txt"
            if not standard.is_file():
                sys.exit(f"{pj['name']} ships no licence file: add the standard text of its licence as {standard}")
            text = (f"(no licence file in the published package) License: {pj.get('license')}; "
                    f"author: {author or 'not stated'}; {pj.get('repository', {}).get('url', '') if isinstance(pj.get('repository'), dict) else pj.get('repository', '')}"
                    f"\n\n{STANDARD_TEXT}\n\n{read(standard)}")
        pkgs.append((pj["name"], pj["version"], pj.get("license", meta.get("license")), text))
    pkgs.sort()
    lines = [RULE, "JavaScript packages bundled into the Musaic user interface", RULE, "",
             f"{len(pkgs)} packages (non-dev entries of frontend/package-lock.json).", ""]
    for name, ver, lic, text in pkgs:
        lines += [BLOCK, f"{name} {ver} ({lic})", "", text, ""]
    return lines, len(pkgs)


def fonts_section() -> list[str]:
    lines = [RULE, "Fonts", RULE, ""]
    for d in sorted((FRONTEND / "public" / "fonts").iterdir()):
        ofl = d / "OFL.txt"
        if ofl.is_file():
            lines += [BLOCK, f"{d.name} (SIL Open Font License 1.1)", "", ofl.read_text().strip(), ""]
    return lines


SQLITE = """SQLite (bundled into the binary through libsqlite3-sys)
------------------------------------------------------
The SQLite source code is in the public domain
(https://sqlite.org/copyright.html). The libsqlite3-sys / rusqlite
bindings are listed under the Rust crates below.
"""


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(prog="python3 scripts/desktop_notices.py", description=__doc__,
                                 formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--target", default="aarch64-apple-darwin")
    ap.add_argument("--out", type=Path, default=DEFAULT_OUT)
    args = ap.parse_args(argv)

    rust, n_crates = rust_section(args.target)
    npm, n_npm = npm_section()
    head = [
        "Musaic — third-party notices",
        "",
        "Musaic includes the third-party software listed below. Each component is",
        "used under the licence shown with it.",
        "",
        RULE,
        "Native components",
        RULE,
        "",
        (NOTICES_DIR / "chromaprint.txt").read_text().rstrip(),
        "",
        (NOTICES_DIR / "LGPL-2.1.txt").read_text().rstrip(),
        "",
        SQLITE,
    ]
    text = "\n".join(head + rust + npm + fonts_section()) + "\n"
    if bad := unfilled(text):
        sys.exit("licence texts with an unfilled template placeholder instead of the copyright holder:\n  "
                 + "\n  ".join(bad))
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(text, encoding="utf-8")
    print(f"{args.out}: {len(text.encode())} bytes; {n_crates} crates, {n_npm} npm packages, "
          f"sha256 {hashlib.sha256(text.encode()).hexdigest()[:16]}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
