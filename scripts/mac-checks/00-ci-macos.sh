# What the macOS job of CI runs (.github/workflows/rust-tests.yml), for the
# times that job did not get a runner. Its HFS+ volume step is not repeated
# here. Sourced by scripts/validate_on_mac.sh; keep the two in step with CI.

ci_ui() { cd "$ROOT/frontend" && npm ci && npm run build; }

# The generated audio library the tests read. Tool versions as CI pins them;
# the manifest's timestamp is put back so the checkout stays clean.
ci_synthetic_library() {
  cd "$ROOT/rust" || return 1
  if [ ! -d testdata/synthetic-library/library ]; then
    python3 -m venv "$OUT_DIR/venv" || return 1
    "$OUT_DIR/venv/bin/pip" install --disable-pip-version-check -q \
      numpy==2.5.4 soundfile==0.14.0 mutagen==1.48.1 Pillow==13.0.0 || return 1
    "$OUT_DIR/venv/bin/python" testdata/synthetic-library/gen_fixture_library.py || return 1
    git checkout -- testdata/synthetic-library/library.manifest.json
  fi
  python3 testdata/synthetic-library/verify_library.py
}

in_rust() { cd "$ROOT/rust" && "$@"; }

auto ci-macos-ui        "Build the UI"                 ci_ui
auto ci-macos-library   "Synthetic audio library"      ci_synthetic_library
auto ci-macos-fmt       "cargo fmt --check"            in_rust cargo fmt --all --check
auto ci-macos-clippy    "cargo clippy -D warnings"     in_rust cargo clippy --workspace --all-targets --locked -- -D warnings
auto ci-macos-catalog   "Agent tool catalog is current" in_rust cargo run -q -p musaic-cli --locked -- catalog --check
auto ci-macos-test      "cargo test --workspace"       in_rust cargo test --workspace --locked --no-fail-fast
