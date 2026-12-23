#!/usr/bin/env bash
# Validate on a Mac what CI did not: run by hand, at the Mac.
#
#   scripts/validate_on_mac.sh                 # every check, in order
#   scripts/validate_on_mac.sh --list          # what there is, run nothing
#   scripts/validate_on_mac.sh --only 008      # checks whose id contains "008"
#   scripts/validate_on_mac.sh --auto          # only the checks that need nobody
#   scripts/validate_on_mac.sh --manual        # only the ones that ask you
#   scripts/validate_on_mac.sh --no-app        # do not start the app (it is open already)
#
# The checks live in scripts/mac-checks/*.sh and run in file-name order. To add
# one, add a file there (or lines to an existing one) using the three helpers:
#
#   auto   <id> <title> <command> [args...]    runs the command; pass = exit 0
#   manual <id> <title> <instructions>         shows the instructions and asks
#                                              pass / fail / skip, with a note
#   note   <text>                              a line in the report
#
# A group of manual checks that needs the app open sets USE_APP=1 before them
# and calls stop_app after: the first of them that runs starts the desktop app
# on a scratch config directory and a copy of the synthetic library (never
# ~/.musaic, never a real library, keys in memory, no network).
# MUSAIC_CHECK_LIBRARY names another generated folder to copy instead (for
# checks that need a large collection); it must be inside this checkout or the
# temp directory.
#
# Every run writes a report under rust/target/mac-validation/ (gitignored) and
# exits 1 if any check failed. Works with the bash that macOS ships (3.2).
set -uo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
export PATH="$HOME/.cargo/bin:$PATH"
# What CI sets, for the same reason: far smaller build output.
export CARGO_PROFILE_DEV_DEBUG="${CARGO_PROFILE_DEV_DEBUG:-0}"

MODE=all        # all | auto | manual
ONLY=""
LIST=0
ALLOW_NON_MAC=0
NO_APP=0
USE_APP=0
while [ $# -gt 0 ]; do
  case "$1" in
    --list) LIST=1 ;;
    --auto) MODE=auto ;;
    --manual) MODE=manual ;;
    --only) shift; ONLY="${1:-}" ;;
    --no-app) NO_APP=1 ;;
    --allow-non-mac) ALLOW_NON_MAC=1 ;;   # for trying the script itself elsewhere
    -h|--help) sed -n '2,26p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "unknown option: $1 (try --help)" >&2; exit 2 ;;
  esac
  shift
done

if [ "$LIST" = 0 ] && [ "$ALLOW_NON_MAC" = 0 ] && [ "$(uname -s)" != "Darwin" ]; then
  echo "This is for a Mac ($(uname -s) here). Nothing was run." >&2
  exit 2
fi

OUT_DIR="${CARGO_TARGET_DIR:-$ROOT/rust/target}/mac-validation"
REPORT="$OUT_DIR/report-$(date +%Y%m%d-%H%M%S).md"
PASSED=0; FAILED=0; SKIPPED=0
APP_PID=""; APP_TMP=""

wanted() { # <kind> <id>
  if [ -n "$ONLY" ]; then case "$2" in *"$ONLY"*) ;; *) return 1 ;; esac; fi
  [ "$MODE" = all ] || [ "$MODE" = "$1" ]
}

record() { # <result> <id> <title> [note]
  case "$1" in pass) PASSED=$((PASSED+1)) ;; FAIL) FAILED=$((FAILED+1)) ;; skip) SKIPPED=$((SKIPPED+1)) ;; esac
  printf '| %s | `%s` | %s | %s |\n' "$1" "$2" "$3" "${4:-}" >> "$REPORT"
}

note() {
  [ "$LIST" = 1 ] && return 0
  printf '\n%s\n' "$*"
  printf '| | | %s | |\n' "$*" >> "$REPORT"
}

auto() { # <id> <title> <command...>
  local id="$1" title="$2"; shift 2
  if [ "$LIST" = 1 ]; then printf 'auto    %-28s %s\n' "$id" "$title"; return 0; fi
  wanted auto "$id" || return 0
  local log="$OUT_DIR/$id.log"
  printf '\n== %s: %s\n   (output in %s)\n' "$id" "$title" "$log"
  if "$@" > "$log" 2>&1; then
    echo "   pass"; record pass "$id" "$title"
  else
    echo "   FAIL (exit $?). Last lines:"; tail -n 15 "$log" | sed 's/^/     /'
    record FAIL "$id" "$title" "see $id.log"
  fi
}

manual() { # <id> <title> <instructions>
  local id="$1" title="$2" text="$3" answer="" why=""
  if [ "$LIST" = 1 ]; then printf 'manual  %-28s %s\n' "$id" "$title"; return 0; fi
  wanted manual "$id" || return 0
  if [ "$USE_APP" = 1 ]; then start_app || { record skip "$id" "$title" "the app could not be started"; return 0; }; fi
  printf '\n== %s: %s\n%s\n' "$id" "$title" "$text"
  while :; do
    printf '   [p]ass, [f]ail or [s]kip? '
    read -r answer || answer=s
    case "$answer" in p|P|f|F|s|S) break ;; esac
  done
  case "$answer" in
    p|P) record pass "$id" "$title" ;;
    f|F) printf '   What happened? '; read -r why || why=""; record FAIL "$id" "$title" "$why" ;;
    *)   printf '   Why skipped? (Enter for none) '; read -r why || why=""; record skip "$id" "$title" "$why" ;;
  esac
}

# The desktop app on a scratch config directory, with a copy of the synthetic
# library (or MUSAIC_CHECK_LIBRARY) to choose as the music folder. Prints (and
# copies) that folder.
start_app() {
  if [ "$NO_APP" = 1 ] || [ -n "$APP_PID" ]; then return 0; fi
  local src="${MUSAIC_CHECK_LIBRARY:-$ROOT/rust/testdata/synthetic-library/library}"
  if [ ! -d "$src" ]; then
    echo "   No music folder at $src (run the ci-macos checks first, or see CLAUDE.md)." >&2
    return 1
  fi
  # Only a generated folder: one inside this checkout or the temp directory.
  # A real music library is never copied or opened by a development run.
  local real root tmp
  real="$(cd "$src" && pwd -P)"
  root="$(cd "$ROOT" && pwd -P)"
  tmp="$(cd "${TMPDIR:-/tmp}" && pwd -P)"
  case "$real/" in
    "$root"/*|"$tmp"/*) ;;
    *)
      echo "   MUSAIC_CHECK_LIBRARY must be a generated folder inside $root or $tmp; refusing $real." >&2
      return 1
      ;;
  esac
  APP_TMP="$(mktemp -d)"
  cp -R "$src" "$APP_TMP/library"
  echo "   Building and starting the app (first build takes a while)…"
  ( cd "$ROOT/rust" && exec cargo run -q -p musaic-desktop -- \
      --config-dir "$APP_TMP/config" --dev-memory-secrets --network offline ) \
    > "$OUT_DIR/app.log" 2>&1 &
  APP_PID=$!
  echo "   Music folder to choose in the app: $APP_TMP/library"
  if command -v pbcopy > /dev/null 2>&1; then
    printf '%s' "$APP_TMP/library" | pbcopy && echo "   (copied to the clipboard; in the folder chooser press Cmd+Shift+G and paste)"
  fi
}

stop_app() {
  USE_APP=0
  if [ -n "$APP_PID" ]; then kill "$APP_PID" 2> /dev/null; wait "$APP_PID" 2> /dev/null; APP_PID=""; fi
  if [ -n "$APP_TMP" ] && [ -d "$APP_TMP" ]; then rm -rf "$APP_TMP"; APP_TMP=""; fi
}
trap stop_app EXIT

if [ "$LIST" = 0 ]; then
  mkdir -p "$OUT_DIR"
  {
    echo "# Mac validation, $(date '+%Y-%m-%d %H:%M')"
    echo
    echo "- commit: $(git -C "$ROOT" rev-parse --short HEAD 2> /dev/null) on $(git -C "$ROOT" rev-parse --abbrev-ref HEAD 2> /dev/null)"
    echo "- macOS: $(sw_vers -productVersion 2> /dev/null || uname -sr), $(uname -m)"
    echo
    echo "| result | check | what | note |"
    echo "| --- | --- | --- | --- |"
  } > "$REPORT"
fi

for check in "$ROOT"/scripts/mac-checks/*.sh; do
  [ -f "$check" ] || continue
  # shellcheck source=/dev/null
  . "$check"
done

[ "$LIST" = 1 ] && exit 0
stop_app
printf '\n%d passed, %d failed, %d skipped.\nReport: %s\n' "$PASSED" "$FAILED" "$SKIPPED" "$REPORT"
{ echo; echo "$PASSED passed, $FAILED failed, $SKIPPED skipped."; } >> "$REPORT"
[ "$FAILED" = 0 ]
